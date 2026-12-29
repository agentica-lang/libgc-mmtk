/* What an allocation gives: size, alignment, zeroed memory, and bytes that no other object has. */
#include "check.h"

#include <string.h>

enum { OBJECTS = 30000 };

static const size_t sizes[] = {0,    1,    7,    8,     15,    16,    17,    24,     100,     255,    256,
                               1000, 4000, 4096, 16000, 16384, 32768, 65536, 100000, 1 << 20, 9000001};

int main(void) {
  /* Before GC_init on purpose. */
  struct node *list = push(NULL, 100, 1);
  CHECK(list != NULL);
  GC_init();
  GC_init();
  CHECK(check_list(list) == 1);

  /* volatile: the compiler knows that two results of a malloc differ, and would not compare them. */
  void *volatile empty = GC_malloc(0);
  void *volatile other = GC_malloc(0);
  CHECK(empty != NULL && other != NULL && empty != other);

  for (size_t i = 0; i < sizeof sizes / sizeof *sizes; i++) {
    void *p = GC_malloc(sizes[i]);
    CHECK(p != NULL && is_aligned(p));
    check_zeroed(p, sizes[i]);
    memset(p, 0xff, sizes[i]);
    p = GC_malloc_atomic(sizes[i]);
    CHECK(p != NULL && is_aligned(p));
    memset(p, 0xff, sizes[i]);
  }

  uint32_t random = 42;
  for (int i = 0; i < OBJECTS; i++) {
    /* Mostly small, and one of each 256 up to 256 KB. */
    size_t limit = i % 256 == 0 ? 256 << 10 : 512;
    list = push(list, next_random(&random) % limit, (uint32_t)i + 1);
    CHECK(list != NULL);
  }
  CHECK(check_list(list) == OBJECTS + 1);
  return 0;
}
