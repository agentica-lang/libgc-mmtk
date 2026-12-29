---
name: libgc-mmtk-dev
description: >-
  Develops libgc-mmtk, the API of the Boehm collector (libgc) on top of MMTk: its
  C part, the Rust binding, the tests, cchecker and CI. Use when starting a phase
  of PLAN.md, adding a function of libgc, or changing or debugging anything in
  this repository, and before reading the source of MMTk for it. Not for programs
  that only link the library, or for other MMTk bindings.
---

# Work on libgc-mmtk

Read [PLAN.md](../../../PLAN.md) first: the phase to do, and what MMTk gives and
does not give. This file is how to do it.

## Build and test

`make test` needs the libgc of the system (`pkg-config bdw-gc`). The first build
takes one or two minutes, because a build dependency of MMTk compiles libgit2.

Each test runs with this library and with the real libgc. That is the proof that
a test asks for libgc's behavior and not for ours: when it fails with libgc, the
test is wrong.

| To | Do |
|---|---|
| add a test | a new `tests/NAME.c` that includes `check.h`; the Makefile finds it |
| run one test | `make build/test/NAME build/libgc-test/NAME`, then run both files (`build/test/own/NAME` for an own one) |
| see what a test wrote to stderr | after `make test`: `build/test/NAME.err` and `build/libgc-test/NAME.err`; it prints the end of them only when the test fails, and it runs all the tests before it fails |

A test that libgc passes may still print many `GC Warning` lines there: normal
when it fills the heap.

MMTk checks what the binding gives it (sizes, alignment, bits) only with debug
assertions. Run the tests with them after a change in `binding/`, and then build
the normal library again (about a minute each time):

```sh
CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true make -B build/libgc-mmtk.a && make test
make -B build/libgc-mmtk.a
```

When you write a test:

- `tests/check.h` has `CHECK`, and lists of objects with a pattern that show two
  objects that overlap. In a test with threads, `pthread_create` is libgc's.
- The compiler knows what a malloc is: it removes a comparison of two results,
  or of a result with the address of a variable. Use `volatile`, or define
  `GC_OOM_FUNC_RETURNS_ALIAS` before the include when an out-of-memory function
  returns memory of the program.
- CI has another version of libgc (8.2.6 in Ubuntu 24.04), with other
  attributes: there `GC_size` does not take NULL. For a new function, compare its
  declaration in the tag `v8.2.6` of bdwgc.
- `GC_malloc` has `alloc_size`, and the tests are compiled with
  `_FORTIFY_SOURCE=3`: a write of `GC_size(p)` bytes ends the test, unless `p` is
  `volatile`.
- Both libraries collect during the test. Keep in reach (stack, static data, another
  object) all that has to stay alive.
- Do not ask that one exact object dies: an old word in the stack can hold it.
  Ask that a program that makes many times its limit in garbage never gets NULL,
  and leave room in the limit for one more copy of what should have died.
- To show that something keeps an object alive, hide its address (`hide` in
  `tests/roots.c`) and clear the stack before the collection.
- What happens at `GC_init` happens once in a process: fork for each case, as
  `tests/limit_values.c` does.
- Use tens of MB, not GB, and set the limit with `GC_set_max_heap_size`.
- For a limit or a race, check a property that is true in every run (what is
  live stays under the limit). A test that needs luck to pass is wrong. A new
  test of a fix should fail with the library from before the fix; do not break
  the code on purpose to see a test fail.

To count the collections of a program, put a breakpoint on `gcm_stop` in gdb, with
`silent` and `continue` as its commands, and read `info breakpoints` at the end.
Many of them for little garbage means that the memory between live objects is not
used again: run the test some ten times, since it can happen only in some runs.

## Measure

`make bench` runs the programs of `bench/` with this library and with libgc, in
turns, in some two minutes: medians and ranges, with the context switches. The
libgc is the one of the system, or another with `BENCH_LIBGC` (its flags). Its
version matters: 8.2.8 takes 40 % more time than 8.2.12 with buffers. Run it with
nothing beside it, and put a table that matters in `bench/results.md`. Two tables
of different moments do not compare: use the libgc of each one.

## cchecker

`make cchecker` clones the pinned version and runs it over every C file. It needs
`agentica` on the PATH (or `AGENTICA=path`), gcc, clang and clang-tidy. CI uses
gcc 14, clang 19 and clang-tidy 19, and another version can find other things:

```sh
make cchecker CCHECKER_FLAGS="--gcc gcc-14 --clang clang-19 --clang-tidy clang-tidy-19"
```

- Headers are not given to it: gcc fails on a header alone. It reports what it
  finds in a header through a C file that includes it, so each header needs one.
- There is no baseline: every finding is new. Fix it, or write
  `/* cchecker: ignore CODE: reason */` on the line before the one it names.
- `CC-OWN-GC-IN-STATIC` is a false positive here: libgc looks for pointers in
  static data.

## The map

A call goes `include/gc.h` -> `src/gc.c` -> `src/heap.h` -> `binding/src/lib.rs`.

- **C** has the public API and what needs no heap (the out-of-memory function),
  in `gc.c`, and in `roots.c` the registers, the stack, the static data and the
  start of a thread, that Rust calls.
