---
name: pcbcraft-scripting
description: >
  Run Rhai scripts with pcbcraft (MCP tool script_run, or pcbcraft script
  run) that call every pcbcraft command as a function. Use for drawing a
  helper picture on the board render (route hints, numbered pads, arrows,
  labels), for calculations over many parts or nets (dividers, RC time
  constants, power, totals), for a custom part-alternative search with your
  own scoring, and for geometry over many points (free-space scans,
  distance checks, sweeps). Use whenever answering would otherwise take
  more than a few dependent pcbcraft calls, or a loop over parts or nets.
---

# pcbcraft scripting

One `script_run` call replaces a chain of tool calls. The script runs in `cwd`, calls any pcbcraft tool as a function, computes, and returns only the answer, so large intermediate data such as a full geometry dump or the BOM never passes through your context. Images the script returns come back as image content you can see, and the user sees them too.

Before writing a script, call `script_api` once to see every name a script can use. Call `script_api` with `object` set to a name for its page, for example `Image`, `tools`, or a tool name such as `export_2d`. Nothing outside that list exists.

## Without a script

For a single picture, `export_2d` or `geometry_dump` with `format: "png"` take `mark` (a list of mark maps, the same as `img.draw`) and `output: "inline"`, which returns the PNG to you as an image. Use a script when the marks depend on data from other tools.

Projects can name scripts under `scripts` in `pcbcraft.yaml`. `script_list` lists them, and `script_run` with `name` runs one.

## Rules

- A tool is a function with the MCP name, taking a map of its MCP arguments without `cwd`: `geometry_find_symbol(#{ reference: "U1" })`. `name()` is the same as `name(#{})`.
- Exports return an `Artifact` in memory and write nothing unless you pass `output`. A PNG (`export_2d`, or `geometry_dump` with `format: "png"`) returns an `Image`. Pass an artifact where a tool expects a path: `export_cpl(#{ input: export_pos(), bom: export_bom() })`.
- Tools with a `format` return maps and arrays by default. Pass `format: "human"` for the report text.
- A failed tool throws a `ToolError` map (`tool`, `code`, `message`). Catch it with `try { ... } catch (err) { ... }` when failure is an answer, for example failed tests.
- `emit(value)` and the last expression are returned: a string as text, maps and arrays as JSON, an `Image` as a picture.
- Coordinates are board millimetres, with Y downward, as in `geometry_dump`. Image drawing methods take the same points.
- Arguments: `arg: ["net=VBUS"]` over MCP, `--arg net=VBUS` on the CLI, read as `ARGS.net`.
- Rhai has no tuple destructuring. `array.reduce(|acc, x| ..., initial)` needs its initial value. `try` / `catch` is a statement, not an expression.

## What calls cost

The board is parsed once and shared by every call until the file changes, so many small questions in one script are cheap.

- **Cheap, fine in a loop of hundreds:** `geometry_check`, `geometry_find_symbol`, `geometry_is_occupied`, `geometry_find_free`, `geometry_get_distance_between`, `board_rules`.
- **Half a second or more, call once and keep the result:** `geometry_dump` of a whole layer, and any picture. Narrow a dump with `window`, `layer`, and `net`. For the pads of one part use `geometry_find_symbol`, and for lists of parts and nets `board_summary`.
- **Seconds, never in a loop:** whatever runs KiCad: `export_2d` and the other exports, `board_unrouted`, and ERC or DRC tests.
- **Pictures:** pass `output: "inline"` to `geometry_dump` when you only emit the picture. It is several times faster. To show variants, render the base once and copy it: `let b = base; b.polyline(...); emit(b);`.

Try many candidates in one script and return the best ones. Do not make one tool call per candidate:

```rhai
// Where on a ring around a point a via of this net may go.
// Leave out diameter and drill to take them from the net class.
let net = ARGS.net ?? "SIG";
let at = [20.0, 20.0];
let legal = [];
for step in 0..24 {
    let angle = step.to_float() * PI() / 12.0;
    let x = at[0] + 1.5 * angle.cos();
    let y = at[1] + 1.5 * angle.sin();
    let answer = geometry_check(#{ net: net, via: `${x},${y}`, diameter: 0.6, drill: 0.3 });
    if answer.ok { legal.push([x, y]); }
}
let base = geometry_dump(#{ format: "png", output: "inline", window: "14-26x14-26" });
for place in legal { base.circle(place, 0.3, #{ color: "lime", fill: true }) }
emit(#{ legal: legal.len() });
base
```

