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

For phase 2: when `is_gc_required` says yes, MMTk drops the reservation and
tries again inside the same allocation, so the limit has to be decided in the
trigger, and `with_room_for_large` goes away or shrinks. `will_oom_on_alloc`
compares with 1 TB and not with the limit of the program, so the binding keeps
its own check for a request that can never fit.

## What MMTk gives, and what it does not

Read in the source of `mmtk` 0.33.0. Nothing there makes the idea fail.

- **Finding objects.** With the feature `vo_bit`, one bit for each 8 bytes says
  where an object starts, and `find_object_from_internal_pointer` goes back from
  any address to that bit and compares the size of the object. For small
  objects the search ends after 16 KB (256 bytes of bits). For a large object
  it visits one page at a time, so a pointer to the end of a 1 GB object costs
  262,144 steps. The limit of the search is an argument, so the size of the
  largest live object can cap it; if the cost still shows in phase 3, the
  binding needs a table of its own.
- **The plan is Immix** with the feature `immix_non_moving`. MarkSweep does not
  move either, but it keeps a free list for each size, its general sweep looks
  at every 8 bytes of a dead cell, and a header costs it more memory.
  PageProtect does not move either, and is for debugging: each object takes
  pages of its own. The other plans move objects (the default, GenImmix, does),
  need a write barrier, which a C program does not have, or never collect. The
  plan is an option at run time, so phase 3 can also measure MarkSweep.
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
  same reason `GC_malloc` in a signal handler is not supported.
- **The end of a thread.** The binding gives back MMTk's state of a thread when
  the thread ends. A destructor of a pthread key can run later and allocate: the
  thread then gets a new state that nobody gives back, and that counts as a
  thread for ever. Phases 2 (is there a second thread?) and 4 (whom to stop)
  have to deal with it.
- **The end of the memory.** MMTk answers a full heap with a collection, and
  with a panic when there are none, so in phase 1 the binding watches the limit
  itself. When the *system* refuses memory, MMTk cannot go on and the process
  ends, where libgc returns NULL. For that reason the limit without
  `GC_set_max_heap_size` is the memory of the machine.
- **Address space.** It reserves about 19 TB of addresses, without using memory:
  10.7 TB for the side metadata, which covers all of the 47 bits of an address
  and which no option reduces, and 2 TB for each of four spaces, because it
  fixes them at the start and the limit of the heap can go up later (to 1 TB at
  most). A program under `ulimit -v` cannot start.
- **Free memory stays in the process.** Neither Immix nor the space of large
  objects gives free pages back, so a process stays at its largest size. libgc
  does give them back, and a program such as Agentica needs that by default, so
  it can decide the experiment and it is part of phase 3. Two ways, neither
  tried: `MADV_DONTNEED` where MMTk releases a block or pages (`release_block`,
  `release_pages`), in a patched crate; or from the binding, walking the gaps
  between the live objects after a collection, with the world stopped.
- **All memory is zeroed**, also that of `GC_malloc_atomic`. So a large buffer
  that the program never fills costs time and also memory: all its pages are
  touched.
- **When to collect.** The default heap has a fixed size, half of the memory of
  the machine. The binding can give a policy of its own, and phase 2 needs it.
