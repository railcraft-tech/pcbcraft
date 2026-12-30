# Scripting

[User guide](README.md)

`pcbcraft script run` runs a [Rhai](https://rhai.rs/book/) script in the project directory. Every MCP tool is a function in the script with the same name and the same arguments, given as a map. A script can therefore do in one call what would otherwise take an agent many tool calls: loop over parts, combine geometry queries, compute, and draw the result on a picture of the board.

```sh
pcbcraft script run route-hint.rhai --arg net=SIG
pcbcraft script run -e 'geometry_find_symbol(#{ reference: "R1" }).window'
echo 'export_pos().text()' | pcbcraft script run -
pcbcraft script api            # every name a script can use
pcbcraft script api Image      # one page, with signatures
```

Over MCP the tool is `script_run`, with `source` or `file`, `arg`, `timeout`, and `output_dir`. Images the script emits come back as image content, so the agent sees them. `script_api` returns the documentation pages. See [MCP](../MCP.md).

The full reference is [Scripting API](scripting-api/README.md). In short:

- `export_bom()`, `geometry_dump(#{ layer: ["F.Cu"] })`: each tool is a function. Tools that write a file return an [`Artifact`](scripting-api/Artifact.md) in memory instead, and a PNG returns an [`Image`](scripting-api/Image.md). Passing `output` also writes the file where the CLI would.
- `board()` opens the board once as a [`Board`](scripting-api/Board.md). See [Working on the board](#working-on-the-board).
- `schematic()` opens the sheets once as a [`Schematic`](scripting-api/Schematic.md). See [Drawing a schematic](#drawing-a-schematic).
- `schematic().circuit([...])` takes a few parts of it as a [`Circuit`](scripting-api/Circuit.md), for which ngspice calculates voltages and currents: hot plug, inrush, the damping of a filter. `t.chart([...])` draws them. For what a circuit has no part for, [`spice_run`](spice.md) takes a netlist.
- `board().impedance("RF")`, `.current(...)`, `.heat(...)`, and `.fields(...)` calculate [fields](fields.md) on the copper of the board with Elmer and openEMS: is this line 50 Ω, how much voltage is lost, how warm does it get, what does a gap in the plane cost. `board().inductance("U1.6", "GND")` needs no program: is this decoupling capacitor any good.
- [`ghdl_run`](ghdl.md) checks with GHDL whether the chips of the schematic work together.
- An artifact passed where a tool expects a path is written to a temporary file for it: `export_cpl(#{ input: export_pos(), bom: export_bom() })`.
- Tools with a `format` return data (maps and arrays) unless the call asks for `format: "human"`.
- A failing tool throws a [`ToolError`](scripting-api/ToolError.md), which `try` / `catch` can handle.
- `emit(value)` and the script's last expression are what the run returns: text, JSON, files, or images. On the command line files go into `--output-dir`, or into `.pcbcraft/output` without it.
- A script sees nothing else: no time of day, no `eval`, no network or process access, and files only through the tools and `read_text`/`write_text`. It runs for at most 300 seconds unless `--timeout` says otherwise.

## Named scripts

A project can name its scripts in `pcbcraft.yaml`, so they run by name and an agent can discover them:

```yaml
scripts:
  route-hint:
    file: scripts/route-hint.rhai
    description: Draw the route of one net on the board render. Arg net.
```

`pcbcraft script run --name route-hint --arg net=SIG` runs it, and `pcbcraft script list` lists them. Over MCP, `script_run` takes `name`, and `script_list` lists them. A named script's `import` reads files next to it.

The `pcbcraft` skill brings five ready scripts for layout reviews. See [Design knowledge](ai.md#design-knowledge).

## Working on the board

Open the board once and ask it with methods:

```rhai
let b = board();
let net = ARGS.net ?? "SIG";
let pads = b.pads(net);                       // every pad of the net, with its centre
let rules = b.rules(net);                     // clearance, track width, via size
let start = pads[0].at;
let answer = b.check(#{ net: net, layer: "F.Cu", track: [start, [start[0], start[1] + 1.0]], width: 0.2 });
let copper = b.shapes(#{ net: net, layer: "F.Cu", source: ["track", "zone"] });
#{ pads: pads.len(), clearance: rules.clearanceMm, legal: answer.ok, pieces: copper.len() }
```

A `Board` has three advantages over calling the tools one by one:

- **One state.** It stays as it was opened, even when somebody saves the board during the run.
- **Filters in place.** `b.shapes(...)` picks shapes without copying a layer into maps, and `b.pads(net)` and `b.pad("U1", 24)` go straight to a pad.
- **Script values.** Points are `[x, y]`, a window is a map, and one name does where a tool wants a list.

The methods and the tools share their code, so they give the same answers. Use the tool functions for everything a `Board` does not have: exports, tests, the BOM, parts, and pictures larger than 2048 px.

## Proposing a route or a placement

`b.draft()` starts a [`Draft`](scripting-api/Draft.md): the board with proposed tracks, vias, and moved parts on it, and without the old tracks that `d.unroute` takes away. Each piece is checked as it is added, against the board and the pieces before it, so a script can try several ways and compare them:

```rhai
let b = board();
let d = b.draft();
let from = b.pad("R1", 1).at;
let to = b.pad("R3", 1).at;
for y in [18.5, 22.0, 26.0, 28.0] {
    d.attempt(`y=${y}`, #{ keep: false, joins: "SIG" }, |t| {
        t.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [from, [22, y], [27, y], to] });
    });
}
if d.choose() == () { print("nothing fits"); }
emit(d.report());
emit(d.items());
d.picture(#{ attempts: true, labels: true })
```

An attempt is a block of changes that stays whole or not at all: the first piece that does not fit takes the others back. So one script tries many ways, `choose` takes the best, and `report` says for each of the others what was in the way and by how much.

Tracks run in 45 degree steps, as KiCad routes them: a script gives the points to pass, and `track` adds the bends and cuts right angles. `angle: 90` and `angle: "free"` turn that off.

A draft is a proposal. pcbcraft never writes it to the KiCad files: the picture is for the user, and `d.items()` gives exact coordinates to whoever edits the board. `d.apply()` moves a finished draft into the KiCad that has the board open, which draws it, checks it, and saves. See [KiCad](kicad.md). `d.verify()` lets KiCad check a finished draft on a temporary copy, including custom rules and solder mask, which the check of each piece does not cover.

## Drawing a schematic

`schematic()` opens the sheets of the project, and `s.draft()` starts a [`SchematicDraft`](scripting-api/SchematicDraft.md). The script says which parts there are, which of them belong together, and which pins are connected. pcbcraft draws it: short lines, labels where a line would be long or in the way, supply symbols, a frame with a title around each group, and the boxes of new sheets.

```rhai
// needs: kicad-cli, schematic
let d = schematic().draft();

d.sheet("Sensor");                                                  // a new sheet
d.group("Temperature sensor");                                      // a frame on it
d.place("R5", #{ symbol: "Device:R", value: "10k", at: [0, 0] });
d.place("R6", #{ symbol: "Device:R", value: "NTC 10k", pin: "1", from: "R5.2", by: [0, 4] });
d.place("C5", #{ symbol: "Device:C", value: "100nF", pin: "1", from: "R5.2", by: [9, 4] });
d.power("+3V3", "R5.1");
d.power("GND", ["R6.2", "C5.2"]);
d.net("TEMP", ["R5.2", "R6.1", "C5.1", "U2.PA2"]);                  // U2 is on another sheet

emit(d.report());
for change in d.summary().sheets {
    emit(d.picture(#{ sheet: change.sheet }));
}
```

Texts do not overlap in it, and lines do not cross. What finds no such place is in the report, with what to do about it. Look at the pictures, change the script until they are right, and end it with `d.apply()`: KiCad checks a copy with its netlist and its ERC, and then the sheets are saved. The schematic editor of KiCad 10 has to be closed for that. See [KiCad](kicad.md#saving-a-schematic).

An existing schematic is changed in the same way. `s.parts`, `s.net("SDA")`, and `s.picture()` show what is there, `d.group` with the title of a frame adds to it, and everything that the script does not mention stays as it is.

## What calls cost

The board is parsed once and shared by every call of a run, and over MCP also between runs, until the file changes. Ask small questions in a loop and keep the large answers out of it. On a dense six-layer board, with an optimised build:

| Call | About |
|---|---|
| `board()` again, `b.part`, `b.pad`, `b.rules`, `b.shapes` with a filter; `geometry_find_symbol`, `board_rules` | under 1 ms |
| `b.check`, `b.find_free` for a via, `b.distance`; `geometry_check`, `geometry_find_free` for a via, `geometry_get_distance_between` | 3 ms |
| `d.track`, `d.via` of a draft; a new `d.move` | 1 to 2 ms; 5 ms |
| `d.unroute` | 1 to 3 ms; 40 ms for a ground net |
| Copying a draft and changing the copy | 9 ms |
| `d.summary(net)` | 1 ms; 0.25 s for a ground net with large pours |
| `b.is_occupied`, `geometry_is_occupied` | 10 ms |
| `geometry_dump` of a 10 × 10 mm window on one layer | 25 ms |
| `geometry_dump` of a whole layer | 0.5 s |
| `b.picture`, whole board; `geometry_dump` as a PNG | 1.3 s; 1.3 s with `output: "inline"`, 4.6 s without |
| `d.attempt` with one or two pieces | 10 ms |
| `d.picture`, one part or net | 0.6 s |
| `export_2d` | 4 s |
| `b.unrouted`, `board_unrouted`, a DRC test | 10 s |
| `d.verify` | 12 to 16 s, then 7 s for each further draft of the same `Board` |
| `d.apply` | 10 s on a small board, 27 s on one with 6 MB |

On a schematic with 8 sheets, 190 parts, and 2 MB:

| Call | About |
|---|---|
| `s.part`, `s.net` | under 1 ms |
| A step of a `SchematicDraft` | 3 ms |
| `schematic()`, `s.problems`; `d.summary` and `d.report` after a change | 0.1 to 0.2 s |
| `s.picture`, `d.picture` | 2 s after a change, then 0.2 s for each further picture |
| `d.verify`, `d.apply` | 8 s; 1 s on three small sheets |

- Go through the shapes of a layer or a net with `b.shapes`, not with a dump. When you do need a dump, narrow it with `window`, `layer`, and `net`.
- Keep a dump or a picture in a variable and use it again. `let copy = img;` makes a second picture to draw on without rendering the board again.
- For a picture you only want to show, use `b.picture`, or pass `output: "inline"` to `geometry_dump`.
- Call what runs `kicad-cli` (`export_*`, `b.unrouted`, `d.verify`, `d.apply`, pictures of a schematic, ERC and DRC tests) outside loops.

## Uses

The examples below run on a board, and say on their first line what else they need. `crates/cli/src/script/tests.rs` runs all but those that need the network.

### Drawing pictures for the user

Mark the pads of a net, number them, and draw the route order on the real render of the board. Coordinates are board millimetres, so shapes of the board land on their pixels.

```rhai
// needs: kicad-cli
let net = ARGS.net ?? "SIG";
let img = export_2d(#{ width: 1200 });
let pads = board().shapes(#{ source: "pad", net: net, layer: "F.Cu" });
if pads.len() < 2 { throw `net ${net} has fewer than two front pads`; }
for (pad, i) in pads {
    img.outline(pad.occupied, #{ color: "yellow", width: "3px" });
    img.marker(pad.at, i + 1);
    if i > 0 {
        img.arrow(pads[i - 1].at, pad.at, #{ color: "cyan", width: "4px" });
    }
}
img.label(img.to_mm([16, 16]), `Route ${net}: follow 1 → ${pads.len()}`, #{ text_size: "20px", color: "white" });
img
```

The same works without KiCad on the geometry picture, which shows clearances:

```rhai
let b = board();
let img = b.picture(#{ layer: ["F.Cu", "F.CrtYd"] });
let gap = b.distance("R1", "R2");
img.circle(gap.edgeAt, "10px", #{ color: "magenta", width: "3px" });
img.label([gap.edgeAt.x, gap.edgeAt.y - 1.5], `${gap.edgeToEdgeMm} mm`, #{ color: "magenta" });
img.scale(1024);
img
```

### Calculating electrical parameters

Read the values once and compute in the script, instead of passing the whole BOM through the agent's context. `parse_value` uses the same rules as the validators: `4k7`, `100nF`, `1/16W`.

```rhai
// needs: kicad-cli, schematic
let rows = parse_csv(export_bom());
let value = |designator| {
    let row = rows.find(|row| designator in row.Designator.split(","));
    if row == () { throw `no ${designator} in the BOM`; }
    parse_value(row.Comment)
};
let top = value.call("R1");
let bottom = value.call("R2");
let cap = value.call("C1");
let ratio = bottom / (top + bottom);
#{
    divider_ratio: ratio,
    out_at_5v: 5.0 * ratio,
    tau_ms: 1000.0 * cap * top * bottom / (top + bottom),
}
```

Where a validator already exists, call it instead of repeating its rule: `tests_single_run(#{ type_name: "ResistorPower", spec: #{ ... } })` returns `ok` and its `findings` as data, also when it fails.

### Your own search for alternatives

Loop over the BOM rows without a stock part, build a catalog query from each row, widen it step by step, and score the hits by your own weights. `parts_alternatives` uses fixed rules from a YAML file; a script can use any.

```rhai
// needs: kicad-cli, schematic, network
let best = #{};
for row in parse_csv(export_bom()) {
    if row["LCSC Part #"] != "" { continue; }
    let name = row.Footprint.split(":")[-1].split("_");   // R_0805_2012Metric
    let size = if name.len() > 1 { name[1] } else { "" };
    let hits = [];
    for query in [#{ basic: true }, #{}] {
        query.supplier = "jlcpcb";
        query.query = row.Comment;
        query.param = [`package=${size}`];
        hits = parts_search(query);
        if hits.len() > 0 { break; }
    }
    let score = |hit| (hit.stock ?? 0) / 1000.0 - (hit.price ?? 1.0) * 100.0;
    hits.sort(|a, b| if score.call(b) > score.call(a) { 1 } else { -1 });
    best[row.Designator] = hits.extract(0, 3).map(|hit| `${hit.part} ${hit.mpn} stock ${hit.stock}`);
}
best
```

### Geometry and simulations

Combine geometry queries in loops. This scans the board on a grid for the front-side spot with the most free space around it, for a new SMD part, and marks the result on the picture. Only front copper and courtyards count, so a ground pour on the back does not block it.

```rhai
let b = board();
let edges = b.outline;
let best = #{ room: -1.0 };
let step = 5.0;
let y = edges.yMin + step;
while y < edges.yMax {
    let x = edges.xMin + step;
    while x < edges.xMax {
        let spot = b.is_occupied([x, y], #{ size: 20.0, layer: ["F.Cu", "F.CrtYd"] });
        if !spot.occupied {
            let sides = [spot.free.up.mm, spot.free.down.mm, spot.free.left.mm, spot.free.right.mm];
            let room = sides.reduce(|least, mm| if mm < least { mm } else { least }, 1e9);
            if room > best.room { best = #{ x: x, y: y, room: room }; }
        }
        x += step;
    }
    y += step;
}
if best.room < 0.0 { throw "no free spot on the front"; }
let img = b.picture();
img.circle([best.x, best.y], best.room, #{ color: "lime", fill: "#32d74b40" });
img.label([best.x, best.y], `${best.room} mm free`, #{ color: "lime" });
img.scale(1024);
emit(best);
img
```

Other checks follow the same pattern: the distance from every decoupling capacitor to its IC with `b.distance`, a footprint swept along an edge with `b.is_occupied`, or the copper of one net with `b.shapes(#{ net: ... })`.
