/*
 * Temporary: the smallest program that shows the problem. Several threads
 * call fopen() at the same moment, as the first stdio calls of the process,
 * and nobody closes anything, so every thread must get a FILE of its own.
 *
 *   cc -O2 -pthread -o fopenrace fopenrace.c
 *   while ./fopenrace; do :; done
 *
 * Exit status 1 and a line on stdout when two threads got the same FILE.
 */

#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

#define THREADS 8

static atomic_int go;
static FILE *files[THREADS];

static void *worker(void *arg) {
  int index = (int)(intptr_t)arg;
  while (!atomic_load(&go)) {
  }
  files[index] = fopen("/dev/null", "r");
  return NULL;
}

int main(void) {
  pthread_t threads[THREADS];
  for (int i = 0; i < THREADS; ++i) {
    pthread_create(&threads[i], NULL, worker, (void *)(intptr_t)i);
  }
  usleep(1000);
  atomic_store(&go, 1);
  for (int i = 0; i < THREADS; ++i) {
    pthread_join(threads[i], NULL);
  }
  int same = 0;
  for (int i = 0; i < THREADS; ++i) {
    for (int j = i + 1; j < THREADS; ++j) {
      if (files[i] != NULL && files[i] == files[j]) {
        printf("FOPENRACE threads %d and %d got the same FILE %p (fd %d)\n", i, j,
               (void *)files[i], fileno(files[i]));
        same = 1;
      }
    }
  }
  return same;
}
