/* When the program cannot be stopped nothing is collected: the heap grows up to its limit and nothing is lost. */
#define _GNU_SOURCE
#include "check.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/syscall.h>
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

/* A program with one thread forks after some collections: both go on, and what they had stays. */
static void after_a_fork(void) {
  struct node *list = push(push(NULL, 100, 1), 5000, 2);
  CHECK(list != NULL);
  for (int i = 0; i < 3; i++) {
    CHECK(fill() >= (size_t)LIMIT * 4);
    run(in_a_child);
    CHECK(check_list(list) == 2);
  }
  /* A child where no handler of fork runs. */
  pid_t child = (pid_t)syscall(SYS_fork);
  CHECK(child >= 0);
  if (child == 0) {
    check_grew(fill());
    _exit(check_list(list) == 2 ? 0 : 1);
  }
  int status;
  CHECK(waitpid(child, &status, 0) == child);
  CHECK(status == 0);
}

static void still_collects(void) {
  CHECK(fill() >= (size_t)LIMIT * 4);
}

/* As a daemon does: the child of a parent that never collected collects. */
static void before_collecting(void) {
  CHECK(GC_malloc(1000) != NULL);
  run(still_collects);
  still_collects();
}

/* The warning cannot be written, and the program goes on. */
static void without_stderr(void) {
  CHECK(freopen("/dev/full", "w", stderr) != NULL && fileno(stderr) == STDERR_FILENO);
  after_a_thread();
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
  run(before_collecting);
  run(without_stderr);
  run(without_more_threads);
  run(with_a_larger_stack);
  return 0;
}
