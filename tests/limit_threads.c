/* Threads that want the last room at once: what is live stays under the limit, and a request that fits is not refused
   because another thread asks for one that does not. */
#include "check.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>

/* Each round has room for one or two objects more, and every thread asks for one. MARGIN: the blocks of small objects. */
enum { THREADS = 8, ROUNDS = 8, STEP = 8 << 20, OBJECT = 5 << 20, MARGIN = 1 << 20 };

/* The second part starts with some 55 MB in use, and has room for SMALLER * REQUESTS but not for TOO_MUCH. */
enum { LAST_LIMIT = 128 << 20, TOO_MUCH = 96 << 20, SMALLER = 256 << 10, REQUESTS = 40 };

static pthread_barrier_t barrier;
static void *kept[ROUNDS][THREADS];
static atomic_bool done;

/* cchecker: ignore CC-OWN-GC-IN-STATIC: libgc looks for pointers in static data. */
static void *work(void *arg) {
  int thread = *(int *)arg;
  for (int round = 0; round < ROUNDS; round++) {
    int turn = pthread_barrier_wait(&barrier);
    if (turn == PTHREAD_BARRIER_SERIAL_THREAD) {
      GC_set_max_heap_size((size_t)STEP * (size_t)(round + 1));
    }
    pthread_barrier_wait(&barrier);
    kept[round][thread] = GC_malloc_atomic(OBJECT);
    pthread_barrier_wait(&barrier);
    if (turn == PTHREAD_BARRIER_SERIAL_THREAD) {
      size_t live = 0;
      for (int i = 0; i <= round; i++) {
        for (int j = 0; j < THREADS; j++) {
          live += kept[i][j] != NULL ? OBJECT : 0;
        }
      }
      CHECK(live > 0 && live <= (size_t)STEP * (size_t)(round + 1) + MARGIN);
    }
  }
  return NULL;
}

static void *ask_too_much(void *arg) {
  (void)arg;
  pthread_barrier_wait(&barrier);
  while (!atomic_load(&done)) {
    CHECK(GC_malloc_atomic(TOO_MUCH) == NULL);
  }
  return NULL;
}

static void *ask_what_fits(void *arg) {
  (void)arg;
  pthread_barrier_wait(&barrier);
  for (int i = 0; i < REQUESTS; i++) {
    CHECK(GC_malloc_atomic(SMALLER) != NULL);
  }
  atomic_store(&done, true);
  return NULL;
}

static void run(void *(*first)(void *), void *(*others)(void *)) {
  CHECK(pthread_barrier_init(&barrier, NULL, THREADS) == 0);
  pthread_t threads[THREADS];
  int numbers[THREADS];
  for (int i = 0; i < THREADS; i++) {
    numbers[i] = i;
    CHECK(pthread_create(&threads[i], NULL, i == 0 ? first : others, &numbers[i]) == 0);
  }
  for (int i = 0; i < THREADS; i++) {
    CHECK(pthread_join(threads[i], NULL) == 0);
  }
  CHECK(pthread_barrier_destroy(&barrier) == 0);
}

int main(void) {
  GC_set_max_heap_size(STEP);
  GC_init();
  run(work, work);
  GC_set_max_heap_size(LAST_LIMIT);
  run(ask_what_fits, ask_too_much);
  return 0;
}
