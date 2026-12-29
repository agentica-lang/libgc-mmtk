/* The end of the memory: NULL or what the function of the program returns, nothing already allocated is lost, and a
   raised limit gives more memory. */
#define GC_OOM_FUNC_RETURNS_ALIAS
#include "check.h"

enum { LIMIT = 16 << 20, NODE = 1000 };

static size_t asked;
static int fallback;

static void *give_fallback(size_t bytes) {
  asked = bytes;
  return &fallback;
}

static struct node *fill(struct node *list) {
  for (uint32_t seed = 1;; seed++) {
    struct node *node = push(list, NODE, seed);
    if (node == NULL) {
      return list;
    }
    list = node;
  }
}

static void check_filled(const struct node *list, size_t limit) {
  size_t bytes = check_list(list) * NODE;
  CHECK(bytes > limit / 2 && bytes < limit);
}

int main(void) {
  GC_set_max_heap_size(LIMIT);
  GC_init();

  /* Larger than the limit, and sizes that overflow when a header is added. */
  volatile size_t huge = SIZE_MAX;
  CHECK(GC_malloc((size_t)LIMIT * 2) == NULL);
  CHECK(GC_malloc_atomic(huge) == NULL);
  CHECK(GC_malloc(huge - 8) == NULL);

  struct node *list = fill(NULL);
  check_filled(list, LIMIT);
  GC_set_max_heap_size((size_t)LIMIT * 6);
  list = fill(list);
  check_filled(list, (size_t)LIMIT * 6);

  GC_set_oom_fn(give_fallback);
  CHECK(GC_get_oom_fn() == give_fallback);
  CHECK(GC_malloc(LIMIT) == &fallback);
  CHECK(asked == LIMIT);

  GC_set_max_heap_size(0);
  CHECK(GC_malloc(LIMIT) != &fallback);
  check_filled(list, (size_t)LIMIT * 6);
  return 0;
}
