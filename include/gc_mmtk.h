/* What this library has and libgc does not. */
#ifndef GC_MMTK_H
#define GC_MMTK_H

#ifdef __cplusplus
extern "C" {
#endif

/* Collect after the program allocated `times` its live data, at most 256 MB. 0, the default, is the rule of libgc: a
   third of what a collection has to look at. A larger number is less time and more memory. */
extern void GC_set_live_growth(unsigned times);

#ifdef __cplusplus
}
#endif

#endif
