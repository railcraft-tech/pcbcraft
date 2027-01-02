# MCP

`pcbcraft mcp` speaks the Model Context Protocol on standard input and output. Each CLI command is a tool with the same arguments. The tool name is the command path with spaces replaced by underscores, for example `export_bom` and `tests_run`. `pcbcraft mcp` itself is not a tool.

Each tool requires `cwd`, an absolute project directory. Relative paths and `pcbcraft.yaml` are resolved from that directory, and the server does not change its own directory between calls. JSON keys use underscores where the flag uses a hyphen (`around_space`, `include_out_of_stock`). An omitted field means the same thing as an omitted flag.

The answer is the first text block. Notes about it are a second block, so an answer in JSON parses as it is. An answer read from a KiCad file ends its notes with the file and the age of its last save, for example `board.kicad_pcb: saved 2026-12-22 14:02:11, 3 min ago`. When the board is open in pcbnew the line adds that edits not saved there are not in the answer.

Replies are sized for a model. JSON comes back compact (the CLI prints it indented). The answer gets first use of the 256 KiB text budget. Notes are shortened to fit the space left, up to 16 KiB. Use `overview` or `limit` for the board, `summary` and `report_json` for test reports, or `window`, `layer` and `net` to narrow geometry. JSON from `geometry_dump` is compact both with and without `output: "inline"`. A cancelled call stops a running script at its next step. A running `kicad-cli` call can continue for at most 10 minutes.

Run an optimised build as the server. `make install` puts one in `~/.local/bin`; a debug build answers several times slower. Restart the MCP client after installing, because a running server keeps the old program. The server shares parsed boards, rules, and tracks between calls until their file changes. `board_unrouted` answers from the last DRC the server ran, also one started by a test, while the board and its `.kicad_pro` and `.kicad_dru` files stay as they were.

A name that matches nothing (a net, a footprint reference, a layer, a test, a test group) is an error that names the closest ones, for example `no net 'gnd'; did you mean 'GND'?`.

`format` takes the same words in every tool that has it: `human` for a printed report, `json`, `yaml`, or `png`. Each tool accepts only some of them, and its schema lists which. `text` is an older name for `human` and is still accepted. A value outside the list is refused before the command runs, the same as an unknown flag value.

Start with `board_summary` and `overview: true` when you need the outline, layers and counts. Use `limit` (1–100) to get a page of both lists. Pass `nextOffset` as `offset` for the next page, and start again if the saved board changes between pages. Without these options, `board_summary` (CLI `pcbcraft board summary`) returns the board outline, the copper layers, every footprint (`ref`, `value`, `footprint`, `side`, anchor `at`, `rotation`, `courtyard`, `pads`), every net (`name`, `pads`, `copper`), and `board`, `savedSecondsAgo`, and `openInKicad`. pcbcraft reads the saved file; when `openInKicad` is true, pcbnew may hold changes that are not in it.

