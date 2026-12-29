/* Shared by the tests, which use only gc.h: they run with this library and with libgc. */
#ifndef CHECK_H
#define CHECK_H

#define GC_THREADS
#include <gc.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define CHECK(cond)                                                      \
  do {                                                                   \
    if (!(cond)) {                                                       \
      fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #cond); \
      exit(1);                                                           \
    }                                                                    \
  } while (0)

/* A list of objects of any size, each filled with bytes of its own: two that overlap spoil each other. */
struct node {
  struct node *next;
  size_t size;
  uint32_t seed;
  unsigned char bytes[];
};

static inline uint32_t next_random(uint32_t *state) {
  uint32_t x = *state;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  return *state = x;
}

static inline int is_aligned(const void *p) {
  return (uintptr_t)p % 16 == 0;
}

static inline void check_zeroed(const void *p, size_t size) {
  const unsigned char *bytes = p;
  for (size_t i = 0; i < size; i++) {
    CHECK(bytes[i] == 0);
  }
}

/* NULL when there is no memory. */
static inline struct node *push(struct node *next, size_t size, uint32_t seed) {
  struct node *node = GC_malloc(sizeof *node + size);
  if (node == NULL) {
    return NULL;
  }
  CHECK(is_aligned(node));
  check_zeroed(node, sizeof *node + size);
  node->next = next;
  node->size = size;
  node->seed = seed;
  for (size_t i = 0; i < size; i++) {
    node->bytes[i] = (unsigned char)next_random(&seed);
  }
  return node;
}

/* How many nodes the list has. */
static inline size_t check_list(const struct node *node) {
  size_t count = 0;
  for (; node != NULL; node = node->next) {
    uint32_t seed = node->seed;
    for (size_t i = 0; i < node->size; i++) {
      CHECK(node->bytes[i] == (unsigned char)next_random(&seed));
    }
    count++;
  }
  return count;
}

#endif
