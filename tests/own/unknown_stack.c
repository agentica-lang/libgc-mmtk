/* The system does not tell where the stack is, as without /proc. */
#define _GNU_SOURCE
#include "check.h"

#include <errno.h>
#include <pthread.h>

enum { LIMIT = 32 << 20 };

/* Instead of the one of glibc. */
int pthread_getattr_np(pthread_t thread, pthread_attr_t *attr) {
  (void)thread;
  (void)attr;
  return ENOENT;
}

/* The main thread still collects. */
int main(void) {
  GC_set_max_heap_size(LIMIT);
  GC_init();
  struct node *list = push(push(NULL, 100, 1), 5000, 2);
  CHECK(list != NULL);
  for (size_t i = 0; i < (size_t)LIMIT * 4 / 1000; i++) {
    CHECK(GC_malloc(1000) != NULL);
  }
  CHECK(check_list(list) == 2);
  return 0;
}
