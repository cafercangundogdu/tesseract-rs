/*
 * Temporary: LD_PRELOAD library for FreeBSD that watches the stdio calls
 * tesseract::LoadDataFromFile() makes on *.traineddata files and reports the
 * ones that do not do what they should. It also reports close() calls that
 * fail and fclose() calls on a FILE that is not open, because a stray close
 * in one thread takes the descriptor away from another.
 *
 * Reports go to stderr and, when SHIM_LOG is set, to that file. The file is
 * opened for each report and closed again, so that the descriptor numbers of
 * the process stay what they are without the library.
 */

#include <sys/types.h>
#include <sys/stat.h>
#include <sys/user.h>

#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <fcntl.h>
#include <pthread.h>
#include <pthread_np.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static FILE *(*real_fopen)(const char *, const char *);
static int (*real_fseek)(FILE *, long, int);
static long (*real_ftell)(FILE *);
static size_t (*real_fread)(void *, size_t, size_t, FILE *);
static int (*real_fclose)(FILE *);
static int (*real_close)(int);

static __thread FILE *cur_fp;
static __thread int cur_fd = -1;
static __thread char cur_path[200];

static void resolve(void) {
  if (real_fopen == NULL) {
    real_fopen = (FILE * (*)(const char *, const char *)) dlsym(RTLD_NEXT, "fopen");
    real_fseek = (int (*)(FILE *, long, int))dlsym(RTLD_NEXT, "fseek");
    real_ftell = (long (*)(FILE *))dlsym(RTLD_NEXT, "ftell");
    real_fread = (size_t(*)(void *, size_t, size_t, FILE *))dlsym(RTLD_NEXT, "fread");
    real_fclose = (int (*)(FILE *))dlsym(RTLD_NEXT, "fclose");
    real_close = (int (*)(int))dlsym(RTLD_NEXT, "close");
  }
}

__attribute__((constructor)) static void shim_init(void) {
  resolve();
}

static void slog(const char *format, ...) {
  char line[700];
  int n = snprintf(line, sizeof(line), "SHIM pid=%d tid=%d ", (int)getpid(),
                   pthread_getthreadid_np());
  va_list ap;
  va_start(ap, format);
  n += vsnprintf(line + n, sizeof(line) - n - 1, format, ap);
  va_end(ap);
  if (n > (int)sizeof(line) - 2) {
    n = sizeof(line) - 2;
  }
  line[n++] = '\n';
  (void)write(2, line, n);
  const char *path = getenv("SHIM_LOG");
  if (path != NULL) {
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    if (fd >= 0) {
      (void)write(fd, line, n);
      real_close(fd);
    }
  }
}

static void stack(void) {
  void *frames[32];
  int n = backtrace(frames, 32);
  char line[700];
  int len = 0;
  for (int i = 0; i < n && len < (int)sizeof(line) - 40; ++i) {
    Dl_info info;
    if (dladdr(frames[i], &info) != 0 && info.dli_fname != NULL) {
      const char *base = strrchr(info.dli_fname, '/');
      len += snprintf(line + len, sizeof(line) - len, " %s+0x%lx",
                      base != NULL ? base + 1 : info.dli_fname,
                      (unsigned long)((char *)frames[i] - (char *)info.dli_fbase));
    } else {
      len += snprintf(line + len, sizeof(line) - len, " %p", frames[i]);
    }
  }
  slog("  stack:%s", line);
}

/* What the descriptor behind fp is at this moment. */
static void describe(FILE *fp) {
  int fd = fileno(fp);
  struct stat st;
  memset(&st, 0, sizeof(st));
  errno = 0;
  int stat_result = fstat(fd, &st);
  int stat_errno = errno;
  errno = 0;
  off_t position = lseek(fd, 0, SEEK_CUR);
  int seek_errno = errno;
  const char *now = "?";
#ifdef F_KINFO
  struct kinfo_file info;
  memset(&info, 0, sizeof(info));
  info.kf_structsize = sizeof(info);
  if (fcntl(fd, F_KINFO, &info) == 0) {
    now = info.kf_path;
  }
#endif
  slog("  fp=%p _flags=0x%x fd=%d (at fopen %d) fstat=%d errno=%d st_size=%jd lseek=%jd errno=%d "
       "fd is now \"%s\"",
       (void *)fp, (unsigned)(unsigned short)fp->_flags, fd, cur_fd, stat_result, stat_errno,
       (intmax_t)st.st_size, (intmax_t)position, seek_errno, now);
}

static int is_traineddata(const char *path) {
  static const char suffix[] = ".traineddata";
  size_t n = path != NULL ? strlen(path) : 0;
  return n >= sizeof(suffix) - 1 && strcmp(path + n - (sizeof(suffix) - 1), suffix) == 0;
}

FILE *fopen(const char *path, const char *mode) {
  resolve();
  FILE *fp = real_fopen(path, mode);
  int saved = errno;
  if (is_traineddata(path)) {
    if (fp == NULL) {
      slog("fopen(\"%s\") = NULL errno=%d (%s)", path, saved, strerror(saved));
    } else {
      cur_fp = fp;
      cur_fd = fileno(fp);
      strlcpy(cur_path, path, sizeof(cur_path));
    }
  }
  errno = saved;
  return fp;
}

int fseek(FILE *fp, long offset, int whence) {
  resolve();
  int result = real_fseek(fp, offset, whence);
  int saved = errno;
  if (fp == cur_fp && result != 0) {
    slog("fseek(\"%s\", %ld, %d) = %d errno=%d (%s)", cur_path, offset, whence, result, saved,
         strerror(saved));
    describe(fp);
  }
  errno = saved;
  return result;
}

long ftell(FILE *fp) {
  resolve();
  errno = 0;
  long result = real_ftell(fp);
  int saved = errno;
  if (fp == cur_fp && result <= 0) {
    slog("ftell(\"%s\") = %ld errno=%d (%s)", cur_path, result, saved, strerror(saved));
    describe(fp);
  }
  errno = saved;
  return result;
}

size_t fread(void *data, size_t size, size_t count, FILE *fp) {
  resolve();
  errno = 0;
  size_t result = real_fread(data, size, count, fp);
  int saved = errno;
  if (fp == cur_fp && result != count) {
    slog("fread(\"%s\") = %zu of %zu errno=%d (%s) ferror=%d feof=%d", cur_path, result, count,
         saved, strerror(saved), ferror(fp), feof(fp));
    describe(fp);
    stack();
  }
  errno = saved;
  return result;
}

int fclose(FILE *fp) {
  resolve();
  if (fp != NULL && fp->_flags == 0) {
    slog("fclose(%p) on a FILE that is not open", (void *)fp);
    stack();
  }
  if (fp == cur_fp) {
    cur_fp = NULL;
  }
  return real_fclose(fp);
}

int close(int fd) {
  resolve();
  int result = real_close(fd);
  int saved = errno;
  if (result != 0) {
    slog("close(%d) = %d errno=%d (%s)", fd, result, saved, strerror(saved));
    stack();
  }
  errno = saved;
  return result;
}
