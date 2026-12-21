# Build pcbcraft and run its unit tests.
#
# `make` compiles every crate. `make test` runs the tests that live next to
# the source (`#[cfg(test)]` in libraries and in the pcbcraft binary).
# `make install` builds an optimised binary and copies it to $(PREFIX)/bin:
# the MCP server runs several times faster than the debug build.

CARGO ?= cargo
PREFIX ?= $(HOME)/.local

.PHONY: all build test install

all: build

build:
	$(CARGO) build --workspace

test:
	$(CARGO) test --workspace --lib --bins

install:
	$(CARGO) build --release -p pcbcraft
	install -D -m 755 target/release/pcbcraft $(PREFIX)/bin/pcbcraft
