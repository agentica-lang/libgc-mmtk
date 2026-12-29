/* What the programs share. They use only gc.h, so they build with this library and with libgc.

   PROGRAM          runs the work and prints milliseconds, those of the processor, voluntary and involuntary context
                    switches, and the peak and the final resident KB
   PROGRAM pauses   only times each allocation, and prints the longest and the total pause in milliseconds

   With BENCH_GROWTH=1 a collection comes after the program allocated twice its live data, with both libraries. With
   BENCH_MARK_THREADS=1 libgc marks with more threads: it starts them with the second thread of a program, or when it
   is told. */
#ifndef BENCH_H
#define BENCH_H

#define GC_THREADS
#include <gc.h>

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

#ifndef GC_VERSION_MAJOR
#include <gc_mmtk.h>
#endif

/* An allocation that takes less is not counted as a pause. */
enum { PAUSE_NS = 20000 };

static bool timed;
static int64_t longest_ns;
static int64_t total_ns;

static inline int64_t nanoseconds(clockid_t clock) {
  struct timespec now;
  clock_gettime(clock, &now);
  return (int64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

static inline void *checked(void *p) {
  if (p == NULL) {
    fprintf(stderr, "no memory\n");
    exit(1);
  }
  return p;
}

static inline void *allocate(size_t size, bool pointer_free) {
  if (__builtin_expect(!timed, 1)) {
    return checked(pointer_free ? GC_malloc_atomic(size) : GC_malloc(size));
  }
  int64_t before = nanoseconds(CLOCK_MONOTONIC);
  void *p = checked(pointer_free ? GC_malloc_atomic(size) : GC_malloc(size));
  int64_t took = nanoseconds(CLOCK_MONOTONIC) - before;
  if (took >= PAUSE_NS) {
    total_ns += took;
    longest_ns = took > longest_ns ? took : longest_ns;
  }
  return p;
}

static inline uint32_t next_random(uint32_t *state) {
  uint32_t x = *state;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  return *state = x;
}

static inline long status_kb(const char *name) {
  FILE *status = fopen("/proc/self/status", "r");
  char line[256];
  long kb = -1;
  while (status != NULL && fgets(line, sizeof line, status) != NULL) {
    if (strncmp(line, name, strlen(name)) == 0) {
      kb = strtol(line + strlen(name), NULL, 10);
    }
  }
  if (status != NULL) {
    fclose(status);
  }
  return kb;
}

#ifdef GC_VERSION_MAJOR
/* The rule of the virtual machine of Agentica. libgc has no count of the live bytes: they are what was in use after the
   last collection, less what its lazy sweep found free since. */
static inline void GC_CALLBACK grow_from_live(GC_EventType event) {
  static size_t used;
  static size_t found;
  struct GC_prof_stats_s stats;
  if (event == GC_EVENT_MARK_START) {
    GC_get_prof_stats_unsafe(&stats, sizeof stats);
    size_t garbage = stats.bytes_reclaimed_since_gc > found ? stats.bytes_reclaimed_since_gc - found : 0;
    size_t live = used > garbage ? used - garbage : 0;
    size_t most = (size_t)256 << 20;
    GC_set_min_bytes_allocd(live == 0 ? 1 : live > most / 2 ? most : live * 2);
  } else if (event == GC_EVENT_RECLAIM_END) {
    GC_get_prof_stats_unsafe(&stats, sizeof stats);
    used = stats.heapsize_full - stats.free_bytes_full;
    found = stats.bytes_reclaimed_since_gc;
  }
}
#endif

static inline void configure(void) {
  bool growth = getenv("BENCH_GROWTH") != NULL;
#ifdef GC_VERSION_MAJOR
  if (growth) {
    GC_set_free_space_divisor(2);
    GC_set_on_collection_event(grow_from_live);
  }
  if (getenv("BENCH_MARK_THREADS") != NULL) {
    GC_start_mark_threads();
  }
#else
  if (growth) {
    GC_set_live_growth(2);
  }
#endif
}

/* `work` leaves its live objects in static data, and `drop` lets them go. */
static inline int bench(int argc, char **argv, void (*work)(void), void (*drop)(void)) {
  timed = argc > 1 && strcmp(argv[1], "pauses") == 0;
  int64_t start = nanoseconds(CLOCK_MONOTONIC);
  GC_init();
  configure();
  work();
  int64_t wall = nanoseconds(CLOCK_MONOTONIC) - start;
  int64_t processor = nanoseconds(CLOCK_PROCESS_CPUTIME_ID);
  if (timed) {
    printf("%.4f %.4f\n", (double)longest_ns / 1e6, (double)total_ns / 1e6);
    return 0;
  }
  struct rusage usage;
  getrusage(RUSAGE_SELF, &usage);
  long peak = status_kb("VmHWM:");
  drop();
  /* libgc gives a block back when it was free in some collections. */
  for (int i = 0; i < 10; i++) {
    GC_gcollect();
  }
  printf("%.3f %.3f %ld %ld %ld %ld\n", (double)wall / 1e6, (double)processor / 1e6, usage.ru_nvcsw, usage.ru_nivcsw,
         peak, status_kb("VmRSS:"));
  return 0;
}

#endif
