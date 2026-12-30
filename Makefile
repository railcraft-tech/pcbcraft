# Build pcbcraft and run its unit tests.
#
# `make` compiles every crate. `make test` runs the tests that live next to
# the source (`#[cfg(test)]` in libraries and in the pcbcraft binary).
# `make install` builds an optimised binary and copies it to $(PREFIX)/bin:
# the MCP server runs several times faster than the debug build.

CARGO ?= cargo
PREFIX ?= $(HOME)/.local

.PHONY: all build test test-kicad test-kicad-window test-kicad-window-11 test-spice test-ghdl test-fields test-online test-bridge-online notices install

all: build

build:
	$(CARGO) build --workspace

test:
	$(CARGO) test --workspace --lib --bins

# Compares pcbcraft with the installed kicad-cli 10. CI has none, so run it
# after changing anything that reads boards, nets, or KiCad reports.
test-kicad:
	$(CARGO) test -p pcbcraft --bins --test against_kicad --test fixture_board --test panel -- --ignored
	$(CARGO) test -p pcbcraft-kicad --lib installed_kicad -- --ignored

# Changes a board that is open in KiCad, over its API. Each test starts a KiCad
# of its own on a screen that nobody sees, with its own settings. Needs KiCad and
# Xvfb, the X server without a screen. PCBCRAFT_KICAD_BRIDGE names a bridge that
# is not released yet.
test-kicad-window:
	$(CARGO) test -p pcbcraft --test open_board -- --ignored

# The same with a schematic, which only KiCad 11 can do. While KiCad 10 is
# installed, PCBCRAFT_EESCHEMA names the eeschema of KiCad 11.
test-kicad-window-11:
	$(CARGO) test -p pcbcraft --test open_schematic -- --ignored

# Compares simulated circuits with solutions that are known, and runs the
# examples, the ready scripts, the test type, and netlists for spice_run. Needs
# the program ngspice, and kicad-cli for the test type.
test-spice:
	$(CARGO) test -p pcbcraft --bins --test skill_scripts --test simulation --test evidence --test spice ngspice -- --ignored

# Tests in VHDL on the connections of a schematic, with mistakes that they have
# to find, and the examples. Needs the program GHDL.
test-ghdl:
	$(CARGO) test -p pcbcraft --bins --test ghdl ghdl -- --ignored

# Compares impedance, widths, current, heat, and waves with answers that are
# known, and runs the examples. Needs Elmer and openEMS, and takes some minutes.
# Each run uses up to 3 threads.
test-fields:
	$(CARGO) test -p pcbcraft --bins --test fields -- --ignored --test-threads 2 elmer openems
	$(CARGO) test -p pcbcraft-simulators --test widths -- --ignored

# Asks jlcpcb.com for its stackups and one question for each kind of line, and
# compares the answers with those from before. It says whether JLCPCB changed
# something. No other test needs the network. Run it by hand, and not often.
test-online:
	$(CARGO) test -p pcbcraft-suppliers --test jlcpcb -- --ignored

# Downloads the bridge that this pcbcraft names in crates/kicad-client/release.
# Run it after changing that version.
test-bridge-online:
	$(CARGO) test -p pcbcraft-kicad-client on_github -- --ignored

# The licences of all libraries, as CI puts them into an archive. Fails on one that
# about.toml does not allow. Needs cargo-about.
notices:
	$(CARGO) about generate --fail --locked -m crates/cli/Cargo.toml -c about.toml about.hbs > target/THIRD-PARTY-NOTICES

install:
	$(CARGO) build --release -p pcbcraft
	install -D -m 755 target/release/pcbcraft $(PREFIX)/bin/pcbcraft
