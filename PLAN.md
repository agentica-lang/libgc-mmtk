# Plan

Phases in order. Each one is one pull request that builds, passes its tests and
is of use alone. The next one starts when the previous one is merged.

| # | Phase | What it delivers |
|---|---|---|
| 1 | Base | `make` builds the library. `GC_init`, `GC_malloc` and `GC_malloc_atomic` allocate through MMTk, from any thread, and never collect. The heap limit and the function for the end of the memory. CI on Linux x86-64 with cchecker and clippy |
| 2 | Collect, one thread | Roots from the registers, the stack and the global data; conservative marking with interior pointers; nothing moves. When to collect, as libgc decides it. `GC_gcollect`, heap size, `GC_size`. With a second thread the heap grows and nothing is collected |
| 3 | First measurement | Two or three allocation programs against libgc: time, pauses, memory. Free memory goes back to the system (below). **Go on only if it promises** |
| 4 | Threads | Register and unregister threads, stop and resume them, `GC_do_blocking`, `GC_call_with_alloc_lock`, `fork` |
| 5 | Finalizers and links | Finalizers on demand, disappearing links, statistics and collection events |
| 6 | Pointer layouts | An allocation call that says where the pointers of an object are |
| 7 | Decision | The virtual machine of Agentica built with it, unchanged: its tests and its memory benchmarks against libgc. The result is written down, also when it is "stop" |

It is worth continuing after phase 7 when the pauses or the total time are about
30 % better than libgc and memory is not clearly worse. Then: Linux arm64,
macOS. Windows keeps libgc.

**Phases 4 to 7 are paused.** The advice of phase 3 is to stop, and the owner
keeps the work to optimize it further later. When it resumes:

1. A review of the code of phase 3, which was merged without one.
2. Marking in the binding instead of MMTk's, the largest cost that is left, and
   the comparison with libgc again.
3. Only if the numbers then justify threads, and before phase 4: models in Lean
   of the protocol that stops and resumes the threads, of the lookup of interior
   pointers and of the memory limit, each compared with the code by tests.

## Phase 3: the result

Four programs of `bench/`, medians of 5 runs, on a shared 4-core x86
laptop-class CPU with 12 GB of RAM. libgc is 8.2.12 with the flags of Agentica.
All the tables, with ranges and context switches: `bench/results.md`. "Before"
and "now" are of two moments and the machine was 7 to 20 % slower in the second
one, so each has its libgc beside it.

| | before / libgc | now / libgc | now / libgc, both with the growth of Agentica |
|---|---|---|---|
| **Time, ms** | | | |
| buffers | 490 / 287 | 437 / 313 | 360 / 269 |
| live_heap | 736 / 547 | 929 / 587 | 434 / 410 |
| short_lived | 455 / 174 | 193 / 201 | 186 / 179 |
| sparse | 544 / 394 | 754 / 471 | 655 / 294 |
| **Processor time, ms** | | | |
| buffers | 816 / 287 | 467 / 313 | 368 / 269 |
| live_heap | 2003 / 548 | 1485 / 588 | 504 / 411 |
| short_lived | 530 / 175 | 202 / 201 | 194 / 180 |
| sparse | 809 / 395 | 1144 / 471 | 937 / 295 |
| **Longest pause, ms** | | | |
| buffers | 4.5 / 0.2 | 1.3 / 0.2 | 1.2 / 1.4 |
| live_heap | 43 / 31 | 43 / 30 | 46 / 27 |
| short_lived | 2.4 / 0.1 | 1.2 / 0.1 | 0.9 / 0.1 |
| sparse | 17 / 5.4 | 17 / 6.4 | 18 / 6.0 |
| **Largest resident size, MB** | | | |
| buffers | 46 / 29 | 43 / 30 | 67 / 57 |
| live_heap | 158 / 83 | 121 / 83 | 189 / 165 |
| short_lived | 13 / 2.3 | 16 / 2.1 | 16 / 2.3 |
| sparse | 83 / 12 | 40 / 12 | 45 / 21 |
| **At the end, with all freed, MB** | | | |
| buffers | 46 / 29 | 9 / 30 | 9 / 2.2 |
| live_heap | 156 / 83 | 16 / 83 | 20 / 15 |
| short_lived | 13 / 2.3 | 9 / 2.1 | 9 / 2.0 |
| sparse | 83 / 12 | 11 / 12 | 11 / 4.2 |

In time, live_heap and sparse got worse than before: they collect as often as
libgc now, where before they let the heap grow, and with two threads and not
eight.

A program with threads also gets the marking threads of libgc, one for each
processor, and that is another comparison. In live_heap and sparse they make
libgc faster (452 and 328 ms, longest pause 13 and 4 ms), so ours takes twice its
time. In short_lived and buffers they make it slower (441 and 470 ms), and ours
is better: 56 % less time in short_lived, 7 % in buffers. But `GC_MARKERS=1`
gives a program that gain with no change of library.

### The advice: stop

