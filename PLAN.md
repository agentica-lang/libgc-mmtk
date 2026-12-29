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

For phase 3, what phase 2 found and did not solve:

- **Sparse small objects are the largest risk.** Immix frees whole lines of 256
  bytes, so one small live object holds one or two lines. A program that keeps
  one of each 16 objects of 40 bytes, with no limit, has a heap of 36 MB, and of
  3 MB with libgc (`between_live` in `tests/garbage.c`). `alloc_small` and
  `alloc_in_hole` in `mutator.rs` are only for Immix.
- **Marking is slower than in libgc**: a list of a million nodes takes some
  90 ms, and 15 ms with libgc. A list is the worst case, one node at a time.
- **A small collection costs some 0.4 ms**, and 0.04 ms with libgc: it wakes
  MMTk's threads, one for each processor.
- **An allocation of a small object that returns NULL costs two collections.**
  Only MMTk knows if there is a hole left, and it looks for a block after it.

The memory numbers of phase 3 must come from the resident size of the process and
not from `GC_get_heap_size`. That does not count the gaps between large objects:
with objects of 1 MB, every other one freed, and then objects of 2 MB, the
process has more than it says.

What to try in phase 3, in this order. These are claims of a review that measured
nothing:

1. Count the bytes allocated since the last collection, as libgc does. The
   trigger does not see what goes in the holes, so a sparse heap grows before it
   collects: it can be the reason of the 12 times larger heap.
2. Look up `word - 1` instead of one more byte in each object (`size_for`). That
   byte costs 16 for objects of 8, 24, 40 and 56 bytes. The end of a full object
   is 8 modulo 16, on the header of the next one, so nothing else is there.
3. Set `no_finalizer` and `no_reference_types`, and use 1, 2 or 4 threads: less
   work and fewer threads to wake in a small collection.
4. Mark in a free bit of the header an object that `scan` in `mark.rs` saw
   ahead: now it is read twice.
5. Reject early a word that is no pointer, with the range of the heap in use:
   now the range is that of all the addresses that MMTk reserves.
6. The plan MarkSweep, which reuses each dead cell and not lines.

## What MMTk gives, and what it does not

Read in the source of `mmtk` 0.33.0. Nothing there makes the idea fail.

- **Finding objects.** With the feature `vo_bit`, one bit for each 8 bytes says
  where an object starts, and `find_object_from_internal_pointer` goes back from
  any address to that bit and compares the size of the object. For small
  objects the search ends after 16 KB (256 bytes of bits). For a large object
  it visits one page at a time, so a pointer to the end of a 1 GB object costs
  262,144 steps. The limit of the search is an argument: the size of the
  largest object alive in the last collection, or allocated after it. If the
  cost still shows in phase 3, the binding needs a table of its own.
- **The plan is Immix** with the feature `immix_non_moving`. MarkSweep does not
  move either, but it keeps a free list for each size, its general sweep looks
  at every 8 bytes of a dead cell, and a header costs it more memory.
  PageProtect does not move either, and is for debugging: each object takes
  pages of its own. The other plans move objects (the default, GenImmix, does),
  need a write barrier, which a C program does not have, or never collect. The
  plan is an option at run time, so phase 3 can also measure MarkSweep.
- **Holes.** MMTk puts objects of up to 256 bytes in the holes of the blocks in
  use, and larger ones only in empty blocks. As nothing moves, a few live
  objects keep each block, and without help the heap of a program with objects
  of 1 KB fills with garbage. So the binding looks for a hole for them.
- **Objects without a type.** The binding must give the size of an object, from
  a header of 8 bytes: the size and, in its low bits, whether the object may
  hold pointers. Mark bits are on the side. Phase 6 has three free bits
  there for a layout. An object is one byte larger than asked, as in libgc,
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
  one lock for the large objects: phase 4 can remove it. When the *system* refuses memory, MMTk cannot go on and the process
  ends, where libgc returns NULL. For that reason the limit without
  `GC_set_max_heap_size` is the memory of the machine.
- **Address space.** It reserves about 19 TB of addresses, without using memory:
  10.7 TB for the side metadata, which covers all of the 47 bits of an address
  and which no option reduces, and 2 TB for each of four spaces, because it
  fixes them at the start and the limit of the heap can go up later (to 1 TB at
  most). A program under `ulimit -v` cannot start.
- **Free memory stays in the process.** The limit and the policy count the pages
  in use, and what the small objects free does not serve the large ones, so a
  process can have twice its limit, and more with gaps between large objects.
  Neither Immix nor the space of large objects gives free pages back, so a
  process stays at its largest size. libgc does give them back, and a program such as Agentica needs that by default, so
  it can decide the experiment and it is part of phase 3. Two ways, neither
  tried: `MADV_DONTNEED` where MMTk releases a block or pages (`release_block`,
  `release_pages`), in a patched crate; or from the binding, walking the gaps
  between the live objects after a collection, with the world stopped.
- **All memory is zeroed**, also that of `GC_malloc_atomic`. So a large buffer
  that the program never fills costs time and also memory: all its pages are
  touched.
- **When to collect.** The default heap has a fixed size, half of the memory of
  the machine. The binding has the policy of libgc: the heap grows by a third of
  what a collection looks at (twice the memory with pointers, and a quarter of
  the other), and by 4 MB at least. The trigger is asked only when the heap
  takes a new block or a large object, and not when a hole is used again.
