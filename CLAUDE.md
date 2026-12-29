# pcbcraft

`ARCHITECTURE.md` describes the crates, front ends, data flow, and caches as they are now. Update it in the same change as any architectural change: a new crate, module, port, front end, or result type, or a new rule about where code goes.

## Architecture / layering

Dependencies point inward: `cli` → adapters → `application` → `domain`. Put new code in the innermost crate that can hold it.

- `crates/domain` is the pure model and the file formats: types, rules, and parsers/writers that work on strings and values. No I/O: no filesystem, process, network, or clock.
- `crates/application` holds the use cases and the ports (traits in `ports/`) they call. It depends only on `domain` and takes adapters as `&dyn Trait`.
- `crates/kicad`, `crates/kicad-client`, `crates/suppliers`, `crates/render`, and `crates/simulators` are adapters. They implement the ports with KiCad files and `kicad-cli`, a running KiCad, supplier HTTP APIs, image/PDF output, and the programs that simulate: ngspice, GHDL, Elmer, and openEMS.
- `crates/kicad-client` never opens a `.kicad_*` file, and `crates/kicad` never asks a running KiCad.
- KiCad's API is spoken only by the separate program `pcbcraft-kicad-bridge` (its own repository, GPL-3.0-or-later). Never add KiCad's `.proto` files, code generated from them, or the bridge as a dependency here, and do not embed its binary.
- pcbcraft is under PolyForm Noncommercial or a commercial licence, so nothing under the GPL, LGPL, or AGPL may become part of it, neither copied nor as a dependency. `about.toml` lists the licences that a library may have. A program under such a licence can only be run as a program of its own.
- `crates/cli` is the composition root. It parses flags and MCP arguments, wires adapters into use cases, and prints the result. One function per command serves both the CLI and the MCP tool.

`pcbcraft.yaml` parsing lives in `application/src/config.rs`: it is application configuration, not domain model. New configuration code belongs in `application`.

## CLI and MCP arguments

Each command's argument struct in `crates/cli/src/commands/` derives both clap `Args` and serde `Deserialize`. The MCP schema for it lives in `commands/mod.rs`; `every_tool_schema_matches_its_argument_struct` fails when a field and a schema property disagree. `format` options use `args::OutputFormat` with a per-command subset.
