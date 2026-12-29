/* A table of chains with some 70 MB alive, that changes slowly, and garbage beside it. */
#include "bench.h"

enum { BUCKETS = 50000, ENTRIES = 400000, ROUNDS = 1000000, REPLACE_EACH = 8 };

struct entry {
  struct entry *next;
  char *text;
  uint64_t key;
};

static struct entry **table;

static struct entry *new_entry(uint32_t *random, struct entry *next) {
  struct entry *entry = allocate(sizeof *entry, false);
  size_t size = 32 + next_random(random) % 160;
  entry->text = allocate(size, true);
  memset(entry->text, 'x', size);
  entry->key = size;
  entry->next = next;
  return entry;
}

static void work(void) {
  uint32_t random = 1;
  table = allocate(BUCKETS * sizeof *table, false);
  for (int i = 0; i < ENTRIES; i++) {
    table[i % BUCKETS] = new_entry(&random, table[i % BUCKETS]);
  }
  for (int i = 0; i < ROUNDS; i++) {
    struct entry *entry = new_entry(&random, NULL);
    struct entry **at = &table[next_random(&random) % BUCKETS];
    if (i % REPLACE_EACH == 0 && *at != NULL) {
      /* The first of the chain dies, and the new one goes to its end. */
      *at = (*at)->next;
      while (*at != NULL) {
        at = &(*at)->next;
      }
      *at = entry;
    }
  }
}

static void drop(void) {
  table = NULL;
}

int main(int argc, char **argv) {
  return bench(argc, argv, work, drop);
}
