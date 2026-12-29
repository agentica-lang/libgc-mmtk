/* The part of libgc's gc.h that this library has. The names and the behavior are libgc's. */
#ifndef GC_H
#define GC_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef size_t GC_word;

/* A program whose GC_oom_func returns memory that it already uses defines GC_OOM_FUNC_RETURNS_ALIAS, as with libgc. */
#ifdef GC_OOM_FUNC_RETURNS_ALIAS
#define GC_ATTR_MALLOC
#else
#define GC_ATTR_MALLOC __attribute__((malloc))
#endif

/* What an allocation that finds no memory returns. It gets the size that was asked for. */
typedef void *(*GC_oom_func)(size_t bytes);

/* What a program must respect. The collector finds the pointers of the registers, of the stack, of the static data of
   the program and its libraries, and of the memory of GC_malloc: an aligned word that holds the address of any byte of
   an object, or of its end, keeps it alive. It does not look into memory of malloc or mmap, nor, as libgc in the first
   thread, into thread-local variables.

   Until this library knows about threads, unlike libgc:
   - Only one thread may use it if memory has to be freed. When a second thread calls it, nothing is collected any
     more: the heap grows up to its limit, and then an allocation returns NULL.
   - A thread that never calls this library is not seen. It is not stopped during a collection, and what only its stack
     or its registers point to is freed: keep another pointer to it in static data or in an object. It must not write
     pointers in objects either, because the collector may have looked there already.
   - Nothing is collected while the program runs on a stack that it made itself, nor in the child of a fork after the
     first collection of the parent. On such a stack the pointers are not seen when the main stack collects.
   - Do not call it from a signal handler. */

/* Calling it again does nothing, and an allocation before it calls it. */
void GC_init(void);

/* Memory aligned to 16 bytes. GC_malloc gives it zeroed, and the collector looks for pointers in it. A program
   must not keep the only pointer to an object in memory of GC_malloc_atomic, nor expect that memory to be zeroed. */
void *GC_malloc(size_t bytes) GC_ATTR_MALLOC __attribute__((alloc_size(1)));
void *GC_malloc_atomic(size_t bytes) GC_ATTR_MALLOC __attribute__((alloc_size(1)));

/* Collects now. */
void GC_gcollect(void);

/* The size of the heap, with its free memory. It never goes down: it is the most that was in use at once. */
size_t GC_get_heap_size(void);

/* The bytes that the program can use of an object, some more than it asked for. The argument is what the allocation
   returned, or NULL, which gives 0. */
size_t GC_size(const void *obj_addr);

/* The limit of the heap, at any time. With 0, and before the first call, it is the memory of the machine, and never
   more than 1 TB: when the system has no memory for a heap below its limit, the process ends (libgc returns NULL). */
void GC_set_max_heap_size(GC_word bytes);

/* The default function returns NULL. */
void GC_set_oom_fn(GC_oom_func fn) __attribute__((nonnull(1)));
GC_oom_func GC_get_oom_fn(void);

#ifdef __cplusplus
}
#endif

#endif
