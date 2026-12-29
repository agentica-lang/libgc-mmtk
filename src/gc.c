#include "gc.h"
#include "gc_mmtk.h"

#include "heap.h"

#include <errno.h>
#include <stdatomic.h>

static void *return_null(size_t bytes) {
  (void)bytes;
  return NULL;
}

static _Atomic(GC_oom_func) oom_fn = return_null;

void GC_init(void) {
  gcm_init();
}

static inline void *alloc(size_t bytes, bool pointer_free) {
  int before = errno;
  void *p = gcm_alloc(bytes, pointer_free);
  errno = before;
  if (__builtin_expect(p == NULL, 0)) {
    return atomic_load(&oom_fn)(bytes);
  }
  return p;
}

void *GC_malloc(size_t bytes) {
  return alloc(bytes, false);
}

void *GC_malloc_atomic(size_t bytes) {
  return alloc(bytes, true);
}

void GC_set_max_heap_size(GC_word bytes) {
  gcm_set_max_heap(bytes);
}

void GC_set_live_growth(unsigned times) {
  gcm_set_live_growth(times);
}

void GC_set_oom_fn(GC_oom_func fn) {
  atomic_store(&oom_fn, fn);
}

GC_oom_func GC_get_oom_fn(void) {
  return atomic_load(&oom_fn);
}

void GC_gcollect(void) {
  int before = errno;
  gcm_collect();
  errno = before;
}

size_t GC_get_heap_size(void) {
  return gcm_heap_size();
}

size_t GC_size(const void *obj_addr) {
  return obj_addr == NULL ? 0 : gcm_size(obj_addr);
}
