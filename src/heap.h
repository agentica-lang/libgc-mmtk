/* What crosses between the C part and the binding. */
#ifndef GCM_HEAP_H
#define GCM_HEAP_H

#include <stdbool.h>
#include <stddef.h>

/* In the binding (binding/src/lib.rs). */

void gcm_init(void);

/* As gcm_alloc when the memory is at hand. NULL: ask gcm_alloc. It does not change errno. */
void *gcm_alloc_fast(size_t bytes, bool pointer_free);

/* Zeroed memory aligned to 16 bytes, or NULL when the heap has no room, also after a collection. */
void *gcm_alloc(size_t bytes, bool pointer_free);

/* 0: the memory of the machine. */
void gcm_set_max_heap(size_t bytes);

/* 0: the rule of libgc. */
void gcm_set_live_growth(unsigned times);

void gcm_collect(void);
size_t gcm_heap_size(void);

/* The bytes that the program can use of an object, from its first address. */
size_t gcm_size(const void *object);

/* Only while gcm_stop runs: memory where the collection looks for pointers, and the wait until it ends. */
void gcm_add_root(const void *start, const void *end);
void gcm_wait_for_collection(void);

/* In the C part (src/roots.c). */

/* Addresses for a table, that take memory only where they are written. NULL when there are none. */
void *gcm_reserve(size_t bytes);

/* The system can have the memory of these whole pages. They stay mapped, and are zero when they are used again. */
void gcm_give_back(void *start, size_t bytes);

bool gcm_is_main_thread(void);

/* Remembers the stack of this thread, the one that gcm_stop will give. False when the system does not tell it. */
bool gcm_find_stack(void);

/* False when the program runs on a stack of its own, where gcm_stop cannot find the pointers. */
bool gcm_on_stack(void);

/* Gives the registers, the stack and the static data to the collection, and returns when it ends. */
void gcm_stop(void);

/* False when the system gives no thread. */
bool gcm_start_thread(void *(*run)(void *), void *arg);

#endif
