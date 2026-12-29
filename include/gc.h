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
     pointers in objects either, because the collector may have looked there already, nor call dlclose while the other
     thread may be collecting.
   - Nothing is collected while the program runs on a stack that it made itself, nor in the child of a fork after the
     first collection of the parent, nor when the system gives no thread or does not tell where the stack is. The
     pointers of a stack of its own are not seen when the program collects on the first one.
   - A program with one thread may fork, and the child may go on allocating. If at the fork another thread may be inside
     the library, or a collection may be running, the child must not call the library: only exec or _exit.
   - The first time that something of this makes a collection impossible, one line on stderr says it.
   - Do not call it from a signal handler. */

/* Calling it again does nothing, and an allocation before it calls it. */
void GC_init(void);

/* Memory aligned to 16 bytes. GC_malloc gives it zeroed, and the collector looks for pointers in it. A program
   must not keep the only pointer to an object in memory of GC_malloc_atomic, nor expect that memory to be zeroed. */
void *GC_malloc(size_t bytes) GC_ATTR_MALLOC __attribute__((alloc_size(1)));
void *GC_malloc_atomic(size_t bytes) GC_ATTR_MALLOC __attribute__((alloc_size(1)));

/* Collects now. */
void GC_gcollect(void);

/* The bytes that the process has for objects, in use or free. It never goes down, and it can be more than the limit:
   the memory that small objects (up to some 16 KB) free does not serve large ones, nor the other way round. So it is the
   most that small objects used at once, and the most that large ones used at once. It does not count the gaps between
   large objects, where a larger one does not fit: the resident size of the process can be more. */
size_t GC_get_heap_size(void);

/* The bytes that the program can use of an object, some more than it asked for. The argument is what the allocation
   returned, or NULL, which gives 0. */
size_t GC_size(const void *obj_addr);

/* The limit of the heap, at any time. It is for what is in use at once, small and large objects together (in libgc, for
   what the process has). With 0, and before the first call, it is the memory of the machine, and never
   more than 1 TB: when the system has no memory for a heap below its limit, the process ends (libgc returns NULL). */
void GC_set_max_heap_size(GC_word bytes);

/* The default function returns NULL. */
void GC_set_oom_fn(GC_oom_func fn) __attribute__((nonnull(1)));
GC_oom_func GC_get_oom_fn(void);

#ifdef __cplusplus
}
#endif

#endif
