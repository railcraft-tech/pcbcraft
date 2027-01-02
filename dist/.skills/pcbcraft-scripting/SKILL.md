---
name: pcbcraft-scripting
description: >
  Run Rhai scripts with pcbcraft (MCP tool script_run, or pcbcraft script
  run) that call every pcbcraft command as a function. Use for drawing a
  helper picture on the board render (route hints, numbered pads, arrows,
  labels), for calculations over many parts or nets (dividers, RC time
  constants, power, totals), for a custom part-alternative search with your
  own scoring, for geometry over many points (free-space scans, distance
  checks, sweeps), for simulating a few parts of a circuit with ngspice
  (hot plug, inrush, filter damping), for the impedance, voltage drop, and
  heat of the copper, and for proposing a route or a placement: tracks,
  vias, moved parts, and old tracks taken away, checked step by step and
  shown as a picture. Use whenever answering would otherwise take more than
  a few dependent pcbcraft calls, or a loop over parts or nets.
---

# pcbcraft scripting

One `script_run` call replaces a chain of tool calls. The script runs in `cwd`, calls any pcbcraft tool as a function, computes, and returns only the answer, so large intermediate data such as a full geometry dump or the BOM never passes through your context. Images the script returns come back as image content you can see, and the user sees them too.

Use `script_api` when you need to discover an unfamiliar function. Omit `object` for the index, or pass a tool name such as `export_2d` or a section link such as `Board.md#padreference-number`.

On the command line these are `pcbcraft script run FILE --output-dir DIR`, which writes pictures and files into DIR (without it emitted ones go into `.pcbcraft/output`), and `pcbcraft script api NAME`.

## Without a script

For a single picture, `export_2d` or `geometry_dump` with `format: "png"` take `mark` (a list of mark maps, the same as `img.draw`) and `output: "inline"`, which returns the PNG to you as an image. Use a script when the marks depend on data from other tools.

Projects can name scripts under `scripts` in `pcbcraft.yaml`. `script_list` lists them, and `script_run` with `name` runs one.

## Rules

- A tool is a function with the MCP name, taking a map of its MCP arguments without `cwd`: `geometry_find_symbol(#{ reference: "U1" })`. `name()` is the same as `name(#{})`.
- Exports return an `Artifact` in memory and write nothing unless you pass `output`. A PNG (`export_2d`, or `geometry_dump` with `format: "png"`) returns an `Image`. Pass an artifact where a tool expects a path: `export_cpl(#{ input: export_pos(), bom: export_bom() })`.
- Tools with a `format` return maps and arrays by default. Pass `format: "human"` for the report text.
- A failed tool throws a `ToolError` map (`tool`, `code`, `message`). Catch it with `try { ... } catch (err) { ... }` when failure is an answer. Failed tests do not throw: `tests_run()` and `tests_single_run()` return `ok`, `summary`, `tests`, and `findings`, so check `ok`.
- `emit(value)` and the last expression are returned: a string as text, maps and arrays as JSON, an `Image` as a picture.
- Coordinates are board millimetres, with Y downward, as in `geometry_dump`. Image drawing methods take the same points.
- Arguments: `arg: ["net=VBUS"]` over MCP, `--arg net=VBUS` on the CLI, read as `ARGS.net`. `save=1` is the number 1 and `all=true` a boolean, so compare without quotes: `ARGS.save == 1`.
- A function given to `map` or `filter` cannot use the variable the line starts from: not `b.parts.map(|p| b.part(p.ref))`, but `let parts = b.parts; parts.map(|p| b.part(p.ref))`, or a `for` loop.
- Some words are reserved and cannot follow a dot, `package` for example: write `hit["package"]`.
- Rhai has no tuple destructuring. `array.reduce(|acc, x| ..., initial)` needs its initial value. `try` / `catch` is a statement, not an expression.

## Work on the board object

For anything that asks the board more than one question, start with `let b = board();` and use its methods. When you need shapes for many nets or parts, fetch them once and group by `net` or `ref` inside the script. It is one state of the board for the whole run, and it takes and returns script values: points as `[x, y]`, windows as maps, one name or a list.

