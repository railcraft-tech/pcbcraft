# tools

[Scripting API](README.md)

Every MCP tool except `script_run` is a script function with the same name. It takes one map with the tool's MCP arguments, without `cwd`, which the run sets. `name()` is the same as `name(#{})`. The arguments, their defaults, and their errors are the same as the CLI flags and the MCP tool. A key the tool does not know is an error.

Three rules differ from MCP:

- **Files stay in memory.** A tool that writes a file returns an [`Artifact`](Artifact.md) instead. Passing `output` also writes the file where the CLI would. An artifact passed as an argument becomes a path to it.
- **Data by default.** When a tool has a `format` argument and the call does not set it, a script gets `json`, or `yaml` when the tool has no `json`. Both come back as maps and arrays. Pass `format: "human"` for the printed report.
- **Failures throw.** A tool that ends with a non-zero exit code throws a [`ToolError`](ToolError.md). A failed test run is the exception: it returns its findings, with `ok` set to `false`.

The parsed board, its rules, and its tracks are shared between calls, so asking many small questions is cheap. What costs time is a dump of a whole layer, a picture, and any tool that runs `kicad-cli`; see [what calls cost](../scripting.md#what-calls-cost).

Notes the tool writes to stderr go to the run's log. The KiCad files the tools read are named there once, with the age of their last save. `pcbcraft script api tools` and `script_api` with `object: "tools"` list every tool's arguments from its schema, and `object: "export_2d"` lists one tool's arguments.

```rhai
let report = geometry_get_distance_between(#{ symbol1: "R1", symbol2: "R2" });
print(report.edgeToEdgeMm);
let picture = geometry_dump(#{ format: "png", window: "0-20x0-20" });
picture
```

## board_summary

Returns data: the board `outline`, `copperLayers`, every footprint under `footprints` (`ref`, `value`, `footprint`, `side`, `at`, `rotation`, `courtyard`, `pads`), every net under `nets` (`name`, `pads`, `copper`), and `board`, `savedSecondsAgo`, and `openInKicad`. See [geometry.md](../geometry.md#what-is-on-the-board).

## board_unrouted

Returns data: `unrouted`, the number of missing connections, and `nets`, each with `net` and its `missing` pairs (`from`, `to`, `distanceMm`). It runs a KiCad DRC, which takes seconds. Asking again in the same script is immediate while the board and its rules stay the same. See [geometry.md](../geometry.md#what-is-left-to-route).

## board_rules

Returns data, because scripts default to `format: "json"`: `netClasses`, `matchedBy`, `rules` (each length with `mm`, `from`, and maybe `belowMinimum`), `minimums`, `customRules`, and `custom`, what the custom rules say, for one `net`. See [net-classes.md](../net-classes.md#which-rules-hold-for-a-net).

## kicad_status

Returns data: `ok`, `board`, `open`, `savesTo` (`"KiCad"`, `"file"`, or null), `unsaved`, `differences`, `problem`, `running`, every KiCad whose API listens, and `schematic`, whether a draft of the schematic can be saved: `ok`, `live`, `file`, `problem`, `waiting`, and `copy`. See [kicad.md](../kicad.md#is-the-board-ready).

## kicad_apply

Returns data: `ok`, `applied`, `confirmed`, `saved`, `takenBack`, `kept`, `savesTo`, `problem`, `items` with the ids KiCad has for each change, `violations`, `opens`, and `drc`. `changes` takes the array of `items()` of a [`Draft`](Draft.md). In a script, [`d.apply()`](Draft.md#applyargs) does the same without the detour. See [kicad.md](../kicad.md#moving-a-draft-into-kicad).

## kicad_schematic_apply

Returns data: `ok`, `schematic`, `name`, `confirmed`, `saved`, `takenBack`, `kept`, `problem`, `sheets`, `violations`, `noRoom`, `check`, `copy`, and `note`. `changes` takes the array of `items()` of a [`SchematicDraft`](SchematicDraft.md). In a script, [`d.apply()`](SchematicDraft.md#applyargs) does the same without the detour. See [kicad.md](../kicad.md#saving-a-schematic).

## kicad_update_pcb

Returns data: `ok`, `upToDate`, `summary`, `add`, `change`, `fields`, `variants`, `extra`, `nets`, `oldNets`, `leftOnPads`, `padSettings`, `notes`, `problems`, `saved`, `takenBack`, `kept`, `backup`, `parity`, and `drc`. Without `apply: true` it only says what the board needs to follow the schematic. `refresh: ["J6"]` takes a footprint from the library anew, and with `reset_pads: true` also without what was set on its pads on the board, `footprint: ["H3=Library:Name"]` gives another one to a part that is only on the board, and `delete_copper: true` takes away the copper of nets that no pad has any more. `on_errors` decides about an update with new errors in the DRC, as in `kicad_apply`. See [kicad.md](../kicad.md#update-the-board-from-the-schematic).

## kicad_resolve

Returns data: `ok`, `name`, `saved`, `takenBack`, and `problem`. `edits: true` with `save` saves the board as it is in KiCad, with what a person edited there, and lists that under `edits`. With `document: "schematic"` it is about the change of the schematic, and `note` says what to do in KiCad. See [kicad.md](../kicad.md#a-change-that-was-kept).

## project_new

Returns data: `project`, `schematic`, and `board`, the three files of the new project. It writes nothing when one of them is there already. In a folder with one project, `schematic()` and `board()` open it in the same script. See [kicad.md](../kicad.md#a-new-project).

## board_setup

Returns text: the rules written, or with `profile: "show"` the current rules. See [board-setup.md](../board-setup.md).

## board_net_classes_list

Returns data: `classes`, `references`, and `overlaps`, the nets with more than one class, because scripts default to `format: "json"`. See [net-classes.md](../net-classes.md).

## board_net_classes_add

Returns text: what was added or changed, and how many nets each pattern catches, with warnings. It writes `.kicad_pro`. See [net-classes.md](../net-classes.md).

## board_net_classes_remove

Returns text: what was removed. It writes `.kicad_pro`. See [net-classes.md](../net-classes.md).

## stackup_list

Returns data: `provider`, `layers`, `thicknessMm`, `outerOz`, `innerOz`, `asked`, and `stackups`, each with `name`, `default`, `extraFee`, `thicknessMm`, and `sheets`. It asks the factory over the network when it has no answer of the last 7 days. See [stackups.md](../stackups.md#stackup-list).

## stackup_apply

Returns data: `stackup`, `board`, `changed`, `layers`, `layersBefore`, `backup`, `thicknessMm`, `thicknessBeforeMm`, `filledVias`, `extraFee`, and `order`. It writes the board file, so a `Board` that was opened before still has the old stackup. See [stackups.md](../stackups.md#stackup-apply).

## impedance_calculate

Returns data: `stackups`, each with `widthMm`, `ohms`, `planes`, and `netClass`, or with an `error`, and `leftOut`. Every call counts against the time limit of the script. See [stackups.md](../stackups.md#impedance).

```rhai
// needs: elmer
let ask = #{ provider: "elmer", ohms: 90, pair: true };
[0.15, 0.2].map(|gap| {
    let own = impedance_calculate(ask + #{ gap: gap }).stackups[0];
    #{ gap: gap, width: own.widthMm, ohms: own.ohms }
})
```

## panel_make

Returns data: `ok`, `written`, `sizeMm`, `copies`, `tabs` or `vCuts`, `marks`, `fabricator`, `drc`, `files`, `next`, and where there is something to say `notes`, `leftOut`, and `why`. New errors of the DRC do not throw: `ok` is `false`. A board that cannot be cut or held that way throws a `ToolError`. `tab_sides` is a list like `["left", "top-bottom"]`, and `tab_at` one like `["left=104.5"]`; a single value may stand without the brackets. With `outside: "right"` half of the boards are turned, and have `turn: 180` in `copies`. With several projects in `input` there is `boards` with the `name`, the `board`, and the `tabs` of each, and every one of `copies` names its `board`; `rows: [1, "relay:3"]` is then for one of them. `input: "order"` makes the panel `order` of `pcbcraft.yaml`. See [panels.md](../panels.md).

```rhai
// needs: kicad-cli
let made = panel_make(#{ rows: 2, columns: 2, dry_run: true });
print(`${made.sizeMm.width} x ${made.sizeMm.height} mm, ${made.drc.errors} new errors`);
```

## export_bom

Returns an `Artifact` (CSV): the JLCPCB bill of materials. `use_fallback: ["SW1", "SW2=C318884"]` orders spare parts. See [exporting.md](../exporting.md).

## export_pos

Returns an `Artifact` (CSV): the raw KiCad position file. See [exporting.md](../exporting.md).

## export_cpl

Returns an `Artifact` (CSV): the five JLCPCB columns. The correction report goes to the log. With `dry_run: true` it returns `()`. `input` and `bom` take artifacts from `export_pos` and `export_bom`. `use_fallback` is the list that `export_bom` got. See [exporting.md](../exporting.md).

## export_gerbers

Returns an `Artifact` (zip) of the Gerbers and drill files. See [exporting.md](../exporting.md).

## export_drawing

Returns an `Artifact` (PDF): the A4 drawing. See [exporting.md](../exporting.md).

## export_2d

Returns an [`Image`](Image.md) of the orthographic 3D view, framed in board millimetres. It needs `kicad-cli`. See [geometry.md](../geometry.md#png-export).

## export_evidence

Runs the tests and returns an `Artifact` (JSON): what came out, with the files and the programs it is about. `parse_json(export_evidence().text())` is a map with `run`, `files`, `programs`, `asked`, and `documents`. `format: "human"` gives the page. Nothing is written without `output`. A failed test does not throw. See [evidence.md](../evidence.md).

## export_report

Returns an `Artifact` (PDF): the Markdown files in `files` as one report. `title` is optional. Nothing is written without `output`. A picture that is missing throws a `ToolError` that names the file and the line, and letters that the font does not have go to the log. See [report.md](../report.md).

```rhai
write_text("review.md", "# Review\n\nThe supply is fine.\n");
export_report(#{ files: ["review.md"], title: "Board C" }).save("review.pdf");
```

## tests_run

Returns data, because scripts default to `format: "json"`: `ok`, `summary`, `tests`, and `findings`, every one of them with its `test`, `subtest`, `severity`, and `message`, and where known `net`, `ref`, `at`, `value`, `limit`, `unit`, and `repair`. See [The findings as data](../tests.md#the-findings-as-data).

A failed test does not throw: `ok` is `false`. Neither does a [test file that cannot run](../tests.md#a-file-that-cannot-run), as long as others ran: `broken` names it. A setup error throws a `ToolError` with code 2, and so does a run in which no file could run. With `format: "human"` it returns the text report, and a failed test throws a `ToolError` with code 1 whose `output` is that report.

```rhai
let run = tests_single_run(#{ type_name: "EMCValidator", spec: #{ project: "board.kicad_pro" } });
let vias = run.findings.filter(|f| f.subtest == "return-path");
for via in vias { print(`${via.net} at ${via.at}: ${via.message}`); }
run.ok
```

## tests_list

Returns text: the test files, then the types this program can run. See [tests.md](../tests.md).

## tests_init_defaults

Returns `()`: it writes the default test files and notes them. See [tests.md](../tests.md).

## tests_init_type

Returns `()`: it writes one test file and notes it. See [tests.md](../tests.md).

## tests_single_run

Returns the same data as [`tests_run`](#tests_run) for one spec, and throws in the same cases. `spec` is a map. See [tests.md](../tests.md#one-run).

## parts_alternatives

Returns data: `#{ items: [#{ name, matches: [#{ supplier, id, mpn, package }] }] }`, because scripts default to `format: "yaml"`, which is data. See [parts.md](../parts.md).

## parts_search

Returns data: an array of part cards with `supplier`, `part`, `mpn`, `package`, `stock`, `price`, and `parameters`. It needs the network. See [parts.md](../parts.md).

## parts_download_model

Returns text: what was downloaded. It writes the EasyEDA library. See [parts.md](../parts.md).

## parts_download_datasheet

Returns text: where the datasheet was written. See [parts.md](../parts.md).

## components_sync

Returns text: the database path and counts. It writes `.pcbcraft/components.sqlite3`. See [parts.md](../parts.md).

## components_show

Returns data: one catalog card, or an array of cards, each with the moment `fetchedAt` its stock and price are of. See [parts.md](../parts.md#parts-of-the-project).

## footprint_compare

Returns data: `same`, `copy`, `original`, `pads` (what decides whether the part fits, one text for each pad), `looks` (corners, solder mask, paste, and drawings), and `whole` when all pads were mirrored or turned. See [parts.md](../parts.md#compare-a-footprint-with-its-original).

## footprint_export

Returns data: `library`, `folder`, `registered` (the project did not know the library), `footprints`, each with its new name `footprint`, the `parts` that have it, and `written`, and `notes`. It writes into the project. See [parts.md](../parts.md#take-the-footprints-of-a-board-into-a-library).

## net_dump

Returns data: each net named `name` with `trackWidthsMm`, `routed` (`totalMm`, `layersMm`, `vias`), `pins` (`#{ ref, pin, name }`), and `connections` (`#{ from, to }` pins), because scripts default to `format: "json"`. See [nets.md](../nets.md).

## geometry_dump

`net: ["GND"]` keeps only those nets and the board outline. `mark` draws marks on a PNG, but a script draws on the returned [`Image`](Image.md) instead. Returns data: `#{ unit, window, layers }`, where `layers` maps a layer name to its shapes. Each shape has `source`, `ref`, `pad`, `net`, and an [`Outline`](Outline.md) in `occupied` and `clearance`. With `format: "png"` it returns an [`Image`](Image.md) instead, and with `output` set it returns the JSON as an [`Artifact`](Artifact.md) besides writing it. See [geometry.md](../geometry.md#dumping-the-whole-board).

## geometry_is_occupied

Returns data: whether the point is blocked, and how far the free space reaches in each direction. See [geometry.md](../geometry.md#checking-for-free-space-at-given-coordinates).

## geometry_find_symbol

Returns data: where one footprint sits (`at`, `rotation`, `side`, `courtyard`, `window`) and its `pads` table. With `outlines: true`, also its shapes under `layers`, in the same form as `geometry_dump`. See [geometry.md](../geometry.md#finding-a-symbol).

## geometry_check

Returns data: `ok`, `violations`, `connects`, `cutsPours`, `narrowGaps`, the sizes used under `candidate`, and maybe `unreadRules`. See [geometry.md](../geometry.md#may-i-put-this-here).

## geometry_find_free

Returns data: `free`, the places that fit, nearest first, each with `at` and `distanceMm`. For a via maybe also `almost`, the places that nearly fit, with what is `inTheWay`. With `size` also `crosses`, the tracks and vias there, and `coversPrint`, the texts and lines of the silkscreen there. See [geometry.md](../geometry.md#may-i-put-this-here).

## geometry_get_distance_between

Returns data: the gaps, the centre distance, and the neighbours, because scripts default to `format: "json"`. See [geometry.md](../geometry.md#distance-between-two-symbols).

## spice_run

Returns data: `analyses`, each with `analysis`, `over`, and `signals` by name, because scripts default to `format: "json"`. With `format: "png"` it returns an `Image`. `messages` has what ngspice complained about, and `printed` what commands printed. Take [`circuit`](Circuit.md) when it can describe what you need. See [spice.md](../spice.md).

## ghdl_run

Returns data: `ok`, `ended`, `failures`, and `nets`, the nets that float or are unknown. A test that fails is returned with `ok` set to `false`; VHDL that GHDL refuses throws. With `part` and no source it returns `vhdl`, the text that a test is written against, and runs nothing. With `mutate: true` the key `mutate` says which mistakes in the connections the test did not notice. See [ghdl.md](../ghdl.md).

## elmer_run

Returns data: `scalars`, the values that the input saved, by file and name, `files`, and `messages`. It throws when Elmer does not come to its end. Take [`impedance`, `current`, or `heat`](Board.md) of a `Board` when they answer the question. See [fields.md](../fields.md).

## openems_run

Returns data: `cells`, `ended`, which says why the run stopped, and `probes` by name with `peak`, and with `hertz` also a `spectrum` of `magnitude` and `degrees`. It throws when openEMS does not come to its end. Take [`fields`](Board.md) of a `Board` when it answers the question. See [fields.md](../fields.md).

## script_list

Returns data: the scripts named in `pcbcraft.yaml`, each `#{ name, file, description }`, because scripts default to `format: "json"`. See [scripting.md](../scripting.md#named-scripts).

## script_api

Returns data: the allowlist entries, because scripts default to `format: "json"`. Pass `format: "human"` for the page text, also for a page of the user guide, which has no entries. See [README.md](README.md).

## skills_install

Returns `()`: it writes the bundled skills and notes them. See [ai.md](../ai.md).
