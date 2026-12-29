# libgc-mmtk

The API of libgc on top of MMTk: a C part (`include/`, `src/`) and a Rust
part, the MMTk binding (`binding/`). The Makefile lists the commands; run
`make test`, `make lint` and `make cchecker` before a commit. For any
change here, load the skill `.agents/skills/libgc-mmtk-dev/`.

## Golden rules

They come before every other rule here, except one: a live object is never
freed. A change that breaks one of them does not go in, unless its pull request
says why it cannot be done otherwise, with a measurement.

1. **Zero copy, whenever possible.** No byte is copied or written without need:
   not the data of the program, not the lists that a collection uses, not zeros
   over memory that is already zero or that nobody asked to be zeroed.
2. **As few context switches as possible.** Threads that hand work to each other
   spin, or use something as cheap, before they sleep. The spin has a limit, and
   there is none with one processor. The best switch is the one that does not
   happen: do not wake a thread for work that is not worth it.

## Rules

- A test uses only `gc.h` and passes with libgc too. One of what libgc does not
  promise goes in `tests/own/`, which runs with this library alone.
- [cchecker](https://github.com/agentica-lang/cchecker) checks every C file, in
  CI too, from the first one. A finding is fixed, or silenced beside the code
  with the reason.
- The C API has the names and the behavior of libgc. A function that libgc does
  not have goes in a header of its own.
- Every `unsafe` block says why it is sound.
- A number in the README names the machine, the program and the two versions
  compared.
- Everything here is in English.
