/* What a collection frees goes back to the system some collections later. What is alive beside it, or came there before
   that, stays as it is, and what comes there after is zeroed. */
#include "check.h"

enum { PLACES = 48, ROUNDS = 150, LARGEST = 300000 };

static struct node *places[PLACES];

int main(void) {
  GC_init();
  uint32_t seed = 7;
  for (uint32_t round = 0; round < ROUNDS; round++) {
    /* Few in most rounds, so that some pages wait long and others only a little. */
    uint32_t changes = round % 50 == 0 ? PLACES : next_random(&seed) % 4;
    for (uint32_t i = 0; i < changes; i++) {
      struct node **place = &places[next_random(&seed) % PLACES];
      if (next_random(&seed) % 3 == 0) {
        *place = NULL;
      } else if (next_random(&seed) % 2 == 0) {
        *place = push(NULL, next_random(&seed) % LARGEST, round + 1);
      } else {
        struct node *list = NULL;
        for (uint32_t n = 0; n < 200; n++) {
          list = push(list, next_random(&seed) % 1000, round + n + 1);
        }
        *place = list;
      }
    }
    GC_gcollect();
    for (int i = 0; i < PLACES; i++) {
      check_list(places[i]);
    }
  }
  return 0;
}
