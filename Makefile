# Build pcbcraft and run its unit tests.
#
# `make` compiles every crate. `make test` runs the tests that live next to
# the source (`#[cfg(test)]` in libraries and in the pcbcraft binary).
# `make install` builds an optimised binary and copies it to $(PREFIX)/bin:
# the MCP server runs several times faster than the debug build.

CARGO ?= cargo
PREFIX ?= $(HOME)/.local

.PHONY: all build test test-kicad test-spice test-ghdl test-fields install

all: build

build:
	$(CARGO) build --workspace

test:
	$(CARGO) test --workspace --lib --bins

# Compares pcbcraft with the installed kicad-cli 10. CI has none, so run it
# after changing anything that reads boards, nets, or KiCad reports.
test-kicad:
	$(CARGO) test -p pcbcraft --bins --test against_kicad --test fixture_board -- --ignored
	$(CARGO) test -p pcbcraft-kicad --lib installed_kicad -- --ignored

# Compares simulated circuits with solutions that are known, and runs the
# examples, the ready scripts, the test type, and netlists for spice_run. Needs
# the program ngspice, and kicad-cli for the test type.
test-spice:
	$(CARGO) test -p pcbcraft --bins --test skill_scripts --test simulation --test spice ngspice -- --ignored

# Tests in VHDL on the connections of a schematic, with mistakes that they have
# to find, and the examples. Needs the program GHDL.
test-ghdl:
	$(CARGO) test -p pcbcraft --bins --test ghdl ghdl -- --ignored

# Compares impedance, current, heat, and waves with answers that are known, and
# runs the examples. Needs Elmer and openEMS, and takes some minutes. Each run
# uses up to 3 threads.
test-fields:
	$(CARGO) test -p pcbcraft --bins --test fields -- --ignored --test-threads 2 elmer openems

install:
	$(CARGO) build --release -p pcbcraft
	install -D -m 755 target/release/pcbcraft $(PREFIX)/bin/pcbcraft
