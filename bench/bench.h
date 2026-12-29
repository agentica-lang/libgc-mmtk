/* What the programs share. They use only gc.h, so they build with this library and with libgc.

   PROGRAM          runs the work and prints milliseconds, those of the processor, voluntary and involuntary context
                    switches, and the peak and the final resident KB
   PROGRAM pauses   only times each allocation, and prints the longest and the total pause in milliseconds */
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

/* `work` leaves its live objects in static data, and `drop` lets them go. */
static inline int bench(int argc, char **argv, void (*work)(void), void (*drop)(void)) {
  timed = argc > 1 && strcmp(argv[1], "pauses") == 0;
  int64_t start = nanoseconds(CLOCK_MONOTONIC);
  GC_init();
#ifdef GC_VERSION_MAJOR
  /* libgc starts its marking threads with the second thread of a program, or when it is told. */
  if (getenv("BENCH_MARK_THREADS") != NULL) {
    GC_start_mark_threads();
  }
#endif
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
