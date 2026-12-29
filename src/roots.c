#define _GNU_SOURCE
#include "heap.h"

#include <link.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>

/* The stack of the only thread that collects. Both stay NULL when the system does not tell: then nothing is collected. */
static char *stack_low;
static char *stack_high;

void gcm_find_stack(void) {
  pthread_attr_t attr;
  if (pthread_getattr_np(pthread_self(), &attr) != 0) {
    return;
  }
  void *low;
  size_t size;
  if (pthread_attr_getstack(&attr, &low, &size) == 0) {
    stack_low = low;
    stack_high = stack_low + size;
  }
  pthread_attr_destroy(&attr);
}

bool gcm_on_stack(void) {
  uintptr_t here = (uintptr_t)__builtin_frame_address(0);
  return here >= (uintptr_t)stack_low && here < (uintptr_t)stack_high;
}

static int add_data(struct dl_phdr_info *info, size_t size, void *arg) {
  (void)size;
  (void)arg;
  for (int i = 0; i < info->dlpi_phnum; i++) {
    const ElfW(Phdr) *segment = &info->dlpi_phdr[i];
    if (segment->p_type == PT_LOAD && (segment->p_flags & PF_W) != 0) {
      const char *start = (const char *)(info->dlpi_addr + segment->p_vaddr);
      gcm_add_root(start, start + segment->p_memsz);
    }
  }
  return 0;
}

/* Its frame is below the one of gcm_stop, with the registers. The red zone needs no care: only a function that calls
   nothing uses it, and the program is in a call. */
__attribute__((noinline)) static void stop_below_registers(void) {
  gcm_add_root(__builtin_frame_address(0), stack_high);
  /* Here and not in a thread of the collector, which would wait for ever for a lock of the loader that this one has. */
  dl_iterate_phdr(add_data, NULL);
  gcm_wait_for_collection();
}

__attribute__((noinline)) void gcm_stop(void) {
  /* Puts in this frame every register that a called function has to keep. */
  __builtin_unwind_init();
  stop_below_registers();
  /* Without it the call above could be a jump, after taking the registers out of the frame. */
  __asm__ volatile("");
}

bool gcm_start_thread(void *(*run)(void *), void *arg) {
  sigset_t all;
  sigset_t before;
  sigfillset(&all);
  /* The handlers of the program must not run in a thread that it does not know. */
  if (pthread_sigmask(SIG_SETMASK, &all, &before) != 0) {
    return false;
  }
  pthread_t thread;
  bool started = pthread_create(&thread, NULL, run, arg) == 0;
  if (started) {
    pthread_detach(thread);
  }
  pthread_sigmask(SIG_SETMASK, &before, NULL);
  return started;
}
