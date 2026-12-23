# Architecture

This file describes how pcbcraft is built today. Update it in the same change as any architectural change: a new crate, module, port, front end, or result type, a new rule about where code goes, or a change to how data flows between layers. Plans in `context/plans/` describe intended work. This file describes what exists.

## Crates

```mermaid
flowchart TD
  cli[cli — composition root: clap, MCP, scripts, command registry]
  app[application — use cases, ports, configuration]
  domain[domain — model, rules, file formats]
  kicad[kicad — KiCad files and kicad-cli]
  suppliers[suppliers — LCSC, PCBWay, EasyEDA over HTTP]
  render[render — PNG and PDF output]
  cli --> app
  cli --> kicad
  cli --> suppliers
  cli --> render
  app --> domain
  kicad --> app
  kicad --> domain
  suppliers --> app
  suppliers --> domain
  render --> domain
```

Dependencies point inward. New code goes in the innermost crate that can hold it. Adapters do not depend on each other. Every crate has `forbid(unsafe_code)`.

| Crate | Holds | Must not |
|---|---|---|
| `domain` | Types, rules, and parsers and writers that work on strings and values: CPL correction, drawing pages, geometry (outlines, clearance, offsetting, separation, routing, the KiCad camera in `frame.rs`, and what a board says beyond its shapes in `facts.rs`), nets, parts, net classes, electrical values, test-file format, and `names::unknown`, the one message for a name that matches nothing | Do any I/O: filesystem, process, network, or clock |
| `application` | Use cases (`board`, `export`, `geometry`, `net`, `parts`, `validate`), the ports in `ports/`, and `pcbcraft.yaml` parsing in `config.rs` | Depend on an adapter. It takes adapters as `&dyn Trait` |
| `kicad` | The `Fabrication`, `BoardSource`, `NetGraphSource`, `NetClassStore`, `ComponentStore`, `RotationDb`, and other port implementations. Reads `.kicad_*` s-expressions and runs `kicad-cli` (`KICAD_CLI` overrides the binary; a run is stopped after 10 minutes). `scratch::ScratchDir` is the per-call temporary directory every crate uses | Call supplier APIs |
| `suppliers` | `SupplierCatalog`, `PartCards`, `EasyedaCad`, and `LiveStock` (the `PartStock` of the availability test) over HTTP. Requests retry on 429, 5xx, and transport errors | Read KiCad files |
| `render` | `geometry_png` and the mark painter (tiny-skia, ttf-parser), and `PdfRenderer` (printpdf) | Know about KiCad or suppliers |
| `cli` | The `pcbcraft` binary: clap, the MCP server, the Rhai script runtime, the command registry, terminal printing, the JUnit writer, and the bundled skills | Hold domain rules |

## Commands and front ends

One function per command lives in `crates/cli/src/commands/`. The CLI and MCP both call it.

- Each command's argument struct derives clap `Args` and serde `Deserialize`. An omitted JSON field means the same as an omitted flag.
- `commands/mod.rs` holds the registry, `tools()`. A `Tool` has a name, which is the command path joined with `_`, a description, a JSON schema, and `run: fn(&Value) -> Outcome`. `run` parses the arguments, `cwd` included, and runs the command without delivering the result. The test `every_tool_schema_matches_its_argument_struct` keeps each schema and struct in step.
- `format` options use `args::OutputFormat`, with a subset of formats for each command.
- A command returns an `Outcome` (`commands/output.rs`): a `Product`, `notes` for stderr, an exit `code`, and `files`, the KiCad files the answer is about. A command does not write its own output. The product is one of these:
  - `Nothing`.
  - `Text`, a report for a person.
  - `Data { value, text, compact }`. `value` is the machine-readable form. `text` is how the CLI prints it, and `compact`, when present, how MCP prints it: `Outcome::json` and `Outcome::serialized` fill both, indented and compact. They keep the printed field order, because `serde_json::Value` sorts keys.
  - `File { artifact, target }`. The artifact is the name, media type, and bytes, held in memory. The target is `Default(path)`, `Given(path)`, or `Stdout`, and `Target::of(cwd, output, default_name)` builds it from the `output` argument.
