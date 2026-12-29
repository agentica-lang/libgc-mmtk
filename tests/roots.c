/* Each place where the only pointer to an object can be: the object keeps its bytes after several collections. */
#define _GNU_SOURCE
#include "check.h"

#include <dlfcn.h>
#include <string.h>

enum { OBJECTS = 200, DEPTH = 20000, COLLECTIONS = 3 };

static const size_t sizes[] = {1, 16, 100, 240, 256, 1000, 5000, 16000, 17000, 100000, 3 << 20};
enum { SIZES = sizeof sizes / sizeof *sizes };

static void *in_bss;
static void *in_data = &in_data;

/* An address that the collector cannot recognize. */
static uintptr_t hide(const void *p) {
  return ~(uintptr_t)p;
}

static void *show(uintptr_t hidden) {
  return (void *)~hidden;
}

__attribute__((noinline)) static uintptr_t hidden_list(uint32_t seed) {
  struct node *list = NULL;
  for (uint32_t i = 0; i < OBJECTS; i++) {
    list = push(list, i, seed + i);
    CHECK(list != NULL);
  }
  return hide(list);
}

/* Takes away what earlier calls left in the stack. */
__attribute__((noinline)) static void clear_stack(void) {
  volatile char bytes[16384];
  for (size_t i = 0; i < sizeof bytes; i++) {
    bytes[i] = 0;
  }
}

/* The room of what was freed gets other bytes. */
__attribute__((noinline)) static void collect(void) {
  clear_stack();
  for (int i = 0; i < COLLECTIONS; i++) {
    GC_gcollect();
    for (int j = 0; j < 20000; j++) {
      void *p = GC_malloc(64);
      CHECK(p != NULL);
      memset(p, 0xff, 64);
    }
  }
}

/* The compiler keeps the variable in the register that a called function has to preserve. */
#define CHECK_REGISTER(name)                                  \
  do {                                                        \
    uintptr_t hidden = hidden_list(1);                        \
    clear_stack();                                            \
    register void *only __asm__(name) = show(hidden);         \
    hidden = 0;                                               \
    __asm__ volatile("" : "+r"(only), "+r"(hidden));          \
    GC_gcollect();                                            \
    __asm__ volatile("" : "+r"(only));                        \
    struct node *list = only;                                 \
    collect();                                                \
    CHECK(check_list(list) == OBJECTS);                       \
  } while (0)

__attribute__((noinline)) static void check_registers(void) {
#ifdef __x86_64__
  CHECK_REGISTER("rbx");
  CHECK_REGISTER("r12");
  CHECK_REGISTER("r13");
  CHECK_REGISTER("r14");
  CHECK_REGISTER("r15");
#endif
}

__attribute__((noinline)) static void check_deep(uint32_t depth) {
  struct node *volatile mine = push(NULL, 20, depth);
  CHECK(mine != NULL);
  if (depth == DEPTH) {
    collect();
  } else {
    check_deep(depth + 1);
  }
  CHECK(mine->seed == depth && check_list(mine) == 1);
}

static void check_static(void) {
  /* In libc and not in this program, which does not name it. */
  void **in_library = dlsym(RTLD_DEFAULT, "optarg");
  CHECK(in_library != NULL);
  in_bss = show(hidden_list(1));
  in_data = show(hidden_list(2));
  *in_library = show(hidden_list(3));
  collect();
  CHECK(check_list(in_bss) == OBJECTS);
  CHECK(check_list(in_data) == OBJECTS);
  CHECK(check_list(*in_library) == OBJECTS);
  in_bss = in_data = *in_library = NULL;
}

/* A pointer to the middle or to the end of an object, kept in another object. */
static void check_interior(size_t divisor) {
  unsigned char **inside = GC_malloc(SIZES * sizeof *inside);
  CHECK(inside != NULL);
  for (size_t i = 0; i < SIZES; i++) {
    unsigned char *p = GC_malloc(sizes[i]);
    CHECK(p != NULL);
    memset(p, (int)i + 1, sizes[i]);
    inside[i] = p + sizes[i] / divisor;
  }
  collect();
  for (size_t i = 0; i < SIZES; i++) {
    const unsigned char *p = inside[i] - sizes[i] / divisor;
    for (size_t j = 0; j < sizes[i]; j++) {
      CHECK(p[j] == i + 1);
    }
  }
}

/* A large object whose own allocation collects, and then only a pointer far inside it. */
static void check_new_large(void) {
  enum { SIZE = 30 << 20, INSIDE = 20 << 20 };
  static unsigned char *inside;
  for (int round = 0; round < 3; round++) {
    /* The heap grows a little between two collections, so one of these allocations collects, and not always the same. */
    for (int i = 0; i <= round; i++) {
      unsigned char *p = GC_malloc_atomic(SIZE);
      CHECK(p != NULL);
      p[INSIDE - 1] = p[INSIDE] = p[INSIDE + 1] = 7;
      inside = p + INSIDE;
    }
    clear_stack();
    GC_gcollect();
    for (int i = 0; i < 3; i++) {
      unsigned char *other = GC_malloc_atomic(SIZE);
      CHECK(other != NULL);
      other[INSIDE - 1] = other[INSIDE] = other[INSIDE + 1] = 9;
    }
    CHECK(inside[-1] == 7 && inside[0] == 7 && inside[1] == 7);
  }
  inside = NULL;
}

/* Integers that look like pointers: to what was freed, to memory never used, and to nowhere. */
static void check_wild(void) {
  enum { WORDS = 100000 };
  uintptr_t *words = GC_malloc(WORDS * sizeof *words);
  CHECK(words != NULL);
  uint32_t random = 7;
  for (size_t i = 0; i < WORDS; i++) {
    uintptr_t p = (uintptr_t)GC_malloc(i % 1000 == 0 ? 50000 : 40);
    uintptr_t any = (uintptr_t)next_random(&random) << 32 | next_random(&random);
    switch (i % 6) {
    case 0: words[i] = p + any % 64; break;
    case 1: words[i] = p ^ (uintptr_t)1 << any % 64; break;
    case 2: words[i] = p + any % ((uintptr_t)1 << 32); break;
    case 3: words[i] = p - any % ((uintptr_t)1 << 32); break;
    case 4: words[i] = any; break;
    default: words[i] = any % 2 == 0 ? any >> 17 : ~(any >> 40); break;
    }
  }
  collect();
}

/* The first call of the library, deep in the stack: what a caller has is seen too. */
__attribute__((noinline)) static void start_deep(struct node *volatile *of_caller) {
  volatile char frame[100000];
  frame[0] = 0;
  GC_init();
  *of_caller = show(hidden_list(9));
  frame[1] = frame[0];
}

/* Without it all the others would pass with a collector that frees nothing. */
static void check_frees(void) {
  enum { BOUND = 200 << 20 };
  for (size_t total = 0; total < (size_t)BOUND * 2; total += 1000) {
    CHECK(GC_malloc(1000) != NULL);
  }
  CHECK(GC_get_heap_size() < BOUND);
}

int main(void) {
  struct node *volatile mine = NULL;
  start_deep(&mine);
  collect();
  CHECK(check_list(mine) == OBJECTS);
  check_registers();
  check_deep(1);
  check_static();
  check_interior(1);
  check_interior(2);
  check_new_large();
  check_wild();
  check_frees();
  CHECK(check_list(mine) == OBJECTS);
  return 0;
}
