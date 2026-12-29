/* When the program cannot be stopped nothing is collected: the heap grows up to its limit and nothing is lost. */
#include "check.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <ucontext.h>
#include <unistd.h>

enum { LIMIT = 32 << 20, STACK = 1 << 20 };

/* How many bytes of garbage fit before an allocation returns NULL. */
static size_t fill(void) {
  size_t total = 0;
  while (total < (size_t)LIMIT * 4 && GC_malloc(1000) != NULL) {
    total += 1000;
  }
  return total;
}

static void check_grew(size_t total) {
  CHECK(total > LIMIT / 2 && total <= LIMIT);
}

static atomic_bool ready;

static void *give_list(void *arg) {
  (void)arg;
  struct node *list = push(push(NULL, 100, 1), 5000, 2);
  CHECK(list != NULL);
  atomic_store(&ready, true);
  return list;
}

/* The thread ended, and only its result has the list. */
static void after_a_thread(void) {
  pthread_t thread;
  CHECK(pthread_create(&thread, NULL, give_list, NULL) == 0);
  while (!atomic_load(&ready)) {
    usleep(1000);
  }
  GC_gcollect();
  check_grew(fill());
  void *list;
  CHECK(pthread_join(thread, &list) == 0);
  CHECK(check_list(list) == 2);
}

static ucontext_t outside;
static size_t filled;

static void on_own_stack(void) {
  GC_gcollect();
  filled = fill();
}

static void in_a_coroutine(void) {
  ucontext_t inside;
  CHECK(getcontext(&inside) == 0);
  char *stack = malloc(STACK);
  CHECK(stack != NULL);
  inside.uc_stack.ss_sp = stack;
  inside.uc_stack.ss_size = STACK;
  inside.uc_link = &outside;
  makecontext(&inside, on_own_stack, 0);
  CHECK(swapcontext(&outside, &inside) == 0);
  free(stack);
  check_grew(filled);
  /* Back in the stack of the thread it collects again. */
  CHECK(fill() >= (size_t)LIMIT * 4);
}

static void run(void (*program)(void));

static void in_a_child(void) {
  check_grew(fill());
}

static void after_a_fork(void) {
  GC_gcollect();
  run(in_a_child);
  CHECK(fill() >= (size_t)LIMIT * 4);
}

/* A thread that does not use the library forks while the other one collects. The child must be able to allocate. */
static atomic_bool forked;

static void *fork_many(void *arg) {
  (void)arg;
  for (int i = 0; i < 50; i++) {
    run(in_a_child);
  }
  atomic_store(&forked, true);
  return NULL;
}

static void during_collections(void) {
  GC_gcollect();
  pthread_t thread;
  CHECK(pthread_create(&thread, NULL, fork_many, NULL) == 0);
  while (!atomic_load(&forked)) {
    GC_gcollect();
  }
  CHECK(pthread_join(thread, NULL) == 0);
}

static void set_limit(int resource, rlim_t value) {
  struct rlimit limit;
  CHECK(getrlimit(resource, &limit) == 0);
  limit.rlim_cur = value;
  CHECK(setrlimit(resource, &limit) == 0);
}

static void *nothing(void *arg) {
  return arg;
}

static void without_more_threads(void) {
  set_limit(RLIMIT_NPROC, 0);
  pthread_t thread;
  if (pthread_create(&thread, NULL, nothing, NULL) == 0) {
    /* The limit is not for root. */
    CHECK(pthread_join(thread, NULL) == 0);
    return;
  }
  check_grew(fill());
}

__attribute__((noinline)) static void deeper(size_t bytes) {
  volatile char frame[65536];
  frame[0] = 0;
  if (bytes > sizeof frame) {
    deeper(bytes - sizeof frame);
  } else {
    CHECK(fill() >= (size_t)LIMIT * 4);
  }
  frame[1] = frame[0];
}

/* GC_init saw a smaller limit: it still collects deep in the stack. */
static void with_a_larger_stack(void) {
  set_limit(RLIMIT_STACK, 8 << 20);
  deeper(4 << 20);
}

static void run(void (*program)(void)) {
  pid_t child = fork();
  CHECK(child >= 0);
  if (child == 0) {
    if (program == with_a_larger_stack) {
      set_limit(RLIMIT_STACK, 1 << 20);
    }
    GC_set_max_heap_size(LIMIT);
    GC_init();
    program();
    exit(0);
  }
  int status;
  CHECK(waitpid(child, &status, 0) == child);
  CHECK(status == 0);
}

int main(void) {
  run(after_a_thread);
  run(in_a_coroutine);
  run(after_a_fork);
  run(during_collections);
  run(without_more_threads);
  run(with_a_larger_stack);
  return 0;
}