| You want | Write |
|---|---|
| Parts, nets, layers, the board's box | `b.parts`, `b.nets`, `b.layers`, `b.outline` |
| One part with its pads | `b.part("U1")` |
| One pad, or every pad of a net | `b.pad("U1", 24).at`, `b.pads("GND")` |
| Tracks, vias, pours, pads, or drawn lines by filter | `b.shapes(#{ net: "GND", layer: "F.Cu", source: "via" })`. A track and a drawn line have `.ends`, the outline of the board has `.segments` |
| Clearance, track width, and via size of a net | `b.rules("GND")` |
| Whether new copper fits | `b.check(#{ net: "GND", via: [20, 20] })`, `b.check(#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22, 20]] })` |
| A free place for a via near a point, or what is in the way of one | `b.find_free(#{ near: [20, 20], net: "GND" })`: `free`, or `almost` with `inTheWay` and `missingMm` |
| A place for a part of the board, with its pads | `b.find_place("R1", #{ near: [20, 20], rotation: [0, 90] })`, on a draft `d.find_place(...)` |
| A place for a part on a dense board, from which its nets can be reached | `d.find_place("R1", #{ over_tracks: true, reach: true, radius: 3 })`: `mustMoveMm` of each place, `crosses`, and `ways` say which tracks and vias have to move, and how far. Without a place, `almost` names the parts that close it |
| Better places for many parts at once | `d.arrange(#{ parts: ["C1", "R4"], within: 3 })` on a draft, see below |
| Whether a pad can be left at all, and what closes it | `b.escape("U1", 5)`, `b.escape("U1")` for all pads |
| How close parts and pins come to a case or a display, in space, also for a draft | `b.clearance_3d(#{ step: "case.step", at: [0, 0, -1.6], parts: ["J17"], pin_length: 2 })`, between parts `b.clearance_3d(#{ parts: ["J17"], to: ["DS1"] })`, on a draft `d.as_board().clearance_3d(...)` |
| Which pads of the whole board have no or few places for a via, to compare placements | `b.via_places(#{ tracks: false })`, `d.via_places(...)`, `b.picture(#{ via_places: true })` |
| The nearest copper of a net | `b.nearest("GND", [20, 20])[0].at` |
| What is at a point | `b.is_occupied([20, 20], #{ layer: "F.Cu" })` |
| Distance between parts | `b.distance("C1", "U1")` |
| A picture to draw on | `b.picture(#{ window: b.part("U1").window, layer: "F.Cu" })` |
| How the pours and wide tracks of each net run, layer by layer, before and after a draft | `d.picture(#{ layers: ["F.Cu", "B.Cu"], color: "net", before: true })` |
| Missing connections (runs KiCad, seconds) | `b.unrouted()` |

- `b.shapes` returns `Shape` values with `.net`, `.ref`, `.pad`, `.layer`, `.at`, `.window`, `.width`, and `.occupied`. It returns only what matches, without the board outline that a dump adds. Emit `shapes` directly and they become maps, but a pour's outline is long: return the few fields you need.
- Use a tool function for what a `Board` does not have: exports, tests, the BOM, part searches, `export_2d`, and files on disk.
- `check` tests against the saved board only. For more than one new piece use a draft, where each piece sees the ones before it.
- `schematic()` opens the sheets in the same way: parts, nets, pictures, and a draft that draws. See the [pcbcraft-schematic](../pcbcraft-schematic/SKILL.md) skill.

```rhai
let b = board();
let net = ARGS.net ?? "SIG";
let widths = #{};
for track in b.shapes(#{ source: "track", net: net }) {
    let key = `${track.layer} ${track.width}`;
    widths[key] = (widths[key] ?? 0) + 1;
}
#{ class: b.rules(net), pads: b.pads(net).map(|pad| `${pad.ref}.${pad.pad}`), widths: widths }
```

## Propose a route or a placement

What a good route is, by net type: [routing](../pcbcraft/knowledge/routing.md). Around a converter also [power-converters](../pcbcraft/knowledge/power-converters.md).

`b.draft()` is the board with your proposed tracks, vias, and moved parts on it. It is a guide for you and a picture for the user, and changes nothing until `d.apply()` moves it into the KiCad that has the board open.

