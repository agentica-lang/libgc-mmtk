/* Buffers without pointers of 4 KB to 1 MB, as many small as large ones, that the program fills. */
#include "bench.h"

enum { COUNT = 10000, LIVE = 64, SMALLEST_LOG = 12, SIZES = 8 };

static char *live[LIVE];

static void work(void) {
  uint32_t random = 1;
  for (int i = 0; i < COUNT; i++) {
    size_t base = (size_t)1 << (SMALLEST_LOG + next_random(&random) % SIZES);
    size_t size = base + next_random(&random) % base;
    char *buffer = allocate(size, true);
    memset(buffer, 'x', size);
    live[next_random(&random) % LIVE] = buffer;
  }
}

static void drop(void) {
  memset(live, 0, sizeof live);
}

int main(int argc, char **argv) {
  return bench(argc, argv, work, drop);
}
