/* What the C part calls in the binding (binding/src/lib.rs). */
#ifndef GCM_HEAP_H
#define GCM_HEAP_H

#include <stdbool.h>
#include <stddef.h>

void gcm_init(void);

/* Zeroed memory aligned to 16 bytes, or NULL when the heap has no room. */
void *gcm_alloc(size_t bytes, bool pointer_free);

/* 0: the memory of the machine. */
void gcm_set_max_heap(size_t bytes);

#endif
