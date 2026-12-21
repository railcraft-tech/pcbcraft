# Scripting

`pcbcraft script run` and the MCP tool `script_run` run a [Rhai](https://github.com/rhaiscript/rhai) script in a project directory. Every command the CLI and MCP offer can be called from a script under its MCP tool name, with the same arguments as a map. Commands that write a file return that file's contents in memory, so a script can inspect it, pass it to another command, draw on it, save it, or return it. One example is an AI agent that exports the board render, draws the route for one net on it, and gets the picture back in the same MCP call.

There is one command registry. The CLI, MCP, and scripts all call it. No command has code written only for scripts.

## Status

All six phases were implemented on 2026-12-17. Where the implementation differs from the text below, the implementation wins, for these reasons:

- **JSON helpers.** Rhai's `CorePackage` already has `parse_json`, and `BasicMapPackage` has `map.to_json()`. Scripts use those, and `data.md` lists only `parse_csv` and `to_csv`.
- **Mark parsing.** The overlay types in `domain::overlay` do not derive `Deserialize`. `application::overlay::mark_from_json` reads marks next to `outline_from_json` and reuses it. The documentation test reads `STYLE_KEYS`, `MARK_KINDS`, and `COLOR_NAMES` from the domain, not a serde probe.
- **`Image` methods.** The drawing methods change the image in place and return `()`. Chaining on a returned copy would silently drop marks. `scale` shrinks the base picture and the frame and keeps the marks, which are painted at the final size, so pixel lengths keep their size. An emitted image is capped at 2048 px the same way.
- **The KiCad camera.** Measurements on KiCad 10 found that `--pivot` Y points up (the old `export 2d --symbol` framing was mirrored in Y) and that zoom 1 makes the board span 0.96 of the requested height. KiCad also writes an image a few percent smaller than requested. `render_frame` and `RenderFrame::pixels` hold these constants, and the whole-board render has a 4 % margin. The `#[ignore]` calibration test checks the front, the back, 1024 px, and `--symbol`, within 3 px.
- **Font.** DejaVu Sans, cut to Latin, Latin Extended-A, punctuation, and arrows (33 KB), with its licence in `crates/render/assets/`.
- **Index test.** `README.md` must name and link every entry. It does not have to repeat the summary.
- **Delivery.** `Outcome::deliver(Frontend)` takes the front end only for `Target::Inline`. `Product::File` boxes its artifact, so `Outcome` stays small for clippy's `result_large_err`.
- **Phase 6, named scripts.** The MCP server lists its tools before any call, so before it knows a `cwd`. Project scripts therefore cannot be tools of their own. `scripts:` in `pcbcraft.yaml` names them, `script_run` runs one with `name`, and `script_list` lists them.
- **Phase 6, `annotations`.** The argument is `mark`: a list, like `layer` and `pattern`. On the CLI it is a repeatable `--mark JSON`. `output: "inline"` works for every file command, not only images; `./inline` names a file called inline.
- **Examples.** A first line `// needs: kicad-cli`, `// needs: schematic`, or `// needs: network` marks what an example needs. Examples without one run on the fixture board. `kicad-cli` examples run in an `#[ignore]` test. Every example compiles.

## Goals

- Every MCP tool is a script function with the same name, the same argument map without `cwd`, and the same defaults. Adding a tool to the registry makes it available in scripts and in `script api`, with no other change.
- A command that produces a file returns it as a value. In a script, nothing is written unless the script passes `output` or calls `.save()`. The CLI and MCP keep writing files exactly as they do now.
- An image produced by a command knows how board millimetres map to its pixels. A script draws lines, arrows, outlines, and labels in board coordinates, and the shapes from `geometry_dump` can be drawn without conversion.
- MCP returns the images a script emits as image content blocks, so the agent sees them inline.
- Scripts see only what one allowlist in Rust names: the tool functions, two types, a fixed set of helpers, the map shapes Rust reads, and the Rhai packages chosen in that list. The engine is built from that list and nothing else (see "Allowlist" in phase 3).
- Every allowlist entry has a page in `docs/user-guide/scripting-api/`. The binary embeds those pages, and `script_api` returns them to agents. A missing page is a compile error, and an undocumented member fails a test.
- A script cannot do anything that a sequence of MCP calls could not already do. It has resource limits, so a runaway script cannot hang the server.

## Non-goals

- Script-defined MCP tools, and saved scripts registered in `pcbcraft.yaml`. These are listed under follow-ups.
- Incremental streams. `kicad-cli` produces whole files, so an in-memory artifact is the unit of data. "Stream" in this plan means the data passes from one command to the next without a file path chosen by the user.
- Editing KiCad files from scripts beyond what existing commands already do.
- Changes to the CLI flags or MCP schemas of existing tools. Phase 6 is optional and is the only exception.

## Decisions

| Question | Decision | Why |
|---|---|---|
| Function names | Flat MCP tool names: `export_2d(#{...})`, `geometry_dump(#{...})` | Agents already know these names from the MCP tool list. Splitting names into Rhai modules (`board::net_classes::add`) would be a second naming scheme with ambiguous split points. |
| Arguments | One map. Its keys are the MCP properties without `cwd` | The JSON value goes through the same `serde` structs and the same `deny_unknown_fields`. An empty call `tests_list()` means `#{}`. |
| Where the engine lives | `crates/cli/src/script/` | The engine needs the tool registry, and the registry is in the composition root next to `commands/mcp.rs`. Scripts are a third front end beside the CLI and MCP. A separate crate would need a port only to reach the registry. |
| Pure parts | The overlay model and the pixel frame go in `domain`. Rasterising goes in `render` | Follows CLAUDE.md: put code in the innermost crate that can hold it. |
| Data instead of files | Commands return a product and stop writing it. One `deliver` function decides between file, stdout, MCP block, or script value | This replaces `write_out` in `export.rs` and `write_bytes` in `geometry.rs`. "Wrote X" is printed in one place. |
| Drawing | Lazy. An `Image` keeps the base PNG, its frame, and a list of marks. It is painted when saved, emitted, or passed to a command | Drawing calls stay cheap, and painting runs once per output. |
| Engine lifetime | A new `Engine` for each run, without Rhai's `sync` feature | MCP calls run in `spawn_blocking`, and the engine is created and dropped inside that closure. No state crosses runs. |
| What a script can see | An explicit allowlist, `EXPOSED` in `script/api.rs`. `Engine::new_raw()` plus only the Rhai packages that list names | `Engine::new()` would load everything Rhai offers. With a raw engine and one list, a script sees exactly that list, and the documentation is checked against the same list. |
| Documentation | Hand-written pages in `docs/user-guide/scripting-api/`, embedded with `include_str!` | One text serves people (`docs/`) and agents (`script_api`). Rust keeps only a one-line summary for each entry. |

## Layering

```mermaid
flowchart TD
  script[cli::script — Rhai engine, values, helpers]
  registry[cli::commands — tool registry, Outcome, deliver]
  mcp[cli::commands::mcp]
  main[cli main — clap]
  app[application — use cases, dump JSON both ways]
  render[render — geometry_png, overlay painter, text]
  domain[domain — PixelFrame, overlay marks, colours]
  main --> registry
  mcp --> registry
  script --> registry
  script --> render
  registry --> app
  registry --> render
  render --> domain
  app --> domain
```

## ARCHITECTURE.md

Each phase updates `ARCHITECTURE.md` in the same change. Phase 1 covers `Outcome`, `deliver`, and the registry. Phase 2 covers `PixelFrame`. Phase 3 covers the script front end, the allowlist, and `convert.rs`. Phase 4 covers the overlay model and the painter. Phase 5 covers the API documentation and how it is embedded.

## Phase 1 — one result type and one delivery path

This phase changes no behaviour, and the existing tests are its check. It is needed for everything after it.

### `Outcome`

`commands/output.rs` gains the product a command makes. `CommandOutput` stays as the delivered form for the CLI and MCP.

```rust
pub struct Outcome {
    pub product: Product,
    /// What goes to stderr today: progress, the CPL report, "Not writing (dry-run)".
    pub notes: String,
    /// 0 ok, 1 failure (for example failed tests), 2 schema or setup error.
    pub code: i32,
}

pub enum Product {
    Nothing,
    /// A report for a person.
    Text(String),
    /// Machine-readable data. `format` is how the CLI prints it.
    Data { value: serde_json::Value, format: DataFormat }, // Json | Yaml
    /// A file the command made but did not write.
    File { artifact: Artifact, target: Target },
    /// What a script emitted, in order. Only `script_run` returns this.
    Many(Vec<Product>),
}

pub struct Artifact {
    /// Default file name, for example `board-bom.csv`. When the artifact becomes
    /// a command input, the extension is kept, because `export_cpl` relies on `.csv`.
    pub name: String,
    pub media: MediaType, // Csv, Json, Png, Pdf, Zip, Text
    pub bytes: Arc<[u8]>,
    /// Board millimetres to pixels. Set for PNGs made from board geometry.
    pub frame: Option<PixelFrame>,
}

pub enum Target {
    /// The command's default path, `<stem>-bom.csv`.
    Default(PathBuf),
    /// `output` was given.
    Given(PathBuf),
    /// `output` was `-`.
    Stdout,
    /// Emitted by a script and not tied to a path.
    Inline,
}
```

One helper, `target(cwd, args.output.as_deref(), default_name) -> Target`, replaces the `place(cwd, &args.output.clone().unwrap_or_else(...))` code repeated in each export.

### `deliver`

`deliver(outcome, Frontend) -> CommandOutput` is the only code that writes a product.

| Product | CLI | MCP | Script (see phase 3) |
|---|---|---|---|
| `Text` | stdout | text block | `String` |
| `Data` | pretty JSON or YAML on stdout. This is the one copy of `format!("{}\n", to_string_pretty(..))` | text block | Rhai map or array |
| `File` + `Default`/`Given` | write the file, note `Wrote X` | the same | `Artifact` or `Image`; `Given` also writes the file |
| `File` + `Stdout` | bytes on stdout. PNG is still refused | text block | `Artifact` |
| `File` + `Inline` | write `./name` or `output_dir/name` | PNG becomes an image block; UTF-8 text becomes a text block; other binary files get a note asking the script to `.save()` them | not used |
| `Many` | each item in order | each item in order | not used |

`CommandOutput` gains `images: Vec<Artifact>`, which only the MCP front end fills. `mcp.rs` turns those into rmcp image content blocks, base64-encoded with `image/png`.

### Commands

- Every `commands::*` function returns `Outcome` instead of `CommandOutput`. `CommandOutput::from_result` becomes `Outcome::from_result`. `emit()` in `main.rs` calls `deliver(.., Frontend::Cli)`, so the call sites in `main.rs` stay the same.
- Exports stop writing their own output:
  - `export_bom`, `export_cpl`: the CSV text becomes an artifact. With `dry_run` the product is `Nothing`.
  - `export_pos`: `kicad-cli` writes to `scratch`, and the command reads the bytes back.
  - `export_gerbers`: `kicad::gerbers::zip_bytes(dir) -> Vec<u8>`. `zip_dir` becomes a thin wrapper around it.
  - `export_drawing`: `PdfRenderer` returns `Vec<u8>`, because printpdf can save into a buffer. The `DrawingRenderer` port changes to match.
  - `export_2d`: render to `scratch` and read the PNG. The frame is added in phase 2.
  - `geometry_dump`: JSON becomes `Data`, PNG becomes an artifact. `dump_destination` and `write_bytes` go away.
- Commands that print JSON (`geometry_is_occupied`, `geometry_find_symbol`, `geometry_get_distance_between --format json`, `board_net_classes_list --format json`, `components_show`, `parts_search`) return `Data`. `parts_alternatives --format yaml` returns `Data` with `Yaml`.
- Commands whose purpose is to change the project (`board_setup`, `board_net_classes_add`/`remove`, `tests_init_*`, `components_sync`, `parts_download_*`, `skills_install`, the JUnit file of `tests_run`) still write files themselves and return `Text`.

### Registry

`Tool.call: fn(&Value) -> CommandOutput` becomes `Tool.run: fn(&Value) -> Outcome`. The `tool!` call sites stay the same; only the macro body and `invoke` change. MCP calls `deliver(tool.run(&args), Frontend::Mcp)`.

Done when: `make test` and the fixture board tests pass. For each export, a new test checks that the CLI writes the same bytes as `Artifact.bytes`.

## Phase 2 — pixel frame in the domain

- The private `Frame` and `frame()` in `render/src/geometry_png.rs` move to `domain/src/geometry/frame.rs` as `PixelFrame { origin: Point, px_per_mm: f64, width: u32, height: u32, mirror_x: bool }`, with `fit(window, max_side, max_px_per_mm)`, `to_px(Point) -> (f32, f32)`, and `to_mm(x, y) -> Point`.
- `geometry_png` returns `(Vec<u8>, PixelFrame)`, and the artifact keeps the frame.
- `export_2d` builds its frame from the same square it already aims the camera at. For the whole board it also passes an explicit `--pivot`/`--zoom`, computed by `render_frame(board_window, square_around(board_window, 0))`. Both cases then use one computation and do not depend on KiCad's own zoom-to-fit. `--side back` sets `mirror_x`.
- Calibration test, `#[ignore]` because it needs `kicad-cli`: render the fixture board with a transparent background, and check that the bounding box of opaque pixels matches the board outline put through `PixelFrame::to_px`, within 2 px. If KiCad adds a margin, the correction goes into `render_frame`, which is the only place that computes it.

Done when: `geometry_dump --format png` produces the same bytes as before, and `to_px`/`to_mm` have round-trip tests.

## Phase 3 — the script runtime

### Commands

`script run` and `script api` follow the CLAUDE.md rules: an argument struct with clap `Args` and serde `Deserialize`, a schema in `commands/mod.rs`, and the schema test.

```rust
#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct ScriptRunArgs {
    /// Script file, relative to the project directory. `-` reads standard input.
    pub file: Option<PathBuf>,
    /// Script source given inline. Exactly one of file and source.
    #[arg(long, short = 'e')]
    pub source: Option<String>,
    /// `key=value`, repeatable, available as ARGS.key. A value that parses as JSON
    /// is that JSON value; anything else is a string.
    #[arg(long)]
    pub arg: Vec<String>,
    /// Wall-clock limit in seconds. Defaults to 300.
    #[arg(long)]
    pub timeout: Option<u64>,
    /// Also write emitted files here. Without it the CLI writes them into the
    /// project directory, and MCP returns them only inline.
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
}
```

`arg` works like `param` in `parts_search`: a list of `key=value` strings in both front ends. `script_api` takes `format` (`human` or `json`), and its subset is `SCRIPT_API_FORMATS`.

Exit codes: 0 means success. 1 means a runtime error, a `throw`, a failed tool, or a timeout. 2 means a compile error or bad arguments. Errors include `line:column` and the source line.

### Modules

```text
crates/cli/src/script/
  mod.rs       run(cwd, source, args, limits, frontend) -> Outcome; scratch directory per run, removed at the end
  api.rs       the allowlist EXPOSED, the Registrar, the embedded doc pages, `script api`
  engine.rs    Engine::new_raw(), the allowlisted packages, limits, deadline, print/debug sinks, module resolver, disabled symbols
  convert.rs   into_script(Product) -> Dynamic and from_script(Dynamic) -> Value: the only conversions between Rust and Rhai
  tools.rs     one Rhai function per registry tool; artifact inputs; format default; errors
  values.rs    the Artifact and Image script types and their methods
  helpers.rs   json/csv, read_text/write_text, bounds/centre, artifact(), emit()
crates/cli/src/commands/script.rs   run() and api(): one function per command, as for the others
```

Dependency: `rhai = { version = "1.27", features = ["serde", "metadata"] }`. `sync` is not enabled.

### Allowlist (`api.rs`)

Every name a script can use is an entry in one static list. Every piece of code that registers something does so through that list.

```rust
pub struct Exposed {
    /// The name a script uses.
    pub name: &'static str,
    pub kind: Kind, // Type | Function | Constant | MapShape | Tools | Packages
    /// One line for `script api` and checks against the index page.
    pub summary: &'static str,
    /// The page in docs/user-guide/scripting-api/, embedded with include_str!.
    pub page: Page, // { file: &'static str, text: &'static str }
    /// Methods and properties of a Type; fields or kinds of a MapShape.
    pub members: &'static [&'static str],
}

pub static EXPOSED: &[Exposed] = &[ /* the table below */ ];
```

- **One way in.** `values.rs`, `helpers.rs`, and `tools.rs` never touch `Engine` directly. They get a `Registrar` with `type_::<T>(name)`, `method(type, member, f)`, `function(name, f)`, `constant(name, value)`, and `package(name, p)`. Each call looks the name up in `EXPOSED`, and for a member, in the entry's `members`. An unknown name makes engine construction fail. A unit test builds the engine, so a registration without an entry never gets past `make test`, and release builds have no back door.
- **Tool functions are one entry.** `tools` has kind `Tools`. Its members are computed from `tools()` minus `script_run`, not written out a second time. Adding a tool to the registry adds it to the allowlist.
- **One way out and one way in for values.** `convert.rs` is the only code that turns Rust values into Rhai values (`into_script`) and back (`from_script`, and `from_dynamic::<Style>` and the like for map shapes). A script receives only `()`, bool, INT, FLOAT, string, array, map, `Blob`, and the allowlisted types. A test covers every `Product` variant and checks the type names of the values it produces against that set, so no other Rust type reaches a script.
- **The Rhai standard library is allowlisted by package.** `Engine::new_raw()` starts empty. The `rhai` entry adds `CorePackage`, `BasicMathPackage`, `BasicArrayPackage`, `BasicBlobPackage`, `BasicMapPackage`, and `MoreStringPackage`. It leaves out `BasicTimePackage`, so a script has no clock and its output does not depend on when it runs (the deadline is enforced by the engine), and `BitFieldPackage`. The packages are listed and linked to the Rhai Book rather than documented function by function.

The initial list:

| Name | Kind | Page | Members |
|---|---|---|---|
| `tools` | Tools | `tools.md` | every registry tool except `script_run` |
| `Artifact` | Type | `Artifact.md` | `name`, `media_type`, `size`, `text`, `bytes`, `save`, `rename` |
| `artifact` | Function | `Artifact.md` | |
| `Image` | Type | `Image.md` | the drawing methods, `draw`, `width`, `height`, `frame`, `to_px`, `to_mm`, `scale`, `save`, `artifact` |
| `read_image` | Function | `Image.md` | |
| `ARGS` | Constant | `run.md` | |
| `cwd`, `emit`, `print`, `debug` | Function | `run.md` | `print` and `debug` are Rhai built-ins redirected to the log |
| `read_text`, `read_blob`, `write_text` | Function | `files.md` | |
| `parse_json`, `to_json`, `parse_csv`, `to_csv` | Function | `data.md` | |
| `bounds`, `centre` | Function | `geometry.md` | |
| `parse_value` | Function | `electrical.md` | |
| `Point`, `Length`, `Color`, `Style`, `Mark`, `Outline` | MapShape | one page each | struct fields, or the `kind` values of `Mark` and `Outline` |
| `ToolError` | MapShape | `ToolError.md` | `tool`, `code`, `message`, the map a failed tool throws |
| `rhai` | Packages | `language.md` | the packages above |

A map shape is not a Rust type in the script. It is a plain map, and Rust reads it at the boundary. It is still on the list, because a script has to know which keys Rust accepts.

### Tool functions (`tools.rs`)

All tool functions come from one generic loop over `tools()`, with no per-tool code:

1. Each tool except `script_run` is registered through `Registrar::function` under the `tools` entry, using `FuncRegistration::new(tool.name).with_comments(description)`, with two overloads: `name(map)` and `name()`.
2. Arguments:
   - A `cwd` key in the map is refused, because the run already sets the project directory.
   - Any `Artifact` or `Image` value, including those inside arrays, is written once into the run's scratch directory under its own name, and the value is replaced with the absolute path. An image is painted before it is written. Every command that takes a path therefore also takes data from an earlier command: `export_cpl(#{ input: export_pos(), bom: export_bom() })`.
   - If the tool's schema has a `format` enum and the map has no `format`, the bridge sets the first machine-readable value the tool accepts: `json`, otherwise `yaml`. Scripts get data by default, and passing `format: "human"` still gives the report. The rule reads the schema, so new tools follow it automatically.
   - `convert::from_script` turns the map into a `serde_json::Value`, the bridge adds `cwd`, and `tool.run` runs the command.
3. Result, through `convert::into_script`: `Data` becomes a Rhai map or array. `Text` becomes a string and `Nothing` becomes `()`. A `File` becomes an `Image` when it is a PNG with a frame, and an `Artifact` otherwise. `Given` has already been written to the requested path, as in the CLI.
4. `notes` from the command go to the run's log, prefixed `[tool_name]`.
5. When the code is not 0, the call throws `EvalAltResult::ErrorRuntime` carrying a `ToolError` map, `#{ tool, code, message }`. `try { tests_run() } catch (e) { e.code }` lets a script inspect a failed test run. The rule is the same for every tool.

A test, `every_tool_is_a_script_function`, sits beside `every_tool_schema_matches_its_argument_struct`. For each registry tool it checks that the engine has a function of that name, and that the name is a valid Rhai identifier that does not shadow a built-in.

### Values (`values.rs`)

`Artifact` is registered as a custom type. Its bytes are `Arc<[u8]>`, so cloning in Rhai is cheap.

| Member | Meaning |
|---|---|
| `.name`, `.media_type`, `.size` | metadata |
| `.text()` | UTF-8 contents. Binary data is an error |
| `.bytes()` | Rhai `Blob` |
| `.save(path)` | write relative to the project directory. Returns the absolute path |
| `.rename(name)` | a copy with another default name |

`artifact(name, text_or_blob)` creates one from script data, for example a CSV the script edited and then passes to `export_cpl`.

### Helpers (`helpers.rs`)

The set is small. Each helper fills a gap the tools leave:

- `parse_json(text)`, `to_json(value)`, `parse_csv(text_or_artifact)` (an array of maps keyed by the header row), `to_csv(rows)`.
- `read_text(path)`, `read_blob(path)`, `write_text(path, text)`. Paths go through `place(cwd, ..)`, the same rule as tool arguments.
- `bounds(outline)` and `centre(outline)` take an outline from `geometry_dump`/`geometry_find_symbol` as it is. They are parsed by `application::geometry::outline_from_json`, the inverse of `outline_json`, placed next to it in `dump.rs` and covered by a round-trip test.
- `emit(value)` appends to the run's products. The script's last expression is emitted too, unless it is `()`.
- `print`/`debug` go to the log. The CLI passes a sink that writes stdout immediately. MCP collects the log into the first text block.
- `cwd()` returns the project directory.

### Engine and limits (`engine.rs`)

- `Engine::new_raw()`, then only what the `Registrar` adds from `EXPOSED`.
- `set_max_operations` defaults to 50 M. Recursion depth, expression depth, string, array, and map sizes are capped at values set in one `Limits` struct.
- The deadline is checked in `on_progress`. The default is 300 s, and `timeout` overrides it. A tool call that is already running, such as `kicad-cli`, finishes before the script stops, and the documentation says so.
- `eval` is turned off with `disable_symbol`. `import "x"` resolves `.rhai` files relative to the script file, or relative to the project directory for inline source.
- `ARGS` is a constant in the scope.
- Rhai itself has no filesystem, process, or network access. The only effects are the registered tools and the three file helpers, which an MCP client could already reach. Commands share the adapters' existing caches, such as `Memo` and the geometry `.bin`, so repeated calls in one script are cheap.

Done when: `pcbcraft script run -e 'export_bom().text()'` prints the BOM without writing a file, and the CPL pipeline example below works on the fixture board. `script_run` over MCP returns the log and the data. Every entry registered so far has its page in `docs/user-guide/scripting-api/`, and `the_engine_exposes_exactly_the_allowlist` passes.

## Phase 4 — images and drawing

### Domain: `domain/src/overlay/`

```rust
pub struct Mark { pub shape: MarkShape, pub style: Style }

pub enum MarkShape {
    Line { from: Point, to: Point },
    Polyline { points: Vec<Point> },
    Arrow { from: Point, to: Point },
    Circle { centre: Point, radius: Length },
    Rect { min: Point, max: Point },
    Polygon { points: Vec<Point> },
    /// An outline from the geometry model, drawn exactly, arcs included.
    Outline(Outline),
    Label { at: Point, text: String },
    /// A numbered callout: a filled circle with text inside.
    Marker { at: Point, text: String },
}

pub struct Style {
    pub color: Rgba,         // "#rrggbb", "#rrggbbaa", or a short list of names
    pub width: Length,       // Mm(f64) or Px(f64)
    pub fill: Option<Rgba>,
    pub opacity: f32,
    pub dash: Option<[Length; 2]>,
    pub text_size: Length,
}
```

`Style` and `MarkShape` derive `Deserialize`, so a Rhai map reaches them along the same `from_dynamic` → serde path as tool arguments. They also deserialize from JSON (see phase 6). Defaults are given in pixels (3 px lines, 16 px text), so a mark looks the same at every zoom. A length is `0.2` (mm), `"0.2mm"`, or `"3px"`, parsed by one function next to `parse_millimetres`. Points are `[x, y]`, as in the dump JSON. Coordinates are board millimetres when the image has a frame and pixels when it does not, for example a PNG read with `read_image`.

### Render: `render/src/overlay.rs`, `render/src/text.rs`

- `paint(png, frame, marks) -> Vec<u8>` decodes the PNG with `Pixmap::decode_png`, strokes and fills through the `PixelFrame`, and encodes the result. Outline drawing reuses the arc flattening from `geometry_png`, moved into a shared function.
- Arrows get a head sized in pixels. Labels and markers get a contrasting background box with a halo, so they stay readable on copper.
- Text: glyph outlines from `ttf-parser`, which is already in the lock file through `usvg`, become tiny-skia paths. One font is embedded and subset to Latin-1 and Latin Extended-A so Polish labels work. Its licence file sits beside it. Font choice is a decision for this phase: DejaVu Sans or Noto Sans, checked against GPL-3.0. A public-domain Hershey stroke font is the fallback, at the cost of having no diacritics.
- `scale(png, max_side)` for images that are too large.

### Script type `Image`

`Image` wraps an `Artifact` with a frame and a list of `Mark`s. Methods take `&mut self` and return the image, so calls can be chained.

```text
img.line(a, b, style?)      img.polyline(points, style?)   img.arrow(a, b, style?)
img.circle(c, r, style?)    img.rect(min, max, style?)     img.polygon(points, style?)
img.outline(outline, style?)   img.label(at, text, style?)   img.marker(at, text, style?)
img.draw(#{ kind: "arrow", from: .., to: .., color: .. })   // the general form; the methods above build this map
img.width  img.height  img.frame  img.to_px(p)  img.to_mm(px)
img.scale(max_side)  img.save(path)  img.artifact()
read_image(path)                                            // PNG without a frame: pixel coordinates
```

MCP: an emitted image larger than 2048 px on its long side is scaled down to 2048 px. Emitted images over 8 MiB in total end the run with an error that names `img.scale()`.

Done when: the fixture test draws a marker at the centre of a pad on a `geometry_dump --format png` image, and the marker's pixels lie inside that pad's area. No `kicad-cli` is needed for this test. The MCP test checks that `script_run` returns an `image` content block. `Image.md` and the map shape pages are written.

## Phase 5 — scripting API documentation

The pages in `docs/user-guide/scripting-api/` document every allowlist entry. People read them in the repository, and agents get them from `script_api`. Each page is written together with the code it describes: phase 3 writes the pages for `tools`, `Artifact`, the helpers, `ToolError`, and `rhai`, and phase 4 writes `Image` and the drawing shapes. This phase adds the index, the tests, and the agent entry points.

```text
docs/user-guide/scripting-api/
  README.md      index: one line per entry with its summary, linking to its page
  language.md    rhai: the packages turned on, limits, eval turned off, import rules, error positions
  run.md         ARGS, cwd, emit, print, debug
  tools.md       one `## name` section per tool function
  Artifact.md    type Artifact and artifact()
  Image.md       type Image and read_image()
  files.md       read_text, read_blob, write_text
  data.md        parse_json, to_json, parse_csv, to_csv
  geometry.md    bounds, centre
  electrical.md  parse_value
  Point.md  Length.md  Color.md  Style.md  Mark.md  Outline.md  ToolError.md
```

- Pages follow `docs/user-guide/tests/`: a title with the entry name, a link back to `README.md`, prose, then an example. A type page has a `### .member` heading for each member. A map shape page has a table row for each field or `kind`. A page shared by several functions has a `## name` heading for each one.
- `tools.md` does not repeat the command documentation. Each section gives the return value in a script (data, `Artifact` with its media type, or `Image`), the format default when the tool has `format`, and a link to the user-guide page of the command (`exporting.md`, `geometry.md`, and so on). The argument list comes from the schema through `script api tools`.
- `pcbcraft script api` prints `README.md`. `pcbcraft script api Image` prints that entry's page, followed by the exact signatures Rhai reports for its members (`Engine::gen_fn_signatures`), so the prose and the parameter types arrive together. For `tools` it adds each tool's properties from its schema. `--format json` returns the allowlist: names, kinds, summaries, members, and signatures. `ScriptApiArgs { object: Option<String>, format }` serves both front ends. An unknown `object` is an error that lists the valid names.
- The `script_run` description: "Run a Rhai script in cwd. Every other tool of this server is a function with the same name that takes a map of its arguments without cwd, for example export_2d(#{symbol: "J1"}). File exports return an Artifact or Image and write nothing unless output is given. Only the names listed by script_api exist; call script_api with object for one page."
- `docs/user-guide/scripting.md` is the guide, with the examples below and a link to the index. `docs/user-guide/README.md` gets a line for it, and `docs/MCP.md` gets a section. The skills are described in the next section.

Tests in `script/api.rs`:

- `the_engine_exposes_exactly_the_allowlist`: build an engine and collect its functions (`gen_fn_signatures(false)`, with getters normalised from `get$name`), its registered type names, and its scope constants. Compare them in both directions with the names and members in `EXPOSED`.
- `every_entry_is_documented`: each entry's page has the entry's heading, and each member has its `### .member` heading or table row. Struct fields of map shapes (`Style`) and the variant names of `Mark` and `Outline` are read from serde with the `field_names` probe that already checks the tool schemas. That probe moves from the `commands` test module into a shared test helper and gains a `deserialize_enum` case. A new `Style` field without a documentation row fails this test.
- `every_tool_has_a_section`: `tools.md` has `## name` for each registry tool except `script_run`.
- `every_page_is_reachable`: every `.md` file in the directory is `README.md` or the page of some entry, and `README.md` links every page and gives the summary from `EXPOSED`.

### Skills

The skills bundled from `dist/.skills/` are what an agent reads before it decides whether to call a tool or write a script. They are updated in this phase.

- **New skill: `dist/.skills/pcbcraft-scripting/SKILL.md`.** Its description triggers on: script, Rhai, drawing on a board image, a calculation over many parts or nets, a custom search, and a geometric analysis. The body covers:
  - when a script is cheaper than separate tool calls: more than about three dependent calls, a loop over parts or nets, or data that would otherwise go through the agent's context only to be passed back;
  - always calling `script_api` first, and `script_api` with `object` for a type;
  - the rules: tool names and arguments match MCP, file exports come back in memory, a failed tool throws a `ToolError`, and an emitted image comes back inline;
  - one short, tested example for each use below.
- **Example uses.** Each one is a script in `docs/user-guide/scripting.md` and a test on the fixture board.
  1. **Drawing helper pictures for the user.** Export `export_2d` or `geometry_dump --format png`, then mark the pads of a net, number the route order, draw arrows for the suggested track path, circle a DRC location, and label where a part can go. Emit the image so the user sees it in the chat. This is the route-hint example below.
  2. **Calculating electrical parameters efficiently.** Read the BOM and the nets once (`export_bom`, `net_dump`, `components_show`) and compute in the script: divider ratios and output voltages, RC time constants, power in series resistors, and the total decoupling capacitance per rail. Values parse through `parse_value("4k7")`, a new allowlist entry backed by `domain::parts::units::parse_quantity`, so the script uses the same SI rules as the validators. The answer is a small map, not the whole BOM in the agent's context. Where a validator already exists (`Divider`, `TimeConstant`, `ResistorPower`), the script calls `tests_single_run` instead of repeating the rule.
  3. **A custom algorithm for finding alternatives.** Loop over the BOM rows that have no stock or no LCSC number. For each one, build `parts_search` attributes from the row's value and footprint, widen the search step by step (tolerance, voltage rating, package family), score the hits with the script's own weights (basic part, stock, price, matching parameters), and return the best three per designator. This complements `parts_alternatives`, whose rules come from a YAML file.
  4. **Complex simulations and geometric operations.** Combine `geometry_dump`, `geometry_find_symbol`, `geometry_is_occupied`, and `geometry_get_distance_between` in loops. Examples: scan a grid over a window to find the largest free area for a new part, check every decoupling capacitor's distance to its IC power pin, sweep a footprint along an edge to find positions that clear the courtyards, or estimate the copper area of a net from its outlines with `bounds`. Draw the result on the image so the reasoning can be checked.
- **Existing skills get pointers, not copies.** `pcbcraft/SKILL.md` and `reference.md` get a "Scripts" section with the MCP and CLI entry points and a link to the new skill. `lcsc/SKILL.md` points to use 3. `emc/SKILL.md` and `pcb-automated-tests/SKILL.md` point to uses 2 and 4.
- The test in `commands/skills.rs` that lists the bundled files gains `pcbcraft-scripting/SKILL.md`. A new test runs each example script from the skill on the fixture board, using the same code as the documentation tests, so a skill example cannot go stale. Examples that need the network (use 3) or `kicad-cli` (`export_2d`) are `#[ignore]`.

`parse_value` joins the allowlist with the page `electrical.md`.

## Phase 6 — optional follow-ups

- `annotations: [Mark]` on `export_2d` and `geometry_dump --format png`, so an agent can draw without a script. The domain types already deserialize from JSON. The schema test covers the new property.
- `output: "inline"` for image tools over MCP, returning the image directly.
- `net` filter on `geometry_dump`, and `format: json` on `net_dump`.
- `img.overlay(other, opacity)`: lay a `geometry_dump` PNG over a KiCad render, aligned by their frames.
- Named scripts in `pcbcraft.yaml` (`scripts: { route-hint: scripts/route-hint.rhai }`), shown as MCP tools.

## Examples

Draw a suggested route for one net:

```rhai
// pcbcraft script run route-hint.rhai --arg net=VBUS
let net = ARGS.net;
let img = export_2d(#{ width: 1600 });
let copper = geometry_dump(#{ layer: ["F.Cu"] });
let pads = copper.layers["F.Cu"].filter(|s| s.source == "pad" && s.net == net);
if pads.len() < 2 { throw `net ${net} has fewer than two front pads`; }

for (pad, i) in pads {
    img.outline(pad.occupied, #{ color: "#ffea00", width: "3px" });
    img.marker(centre(pad.occupied), `${i + 1}`);
    if i > 0 {
        img.arrow(centre(pads[i - 1].occupied), centre(pad.occupied), #{ color: "#00e5ff", width: "4px" });
    }
}
img.label(img.to_mm([16, 16]), `Route ${net}: follow 1 → ${pads.len()}`, #{ text_size: "20px" });
img   // emitted: MCP returns it as an image
```

Export data and chain it from one command to the next, writing only the result:

```rhai
let bom = export_bom();                                // Artifact, nothing written
let missing = parse_csv(bom).filter(|r| r["LCSC Part #"] == "");
let cpl = export_cpl(#{ input: export_pos(), bom: bom });
cpl.save("fab/board-cpl.csv");
#{ missing: missing.map(|r| r.Designator) }
```

## Tests

- Phase 1: the existing tests unchanged. For each export, the bytes the CLI writes equal `Artifact.bytes`. `deliver` has one test per row of the table.
- Phase 2: `PixelFrame` round trip. `geometry_dump --format png` produces the same bytes as before the move. The `#[ignore]` calibration test for `export_2d` checks front and back.
- Phase 3: `every_tool_is_a_script_function`. `the_engine_exposes_exactly_the_allowlist`. Registering a name that is not in `EXPOSED` fails engine construction. `into_script` produces only allowlisted type names for every `Product` variant. Map → JSON → map round trip. Artifact inputs are materialised with their extension kept. The format default reads the schema. A tool's non-zero code throws a map. `loop {}` stops at the operation limit and at the deadline. `eval` is refused. `cwd` in a tool map is refused. Fixture: the CPL pipeline.
- Phase 4: `Style`/`Length`/`Rgba` parsing. The `MarkShape` round trip through JSON. Pixel checks for a line, a mirrored frame, and a marker inside a pad. MCP `script_run` returns an image block.
- Phase 5: the skill examples run on the fixture board. `every_entry_is_documented`, `every_tool_has_a_section`, `every_page_is_reachable`. `script api` with an unknown object lists the valid names.