1. The condition was 30 % better in time or pauses, with memory not clearly
   worse. Against libgc with one marking thread no program is better in either
   beyond the noise, and all have a larger peak of memory.
2. The best result is a tie: small objects that die soon, and a large live heap
   with the growth of Agentica. In sparse it takes twice the time of libgc.
3. What is left is in how MMTk marks and in its Immix, not in the binding. The
   best case that a dry run promises is still not better than libgc.
4. Threads, the next phase, are the expensive part, and they give libgc its
   parallel marking, that is faster than ours in a large heap.
5. What would change it: MMTk marking with one visit for each object (below), a
   collector that marks while the program runs, or a program of Agentica where
   the pointer layouts of phase 6 save most of the marking. None is measured.

### What each step gave

| Step | Result |
|---|---|
| Count the bytes allocated, also in the holes | Kept. sparse 83 to 43 MB, live_heap 158 to 134 MB. It collects as often as libgc, and as marking was slow, sparse took 3 times longer until the steps below |
| Look up `word - 1` and not an extra byte | Kept, and then replaced by the side tables: sparse took 37 % less time |
| No phases of finalizers and references | Kept. Within the noise |
| Threads | 2. With 1, live_heap takes 40 % more time and sparse 15 % more. With 4, live_heap takes 15 % less and sparse nothing, for 20 to 30 % more processor time and 3 to 4 times the switches. With the processors busy, 1 is better: short_lived takes 271 ms, and 492 ms with 2 |
| Spin before the program sleeps, 50 µs or 1 ms | Taken out. 1 ms saves one of the two switches of a collection, and no time or pause that shows, for 19 % more processor time. Waking takes 7 µs, and the program would spin all the collection, 0.3 ms or more. 50 µs saves nothing |
| No list of the roots, read once | Kept. sparse with one thread takes 9 % less |
| No double reading, and early rejection | Kept. live_heap with one thread from 3.2 to 1.9 s |
| No header in small objects, bit tables at the side, and prefetch | Kept. live_heap with one thread from 1.9 to 1.2 s |
| An allocation path of the binding, which touches errno only when it asks MMTk | Kept, measured with the step before. short_lived from 413 to 162 ms: this was the slowdown of phase 2 |
| Plan MarkSweep | Not used. sparse takes half the memory (19 MB) and live_heap 91 MB, but short_lived takes 2.3 times the time and sparse 15 to 30 % more |
| Huge pages, as an option of MMTk | Not used. Nothing changed |
| Collect after 2 MB at least, and not 4 | Not used. short_lived 16 to 12 MB, for 4 % more time |
| Do not look for pointers in the data that the loader protects | Kept, not measured alone |
| Give memory back | Kept. See the last column of memory. It costs about 5 % in buffers. With a shorter wait it cost 20 % |

### What MMTk costs, and cannot change from here

- **Each live object goes through MMTk twice**: `trace_object` puts it in a
  packet, and later the packet calls the binding and marks its lines. A dry run
  marked the heap of live_heap in the binding alone, with one thread: 18 ms for
  600,000 objects. MMTk needs 43 ms with one thread, 27 with two and 18 with
  four. In sparse it was 5 ms against 8. libgc needs 6 and 2 ms on average, over
  more collections.
  A plan that lets the binding mark by itself would do it. That could bring
  live_heap near libgc by our estimate, and not sparse.
- **The zeroing** (golden rule 1). `get_new_pages_and_initialize` in
  `policy/space.rs` and `acquire_recyclable_lines` in `immix_allocator.rs` zero
  all, also fresh pages, those that went back to the system, and buffers
  without pointers. A scratch copy of MMTk that leaves the large objects to the
  binding, which zeroed only those with pointers, took 12 % less time in
  buffers. It needs an argument in the call that allocates, so a change of the
  crate.
- **Its threads sleep** (golden rule 2). They park in condition variables in
  `scheduler/worker_monitor.rs`, with no spin, and each collection wakes all of
  them: their number is fixed at the start. A small collection costs 2 switches
  with one thread, 7 with two and 19 with four. It needs a spin there, and a
  number of threads for each collection.
- **Immix keeps lines of 256 bytes**: one live object of 40 bytes holds one or
  two of them. libgc uses each dead cell.
- **It starts large**: MMTk allocates about 5 MB for itself, and takes the heap
  in chunks of 4 MB.

## What MMTk gives, and what it does not

Read in the source of `mmtk` 0.33.0. Nothing there makes the idea fail.

- **Finding objects.** With the feature `vo_bit`, one bit for each 8 bytes says
  where an object starts, and `find_object_from_internal_pointer` goes back from
  any address to that bit and compares the size of the object. For small
  objects the search ends after 16 KB (256 bytes of bits). For a large object
  it visits one page at a time, so a pointer to the end of a 1 GB object costs
  262,144 steps. The limit of the search is an argument: the size of the
  largest object alive in the last collection, or allocated after it. For small
  objects the binding reads the bits itself (`mark.rs`).