## Drawing helper pictures for the user

Use this when the user asks where something is, how to route a net, where a part can go, or what a check found. Draw on the board render and emit it.

```rhai
// needs: kicad-cli
let net = ARGS.net ?? "SIG";
let img = export_2d(#{ width: 1200 });
let pads = geometry_dump(#{ layer: ["F.Cu"] }).layers["F.Cu"].filter(|s| s.source == "pad" && s.net == net);
for (pad, i) in pads {
    img.marker(centre(pad.occupied), i + 1);
    if i > 0 { img.arrow(centre(pads[i - 1].occupied), centre(pad.occupied), #{ color: "cyan", width: "4px" }) }
}
img.label(img.to_mm([16, 16]), `Route ${net}: 1 → ${pads.len()}`, #{ text_size: "20px", color: "white" });
img
```

Without `kicad-cli`, draw on `geometry_dump(#{ format: "png", output: "inline" })` instead. It shows copper and clearances. Other marks: `line`, `polyline`, `polygon`, `rect`, `circle`, `outline` (a shape's `occupied` outline, drawn exactly), and `label`. A style map can set `color`, `width` (`"3px"` or millimetres), `fill`, `opacity`, `dash`, and `text_size`. Shrink big pictures with `img.scale(1024)`.

## Calculating electrical parameters efficiently

Read the BOM once and compute in the script. Return a small map, not the BOM. `parse_value("4k7")` gives 4700, and `parse_value("100nF")` gives 1e-7.

```rhai
// needs: schematic
let rows = parse_csv(export_bom());
let value = |designator| parse_value(rows.find(|row| designator in row.Designator.split(",")).Comment);
let top = value.call("R1");
let bottom = value.call("R2");
#{ ratio: bottom / (top + bottom), out_at_3v3: 3.3 * bottom / (top + bottom) }
```

When a validator covers the rule (`Divider`, `TimeConstant`, `ResistorPower`, `VoltageRating`), run it with `tests_single_run(#{ type_name: ..., spec: #{ ... } })` instead of re-deriving it.

## Your own algorithm for finding alternatives

`parts_alternatives` applies fixed YAML rules. A script can query `parts_search` per BOM row, widen the query step by step (basic parts first, then all), and rank hits by its own score: stock, price, basic or extended, matching parameters. Return the top few per designator.

```rhai
// needs: schematic, network
let out = #{};
for row in parse_csv(export_bom()).filter(|row| row["LCSC Part #"] == "") {
    let hits = parts_search(#{ supplier: "jlcpcb", query: row.Comment, basic: true });
    if hits.len() == 0 { hits = parts_search(#{ supplier: "jlcpcb", query: row.Comment }); }
    hits.sort(|a, b| (b.stock ?? 0) - (a.stock ?? 0));
    out[row.Designator] = hits.extract(0, 3).map(|hit| `${hit.part} ${hit.mpn}`);
}
out
```

## Complex simulations and geometric operations

Loop geometry queries instead of calling them one by one. Examples: scan a grid with `geometry_is_occupied` for the largest free spot, check every decoupling capacitor's distance to its IC with `geometry_get_distance_between`, or sweep a footprint along the edge. Draw the result so the user can check it.

```rhai
let spots = [];
for x in [15.0, 20.0, 25.0, 30.0, 35.0] {
    let spot = geometry_is_occupied(#{ x: x, y: 30.0, size: 10.0, layer: ["F.Cu", "F.CrtYd"] });
    if !spot.occupied { spots.push([x, 30.0]); }
}
let img = geometry_dump(#{ format: "png", output: "inline" });
for at in spots { img.circle(at, 1.0, #{ color: "lime", fill: true }) }
img.scale(800);
emit(#{ free: spots });
img
```

The full guide with longer examples is `docs/user-guide/scripting.md` in the pcbcraft repository.
