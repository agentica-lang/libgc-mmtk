/* When it collects without a limit near: a program that keeps little stays small. And the size of an object. */
#include "check.h"

#include <string.h>

enum { LIVE = 4 << 20, NODE = 500 };

static void check_sizes(void) {
  struct node *list = push(NULL, 100, 1);
  for (size_t size = 0; size < 100000; size += size / 7 + 1) {
    /* volatile: the compiler knows that GC_malloc gives `size` bytes, and would stop a write of more. */
    void *volatile p = GC_malloc(size);
    CHECK(p != NULL && GC_size(p) >= size && GC_size(p) <= size + size / 4 + 4096);
    memset(p, 0xff, GC_size(p));
    list = push(list, 10, (uint32_t)size + 1);
    CHECK(list != NULL);
  }
  GC_gcollect();
  CHECK(check_list(list) > 50);
}

int main(void) {
  GC_init();
  check_sizes();
  struct node *list = NULL;
  for (uint32_t i = 0; i < LIVE / NODE; i++) {
    list = push(list, NODE, i + 1);
    CHECK(list != NULL);
  }
  for (int i = 0; i < 1000000; i++) {
    CHECK(GC_malloc((size_t)i % NODE) != NULL);
  }
  CHECK(check_list(list) == LIVE / NODE);
  /* It allocated 250 MB. */
  CHECK(GC_get_heap_size() >= LIVE && GC_get_heap_size() < (size_t)LIVE * 8);
  return 0;
}
