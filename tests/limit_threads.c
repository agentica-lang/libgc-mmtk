/* Threads that want the last room at once: what is live stays under the limit. */
#include "check.h"

#include <pthread.h>

/* Each round leaves room for one object, and every thread asks for one. MARGIN: the blocks of small objects. */
enum { THREADS = 8, ROUNDS = 8, STEP = 8 << 20, OBJECT = 5 << 20, MARGIN = 1 << 20 };

static pthread_barrier_t barrier;
static void *kept[ROUNDS][THREADS];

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

int main(void) {
  GC_set_max_heap_size(STEP);
  GC_init();
  CHECK(pthread_barrier_init(&barrier, NULL, THREADS) == 0);
  pthread_t threads[THREADS];
  int numbers[THREADS];
  for (int i = 0; i < THREADS; i++) {
    numbers[i] = i;
    CHECK(pthread_create(&threads[i], NULL, work, &numbers[i]) == 0);
  }
  for (int i = 0; i < THREADS; i++) {
    CHECK(pthread_join(threads[i], NULL) == 0);
  }
  return 0;
}
