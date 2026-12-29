/* Objects of 40 bytes, of which one of each 16 stays for long: a live one everywhere, and garbage between them. */
#include "bench.h"

enum { COUNT = 6000000, EACH = 16, LIVE = 100000 };

struct item {
  struct item *other;
  uint64_t values[4];
};

static struct item *live[LIVE];

static void work(void) {
  uint32_t random = 1;
  for (uint32_t i = 0; i < COUNT; i++) {
    struct item *item = allocate(sizeof *item, false);
    item->values[0] = i;
    if (i % EACH == 0) {
      live[next_random(&random) % LIVE] = item;
    }
  }
}

static void drop(void) {
  memset(live, 0, sizeof live);
}

int main(int argc, char **argv) {
  return bench(argc, argv, work, drop);
}
