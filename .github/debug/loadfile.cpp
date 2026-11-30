// Temporary: does what tesseract::LoadDataFromFile() does (fopen, fseek,
// ftell, fseek, fread into a vector, fclose), from several threads that start
// at the same moment, without Tesseract.
//
//   loadfile <file> <threads> <loads per thread> [warm]
//
// With "warm" the main thread opens and closes a FILE once, while the other
// threads exist but before they start, so that their fopen() calls are not
// the first ones of the process.
//
// Exit status 1 and a line per failed load on stderr when a load fails,
// returns other contents than the rest, or when fopen() gives a thread a
// FILE that another thread has open.

#include <atomic>
#include <cerrno>
#include <climits>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <vector>

#include <unistd.h>

static const int kMaxThreads = 64;
// The FILE each thread has open at the moment.
static std::atomic<FILE *> held[kMaxThreads];
static int num_threads;
static std::atomic<int> failures{0};

static bool Load(int thread, const char *filename, std::vector<char> *data, std::string *why) {
  bool result = false;
  char buf[512];
  errno = 0;
  FILE *fp = fopen(filename, "rb");
  if (fp != nullptr) {
    int fd = fileno(fp);
    if (thread >= 0) {
      held[thread].store(fp);
      for (int other = 0; other < num_threads; ++other) {
        if (other != thread && held[other].load() == fp) {
          ++failures;
          fprintf(stderr,
                  "LOADFILE-SAME-FILE pid=%d thread=%d: fopen returned %p (fd %d), which "
                  "thread %d has open\n",
                  getpid(), thread, static_cast<void *>(fp), fd, other);
        }
      }
    }
    int seek_end = fseek(fp, 0, SEEK_END);
    int seek_end_errno = errno;
    auto size = std::ftell(fp);
    int tell_errno = errno;
    int seek_set = fseek(fp, 0, SEEK_SET);
    if (size > 0 && size < LONG_MAX) {
      data->reserve(size + 1);
      data->resize(size);
      errno = 0;
      size_t got = fread(&(*data)[0], 1, size, fp);
      int read_errno = errno;
      result = static_cast<long>(got) == size;
      if (!result) {
        snprintf(buf, sizeof(buf),
                 "fread returned %zu of %ld, errno %d (%s), ferror %d, feof %d, FILE %p, fd %d",
                 got, size, read_errno, strerror(read_errno), ferror(fp), feof(fp),
                 static_cast<void *>(fp), fd);
        *why = buf;
      }
    } else {
      snprintf(buf, sizeof(buf),
               "ftell returned %ld, errno %d (%s), fseek(END) %d errno %d, fseek(SET) %d, "
               "FILE %p, fd %d",
               size, tell_errno, strerror(tell_errno), seek_end, seek_end_errno, seek_set,
               static_cast<void *>(fp), fd);
      *why = buf;
    }
    if (thread >= 0) {
      held[thread].store(nullptr);
    }
    fclose(fp);
  } else {
    int open_errno = errno;
    snprintf(buf, sizeof(buf), "fopen returned NULL, errno %d (%s)", open_errno,
             strerror(open_errno));
    *why = buf;
  }
  return result;
}

static uint64_t Hash(const std::vector<char> &data) {
  uint64_t h = 1469598103934665603ull;
  for (unsigned char c : data) {
    h = (h ^ c) * 1099511628211ull;
  }
  return h;
}

int main(int argc, char **argv) {
  if (argc < 4) {
    fprintf(stderr, "usage: %s <file> <threads> <loads per thread> [warm]\n", argv[0]);
    return 2;
  }
  const char *filename = argv[1];
  num_threads = atoi(argv[2]);
  int loads = atoi(argv[3]);
  bool warm = argc > 4 && strcmp(argv[4], "warm") == 0;
  if (num_threads > kMaxThreads) {
    num_threads = kMaxThreads;
  }

  std::atomic<bool> go{false};
  std::vector<uint64_t> hashes(num_threads * loads, 0);
  std::vector<std::thread> threads;
  for (int t = 0; t < num_threads; ++t) {
    threads.emplace_back([&, t] {
      while (!go.load(std::memory_order_acquire)) {
      }
      for (int i = 0; i < loads; ++i) {
        std::vector<char> data;
        std::string why;
        if (Load(t, filename, &data, &why)) {
          hashes[t * loads + i] = Hash(data);
        } else {
          ++failures;
          fprintf(stderr, "LOADFILE-FAIL pid=%d thread=%d load=%d: %s\n", getpid(), t, i,
                  why.c_str());
        }
      }
    });
  }
  if (warm) {
    // The process has threads now, so stdio takes its locks.
    FILE *fp = fopen(filename, "rb");
    if (fp != nullptr) {
      fclose(fp);
    }
  }
  go.store(true, std::memory_order_release);
  for (auto &thread : threads) {
    thread.join();
  }

  // The reference is read last, so that the threads above make the first
  // stdio calls of the process, as the tests do.
  std::vector<char> reference;
  std::string why;
  if (!Load(-1, filename, &reference, &why)) {
    fprintf(stderr, "LOADFILE-FAIL pid=%d reference: %s\n", getpid(), why.c_str());
    return 1;
  }
  uint64_t expected = Hash(reference);
  for (size_t i = 0; i < hashes.size(); ++i) {
    if (hashes[i] != 0 && hashes[i] != expected) {
      ++failures;
      fprintf(stderr, "LOADFILE-FAIL pid=%d load %zu: contents differ from the reference\n",
              getpid(), i);
    }
  }
  return failures.load() == 0 ? 0 : 1;
}