`board_unrouted` is `pcbcraft board unrouted`: the connections KiCad still reports as missing, with both ends. `geometry_check` and `geometry_find_free` answer "may I put this here" and "where does it fit" for a via, a track, or a part before it is on the board. Points are strings, `"X,Y"`. See [Geometry](user-guide/geometry.md#may-i-put-this-here).

`board_rules` is `pcbcraft board rules --net NAME`: the clearance, track width, via, and differential pair sizes of one net, each with the net class it comes from. See [Net classes](user-guide/net-classes.md#which-rules-hold-for-a-net).

`kicad_status` is `pcbcraft kicad status`: whether changes can go into the board, in the running KiCad that has it open or in its file when nobody has, and what to do when not. `kicad_apply` is `pcbcraft kicad apply`: it moves a finished draft, with its new tracks, vias, moved parts, and removed tracks, into the board as one step, compares KiCad's DRC, and saves. The CLI reads the changes from a file, the tool takes them as `changes`, exactly the list that `items()` of a draft returns. `kicad_resolve` is `pcbcraft kicad resolve`, for a change that was kept without saving. See [KiCad](user-guide/kicad.md).

`kicad_schematic_apply` is `pcbcraft kicad schematic-apply`: it lets KiCad check a finished draft of the schematic on a copy, and saves its sheets. It takes `changes` in the same way, from `items()` of a schematic draft. The schematic editor of KiCad 10 has to be closed for it. That of KiCad 11 can stay open and shows the change at once. `kicad_resolve` with `document: "schematic"` ends a change that was kept, and takes back the one that was saved last. See [Saving a schematic](user-guide/kicad.md#saving-a-schematic). Reading and drawing a schematic has no tools of its own: `script_run` with [`schematic()`](user-guide/scripting-api/Schematic.md) does it.

`export_bom`, `export_pos`, `export_cpl`, `export_gerbers`, and `export_2d` take `variant`, the name of a variant of KiCad 10. See [Variants](user-guide/exporting.md#variants).

`export_evidence` is `pcbcraft export evidence`: it runs the tests and writes a page and JSON about what came out, with the files and programs it is about. The notes have the counts. Exit code 0 means that the record is written, also when tests failed. See [A record of what was checked](user-guide/evidence.md).

`export_report` is `pcbcraft export report`: it sets the Markdown files in `files` as one PDF, with a table of contents, their PNG pictures, and links. `title` and `output` are optional. A picture that is missing is an error that names the file and the line. The notes name letters that the font does not have. See [A report as PDF](user-guide/report.md).

`kicad_update_pcb` is `pcbcraft kicad update-pcb`: what the board needs to follow the schematic, and with `apply` the change of its file, when nobody has the board open. New errors in the DRC end it as `on_errors` says, like a draft. `refresh` takes the footprints of the parts it names from the library anew, `reset_pads` without what was set on their pads on the board, and `footprint` gives another one to a part that is only on the board. `delete_extra` deletes parts that the schematic does not have, and `delete_copper` the copper of nets that no pad has any more. See [Update the board from the schematic](user-guide/kicad.md#update-the-board-from-the-schematic).

`project_new` is `pcbcraft project new NAME`: a project with an empty schematic and an empty board. It writes nothing when one of the files is there already. See [A new project](user-guide/kicad.md#a-new-project).

`board_setup` is `pcbcraft board setup PROFILE`. `profile` is `jlcpcb`, `pcbway`, `custom`, or `show`. Any other value is refused. Pass `file` when the profile is `custom`.

`board_net_classes_list`, `board_net_classes_add`, and `board_net_classes_remove` are `pcbcraft board net-classes list|add|remove`. Lengths are strings in millimetres, for example `"0.2"` or `"0.2mm"`. `pattern` is a list of net name patterns that `add` assigns to the class. The answer says how many nets each one catches, and warns about nets it may not be meant for. `list` names the nets that more than one class claims. `add` needs `replace: true` to change an existing class. `remove` needs `force: true` when net patterns or assignments still name the class.

`stackup_list` and `stackup_apply` are `pcbcraft stackup list|apply`, and `impedance_calculate` is `pcbcraft impedance`. `provider` is required: `jlcpcb` asks JLCPCB over the network, `elmer` calculates on this computer, and neither stands in for the other. Only the numbers of a cross-section are sent. `stackup_apply` writes the board file and refuses a board that KiCad has open. `epsilon` takes a number or `"material"`. See [Stackups and track widths](user-guide/stackups.md).

`panel_make` is `pcbcraft panel make`: several copies of the board in one piece, as a KiCad board of its own in the folder `panel`. The board itself is only read. A panel of one board needs `rows` and `columns`. A list of projects in `input` makes a panel of different boards, and the name of a panel under `panels` in `pcbcraft.yaml` makes that one. When KiCad finds an error in the panel that the board does not have, nothing is written and the exit code is 1, with the answer. Pass the project of the panel to `export_gerbers`, `export_bom`, and `export_cpl`. See [Panels](user-guide/panels.md).

`parts_search` is `pcbcraft parts search`. The CLI reads a JSON attribute object from the `params` file, or from stdin when that is `-`. The tool takes that object as `attributes`. `param` is the list of `key=value` entries, the same as repeating `-p`.

`parts_download_model` is `pcbcraft parts download-model`. `lcsc` is the list of LCSC numbers. `library` and `project` are optional paths relative to `cwd`, and `models_only` is `--models-only`.

`parts_download_datasheet` is `pcbcraft parts download-datasheet`. `supplier` is `lcsc`, `part` is the LCSC number, and `output_dir` is the directory for `datasheet.md`. Relative paths are resolved from `cwd`.

`tests_single_run` is `pcbcraft tests single-run TYPE`. The CLI reads the test spec JSON from stdin. The tool takes that object as `spec`. A path in `spec.project` is relative to `cwd`. The command does not write a test file.

`tests_run` is `pcbcraft tests run`. `group` is `--group`. It runs the file names listed under `tests.groups` in `pcbcraft.yaml`, resolved from `cwd`. Omit `group` to run every file. Do not pass `group` and `name` together. `junit_xml` is `--junit-xml`, a path for a JUnit XML report. A relative path is from `cwd`. The console output stays. `supplier` is the availability check. `quick` is the other local checks, not ERC, DRC, or availability.

`geometry_is_occupied` answers with `occupied`, `blockedBy` (every object that blocks the point, with its layer, kind, part, pad, and net), and `free` (how far the free space reaches each way). `nearby: true` adds the shapes inside the square, which are most of the reply. A point outside the board outline is blocked by the edge.

`geometry_find_symbol` returns where one footprint sits (`at`, `rotation`, `side`, `courtyard`, `window`) and a `pads` table with each pad's net, layers, centre, and size. `outlines: true` adds every shape.

`geometry_get_distance_between` is `pcbcraft geometry get-distance-between`. `symbol1` and `symbol2` are footprint references. `neighbours_dist` is `--neighbours-dist`, a length such as `2mm`, and defaults to 2 mm. Neighbours are parts, keepouts, and the board edge, in four groups: same side, opposite side, both sides (through objects), and inner layers. `all_objects: true` adds tracks, vias, pours, and free holes. `format` is `human` or `json` and defaults to `human` for both the flag and the tool, so pass `format: "json"` to get the numbers rather than the printed report.

`script_run` is `pcbcraft script run`. It runs a Rhai script in `cwd`. Pass the script as `source`, as `file` relative to `cwd`, or as `name`, a script named under `scripts` in `pcbcraft.yaml`. `script_list` lists those names. Every other tool is a function in the script with the same name, taking a map of the same arguments without `cwd`. `arg` is a list of `key=value` pairs, available as `ARGS`, and a value that parses as JSON keeps its type. `timeout` is in seconds and defaults to 300. The result is what the script printed, then what it emitted. Emitted maps and arrays are JSON text, and emitted PNGs are `image` content blocks, shrunk to at most 2048 px on the longer side. `output_dir` also writes emitted files into that directory; they are still returned. A compile error is exit code 2. A runtime error, a failed tool, or the time limit is exit code 1, with the line and column. See [Scripting](user-guide/scripting.md).

`spice_run` is `pcbcraft spice run`. It gives a netlist that you wrote to ngspice as it is, passed as `netlist` or as `file` relative to `cwd`. It is the last resort: a [`Circuit`](user-guide/scripting-api/Circuit.md) in `script_run` takes the values from the schematic and says what it leaves out. `signal` is the list of signals to return, `points` adds points of their curves, and `format: "png"` draws them. See [Netlists for ngspice](user-guide/spice.md).

`ghdl_run` is `pcbcraft ghdl run`. It checks with GHDL whether chips work together. `part` is a list such as `["U1=ls245"]`: pcbcraft writes the connections of these parts as VHDL. Without `file` and `vhdl` it returns this text. With them it runs your models of the parts and your test. `ok` is `false` when an assertion failed or the test did not come to its end, and the exit code is then 1, with the answer. `mutate: true` asks whether the test is any good: pcbcraft makes mistakes in the connections, one after the other, and `mutate.unnoticed` lists those that the test did not notice. See [Logic](user-guide/ghdl.md).

`elmer_run` is `pcbcraft elmer run`, and `openems_run` is `pcbcraft openems run`. They give an input that you wrote by hand to Elmer or openEMS as it is. A `file` runs in its own folder. A text, passed as `sif` or `xml`, runs in a folder that is gone afterwards, unless `output` names one. They are the last resort: the methods [`impedance`, `current`, `heat`, and `fields`](user-guide/scripting-api/Board.md) of a `Board` in `script_run` take the copper from the board and say what they leave out. See [Fields on the board](user-guide/fields.md).

These four tools are listed only when their program is installed. The variables `NGSPICE`, `GHDL`, `ELMERSOLVER`, and `OPENEMS` name another program than the one on the path. `pcbcraft mcp --no-ngspice --no-ghdl --no-elmer --no-openems` turns programs off, one switch for each. A script that needs one that is turned off gets an error with the name of the switch, and the test types `Simulation` and `Logic` fail without ngspice and GHDL. `EMCValidator.pair-impedance` only warns without Elmer. The programs can start other programs and write files when their input says so, so turn them off for a server whose clients must not.

`script_api` documents what a script can use. In the text format use an anchor such as `Board.md#padreference-number` to fetch one section. Without `object` it returns the index. With `object` it returns that page and its signatures: an allowlist name such as `Image` or `tools`, or a tool name such as `export_2d`. It also returns the pages of the user guide, such as `geometry`, `kicad`, or `scripting`, and takes a link as the pages have it. `format: "json"` returns the allowlist as data. The pages are [docs/user-guide/scripting-api](user-guide/scripting-api/README.md).

For large runs, both test tools accept `summary: true` for JSON counts and a small sample of findings. Optional `report_json: "reports/run.json"` writes the full JSON to a new file during the same run. The report path is relative to `cwd`. If writing fails after the tests finish, the tool reports the error and still returns the test results. A summary includes `reportJson` once the file has been written.

`tests_run` and `tests_single_run` take `save_baseline` and `baseline`, a file relative to `cwd`: save the findings before an edit, then run with `baseline` after it to get only the new ones. See [Tests](user-guide/tests.md#what-did-my-edit-break). Both take `format`: `json` returns every finding as data, with its net, part, place, value, and limit where the test knows them. The default `human` cuts long lists. See [The findings as data](user-guide/tests.md#the-findings-as-data).

`output: "inline"` returns a file in the response instead of writing it: a PNG from `export_2d` or `geometry_dump` comes back as an image you can see, and a CSV or JSON file as text. `./inline` is a file named inline.

A picture comes with a line that says which millimetres it shows. `labels: true` names the parts on it, `grid: 1` draws numbered millimetre lines, `highlight: ["/USB_P"]` picks out nets, and `width: 1000` makes a picture that is 1000 pixels wide.

`export_2d` and `geometry_dump` with `format: "png"` take `mark`, a list of marks drawn on the picture in board millimetres, such as `{"kind": "arrow", "from": [10, 20], "to": [15, 20], "color": "cyan"}`. `script_api` with `object: "Mark"` documents them. `geometry_dump` takes `net`, a list of nets to keep; a net or layer the board does not have is an error. `net_dump` takes `format: "json"` for the pins, the joins, and `unjoined`, the pins no track or via reaches. `output: "inline"` on a PDF or zip is an error: pass a path.

`skills_install` is `pcbcraft skills install`. `target` is `cursor`, `claude`, or `codex`. `cursor` writes the skills bundled in the binary into `.cursor/skills/pcbcraft` under `cwd`. `claude` writes each skill into its own folder in `.claude/skills`, and `codex` in `.agents/skills`. `global` is `--global`. It writes `~/.cursor/skills/pcbcraft`, `~/.claude/skills`, or `~/.agents/skills` instead. Omit `global` to write into the project. `force` is `--force`: for `claude` and `codex`, it replaces a skill of the same name that pcbcraft did not write. Without it such a skill is an error and nothing is written.

## Cursor

In the project, `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "pcbcraft": {
      "command": "pcbcraft",
      "args": ["mcp"]
    }
  }
}
```

The same entry in `~/.cursor/mcp.json` enables the server for every project.

## Claude Code

In the project, `.mcp.json`:

```json
{
  "mcpServers": {
    "pcbcraft": {
      "command": "pcbcraft",
      "args": ["mcp"]
    }
  }
}
```

From a terminal:

```text
claude mcp add --transport stdio pcbcraft -- pcbcraft mcp
```

## Codex

In `~/.codex/config.toml`, for every project:

```toml
[mcp_servers.pcbcraft]
command = "pcbcraft"
args = ["mcp"]
tool_timeout_sec = 600
```

The same entry in `.codex/config.toml` of a project enables the server for that project only. Codex reads that file only in a project that you trust.

From a terminal, which writes the file in the home directory:

```text
codex mcp add pcbcraft -- pcbcraft mcp
```

Two things differ from other clients:

- **Timeout.** Codex gives up on a tool call after `tool_timeout_sec`, 60 seconds by default. A simulation, a field calculation, or a long test run can take longer. `codex mcp add` does not set it, so add the line by hand.
- **Environment.** Codex passes only a few variables to the server, such as `HOME` and `PATH`. Name every other variable that pcbcraft has to see in `env_vars`, or set its value in `env`:

```toml
env_vars = ["KICAD_CLI", "NGSPICE"]
```

pcbcraft reads `KICAD_CLI`, `KICAD_API_SOCKET`, `KICAD_API_TOKEN`, `NGSPICE`, `GHDL`, `ELMERSOLVER`, `OPENEMS`, `XDG_CACHE_HOME`, and the KiCad path variables of your library tables, such as `KICAD10_FOOTPRINT_DIR`. You need none of them when the programs are on the path and everything is in its usual place.