### Nets that only have to be connected

`d.route(net)` finds the way for one net, `d.autoroute(#{ nets, keep, time })` for many. Do not write a search of your own.

```rhai
let d = board().draft();
d.unroute("SIG");                                       // here to have something to route
let one = d.route(#{ net: "SIG", width: 0.25, vias: false });   // without width: that of the net class
if !one.ok {
    for part in one.missing { print(`${part.pads}: ${part.violations}, could move: ${part.movable}`); }
}
emit(d.summary().opens);
d.picture(#{ around: "SIG" })
```

The order on a board with many open nets:

1. Route by hand, with attempts as below, what needs a certain way: switching nodes and their loops, feedback and sense lines, pairs, clocks, antennas, and high currents. A router knows distances and rules, not circuits.
2. `d.autoroute(#{ keep: [...] })` with those nets in `keep`, for the rest. Give it time: 60 to 300 s on a dense board, with a script time limit above that. Save `d.items()` with `write_text` and go on in the next script.
3. When nets stay open, read `hints` of the answer first: the board may have vias in pads or smaller sizes that the run was not allowed to use. `missing` of each open net says what is in the way, by how much (`missingMm`), and where a via could go instead (`moveTo`). Moving one via by 0.1 mm is often enough.
4. When a few nets still stay open: `d.improve(#{ stay: [...], time: 120 })`. It clears narrow places, moves small resistors, capacitors, and beads beside them by up to `within` mm (1 without it), and routes again. Put into `stay` what has to be near its pin or in a certain order, such as a crystal and its capacitors or a feedback divider, and show the user the moved `parts`. Nets in `shorter` have less track than before: look whether a second way of a supply or a sense line is gone, and if so do it again with that net in `keep`. Pairs belong into `keep` as well. Leave it out when the user wants no part moved.
5. For each net that is still open: `d.route(net)` says what is in the way. `movable: true` means that `push: true` can make room. `movable: false` means that a pad or a part blocks it: move that part, use another layer or a smaller via, or allow `via_in_pad` when the user agrees to pay for filled vias. More time does not help there.
6. What stays open then is a problem of the placement. `crowded` in the answer names the places that several nets want. Say so, and propose which parts to move there, instead of running it again.
7. Look at the picture and at `lengthMm` and `vias` of what it did, and route again by hand what looks wrong. Then `d.verify()`.

What the router should know beyond the rules of the board, for this run only (also for `d.route`):

- `spacing: #{ "*USB_*": 0.65 }` keeps other nets that far, in mm, from nets with such a name: around a pair of a given impedance, a crystal, or an antenna line. The pattern has to match the whole name, with its sheet.
- `avoid_pours: true` never goes through a filled area of another net, `avoid_pours: ["VCC"]` spares those of these nets. Without it the router cuts a supply pour on an inner layer only when the way around it is long, and ground on the outer layers freely. Name the nets on a board with ground over the outer layers, or little can be connected.
- `bundles: [["SDA", "SCL", "INT"]]` lets these nets run side by side, `pitch: 0.4` so far apart. Use it for buses when the user cares how the board looks, and start with none of those nets routed. Not for pairs with an impedance.
- `cost: #{ bend: 0.8, via: 3, layers: #{ "F.Cu": 1.5 }, avoid: [#{ at, radius, factor: 4 }] }` changes what the router pays: fewer bends or vias, another layer first, a way around a choke. On a dense board high prices leave more nets open.
- `d.keepout(#{ points, layers, temporary: true })` closes an area for tracks, vias, and parts of this draft: a place for a part that comes later, or a channel for a pair. It is never written to the board. `d.remove(id)` opens it again.

A distance or a pour in the way of a net is in `missing` as the rule `spacing` or `pour`. Then ask for less, or route that net without the wish.

