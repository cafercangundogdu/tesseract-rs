/*
 * Temporary: does a libc spinlock keep threads apart when several of them
 * take it for the first time at the same moment?
 *
 * FreeBSD's stdio protects its table of FILE objects with such a lock
 * (__stdio_thread_lock, taken in fopen() and fclose()). libthr sets the lock
 * up on its first use. This program does the same with locks of its own:
 * for each lock all threads take it once, at the same moment (first use),
 * and then a few more times (later use). A thread that finds another one
 * inside the locked region counts a violation.
 *
 *   spinrace <threads>
 *
 * One line of totals on stdout, and appended to $SPINRACE_LOG when set.
 * Exit status 1 when there was a violation, 3 when the threads got stuck.
 */

#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* lib/libc/include/spinlock.h, which is not installed. */
struct _spinlock {
  long spare1;
  long spare2;
  void *thr_extra;
  int spare3;
};
typedef struct _spinlock spinlock_t;
void _spinlock(spinlock_t *);
void _spinunlock(spinlock_t *);

/* libthr has room for 72 of these locks in a process. */
#define LOCKS 40
#define LATER 3

static spinlock_t locks[LOCKS];
static atomic_int stage = -1; /* 2 * lock for its first use, 2 * lock + 1 for the later uses */
static atomic_int finished;
static atomic_int inside;
static atomic_int first_lock_violations; /* first use of the first lock of the process */
static atomic_int first_use_violations;  /* first use of the other locks */
static atomic_int later_violations;
static int num_threads;

static void locked_region(atomic_int *violations) {
  if (atomic_fetch_add(&inside, 1) != 0) {
    atomic_fetch_add(violations, 1);
  }
  for (volatile int i = 0; i < 100; ++i) {
  }
  atomic_fetch_sub(&inside, 1);
}

static void *worker(void *arg) {
  (void)arg;
  for (int lock = 0; lock < LOCKS; ++lock) {
    while (atomic_load(&stage) < 2 * lock) {
    }
    _spinlock(&locks[lock]);
    locked_region(lock == 0 ? &first_lock_violations : &first_use_violations);
    _spinunlock(&locks[lock]);
    atomic_fetch_add(&finished, 1);

    while (atomic_load(&stage) < 2 * lock + 1) {
    }
    for (int i = 0; i < LATER; ++i) {
      _spinlock(&locks[lock]);
      locked_region(&later_violations);
      _spinunlock(&locks[lock]);
    }
    atomic_fetch_add(&finished, 1);
  }
  return NULL;
}

static void report(const char *state) {
  char line[256];
  int n = snprintf(line, sizeof(line),
                   "SPINRACE pid=%d threads=%d locks=%d %s first_lock_violations=%d "
                   "first_use_violations=%d later_violations=%d\n",
                   (int)getpid(), num_threads, LOCKS, state, atomic_load(&first_lock_violations),
                   atomic_load(&first_use_violations), atomic_load(&later_violations));
  (void)write(1, line, n);
  const char *path = getenv("SPINRACE_LOG");
  if (path != NULL) {
    FILE *log = fopen(path, "a");
    if (log != NULL) {
      fputs(line, log);
      fclose(log);
    }
  }
}

static void stuck(int sig) {
  (void)sig;
  report("STUCK");
  _exit(3);
}

int main(int argc, char **argv) {
  num_threads = argc > 1 ? atoi(argv[1]) : 8;
  signal(SIGALRM, stuck);
  alarm(5);

  pthread_t *threads = calloc(num_threads, sizeof(*threads));
  for (int t = 0; t < num_threads; ++t) {
    pthread_create(&threads[t], NULL, worker, NULL);
  }
  /* Let all of them reach their first wait. */
  usleep(2000);
  for (int s = 0; s < 2 * LOCKS; ++s) {
    atomic_store(&finished, 0);
    atomic_store(&stage, s);
    while (atomic_load(&finished) < num_threads) {
      usleep(20);
    }
  }
  for (int t = 0; t < num_threads; ++t) {
    pthread_join(threads[t], NULL);
  }
  int violations = atomic_load(&first_lock_violations) + atomic_load(&first_use_violations) +
                   atomic_load(&later_violations);
  report("done");
  return violations == 0 ? 0 : 1;
}
