/* A pointer to the last byte of an object, or to the one after it, keeps it alive, and a size that fills its place too. The
   objects that follow it stay as they are, and what dies between them is used again. */
#include "check.h"

#include <string.h>

enum { LARGEST = 700, NEIGHBOURS = 3, LARGE_SIZES = 6 };

/* Address of an object, plus its size, less one or not. */
static char **kept;

static unsigned char pattern(size_t size, int neighbour) {
  return (unsigned char)(size * 7 + (size_t)neighbour + 1);
}

/* Not in the frame of the caller, where an address could stay. */
__attribute__((noinline)) static void fill(const size_t *sizes, size_t count) {
  for (size_t i = 0; i < count; i++) {
    for (int n = 0; n < NEIGHBOURS; n++) {
      size_t size = sizes[i];
      char *object = i % 2 == 0 ? GC_malloc(size) : GC_malloc_atomic(size);
      CHECK(object != NULL && is_aligned(object));
      memset(object, pattern(size, n), size);
      /* The middle one is garbage. */
      kept[i * NEIGHBOURS + (size_t)n] = n == 1 ? NULL : object + size - (size_t)(n / 2);
    }
  }
}

__attribute__((noinline)) static void check(const size_t *sizes, size_t count) {
  for (size_t i = 0; i < count; i++) {
    for (int n = 0; n < NEIGHBOURS; n += 2) {
      size_t size = sizes[i];
      const char *start = kept[i * NEIGHBOURS + (size_t)n] - size + (n / 2);
      CHECK(GC_size(start) >= size);
      for (size_t byte = 0; byte < size; byte++) {
        CHECK((unsigned char)start[byte] == pattern(size, n));
      }
    }
  }
}

/* What was freed is given again, of all sizes, zeroed, and the program writes all of it. */
__attribute__((noinline)) static void reuse(uint32_t round) {
  struct node *list = NULL;
  for (uint32_t i = 0; i < 40000; i++) {
    list = push(i % 1000 == 0 ? NULL : list, i % (LARGEST + 1), round * 100000 + i);
    CHECK(list != NULL);
  }
  CHECK(check_list(list) == 1000);
}

/* cchecker: ignore CC-OWN-GC-IN-STATIC: libgc looks for pointers in static data. */
int main(void) {
  GC_init();
  static size_t sizes[LARGEST + LARGE_SIZES];
  size_t count = 0;
  for (size_t size = 1; size <= LARGEST; size++) {
    sizes[count++] = size;
  }
  /* Around the largest small object, and a whole number of pages. */
  const size_t large[LARGE_SIZES] = {8176, 16368, 16384, 16385, 40944, 1 << 20};
  for (int i = 0; i < LARGE_SIZES; i++) {
    sizes[count++] = large[i];
  }
  kept = GC_malloc(count * NEIGHBOURS * sizeof *kept);
  CHECK(kept != NULL);
  fill(sizes, count);
  for (uint32_t round = 0; round < 6; round++) {
    GC_gcollect();
    reuse(round);
    check(sizes, count);
  }
  return 0;
}