With parts on both sides, compare `d.via_places(#{ tracks: false }).total` of each placement first: pads with `none` or `one` place for a via cost the most later. Before a placement is final, ask `d.as_board().escape("U1")` for each dense part, because no router gets out of a closed pad. Then a quick `d.autoroute(#{ time: 30 })` on a copy (`let trial = d;`) shows whether the rest can be routed, and compares two placements by how many nets stay open. `scripts/compare-boards.rhai` of the pcbcraft skill puts boards and drafts side by side: vias, track length, places for vias, and the way from supply pins to capacitors.

### Ways of your own

Try several ways in one script, not one way per script. `d.attempt(name, |t| { ... })` is a block of changes that stays whole or is taken back whole, and the report says why the others failed:

1. Read the net first: `b.rules(net)`, `b.pads(net)`, and `b.draft().summary(net).joined`, which lists the groups of pads that are still separate.
2. Write one attempt per idea, or a loop over a coordinate, a layer, or a place for a via. In it, add pieces with `t.track(#{ net, layer, points, width })`, `t.via(#{ net, at })`, and `t.move("C6", #{ at, rotation })`. The first piece that does not fit ends the attempt, so there is nothing to check by hand. Tracks run at 45 degrees by default: give the pads and the points to pass, and `track` adds the bends, tries them both ways, and cuts right angles. Do not compute the bends yourself, and use `angle: 90` or `"free"` only when the user asks for it.
3. Pass `joins: net`, so an attempt fits only when the net is connected, and `keep: false`, so all of them start from the same state. Turn down what is legal but poor with `t.reject("reason")`.
4. `d.choose()` puts the best one on the draft: fewest vias, then shortest. Return `d.report()` and `d.picture(#{ attempts: true })`, and look at both.
5. When nothing fits, read the report. "0.04 mm too close" means a small shift, a millimetre or more another way or another layer. An object listed under "In the way" stopped several attempts: go around it, or make room as below.
6. When the draft is finished, run `d.verify()` once. KiCad checks a temporary copy, which takes seconds. Only this covers solder mask bridges, the pours as KiCad fills them, and the `.kicad_dru` rules that an answer lists under `unreadRules`. The other rules of `.kicad_dru` hold in every check and route already: `customRule` in a violation names the rule, and `forbidden` the layers and vias it closes to a net.

```rhai
let b = board();
let d = b.draft();
let net = "SIG";
let width = 0.25;                                  // or leave it out for the net class
let from = b.pad("R1", 1).at;
let to = b.pad("R3", 1).at;
let options = #{ keep: false, joins: net };
for y in [18.5, 22.0, 26.0, 28.0] {
    d.attempt(`front y=${y}`, options, |t| {
        t.track(#{ net: net, layer: "F.Cu", width: width, points: [from, [22, y], [27, y], to] });
    });
}
d.attempt("back", options, |t| {
    let down = [17.5, 20.0];
    let up = [27.0, 30.5];
    for at in [down, up] { t.via(#{ net: net, at: at, diameter: 0.6, drill: 0.3 }); }
    t.track(#{ net: net, layer: "F.Cu", width: width, points: [from, down] });
    t.track(#{ net: net, layer: "B.Cu", width: width, points: [down, up] });
    t.track(#{ net: net, layer: "F.Cu", width: width, points: [up, to] });
});
d.choose();
emit(d.report());
emit(d.items());
d.picture(#{ attempts: true, labels: true })
```

Make room, or route a net anew, by taking old tracks away in the same attempt. It leaves the board as it was when the new way does not fit:

```rhai
let d = board().draft();
d.attempt("SIG above the parts, GND below", |t| {
    t.unroute("SIG");                                   // or #{ at: [21, 24] }, #{ pad: "R1.1" }, #{ part: "R1" }
    t.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 17], [23.175, 17], [23.175, 20]] });
    t.track(#{ net: "GND", layer: "F.Cu", width: 0.25, points: [[21, 22], [21, 27]] });
});
emit(d.report());
emit(d.summary().opens);                                // must be empty in the end, `untilFilled` need not
d.picture()
```

