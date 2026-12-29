/* Threads that allocate at once, and new threads after others ended. */
#include "check.h"

#include <pthread.h>

enum { THREADS = 8, ROUNDS = 3, OBJECTS = 5000 };

static struct node *lists[ROUNDS][THREADS];

struct job {
  struct node **list;
  uint32_t seed;
};

static void *work(void *arg) {
  struct job *job = arg;
  uint32_t random = job->seed;
  struct node *list = NULL;
  for (int i = 0; i < OBJECTS; i++) {
    size_t limit = i % 500 == 0 ? 100000 : 300;
    size_t size = next_random(&random) % limit;
    list = push(list, size, random);
    CHECK(list != NULL);
  }
  *job->list = list;
  return NULL;
}

int main(void) {
  GC_init();
  for (int round = 0; round < ROUNDS; round++) {
    pthread_t threads[THREADS];
    struct job jobs[THREADS];
    for (int i = 0; i < THREADS; i++) {
      jobs[i] = (struct job){&lists[round][i], (uint32_t)(round * THREADS + i + 1)};
      CHECK(pthread_create(&threads[i], NULL, work, &jobs[i]) == 0);
    }
    for (int i = 0; i < THREADS; i++) {
      CHECK(pthread_join(threads[i], NULL) == 0);
    }
  }
  for (int round = 0; round < ROUNDS; round++) {
    for (int i = 0; i < THREADS; i++) {
      CHECK(check_list(lists[round][i]) == OBJECTS);
    }
  }
  return 0;
}