- `Outcome::deliver(Frontend)` is the only code that writes a command's product. It writes a file to its target, notes `Wrote <path>`, and refuses binary media on stdout. Over MCP it refuses a text reply above `MCP_TEXT_BYTES` (256 kB) with an error that says how to narrow it, and a PDF or zip asked for `inline` (a script's emitted file is a note instead). It returns `CommandOutput { stdout, stderr, code, images }`. `main.rs` prints that and exits with `code`. `commands/mcp.rs` (rmcp on stdio) calls `Tool.run(&args).deliver(Frontend::Mcp)` on a blocking thread and turns the result into a tool result. A cancelled request sets a flag (`script::with_cancel`) that a running script checks at every step; on stdin EOF the runtime waits at most 2 s for running calls. Scripts write the files they are asked to save (`.save`, `write_text`, `output_dir`) through the same `write_file`, and every write is noted with `output::wrote`.
- A name that matches nothing (footprint, net, layer, test, test group, a rail or override in a test spec) is answered with `domain::names::unknown`, which names the closest ones.
- Commands that exist to change the project write their files themselves and return `Text`. These are `board setup`, `board net-classes add|remove`, `tests init`, `components sync`, `parts download-*`, `skills install`, and the JUnit file of `tests run`.
- `output: "inline"` gives `Target::Inline`: MCP returns the file in the response (a PNG as an image, CSV or JSON as text), and the CLI writes it under its name.
- `ScratchDir` is a temporary directory for `kicad-cli` output. It is removed when the command returns.
- Exit codes: 0 means success, 1 means a failure (for example a failed test or a command error), and 2 means a schema or setup error.
- A relative path is resolved from the current directory. Over MCP it is resolved from the `cwd` argument, which is required and must be absolute. The server never changes its own directory.

- A command that answers from a KiCad file attaches it with `Outcome::about`. `kicad::saved::SavedFile` is the file's save time and whether an editor holds its lock, taken before the file is read. `deliver` turns it into a note: over MCP always, on the CLI only when the file is open. It is never part of the data. A script run names each state of a file once.
- An MCP result has the product text and the notes in separate content blocks.

## Questions about copper that is not there yet

- `application::geometry::check` measures a `Candidate` (a via or a track of a net) against the board shapes with the project's `ClearanceRules`. `free` repeats it over a grid. Pours of other nets do not block: KiCad refills them.
- Outlines are measured exactly, but `separation.rs` skips edges whose boxes are too far away to decide. A pour has thousands of edges, and a check is fast only because of this. A new measurement over outlines should do the same.
- `ClearanceRules::net_rule` resolves a net to its classes as KiCad does: assignments and patterns (wildcard or anchored regular expression), lower priority number first, each class filling what the ones before it leave out, `Default` last. `.kicad_dru` rules are not read; the replies say when there are any.
- `application::geometry::Draft` is a board with proposed changes (`domain::geometry::Change`: a track, a via, or a moved footprint). It owns a working copy of the `BoardGeometry`, made on the first change (`Arc::make_mut`), in which moved shapes keep their index and proposed copper follows the shapes of the board. Every question that takes a board therefore works on a draft unchanged. `check_among` measures against it, and `Owners` says which shapes belong to which change.
- `domain::geometry::track_paths` turns the points of a proposed track into the ways KiCad would route them (45 degrees, 90 degrees, or free), smoothest first, and `Draft::add_track` takes the first legal one. `check` measures exactly the points it is given.
- A draft exists in memory only, and only in scripts. `Draft::items_json` is the exact list of changes for whoever edits the board. `Draft::marks` draws it, like `Guides`.
- `Draft::attempt` runs a block of changes that stays whole or is taken back (`geometry/attempt.rs`). It lends the draft to a function and gets it back with how the function ended: to the end, stopped by a refused change (`Refusal`, with each obstacle and how much room is missing) or by the block itself, or with an error, which is never an answer about the board. Every block leaves an `Attempt`, from which `report`, `choose`, and `attempt_marks.rs` work.
- `application::geometry::verify` compares KiCad's DRC of the board with that of a copy with the draft, through the port `DraftChecker`. `kicad::draft` writes the copy into a scratch directory by editing the text of the board, and returns the change behind each uuid it added or moved. KiCad does not report copper laid across another net, because the copper takes over that net on load, so a draft also has to keep pcbcraft's own rules to be `ok`.
- `board unrouted` takes the missing connections from KiCad's DRC and names their ends with `kicad::geometry::board_items`, a map from uuid to pad, track, via, or zone.