- `unroute` with a point, a pad, or a part takes whole stretches, from one pad or branch to the next, with the vias they need. The `at` and `net` of a violation say which track to take: `t.unroute(#{ net: hit.net, at: hit.at })`. What you take away you owe: `opens` names the nets that are still in more pieces than on the board, `stillOpen` those that were open before, and `choose` takes an attempt that opens a net only when there is no other. `alsoAt` names the pads of other parts that the stretch led to: they have to be connected again too. `looseNear` has the tracks that stopped beside a pad and went with it. `stays` sums up what is locked, grouped, or length-tuned and cannot go. When the user agrees to change what is locked, add `locked: true`.
- Many tracks and vias on the layer of a pour cut it into islands. `d.refill()` estimates in a tenth of a second how the pours come out: `islands` and `largest` with what they were `before`, and `cutOff`, the pads that lose their connection. `pours` and `cutOff` in the summary are the same for the whole draft, and both should be empty. So should `starved`: pads that lost thermal bridges, which KiCad's DRC reports as an error. Move the track that takes them away, or add a short track from the pad into its pour. `necks` has the places where a pour is narrower than the least connection width, which is `connection_width` in KiCad's DRC: those without `before` are from the draft. Move the track beside the place, or lay one of the net of the pour across it.
- Before a part moves, `t.unroute(#{ part: "C6" })` takes its tracks away. Otherwise they stay where they are, as `looseTracks` of the move says.
- In an attempt use the draft it is given, `t`, never `d`. Do not collect functions from a loop in a map for `d.variants`: they would all see the last value. Call `d.attempt` in the loop.
- `d.zone(#{ net, layer, points })` adds a copper zone, for example for a supply on an inner layer. `d.summary().zones` says how it is filled. `d.apply()` writes it only when no KiCad has the board open.
- Silkscreen: `b.texts(#{ layer: "F.SilkS" })` lists the texts with their boxes. `d.text("SDA", #{ at, height: 0.8, stroke: 0.12 })` and `d.line(#{ points })` print new ones, `d.set_text("R1.Reference", #{ at, rotation, height, stroke, hidden })` moves, resizes, hides, or shows one, and `d.erase(id)` takes a free one away. `covers` in each answer has the pads, holes, texts, and lines under it or too near (`gapMm`), and the part that would hide it (`what: "body"`), so try places until it is empty. Do not call `verify` in that loop: it takes seconds, and once at the end is enough. `d.apply()` writes them into an open board too.
- To let the user pick, show the picture with `attempts: true` and the report, and put their choice on the draft with `d.choose("name")`.
- Outside of attempts `d.track`, `d.via`, and `d.move` return `ok` and `violations`, and keep only what is legal. `d.move("C6", #{ side: "back" })` turns a part over. `d.undo()` and `d.remove(id)` take pieces back. `d.fix_corners(#{ nets })` cuts off sharp corners, `d.widen(#{ net, to })` gives a supply net wider tracks as far as there is room and says where there is none, and `snap: true` in `d.track` leads the ends to the middle of their pads. `d.as_board().find_free(#{ near, net })` finds a place for a via that the draft leaves free.
- Before you route a dense part, and whenever a route is refused again and again, ask `b.escape("U1")`. A closed pad has no way out for any route: `blocked` names the narrowest place, how much is missing, and what to move there. After the move ask `d.as_board().escape("U1")` again.
- A signal that changes its layer wants a GND via beside its own. Ask the router for both together, `d.autoroute(#{ return_vias: 1.0 })`, because afterwards there is often no room. `d.stitch(#{ beside: true })` adds them to vias that are there, and `missing` lists those without a place. `d.stitch(#{ net: "GND", near: [20, 20] })` puts one at the nearest legal place to a point and connects it. For a pad that needs its plane, such as one in `cutOff`, ask `d.stitch(#{ from: "C19.2" })`: that via is joined to the pad for certain, and `joins` says how many pads it reaches.
- Parts that change places: `d.move_all([#{ ref: "C6", at: [...] }, #{ ref: "C7", at: [...] }])`. Only the end is checked.
- `overlaps` in the answer of a move, and for each part in `d.summary().parts`, names parts that it lies on although no rule is broken, because a footprint has no courtyard. No DRC finds them. Look at the places, and tell the user which footprint lacks a courtyard.
- Many small parts that should lie better: `d.arrange(#{ parts, wishes: [#{ ref: "C6.1", near: "U1.23", within: 2 }], side, within })` shortens the connections of the named parts, keeps every rule, and is one step for `undo`. Take the tracks of these parts away first. Name a wish for each decoupling capacitor and crystal, because it knows lengths only, and leave out regulators and what the user placed on purpose. Look at `wishes`, `outside`, and `terms` of the answer. Use it for parts without a good place, not to make a finished placement easier to route: it does not know where vias need room.
- To try a stricter or looser rule without a change to the project: `b.draft(#{ rules: #{ min_hole_clearance: 0.2 } })`, with `min_` before the names under `minimums` in `b.rules(net)`, and `classes: #{ Default: #{ clearance: 0.15 } }`. Every check, the router, and `d.verify()` then go by it. On a draft without changes `verify` lists what the board itself breaks. `d.apply()` writes copper and never a rule.
- To go on with a draft in the next script, save it with `write_text("route.json", #{ items: d.items() }.to_json())` and start from `b.draft(parse_json(read_text("route.json")).items)`.
- A long search looks at `time_left()`, the seconds until the time limit, and stops with what it has.
- `let other = d;` copies a draft. A function gets a copy as well, and what it adds is lost. Write `fn add_vias(net) { this.via(...); }` and call `d.add_vias("GND")`, which changes `d` itself, or return the draft from the function.
- `narrower` in the summary names nets whose new tracks are narrower than the ones they replace. Give `width` to keep what somebody chose for a current or an impedance, or tell the user. `narrowGaps` are slits to copper of the same net that cannot be etched: let the two meet, or move them apart. `viasWithoutGround` are new vias of signals that miss a via of ground.
- `looseEnds` in the summary are track ends that reach nothing, usually a wrong coordinate. Take pad centres from `b.pad(...)` and never read positions off a picture.
- `force: true` keeps a piece that breaks a rule. Use it only to show a conflict, and say so.
- Until `d.apply()`, tell the user that a draft is a proposal and is not on the board, and whether KiCad verified it (`verified` in the summary). `ok` alone is not a passed DRC.
- To put a finished draft on the board, run `d.apply()` once, as the last step. KiCad draws it in one step, runs its DRC, and saves. The pcbcraft-kicad skill says what has to be open and how to read the answer. Never apply piece by piece to see what happens: that is what the draft is for.

