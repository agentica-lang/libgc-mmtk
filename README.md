# libgc-mmtk

An experiment: the API of the [Boehm collector](https://github.com/bdwgc/bdwgc)
(libgc) for C programs, on top of [MMTk](https://github.com/mmtk/mmtk-core).

**It allocates and never collects yet.** This repository starts with a small
spike, to learn whether it is worth building. [PLAN.md](PLAN.md) has the phases.

## Build

`make` builds `build/libgc-mmtk.a`. It needs a C compiler and Rust.

```sh
cc -Iinclude program.c build/libgc-mmtk.a -lpthread -ldl -lm
```

`make test` runs each test with this library and with the libgc of the system.

## The spike

- Linux x86-64 only.
- The dozen or so functions that a program needs first: init, allocate (also
  memory without pointers), register a thread, collect, finalizers, statistics.
- Conservative and non-moving, as libgc is.
- One addition: a program may say where the pointers of an object are, so that
  the collector does not have to guess.
- Measured against libgc with the same programs: time, pauses and memory.

It goes on only if it is clearly better than libgc. If it does, macOS and Linux
on arm64 come next. Windows is not planned: MMTk does not support it, and libgc
works there.

## License

Apache-2.0.
