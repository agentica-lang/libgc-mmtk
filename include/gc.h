/* The part of libgc's gc.h that this library has. The names and the behavior are libgc's. */
#ifndef GC_H
#define GC_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef size_t GC_word;

/* What an allocation that finds no memory returns. It gets the size that was asked for. */
typedef void *(*GC_oom_func)(size_t bytes);

/* Calling it again does nothing, and an allocation before it calls it. */
void GC_init(void);

/* Memory aligned to 16 bytes. GC_malloc gives it zeroed, and the collector looks for pointers in it. A program
   must not keep the only pointer to an object in memory of GC_malloc_atomic, nor expect that memory to be zeroed. */
void *GC_malloc(size_t bytes) __attribute__((malloc, alloc_size(1)));
void *GC_malloc_atomic(size_t bytes) __attribute__((malloc, alloc_size(1)));

/* The limit of the heap; 0 takes it away. It may change at any time. */
void GC_set_max_heap_size(GC_word bytes);

/* The default function returns NULL. */
void GC_set_oom_fn(GC_oom_func fn) __attribute__((nonnull(1)));
GC_oom_func GC_get_oom_fn(void);

#ifdef __cplusplus
}
#endif

#endif
