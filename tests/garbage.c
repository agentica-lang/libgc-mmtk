/* A program that allocates many times its limit in garbage: it never gets NULL, what it keeps does not change, and new
   memory is zeroed. Each shape of garbage has a process and a heap of its own. */
#include "check.h"

#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

enum { LIMIT = 48 << 20 };

/* Objects of every size, a few alive at a time, so that a collection starts in an allocation of any size. */
static void any_size(void) {
  enum { SLOTS = 64, ROUNDS = 60000 };
  static struct node *slots[SLOTS];
  uint32_t random = 3;
  size_t total = 0;
  for (uint32_t i = 1; i <= ROUNDS; i++) {
    size_t limit = i % 200 == 0 ? 2 << 20 : i % 20 == 0 ? 40000 : i % 4 == 0 ? 3000 : 200;
    size_t slot = next_random(&random) % SLOTS;
    size_t size = next_random(&random) % limit;
    CHECK(check_list(slots[slot]) <= 1);
    slots[slot] = push(NULL, size, i);
    CHECK(slots[slot] != NULL);
    total += size;
    if (i % 10000 == 0) {
      GC_gcollect();
      GC_gcollect();
    }
  }
  CHECK(total > (size_t)LIMIT * 5);
}

/* Lists of a million nodes that die as a cycle. */
static void long_cycles(void) {
  enum { NODES = 1000000, ROUNDS = 12 };
  for (int round = 0; round < ROUNDS; round++) {
    void **first = GC_malloc(sizeof *first);
    CHECK(first != NULL);
    void **last = first;
    for (int i = 1; i < NODES; i++) {
      void **next = GC_malloc(sizeof *next);
      CHECK(next != NULL && *next == NULL);
      *last = next;
      last = next;
    }
    *last = first;
    if (round == 0) {
      GC_gcollect();
    }
    int count = 1;
    for (void **at = *first; at != first; at = *at) {
      count++;
    }
    CHECK(count == NODES);
  }
}

/* Large objects that only memory without pointers points to: they are freed, and their room is used again. */
static void behind_atomic(void) {
  enum { ROUNDS = 1000 };
  uintptr_t *kept = GC_malloc_atomic(ROUNDS * sizeof *kept);
  CHECK(kept != NULL);
  for (size_t i = 0; i < ROUNDS; i++) {
    size_t size = 200000 + i * 1000;
    void *p = GC_malloc(size);
    CHECK(p != NULL);
    check_zeroed(p, size);
    memset(p, 0xff, size);
    kept[i] = (uintptr_t)p;
  }
  CHECK(kept[0] != 0);
}

/* One object of each EACH stays, so there is a live one everywhere and the room between them has to serve. */
static void between_live(size_t size) {
  enum { EACH = 16 };
  size_t count = (size_t)LIMIT * 4 / size;
  /* Also a collector that frees whole lines of 256 bytes has room, wherever the live ones are. */
  size_t keep = (size_t)LIMIT / 4 / (size + 600);
  struct node **kept = GC_malloc(keep * sizeof *kept);
  CHECK(kept != NULL);
  for (size_t i = 0; i < count; i++) {
    struct node *node = push(NULL, size, (uint32_t)i + 1);
    CHECK(node != NULL);
    if (i % EACH == 0) {
      size_t slot = i / EACH % keep;
      CHECK(check_list(kept[slot]) <= 1);
      kept[slot] = node;
    }
  }
}

static void between_small(void) {
  between_live(40);
}

static void between_medium(void) {
  between_live(1000);
}

static void between_larger(void) {
  between_live(6000);
}

/* exit() has already ended the state of the main thread when it runs this. */
static void while_exiting(void) {
  for (size_t i = 0; i < (size_t)LIMIT * 4 / 1000; i++) {
    if (GC_malloc(1000) == NULL) {
      _exit(1);
    }
  }
}

static void at_exit(void) {
  CHECK(GC_malloc(1000) != NULL);
  CHECK(atexit(while_exiting) == 0);
}

static void run(void (*program)(void), size_t limit) {
  pid_t child = fork();
  CHECK(child >= 0);
  if (child == 0) {
    GC_set_max_heap_size(limit);
    GC_init();
    program();
    CHECK(GC_get_heap_size() > 0 && GC_get_heap_size() <= limit);
    exit(0);
  }
  int status;
  CHECK(waitpid(child, &status, 0) == child);
  CHECK(status == 0);
}

int main(void) {
  run(any_size, LIMIT);
  run(long_cycles, (size_t)LIMIT * 2);
  run(behind_atomic, LIMIT);
  run(between_small, LIMIT);
  run(between_medium, LIMIT);
  run(between_larger, LIMIT);
  run(at_exit, LIMIT);
  return 0;
}
