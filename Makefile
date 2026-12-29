# make              build/libgc-mmtk.a: the C API and the binding in one archive
# make test         the tests, with this library and with the libgc of the system
# make bench        the programs of bench/ with both libraries, and a table (two minutes)
# make lint         cargo fmt and clippy
# make cchecker     cchecker over every C file (needs agentica 0.31 or later, gcc, clang and clang-tidy)

CFLAGS ?= -O2 -g
C_FLAGS := -std=gnu11 -Wall -Wextra -Werror $(CFLAGS)
CARGO := CARGO_TARGET_DIR=$(CURDIR)/build/cargo cargo
MANIFEST := --locked --manifest-path binding/Cargo.toml

# Some distributions turn this on in their gcc: here it is the same everywhere.
TEST_FLAGS := $(C_FLAGS) -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=3

LIB := build/libgc-mmtk.a
OBJECTS := $(patsubst src/%.c,build/%.o,$(wildcard src/*.c))
LIBS := -lpthread -ldl -lm
# The tests in tests/own/ are of what libgc does not promise: they run with this library alone.
TESTS := $(patsubst tests/%.c,%,$(wildcard tests/*.c))
OWN_TESTS := $(patsubst tests/%.c,%,$(wildcard tests/own/*.c))
BENCHES := $(patsubst bench/%.c,%,$(wildcard bench/*.c))
C_SOURCES := $(wildcard src/*.c tests/*.c tests/own/*.c bench/*.c)
HEADERS := $(wildcard include/*.h src/*.h tests/*.h bench/*.h)

.PHONY: FORCE all test bench bench-programs lint cchecker cchecker-clone
all: $(LIB)

build/%.o: src/%.c $(HEADERS)
	@mkdir -p $(@D)
	$(CC) $(C_FLAGS) -Iinclude -c $< -o $@

$(LIB): $(OBJECTS) $(wildcard binding/src/*.rs) binding/Cargo.toml binding/Cargo.lock
	$(CARGO) build $(MANIFEST) --release
	cp build/cargo/release/libgcmmtk.a $@.tmp
	$(AR) rs $@.tmp $(OBJECTS)
	mv $@.tmp $@

build/test/%: tests/%.c $(HEADERS) $(LIB)
	@mkdir -p $(@D)
	$(CC) $(TEST_FLAGS) -Iinclude -Itests $< $(LIB) $(LIBS) -o $@

build/libgc-test/%: tests/%.c $(HEADERS)
	@mkdir -p $(@D)
	$(CC) $(TEST_FLAGS) $< $$(pkg-config --cflags --libs bdw-gc) -lpthread -o $@

test: $(TESTS:%=build/test/%) $(OWN_TESTS:%=build/test/%) $(TESTS:%=build/libgc-test/%)
	@failed=; for t in $^; do \
		if timeout 120 $$t 2> $$t.err; then echo "ok $$t"; \
		else tail -20 $$t.err; echo "FAILED $$t"; failed="$$failed $$t"; fi; \
	done; if [ -n "$$failed" ]; then echo "failed tests:$$failed"; exit 1; fi

build/bench/%: bench/%.c $(HEADERS) $(LIB)
	@mkdir -p $(@D)
	$(CC) $(C_FLAGS) -Iinclude $< $(LIB) $(LIBS) -o $@

# To compare with another libgc: its flags for the compiler, as `-Ipath/include path/libgc.a -lpthread -ldl`.
BENCH_LIBGC ?= $(shell pkg-config --cflags --libs bdw-gc)

build/libgc-bench/flags: FORCE
	@mkdir -p $(@D)
	@echo '$(BENCH_LIBGC)' | cmp -s - $@ || echo '$(BENCH_LIBGC)' > $@

build/libgc-bench/%: bench/%.c $(HEADERS) build/libgc-bench/flags
	$(CC) $(C_FLAGS) $< $(BENCH_LIBGC) -o $@

bench-programs: $(BENCHES:%=build/bench/%) $(BENCHES:%=build/libgc-bench/%)

# libgc marks with one thread, because the programs have one: -threads is libgc with one for each processor. -grown has
# the rule of Agentica: collect after twice the live data, and give unused memory back as the package of libgc does.
bench: bench-programs
	@bench/run.py libgc-mmtk=build/bench libgc=build/libgc-bench libgc-threads=build/libgc-bench,BENCH_MARK_THREADS=1 \
		libgc-mmtk-grown=build/bench,BENCH_GROWTH=1 libgc-grown=build/libgc-bench,BENCH_GROWTH=1,GC_UNMAP_THRESHOLD=6

lint:
	$(CARGO) fmt --manifest-path binding/Cargo.toml --check
	$(CARGO) clippy $(MANIFEST) --release -- -D warnings

# An existing clone is trusted by its path: change the version and the commit together.
AGENTICA ?= agentica
CCHECKER_VERSION := 0.9.1
CCHECKER_COMMIT := e9700e9e9e353c923f15ca1d5f19d70afd84c937
CCHECKER_DIR := build/cchecker/$(CCHECKER_VERSION)
CCHECKER_FLAGS ?=

$(CCHECKER_DIR)/cchecker.agc:
	@mkdir -p build/cchecker
	git -c advice.detachedHead=false clone --quiet --depth 1 --branch $(CCHECKER_VERSION) https://github.com/agentica-lang/cchecker $(CCHECKER_DIR)

cchecker-clone: $(CCHECKER_DIR)/cchecker.agc
	@[ "$$(git -C $(CCHECKER_DIR) rev-parse HEAD)" = "$(CCHECKER_COMMIT)" ] || { echo "cchecker $(CCHECKER_VERSION) is not commit $(CCHECKER_COMMIT)" >&2; exit 1; }

# Every header is included by one of these files, and a finding in it shows there.
cchecker: cchecker-clone
	$(AGENTICA) $(CCHECKER_DIR)/cchecker.agc $(CCHECKER_FLAGS) $(C_SOURCES) -- -std=gnu11 -Iinclude -Itests
