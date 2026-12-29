/* Many small objects of 16 to 64 bytes, and the last thousand are alive. */
#include "bench.h"

enum { COUNT = 8000000, LIVE = 1000 };

struct item {
  struct item *other;
  uint64_t value;
};

static struct item *live[LIVE];

static void work(void) {
  uint32_t random = 1;
  for (uint32_t i = 0; i < COUNT; i++) {
    struct item *item = allocate(sizeof *item + next_random(&random) % 49, false);
    item->value = i;
    live[i % LIVE] = item;
  }
}

static void drop(void) {
  memset(live, 0, sizeof live);
}

int main(int argc, char **argv) {
  return bench(argc, argv, work, drop);
}