## Pictures of the board

`domain::geometry::PixelFrame` maps board millimetres to the pixels of an image. It holds the origin, the pixels per millimetre, the size, and `mirror_x` for back views. Every board picture carries one: `File` artifacts have `frame: Option<PixelFrame>`. Over MCP `PixelFrame::describe` goes beside the picture, after the shrink.

- `geometry dump --format png` gets its frame from `PixelFrame::fit`, which adds a 1 mm margin, allows up to 4096 px, and goes up to 200 px/mm.
- `export 2d` aims the KiCad camera with `render_frame` and builds the frame with `RenderFrame::pixels`, from the size of the PNG KiCad actually wrote. The KiCad 10 constants (`KICAD_FIT`, `KICAD_MIN_ZOOM`) and the inverted pivot Y live in one place, next to `render_frame`.

## Test types

- A test type is one `ValidatorInterface`: its type name, schema, starter `scaffold`, the `pcbcraft.yaml` `groups` a new file joins, and `run`. `validator::validators()` is the one list; `known_types()`, `tests init type`, and the groups come from it, and a test checks that every scaffold passes its own schema.
- A `Line` carries every finding (`details`, with `severities` when they differ), the `notes` above them, and the `cap` that `Line::printed` applies. Nothing is cut before that, because `validate::baseline::Comparison` compares a run with a saved one between the validator and the printer.
- `EMCValidator` measures one `emc::model::Model`, built from the `BoardGeometry` and from the `BoardFacts` of `BoardSource::facts`: the stackup, and the zones with no copper in the file. A check takes a dielectric height from `Model::dielectric_mm`, which reads the setting, then the stackup, then guesses from the number of layers. `emc/nets.rs` judges net names and `emc/classify.rs` judges parts, so that all checks agree on what a rail, a clock, or a connector is.
- ERC and DRC read every list of the KiCad report (`sheets[].violations`; `violations`, `unconnected_items`, `schematic_parity`) and refuse a report with none of them.

## Scripts

`crates/cli/src/script/` is a third front end beside the CLI and MCP. It runs Rhai scripts (`pcbcraft script run`, MCP `script_run`), and its functions call the same registry.