- **Rust** has all that speaks with MMTk. `vm.rs` is what MMTk asks of a virtual
  machine; `object.rs` the sizes, and the header that only large objects have;
  `bits.rs` the bit tables at the side, with what is known of an object;
  `mutator.rs` the state of each thread and the allocation; `limit.rs` the limit
  and when to collect; `unused.rs` gives memory back to the system;
  `world.rs` who can be stopped, and the wait between the program and MMTk's
  threads; `mark.rs` which words are pointers; `heap.rs` the options.
- Only the `gcm_` functions of `src/heap.h` cross, with plain C types. Nothing
  checks that the two sides agree: change `heap.h` together with `lib.rs`, or
  with `world.rs` for those that Rust calls. A panic ends the process
  (`panic = "abort"`).

A collection: the trigger in `limit.rs` or `GC_gcollect` calls `world::request`;
MMTk's threads wait in `stop_all_mutators`; the program goes to `gcm_stop`, which
gives the roots and waits; `resume_mutators` wakes it.

To add a function of libgc:

1. Read its comment in the `gc.h` of the system, and its code in
   [bdwgc](https://github.com/bdwgc/bdwgc) when the comment leaves a doubt.
2. Write a test, and make it pass with libgc first.
3. Declare it in `include/gc.h` with the types and attributes of libgc.
4. Write it in `src/gc.c`. If it needs the heap, add a `gcm_` function.

## MMTk

The version is pinned, so read that source and not the web:
`~/.cargo/registry/src/*/mmtk-<version>/`, there after the first build.
`docs/userguide/` there has the porting guide, and `src/vm/tests/mock_tests/`
has a small example of most of the API.

| Question | Where, in `src/` |
|---|---|
| what the binding must give | `vm/`: `collection.rs`, `scanning.rs`, `object_model.rs`, `active_plan.rs` |
| what the binding can call | `memory_manager.rs` |
| what a plan does and its limits | `plan/immix/global.rs`, `plan/plan_constraints.rs` |
| an allocation, from the call to a full heap | `util/alloc/allocator.rs` (`alloc_slow_inline`), then `policy/space.rs` (`acquire`) |
| when it collects | `util/heap/gc_trigger.rs` |
| the steps of a collection | `scheduler/gc_work.rs`, `plan/tracing/gc_work/` |
| where a small object goes | `util/alloc/immix_allocator.rs` |
| which object holds an address | `util/is_mmtk_object.rs`, `util/metadata/vo_bit/`, and `find_object_from_internal_pointer` of each space in `policy/` |
| address ranges, side metadata | `util/heap/layout/`, `util/metadata/side_metadata/` |
| options and features | `util/options.rs`, `Cargo.toml.orig` (with comments) |

Traps:

- **A space gets its addresses once**, at init, from the largest heap that the
  trigger gives (`estimate_reasonable_contiguous_extent`). It is a constant in
  `limit.rs` and not the limit of the program: with the real limit, a program
  that raises it later aborts with `index out of bounds` in
  `raw_memory_freelist.rs`. A larger constant makes `GC_init` slower.
- **Page counts are cut to `i32`** in the space of large objects. Refuse a huge
  request before MMTk sees it.
- **The pages are counted before the trigger is asked**: `acquire` reserves, then
  polls. In `is_gc_required` the heap already has the new pages.
- **A large object can take one page more** than its size says: MMTk adds the
  alignment (`get_maximum_aligned_size`).
- **An answer of yes in `is_gc_required` is also the only way to refuse memory**,
  and after it a collection has to run: `block_for_gc`, or `world::stop` with
  `at_safepoint: false`. Without it MMTk's threads wait for ever.
- **`request` panics before `initialize_collection`**, which starts the threads:
  `world::request` calls it the first time.
- **The allocation itself can collect**: what the binding notes about an object
  before MMTk returns its address is lost, or old, after that collection.
- **`support_slot_enqueuing` is called for a whole packet** before the first
  `scan_object_and_trace_edges` of it. `mark.rs` lives from that.
- **An object that MMTk gives twice is lost work, one that it never gets is
  freed**: a list of `mark.rs` that ends early (`Near`) frees live objects.
- **Work goes in packets**: what one `scan_object_and_trace_edges` finds is a
  packet of its own if little else is there, about a microsecond each.
- **`default-features = false` also drops `log/release_max_level_off`**, and then
  the `trace!` calls stay in the allocation path. This is why `log` is a
  dependency.
- **A feature is for the whole build, a plan is an option**: `immix_non_moving`
  is a feature, so check `cfg!(feature` before you trust what a plan does.
- **`mmtk_init` reads no environment here** (`new_no_env_vars`): `MMTK_PLAN` and
  the like do nothing.

## A phase

- One pull request for each phase, that builds and passes its tests alone.
- Before the code, check in the source of MMTk what the phase supposes, and
  correct PLAN.md in the same pull request. If something makes the idea fail,
  stop and say it: that is a good result.
- What a later phase needs to know goes in PLAN.md. How to work here goes in this
  file.
- A new dependency needs the owner's agreement.