- **The plan is Immix** with the feature `immix_non_moving`. MarkSweep does not
  move either, but it is slower to allocate, because it keeps a free list for
  each size (phase 3).
  PageProtect does not move either, and is for debugging: each object takes
  pages of its own. The other plans move objects (the default, GenImmix, does),
  need a write barrier, which a C program does not have, or never collect.
- **Holes.** MMTk puts objects of up to 256 bytes in the holes of the blocks in
  use, and larger ones only in empty blocks. As nothing moves, a few live
  objects keep each block, and without help the heap of a program with objects
  of 1 KB fills with garbage. So the binding looks for a hole for them.
- **Objects without a type.** The binding must give the size of an object. Large
  ones have a header of 16 bytes. For small ones, bits at the side say where one
  ends and whether it may hold pointers (`bits.rs`), so marking does not read
  one that holds none. Phase 6 needs a place for a layout. An object is one byte
  larger than asked, as in libgc,
  so that a pointer to its end keeps it alive.
- **Threads.** MMTk stops nobody. It calls the binding to stop and resume the
  threads and to start its worker threads, and it collects only on those: also a
  program with one thread waits for another one. It expects threads to stop
  where they are not allocating. A signal can arrive in the middle of an
  allocation, with a lock of MMTk held or an object without its bit, so in
  phase 4 a thread in an allocation has to stop when it finishes it. For the
  same reason `GC_malloc` in a signal handler is not supported. MMTk's threads
  start with the first collection, so a program that never collects has none.
- **What a program must respect until phase 4.** Only the first thread that uses
  the library is stopped. When a second one uses it, nothing is collected any
  more. A thread that never uses it cannot be seen: it runs during a collection,
  so an object that only its stack or registers point to is freed, and a pointer
  that it moves from one object to another can be missed. `gc.h` says it to the
  programs.
- **Fork.** The child has no thread of MMTk, so it collects only if the parent
  never did. A program with one thread may fork and its child may allocate. For
  the rest `gc.h` says not to use the library in the child, and phase 4 has to
  answer: a small allocation of another thread can hold MMTk's own locks; a
  thread that uses the library can fork while another is in `alloc_large`; and
  a handler that waits before the fork can deadlock with those of the program,
  by their order. `prepare_to_fork` and `after_fork` are MMTk's part.
- **Other stacks.** On a stack that the program made (a coroutine) nothing is
  collected, because the binding does not know its bounds. libgc has functions
  to tell it the stack.
- **The end of a thread.** The binding gives back MMTk's state of a thread when
  the thread ends. A destructor of a pthread key can run later and allocate: the
  thread then gets a new state that nobody gives back, and that counts as a
  thread for ever. A thread that ended can also have left the only pointer to an
  object in its result, before `pthread_join`. Phase 2 avoids both: after a
  second thread it never collects again. Phase 4 has to deal with them.
- **The end of the memory.** The trigger decides the limit, and its only way to
  refuse memory is to ask for a collection. MMTk's own loop collects up to three
  times for one refusal, and for a small object it tries again only with an
  empty block, so it returns NULL with room in the holes. The binding allocates
  with `at_safepoint: false`, which gives the refusal back at once, and collects
  and tries again itself. `will_oom_on_alloc` compares with 1 TB, so the binding
  checks a request larger than the limit. When nothing can be collected the
  trigger cannot refuse, and the binding watches the limit as in phase 1, with
  one lock for the large objects: phase 4 can remove it. When the *system* refuses
  memory, MMTk cannot go on and the process ends, where libgc returns NULL. For that reason the limit without
  `GC_set_max_heap_size` is the memory of the machine.
- **Address space.** It reserves about 23 TB of addresses, without using memory:
  4.4 TB for the bits of the binding,
  10.7 TB for the side metadata, which covers all of the 47 bits of an address
  and which no option reduces, and 2 TB for each of four spaces, because it
  fixes them at the start and the limit of the heap can go up later (to 1 TB at
  most). A program under `ulimit -v` cannot start.
- **Free memory.** Neither Immix nor the space of large objects gives free pages
  back, and what the small objects free does not serve the large ones, so a
  process can have twice its limit for a time. The binding gives them back
  (`unused.rs`) with no change in MMTk: after a collection, with the program
  stopped, `MADV_DONTNEED` for the blocks and pages that nobody used for six
  collections or more. It is safe because MMTk zeroes all that it gives.
- **All memory is zeroed**, also that of `GC_malloc_atomic`. So a large buffer
  that the program never fills costs time and also memory: all its pages are
  touched.
- **When to collect.** The default heap has a fixed size, half of the memory of
  the machine. The binding has the policy of libgc: the heap grows by a third of
  what a collection looks at (twice the memory with pointers, and a quarter of
  the other), and by 4 MB at least. The binding counts the bytes that it gives,
  because MMTk asks the trigger only for a new block or a large object, and not
  when a hole is used again. `GC_set_live_growth` in `gc_mmtk.h` gives the rule
  of Agentica: a number of times the live data.