- `api.rs` holds the allowlist `EXPOSED`: every name a script can use, with its kind, summary, members, and documentation page. Each page in `docs/user-guide/scripting-api/` is embedded with `include_str!`, so a missing page does not compile. `script api` and MCP `script_api` serve those pages. Every registration goes through `Registrar`, which refuses names that are not on the list. Tests check, in both directions, that the engine exposes exactly the list, that every entry and member is documented, and that every documented example compiles.
- `script::run` runs each script on a thread of its own with a 256 MiB stack, because Rhai recurses on the native stack and an MCP blocking thread has 2 MiB. A run may make 512 MiB of files and output (`Session::charge`), and its file functions and imports stay inside the project (`Session::path`, `ProjectModules`).
- `engine.rs` builds a fresh `Engine::new_raw()` for each run, with the Rhai packages the list names (no time, no bit fields), resource limits, a deadline checked in `on_progress`, and `eval` turned off. The engine does not use Rhai's `sync` feature: a run lives on one thread, which over MCP is a `spawn_blocking` thread.
- `tools.rs` registers one function per registry tool (except `script_run`) from one loop. A call converts the map to JSON, refuses `cwd`, defaults `format` to `json` or `yaml` from the tool's schema, runs `Tool.run`, and throws a `ToolError` map when the code is not 0.
- `board.rs` holds the `Board` and `Shape` types. A `Board` wraps `commands::geometry::Loaded`: the shared parsed board, its rules, and the state of its files when it was opened. Geometry commands open a `Loaded` and call functions that take one (`check`, `find_free`, `is_occupied`, `distance`, `rules_json`, `dump`), and `Board` methods call the same functions with the same argument structs, so a method and its tool cannot differ. A new question about the board goes into such a function, or into `application::geometry` when it needs no argument struct. Methods first write script values (points, windows, single names) the way the structs read them. A `Shape` is an index into the shared board, and `convert::to_json` turns one into its map when it leaves the script.
- `draft.rs` holds the `Draft` type over `application::geometry::Draft`. Rhai copies it on assignment, which is how a script makes variants. `Draft.as_board` returns a `Board` whose `Loaded` has the draft's model; it refuses what KiCad would answer from the file. A change that is refused inside an attempt ends the script function with an `ErrorTerminated` that carries the `Stop`, because `try` in a script cannot catch that one.
- `convert.rs` is the only conversion between Rust and Rhai values. Products become Rhai values: `Data` becomes maps, `File` becomes an `Artifact` or, for a PNG, an `Image`. An `Artifact` or `Image` passed as a tool argument is written to the run's scratch directory and replaced by its path.
- `values.rs` holds the `Artifact` and `Image` types. `helpers.rs` holds `cwd`, `emit`, file, CSV, outline, and value functions.
- `scripts:` in `pcbcraft.yaml` names project scripts (`application::config::NamedScript`). `script run --name` and MCP `script_run` with `name` run one, and `script list` / `script_list` lists them. `commands::load_config` is the one reader of `pcbcraft.yaml` in the CLI.
- A run returns `Product::Many`: the printed text, then what it emitted. An emitted file has `Target::Inline`. `Outcome::deliver(Frontend)` writes it under its name on the CLI. On MCP it becomes an image or text content block (`CommandOutput.images`), shrunk to 2048 px and capped at 8 MiB in total.

## Drawing on pictures

- `domain::overlay` holds the marks: `Mark`, `MarkShape`, `Style`, `Length` (millimetres or pixels), and `Rgba`, with `MARK_KINDS` and `STYLE_KEYS`. These two lists drive the parser, the `Image` methods, and the documentation test.
- `application::overlay::mark_from_json` reads a mark from the map a script writes, reusing `point_from_json` and `outline_from_json`, the inverse of the dump JSON.
- `application::geometry::Guides` turns `labels`, `grid`, and `highlight` into marks, so `geometry dump` and `export 2d` draw them alike.
- `render::paint_marks` paints marks through the picture's `PixelFrame`. Without a frame, positions are pixels. Text comes from an embedded DejaVu Sans subset (`render/assets`) through `ttf-parser`. `render::shrink_png` resizes a picture.
- `export 2d` and `geometry dump --format png` take `mark` (`commands/marks.rs`): marks parsed by the same `mark_from_json` and painted by the same `paint_marks` as script images.
- `render::overlay_png` lays one board picture over another, aligned by their frames (`Image.overlay`).
- A script `Image` keeps its base PNG and its marks apart, and paints them only when it is saved, emitted, or passed on. `scale` therefore shrinks the base and the frame, and pixel-sized marks keep their size.

## Data and caches

- pcbcraft writes KiCad project files only through commands whose purpose is to change them: `board setup` and `board net-classes`. `board setup` checks the edited texts with `kicad-cli` on a scratch copy first, then replaces each file by writing beside it and renaming. Both note when KiCad has the project open (its `~name.lck` files), whose next save would undo the change. Schematic and board files are otherwise never written.
- Project-local caches live under `.pcbcraft/` next to the project. They are keyed by a SHA-256 of their inputs:
  - the geometry cache: `geometry/{name}.bin` and `{name}-hash`
  - the net graph cache
  - `components.sqlite3`
  - downloaded EasyEDA libraries
