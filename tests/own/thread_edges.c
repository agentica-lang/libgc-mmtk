/* The first call of the program from several threads at once, and allocations while a thread ends. */
#include "check.h"

#include <pthread.h>

enum { THREADS = 8, OBJECTS = 1000 };

static pthread_barrier_t barrier;
static pthread_key_t key;
static struct node *lists[THREADS][2];

static struct node *build(uint32_t seed) {
  struct node *list = NULL;
  for (uint32_t i = 0; i < OBJECTS; i++) {
    list = push(list, i % 300, seed + i);
    CHECK(list != NULL);
  }
  return list;
}

static void at_thread_end(void *arg) {
  struct node **pair = arg;
  pair[1] = build(1000000);
}

static void *work(void *arg) {
  struct node **pair = arg;
  CHECK(pthread_setspecific(key, pair) == 0);
  pthread_barrier_wait(&barrier);
  pair[0] = build(1);
  return NULL;
}

int main(void) {
  pthread_t threads[THREADS];
  CHECK(pthread_key_create(&key, at_thread_end) == 0);
  CHECK(pthread_barrier_init(&barrier, NULL, THREADS) == 0);
  for (int i = 0; i < THREADS; i++) {
    CHECK(pthread_create(&threads[i], NULL, work, lists[i]) == 0);
  }
  for (int i = 0; i < THREADS; i++) {
    CHECK(pthread_join(threads[i], NULL) == 0);
  }
  for (int i = 0; i < THREADS; i++) {
    CHECK(check_list(lists[i][0]) == OBJECTS);
    CHECK(check_list(lists[i][1]) == OBJECTS);
  }
  return 0;
}
