/* What libgc does not promise, or not in all its versions. */
#include "check.h"

#include <errno.h>
#include <string.h>

enum { LIMIT = 48 << 20, SMALL = 1000 };

int main(void) {
  CHECK(GC_size(NULL) == 0);

  errno = 123;
  GC_set_max_heap_size(LIMIT);
  struct node *list = NULL;
  while (check_list(list) * SMALL < LIMIT / 4) {
    for (uint32_t i = 0; i < 1000; i++) {
      list = push(list, SMALL, i + 1);
    }
  }
  size_t small = GC_get_heap_size();
  CHECK(small >= LIMIT / 4 && small <= LIMIT);
  list = NULL;
  GC_gcollect();

  /* What the small objects had stays in the process. */
  void *volatile large = GC_malloc(LIMIT / 2);
  CHECK(large != NULL);
  CHECK(GC_get_heap_size() >= small + LIMIT / 2);
  CHECK(GC_malloc(LIMIT) == NULL);
  CHECK(errno == 123);
  return 0;
}