- A per-process `Memo` in `kicad` keeps parsed boards, board facts, clearance rules, track layouts, and board items for repeated calls within one process. A changed board is built once, under a per-key lock, however many calls ask at the same time. A cache write that fails (read-only checkout, full disk) is ignored: the cache only saves time.
- `KiCad::unconnected` answers from the last DRC of the process while the board, `.kicad_pro`, and `.kicad_dru` are unchanged. Only missing connections are kept. Every other DRC and ERC finding, and every render, can depend on symbol, footprint, or 3D model libraries, whose changes pcbcraft does not see, so those always run `kicad-cli`.
- `kicad-cli` output and the files written beside a cache before a rename carry a per-call counter (`kicad::scratch`). Parallel MCP calls never share files, and scratch directories are removed afterwards.
- The net graph cache stores each net's pins; the star of connections is rebuilt from them. `net dump` replaces the star of the asked net with the joins traced on the board: a track end or via joins a pad when its copper touches the pad's outline (`PadAt.outlines`), track ends on a via ring or on another track join them, and a straight track joins the pads it runs over.

## Parts from suppliers

- `domain::easyeda` turns an EasyEDA drawing into a `LibraryFootprint`, and `kicad::footprint_lib` writes it. An EasyEDA canvas and a KiCad footprint have the same axes: x right, y down, angles counter-clockwise. Nothing is flipped on the way. Only the y of a 3D model points up.
- `domain::parts::lcsc_matches` decides whether a catalog part fits a query. `suppliers::lcsc` runs one search per accepted package and reads pages until enough parts fit.
- `suppliers::http::read_body` reads every downloaded file. It unpacks gzip, which EasyEDA and LCSC send for some files whatever the request accepts.

## Skills and docs

- `dist/.skills/` is embedded by `crates/cli/build.rs`, and `pcbcraft skills install` writes it out: grouped in `.cursor/skills/pcbcraft/` for Cursor, flat in `.claude/skills/` for Claude Code, which looks one level deep. Links between skills are relative to a sibling folder, so they work in both. `.claude/skills/pcbcraft/.installed-skills` tells pcbcraft's folders from others of the same name.
- `dist/.skills/pcbcraft/knowledge/` holds the design knowledge, one file for each subject, at most 2,500 words. The table in `pcbcraft/SKILL.md` leads to them. They name no source outside the skill, because it is not shipped. A limit that a check applies stays in the skill of that check; the knowledge file gives the design goal. Tests in `commands/skills.rs` hold the table, the links, and the names of commands and tests to what exists.
- `dist/.skills/pcbcraft/scripts/` holds Rhai scripts for measurements that no validator makes. They use only the script API and are self-contained, because they run from the installed skill folder. The table in `pcbcraft/SKILL.md` lists them, the comment at the top of each names its arguments, and `crates/cli/tests/skill_scripts.rs` runs them on a generated board. A measurement that should fail a build belongs in a validator instead.
- `docs/` is the user guide. `docs/MCP.md` documents the tools. `docs/user-guide/scripting-api/` documents the script allowlist, one page per entry, and is compiled into the binary. `context/plans/` holds design plans, numbered in order.

## Tests

`make test-kicad` compares pcbcraft with the installed `kicad-cli` on `tests/fixtures/crosscheck`: pins and net classes with its netlist, the BOM and positions, `board unrouted`, ERC, `geometry check` with its DRC on 165 places, and a draft with the DRC of its copy. These tests are ignored by default, because CI has no KiCad.

`make test` runs `cargo test --workspace --lib --bins`. The end-to-end tests in `crates/cli/tests/` run the binary against `tests/fixtures/two-resistors` and the MCP server over stdio.
