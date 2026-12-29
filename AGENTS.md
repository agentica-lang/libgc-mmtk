# libgc-mmtk

The API of libgc on top of MMTk: a C part (`include/`, `src/`) and a Rust
part, the MMTk binding (`binding/`). The Makefile lists the commands; run
`make test`, `make lint` and `make cchecker` before a commit. For any
change here, load the skill `.agents/skills/libgc-mmtk-dev/`.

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
