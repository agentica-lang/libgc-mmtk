/* The end of the memory: NULL or what the function of the program returns, and nothing already allocated is lost. */
#include "check.h"

enum { LIMIT = 64 << 20, NODE = 1000 };

static size_t asked;
static int fallback;
/* volatile: gcc takes GC_malloc for a malloc, whose result is never the address of a variable. */
static void *volatile fallback_address = &fallback;

static void *give_fallback(size_t bytes) {
  asked = bytes;
  return fallback_address;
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

int main(void) {
  GC_set_max_heap_size(LIMIT);
  GC_init();

  /* Larger than the limit, and sizes that overflow when a header is added. */
  volatile size_t huge = SIZE_MAX;
  CHECK(GC_malloc((size_t)LIMIT * 2) == NULL);
  CHECK(GC_malloc_atomic(huge) == NULL);
  CHECK(GC_malloc(huge - 8) == NULL);

  struct node *list = fill(NULL);
  size_t count = check_list(list);
  CHECK(count * NODE > LIMIT / 2 && count * NODE < LIMIT);

  GC_set_oom_fn(give_fallback);
  CHECK(GC_get_oom_fn() == give_fallback);
  CHECK(GC_malloc(LIMIT / 2) == fallback_address);
  CHECK(asked == LIMIT / 2);

  GC_set_max_heap_size((size_t)LIMIT * 2);
  struct node *more = push(list, NODE, 7);
  CHECK((void *)more != fallback_address);
  CHECK(check_list(more) == count + 1);
  return 0;
}
