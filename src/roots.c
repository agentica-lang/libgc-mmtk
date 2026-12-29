#define _GNU_SOURCE
#include "heap.h"

#include <link.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <unistd.h>

/* Of glibc: where the stack of the main thread started. */
extern void *__libc_stack_end;

/* The stack of the only thread that collects, and the limit that it had. */
static char *stack_low;
static char *stack_high;
static rlim_t stack_limit;

void *gcm_reserve(size_t bytes) {
  void *table = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
  if (table == MAP_FAILED) {
    return NULL;
  }
  /* A page of 2 MB would be the table of 128 MB. */
  madvise(table, bytes, MADV_NOHUGEPAGE);
  return table;
}

void gcm_give_back(void *start, size_t bytes) {
  madvise(start, bytes, MADV_DONTNEED);
}

bool gcm_is_main_thread(void) {
  return getpid() == gettid();
}

static rlim_t current_stack_limit(void) {
  struct rlimit limit;
  return getrlimit(RLIMIT_STACK, &limit) == 0 ? limit.rlim_cur : 0;
}

bool gcm_find_stack(void) {
  stack_limit = current_stack_limit();
  pthread_attr_t attr;
  if (pthread_getattr_np(pthread_self(), &attr) == 0) {
    void *low;
    size_t size;
    bool found = pthread_attr_getstack(&attr, &low, &size) == 0;
    pthread_attr_destroy(&attr);
    if (found) {
      stack_low = low;
      stack_high = stack_low + size;
      return true;
    }
  }
  if (!gcm_is_main_thread() || __libc_stack_end == NULL) {
    return false;
  }
  /* For the main thread glibc reads /proc, which may not be there. It only has to be no larger than the stack can be. */
  const rlim_t usual = 8 << 20;
  stack_high = __libc_stack_end;
  stack_low = stack_high - (stack_limit < usual ? stack_limit : usual);
  return true;
}

static bool is_inside(uintptr_t here) {
  return here >= (uintptr_t)stack_low && here < (uintptr_t)stack_high;
}

bool gcm_on_stack(void) {
  uintptr_t here = (uintptr_t)__builtin_frame_address(0);
  if (is_inside(here)) {
    return true;
  }
  /* The stack of the main thread can grow more when the program raises its limit. */
  return gcm_is_main_thread() && current_stack_limit() != stack_limit && gcm_find_stack() && is_inside(here);
}

/* The loader makes a part of the writable data read-only before the program runs: no pointer to the heap can be there. */
static void add_without(const char *start, const char *end, const char *hidden_start, const char *hidden_end) {
  if (hidden_end <= start || hidden_start >= end) {
    gcm_add_root(start, end);
    return;
  }
  if (hidden_start > start) {
    gcm_add_root(start, hidden_start);
  }
  if (hidden_end < end) {
    gcm_add_root(hidden_end, end);
  }
}

static int add_data(struct dl_phdr_info *info, size_t size, void *arg) {
  (void)size;
  (void)arg;
  const char *relro_start = NULL;
  const char *relro_end = NULL;
  const uintptr_t page = (uintptr_t)sysconf(_SC_PAGESIZE);
  for (int i = 0; i < info->dlpi_phnum; i++) {
    const ElfW(Phdr) *segment = &info->dlpi_phdr[i];
    if (segment->p_type == PT_GNU_RELRO) {
      /* The loader protects whole pages, and leaves the last one when it is not whole. */
      uintptr_t start = info->dlpi_addr + segment->p_vaddr;
      relro_start = (const char *)(start & ~(page - 1));
      relro_end = (const char *)((start + segment->p_memsz) & ~(page - 1));
    }
  }
  for (int i = 0; i < info->dlpi_phnum; i++) {
    const ElfW(Phdr) *segment = &info->dlpi_phdr[i];
    if (segment->p_type == PT_LOAD && (segment->p_flags & PF_W) != 0) {
      const char *start = (const char *)(info->dlpi_addr + segment->p_vaddr);
      add_without(start, start + segment->p_memsz, relro_start, relro_end);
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
