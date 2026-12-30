# Scripting API

[Scripting](../scripting.md)

A script sees only the names on this page. Each one is on an allowlist in `crates/cli/src/script/api.rs`, and the engine is built from that list alone. `pcbcraft script api NAME` and the MCP tool `script_api` with `object` print the same pages, followed by the exact signatures. A page of the user guide that one of them links to is there as well: `script api kicad`, or the link itself, such as `script api ../kicad.md#saving-a-schematic`. So is the page of each [type of test](../tests.md#types), with all keys of its `spec`: `script api PortImmunity`.

## Tools

- [`tools`](tools.md): every MCP tool except `script_run`, as a function of the same name that takes a map of its arguments.

## The board

- [`board`](Board.md#board): open the project's board once. Start here for anything that asks the board more than one question.
- [`Board`](Board.md): the open board: `parts`, `nets`, `part`, `pad`, `pads`, `shapes`, `texts`, `rules`, `check`, `find_free`, `find_place`, `escape`, `nearest`, `is_occupied`, `distance`, `clearance_3d`, `picture`, `unrouted`, `draft`. Fields on its copper: `inductance`, and with Elmer and openEMS `impedance`, `current`, `heat`, `fields`.
- [`Draft`](Draft.md): proposed tracks, vias, zones, moved parts, texts, and removed tracks that are checked against the board and each other: `track`, `via`, `stitch`, `route`, `autoroute`, `improve`, `fix_corners`, `widen`, `keepout`, `zone`, `text`, `line`, `set_text`, `erase`, `move`, `find_place`, `arrange`, `unroute`, `undo`, `remove`, `items`, `summary`, `picture`, `verify`, `as_board`, `apply`. Whole blocks that stay or go together: `attempt`, `variants`, `reject`, `choose`, `attempts`, `report`.
- [`Shape`](Shape.md): one pad, track, via, or pour from `b.shapes(...)`.

## The schematic

- [`schematic`](Schematic.md#schematic): open the project's schematic once, with all of its sheets.
- [`Schematic`](Schematic.md): the open schematic: `sheets`, `parts`, `nets`, `part`, `pins`, `net`, `symbol`, `find_symbol`, `find_footprint`, `problems`, `picture`, `circuit`, `draft`.
- [`SchematicDraft`](SchematicDraft.md): new sheets, groups, parts, and connections that pcbcraft draws: `sheet`, `group`, `place`, `move`, `set`, `delete`, `connect`, `net`, `power`, `source`, `disconnect`, `no_connect`, `text`, `undo`, `remove`, `items`, `summary`, `report`, `picture`, `verify`, `as_schematic`, `apply`.

## Simulation

- [`circuit`](Circuit.md#circuit): make an empty circuit. `s.circuit(["C1", "L1"])` makes one with parts of the schematic.
- [`Circuit`](Circuit.md): a few parts with a source and a load, for ngspice: `resistor`, `capacitor`, `inductor`, `bead`, `diode`, `mosfet`, `voltage`, `current`, `load`, `set`, `remove`, `without`, `disturb`, `parts`, `nets`, `gaps`, `netlist`, `transient`, `impedance`, `gain`.
- [`Transient`](Transient.md): voltages and currents over time: `time`, `signal`, `at`, `crossings`, `energy`, `points`, `chart`.
- [`chart`](chart.md): draw lines over each other: variants of a circuit, or an impedance over frequency.
- [`impedance`, `inductance`, `current`, `heat`, `fields`](Board.md) of a `Board`: what happens in the copper of the board. See [Fields on the board](../fields.md).
- [`impedance_calculate`](tools.md#impedance_calculate): how wide a line has to be, before there is one. [`stackup_list`](tools.md#stackup_list) and [`stackup_apply`](tools.md#stackup_apply) bring the stackup of a factory into the board. See [Stackups and track widths](../stackups.md).
- [`ghdl_run`](tools.md#ghdl_run): whether chips work together. [`spice_run`](tools.md#spice_run), [`elmer_run`](tools.md#elmer_run), and [`openems_run`](tools.md#openems_run) take an input that you wrote by hand, for what nothing above answers.

## Types

- [`Artifact`](Artifact.md): a file a command made, held in memory: CSV, JSON, PNG, PDF, or zip.
- [`artifact`](Artifact.md#artifact): make an Artifact from a name and text or a Blob.
- [`Image`](Image.md): a PNG of the board, of a sheet, or of a chart, with marks drawn on it at their positions: lines, arrows, outlines, labels, and markers.
- [`read_image`](Image.md#read_image): read a PNG as an Image without a board frame.

## The run

- [`ARGS`](run.md#args): the `key=value` arguments of the run, as a map.
- [`cwd`](run.md#cwd): the project directory the script runs in.
- [`elapsed`](run.md#elapsed), [`time_left`](run.md#time_left): seconds since the run began, and until its time limit.
- [`emit`](run.md#emit): return a value, an Artifact, or an image from the run.
- [`print`](run.md#print) and [`debug`](run.md#debug): write to the run's output.

## Functions

- [`read_text`, `read_blob`, `write_text`](files.md): files relative to the project directory.
- [`parse_csv`, `to_csv`](data.md): CSV text to rows of maps and back.
- [`to_json`](data.md#to_json): an array or a map as JSON text.
- [`bounds`, `centre`](geometry.md): the window and centre of an Outline.
- [`parse_value`](electrical.md): a value such as `4k7`, `100nF`, or `5ms` in SI units.

## Map shapes

These are plain maps and arrays. Rust reads them at the boundary, so their keys are listed.

- [`Point`](Point.md): a board position `[x, y]` in millimetres, or one on a sheet in steps.
- [`Outline`](Outline.md): a shape's area as `geometry_dump` prints it.
- [`Mark`](Mark.md): one drawn mark as a map with a `kind`.
- [`Style`](Style.md): how a mark is drawn: `color`, `width`, `fill`, `opacity`, `dash`, `text_size`.
- [`Length`](Length.md): `0.2` or `"0.2mm"` is millimetres, `"3px"` is pixels. On a picture of a sheet, `2` is two steps.
- [`Color`](Color.md): `#rrggbb`, `#rrggbbaa`, or a name.
- [`ToolError`](ToolError.md): the map a failed tool or method throws: `tool`, `code`, `message`, and the report in `output`.

## Language

- [`rhai`](language.md): the Rhai language, the library packages that are turned on, the limits, and what is turned off.