## What calls cost

The board is parsed once and shared by every call until the file changes, so many small questions in one script are cheap.

- **Cheap, fine in a loop of hundreds:** every `Board` and `Draft` method except `picture`, `unrouted`, `route`, `autoroute`, `improve`, `arrange`, `verify`, and `apply`, and the geometry tools of the same names. `d.summary()` and `d.refill()` fill the pours, which takes a tenth of a second, or a second or two on a large board with many pours, so call them when a route is done.
- **Half a second or more, call once and keep the result:** `geometry_dump` of a whole layer, and any picture. Go through shapes with `b.shapes(...)` instead of a dump.
- **From a tenth of a second to a few seconds for each net:** `d.route`. `d.autoroute` and `d.improve` take the time they are given. `d.arrange` needs a second for a few parts, and up to a minute for a hundred.
- **Seconds, never in a loop:** whatever runs KiCad: `export_2d` and the other exports, `b.unrouted()`, `d.verify()`, `d.apply()`, and ERC or DRC tests.
- **Pictures:** use `b.picture(...)`. `geometry_dump` with `format: "png"` draws a larger file and is several times slower. To show variants, render the base once and copy it: `let b = base; b.polyline(...); emit(b);`.

Try many candidates in one script and return the best ones. Do not make one tool call per candidate:

