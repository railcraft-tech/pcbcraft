# Scripting API

[Scripting](../scripting.md)

A script sees only the names on this page. Each one is on an allowlist in `crates/cli/src/script/api.rs`, and the engine is built from that list alone. `pcbcraft script api NAME` and the MCP tool `script_api` with `object` print the same pages, followed by the exact signatures.

## Tools

- [`tools`](tools.md): every MCP tool except `script_run`, as a function of the same name that takes a map of its arguments.

## The board

- [`board`](Board.md#board): open the project's board once. Start here for anything that asks the board more than one question.
- [`Board`](Board.md): the open board: `parts`, `nets`, `part`, `pad`, `pads`, `shapes`, `rules`, `check`, `find_free`, `is_occupied`, `distance`, `picture`, `unrouted`, `draft`.
- [`Draft`](Draft.md): proposed tracks, vias, and moved parts that are checked against the board and each other: `track`, `via`, `move`, `undo`, `remove`, `items`, `summary`, `picture`, `verify`, `as_board`. Whole blocks that stay or go together: `attempt`, `variants`, `reject`, `choose`, `attempts`, `report`.
- [`Shape`](Shape.md): one pad, track, via, or pour from `b.shapes(...)`.

## Types

- [`Artifact`](Artifact.md): a file a command made, held in memory: CSV, JSON, PNG, PDF, or zip.
- [`artifact`](Artifact.md#artifact): make an Artifact from a name and text or a Blob.
- [`Image`](Image.md): a PNG of the board with marks drawn on it in board millimetres: lines, arrows, outlines, labels, and markers.
- [`read_image`](Image.md#read_image): read a PNG as an Image without a board frame.

## The run

- [`ARGS`](run.md#args): the `key=value` arguments of the run, as a map.
- [`cwd`](run.md#cwd): the project directory the script runs in.
- [`emit`](run.md#emit): return a value, an Artifact, or an image from the run.
- [`print`](run.md#print) and [`debug`](run.md#debug): write to the run's output.

## Functions

- [`read_text`, `read_blob`, `write_text`](files.md): files relative to the project directory.
- [`parse_csv`, `to_csv`](data.md): CSV text to rows of maps and back.
- [`bounds`, `centre`](geometry.md): the window and centre of an Outline.
- [`parse_value`](electrical.md): a component value such as `4k7` or `100nF` in SI units.

## Map shapes

These are plain maps and arrays. Rust reads them at the boundary, so their keys are listed.

- [`Point`](Point.md): a board position `[x, y]` in millimetres.
- [`Outline`](Outline.md): a shape's area as `geometry_dump` prints it.
- [`Mark`](Mark.md): one drawn mark as a map with a `kind`.
- [`Style`](Style.md): how a mark is drawn: `color`, `width`, `fill`, `opacity`, `dash`, `text_size`.
- [`Length`](Length.md): `0.2` or `"0.2mm"` is millimetres, `"3px"` is pixels.
- [`Color`](Color.md): `#rrggbb`, `#rrggbbaa`, or a name.
- [`ToolError`](ToolError.md): the map a failed tool or `Board` method throws: `tool`, `code`, `message`, and the report in `output`.

## Language

- [`rhai`](language.md): the Rhai language, the library packages that are turned on, the limits, and what is turned off.
