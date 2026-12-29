/* The memory of a heap that got small goes back to the system. */
#include "check.h"

#include <string.h>
#include <unistd.h>

enum { BYTES = 64 << 20, SMALL = 1000, LARGE = 1 << 20, COLLECTIONS = 8 };

static size_t resident(void) {
  unsigned long pages = 0;
  FILE *file = fopen("/proc/self/statm", "r");
  CHECK(file != NULL && fscanf(file, "%*u %lu", &pages) == 1);
  fclose(file);
  return pages * (size_t)sysconf(_SC_PAGESIZE);
}

/* Not in the frame of main, where an address could stay. */
__attribute__((noinline)) static void fill(size_t size) {
  void **list = NULL;
  for (size_t i = 0; i < BYTES / size; i++) {
    void **object = GC_malloc(size);
    CHECK(object != NULL);
    memset(object, 1, size);
    *object = list;
    list = object;
  }
  CHECK(resident() >= BYTES && GC_get_heap_size() >= BYTES);
}

int main(void) {
  GC_init();
  const size_t sizes[] = {SMALL, LARGE};
  for (int i = 0; i < 2; i++) {
    fill(sizes[i]);
    for (int n = 0; n < COLLECTIONS; n++) {
      GC_gcollect();
    }
    CHECK(resident() < BYTES / 2 && GC_get_heap_size() < BYTES / 2);
  }
  return 0;
}