```rhai
// Where on a ring around a point a via of this net may go.
// Leave out diameter and drill to take them from the net class.
let b = board();
let net = ARGS.net ?? "SIG";
let at = [20.0, 20.0];
let legal = [];
for step in 0..24 {
    let angle = step.to_float() * PI() / 12.0;
    let place = [at[0] + 1.5 * angle.cos(), at[1] + 1.5 * angle.sin()];
    if b.check(#{ net: net, via: place, diameter: 0.6, drill: 0.3 }).ok { legal.push(place); }
}
let base = b.picture(#{ window: #{ xMin: 14, xMax: 26, yMin: 14, yMax: 26 } });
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
let pads = board().shapes(#{ source: "pad", net: net, layer: "F.Cu" });
for (pad, i) in pads {
    img.marker(pad.at, i + 1);
    if i > 0 { img.arrow(pads[i - 1].at, pad.at, #{ color: "cyan", width: "4px" }) }
}
img.label(img.to_mm([16, 16]), `Route ${net}: 1 → ${pads.len()}`, #{ text_size: "20px", color: "white" });
img
```

Without `kicad-cli`, draw on `b.picture()` instead. It shows copper and clearances. Other marks: `line`, `polyline`, `polygon`, `rect`, `circle`, `outline` (a shape's `occupied` outline, drawn exactly), and `label`. A style map can set `color`, `width` (`"3px"` or millimetres), `fill`, `opacity`, `dash`, and `text_size`. Shrink big pictures with `img.scale(1024)`.

## Calculating electrical parameters efficiently

Read the BOM once and compute in the script. Return a small map, not the BOM. `parse_value("4k7")` gives 4700, and `parse_value("100nF")` gives 1e-7.

```rhai
// needs: kicad-cli, schematic
let rows = parse_csv(export_bom());
let value = |designator| parse_value(rows.find(|row| designator in row.Designator.split(",")).Comment);
let top = value.call("R1");
let bottom = value.call("R2");
#{ ratio: bottom / (top + bottom), out_at_3v3: 3.3 * bottom / (top + bottom) }
```

When a validator covers the rule (`Divider`, `TimeConstant`, `ResistorPower`, `VoltageRating`), run it with `tests_single_run(#{ type_name: ..., spec: #{ ... } })` instead of re-deriving it. Each of its `findings` has `subtest`, `severity`, `message`, and where known `net`, `ref`, `at`, `value`, `limit`, and `unit`.

## Simulating a piece of the circuit

`schematic().circuit([...])` takes resistors, capacitors, inductors, and ferrite beads with their nets and values. Add what the rest of the world does: `c.voltage`, `c.current`, `c.load`, a cable as `c.resistor` and `c.inductor`, a clamp as `c.diode`, a load switch as `c.mosfet` with the nets that `s.pins("Q1")` shows. Then ask `c.transient`, `c.impedance`, or `c.gain`. Use it for 5 to 15 parts and a question that you can put into one sentence. When a formula or a validator gives the answer, take that. It needs the program ngspice.

```rhai
// needs: ngspice, schematic
let c = schematic().circuit(["C2", "C3"]);
c.set("C3", #{ esr: "5mΩ" });
c.voltage("reg", ["out", "GND"], 3.3);
c.resistor("track", ["out", "+3V3"], "20mΩ");
c.current("mcu", ["+3V3", "GND"], #{ step: ["50mA", "500mA"], at: "10us", rise: "100ns" });
let lowest = #{};
for value in ["22uF", "10uF", "5uF"] {                 // what is left of C2 under voltage
    c.set("C2", #{ value: value, esr: "5mΩ" });
    lowest[value] = c.transient(#{ time: "100us" }).signal("+3V3").min;
}
lowest
```

- The notes of a run list what the circuit leaves out. Pass them on, and say which values are guesses. Do not give more than two digits of a result.
- Try the values that are worst: the longest cable and the shortest, the highest supply, and a ceramic capacitor that loses by the voltage: `keeps: #{ "0V": 1, "12V": 0.5, "25V": 0.2 }`. With one share, such as half of its value, the peak of a hot plug is too low.
- `t.chart(["VIN", "I(L1)"], #{ levels: #{ "converter": "36V" } })` is a picture for the user, and `chart([#{ name, points }], ...)` lays variants over each other. For a decision take the numbers of `t.signal`: they are exact and cost less.
- When a limit has to hold after later changes too, write the same circuit as a test of the type `Simulation`, or `FrequencyResponse` for an impedance or a gain.
- When the first result surprises you, look at `c.parts`, and estimate the size with a formula.
- `script_api` with `object: "Circuit"` has all parts and their arguments.
- For a bipolar transistor, an op-amp, or a model of a manufacturer there is `spice_run`, which takes a netlist and knows nothing of the schematic. It comes last: see the [pcbcraft-spice](../pcbcraft-spice/SKILL.md) skill.

## Fields on the board

Five methods of a `Board` calculate what happens in its copper. The copper, the layers, and the nets come from the file, so the board needs its physical stackup and filled zones. `leftOut` in each answer says what was assumed and what is missing: pass it on.

| Method | Answers | Takes about |
|---|---|---|
| `b.impedance("RF")`, `b.impedance(["USB_P", "USB_N"])` | Impedance of a line or a pair as it is routed, by sections | 1 to 6 s |
| `b.inductance("U1.6", "GND")`, `b.inductance("U1", "GND")` | Nanohenries from a pad to a plane: a supply pin through its capacitors, a ground pin through its vias, a clamp with `through: "D1"` | 0.1 to 0.5 s for each pad |
| `b.current("+5V", #{ from: "J1", to: #{ "U2": 1.5 } })` | Voltage drop, warming, the densest place, the busiest via | 10 to 20 s |
| `b.heat(#{ "U2": 0.6 }, #{ ambient: 40 })` | How warm the board gets under parts | 7 to 15 s |
| `b.fields("CLK", #{ from: "U3", to: "U1" })` | What arrives of a fast signal and what comes back | 20 s to some minutes |

`b.inductance` needs no program, `b.fields` needs openEMS, and the others need Elmer. A draft gives a board with its proposed copper, so a loop can compare variants before anything changes:

```rhai
// needs: elmer
let b = board();
let ohms = #{};
for width in [0.25, 0.3, 0.35] {
    let d = b.draft();
    d.track(#{ net: "RF", layer: "F.Cu", width: width, points: [[5, 20], [15, 20]] });
    let own = d.as_board().impedance("RF");
    ohms[width.to_string()] = own.sections.find(|s| s.widthMm == width).ohms;
}
ohms
```

Ask `b.fields` with `run: false` first: it says how long it will take. A script has 300 s unless `timeout` says otherwise. When to use these, and how to judge the answers, is in the [pcbcraft-fields](../pcbcraft-fields/SKILL.md) skill.

Whether chips work together, such as address decoders and bus drivers, is a question for `ghdl_run`: see the [pcbcraft-ghdl](../pcbcraft-ghdl/SKILL.md) skill.

## Your own algorithm for finding alternatives

`parts_alternatives` applies fixed YAML rules. A script can query `parts_search` per BOM row, widen the query step by step (basic parts first, then all), and rank hits by its own score: stock, price, basic or extended, matching parameters. Return the top few per designator.

```rhai
// needs: kicad-cli, schematic, network
let out = #{};
for row in parse_csv(export_bom()).filter(|row| row["LCSC Part #"] == "") {
    let hits = parts_search(#{ supplier: "jlcpcb", query: row.Comment, basic: true });
    if hits.len() == 0 { hits = parts_search(#{ supplier: "jlcpcb", query: row.Comment }); }
    hits.sort(|a, b| (b.stock ?? 0) - (a.stock ?? 0));
    out[row.Designator] = hits.extract(0, 3).map(|hit| `${hit.part} ${hit.mpn}`);
}
out
```

## Complex geometric operations

Loop geometry queries instead of calling them one by one. Examples: scan a grid with `b.is_occupied` for the largest free spot, check every decoupling capacitor's distance to its IC with `b.distance`, or sweep a footprint along the edge. Draw the result so the user can check it.

```rhai
let b = board();
let spots = [];
for x in [15.0, 20.0, 25.0, 30.0, 35.0] {
    let spot = b.is_occupied([x, 30.0], #{ layer: ["F.Cu", "F.CrtYd"] });
    if !spot.occupied { spots.push([x, 30.0]); }
}
let img = b.picture();
for at in spots { img.circle(at, 1.0, #{ color: "lime", fill: true }) }
img.scale(800);
emit(#{ free: spots });
img
```

The full guide with longer examples is `script_api` with `object: "scripting"`, or `pcbcraft script api scripting`.
