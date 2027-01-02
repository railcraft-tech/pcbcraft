# Draft

[Scripting API](README.md)

The board with a proposal on it: new tracks, vias, and copper zones, moved parts, texts on the silkscreen, and old tracks taken away. Every new piece is checked against the board and against everything proposed before it, which `check` of a [`Board`](Board.md) cannot do. Use it to work out a route or a placement, to compare options, and to show the user a proposal.

A draft is a guide and a picture. It never writes to a KiCad file. Whoever edits the board works from `d.items()`. A draft that a script emits becomes that list.

```rhai
let d = board().draft();
// Above the pads of R1 and R2, from one SIG pad to the other.
let answer = d.track(#{
    net: "SIG", layer: "F.Cu", width: 0.25,
    points: [[19.175, 20], [19.175, 18.5], [23.175, 18.5], [23.175, 20]],
});
if !answer.ok { print(answer.violations[0]); }     // what is in the way, the gap, the gap needed
emit(d.summary("SIG"));
d.picture(#{ around: "SIG" })
```

A finished draft goes into the board with [`d.apply()`](#applyargs), as one undo step in the KiCad that has the board open.

A failing method throws the same map as a tool, a [`ToolError`](ToolError.md), with `tool` set to the member, for example `Draft.track`. A place that breaks a rule is not a failure: the answer says `ok: false`.

## Copies

A draft is a value, like a map. `let other = d;` makes a second draft that shares the board and goes its own way from there, which costs next to nothing. This is how to try variants:

```rhai
let start = board().draft();
start.via(#{ net: "SIG", at: [19.175, 18], diameter: 0.6, drill: 0.3 });
let front = start;
let back = start;
front.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 18]] });
back.track(#{ net: "SIG", layer: "B.Cu", width: 0.25, points: [[19.175, 18], [23.175, 18]] });
#{ start: start.items().len(), front: front.items().len(), back: back.items().len() }    // 1, 2, 2
```

A function gets a copy too, so what it does to the draft is lost. Call it like a method of the draft, and say `this` in it: then it changes the draft itself.

```rhai
fn escape(net, from, to) {
    this.track(#{ net: net, layer: "F.Cu", width: 0.25, points: [from, to] });
    this.via(#{ net: net, at: to, diameter: 0.6, drill: 0.3 });
}

let d = board().draft();
d.escape("SIG", [19.175, 20], [19.175, 18]);
d.items().len()    // 2
```

Or return the draft from the function: `d = add_vias(d);`.

## Changing the draft

`track`, `via`, `stitch`, and `move` answer at once. The change is kept only when it is legal. `force: true` keeps it anyway: the summary then lists what it breaks, and the picture marks it red. The answer has:

| Key | Meaning |
|---|---|
| `ok` | No rule is broken |
| `added`, `id` | Whether the change is in the draft now, and its number, or `()` |
| `violations` | What is in the way: `rule`, `gapMm`, `requiredMm`, `at`, and the object with its `net`, `ref`, and `pad`. `id` is that of a track or via of the board, as `unroute(#{ ids })` takes it, and `draft` the number of a change of this draft. For a part that is moved also `missingMm`, how much farther away the object would have to be |
| `cutsPours` | Pours of other nets it goes through. KiCad refills them around it |
| `narrowGaps` | Gaps to a track, via, or pad of the same net that are too narrow to be etched: `gapMm`, `requiredMm`, `at`, and the object. No rule of KiCad is about them, so `ok` does not count them. Make the two meet, or keep them apart. The width asked for is the least clearance of the board, or 0.1 mm without one |
| `customRules` | The project has [custom rules](../geometry.md#custom-rules) in a `.kicad_dru` file. The check follows them, and a violation of one has its name in `customRule` |
| `unreadRules` | Those about this change that pcbcraft cannot follow, such as a `length`, and `why`. Only `verify` and `apply` see them. Missing when there are none |

What is locked in KiCad stays, also with `force`. `move`, `move_all`, and `unroute` take `locked: true`, which changes it all the same and leaves its lock on. Ask the user first: somebody locked it on purpose. The change then has `locked: true` in `items()`, so it stays visible to whoever looks at the draft. Without that consent the user can unlock it in KiCad: select it, right-click, Locking > Unlock, and save the board.

### .track(args)

Add a track: `#{ net, layer, points, width, angle, snap, force }`, with two or more points `[x, y]`. Without `width` it takes the one of the net class. The answer is that of `geometry_check`, so it also has `connects`, the copper of the net that it touches.

Between the points the track runs as KiCad routes it. `angle` is the mode:

| `angle` | The track |
|---|---|
| `45`, the default | Horizontal, vertical, and diagonal pieces. A line at another angle gets a bend, and a right angle is cut by up to 1 mm, less where there is no room |
| `90` | Horizontal and vertical pieces |
| `"free"` | Straight from point to point, exactly as given |

So give the pads and the points to pass, not every bend. The first and the last point always stay, and so does a corner on a pad, via, or track of the net. Of the possible bends the smoothest legal one is taken. When none is legal, `violations` is about the smoothest. `candidate.points` in the answer and `points` in `items()` are the track as it really runs. `b.check` does not add bends: it checks the points it gets.

`snap: true` leads the first and the last point to the middle of the pad or via of the net that they are in. The pieces there move aside with them, so a line from a grid of your own keeps its angles.

A new piece that meets copper of its own net only at the rim breaks the rule `connection-width`, when the board sets a least connection width (Board Setup > Constraints) and does not ignore that check: KiCad's DRC reports such a neck too. End the track in the middle of the pad or via, or put a track from middle to middle. Pours are not looked at here: [`refill()`](#refill) finds the narrow places in them.

### .via(args)

Add a via through the whole board: `#{ net, at, diameter, drill, force }`. Without `diameter` and `drill` it takes those of the net class.

A via and the end of a track of the same net that are less than 0.001 mm apart become one point. Otherwise KiCad reports `track_not_centered_on_via`.

### .stitch(args)

Add a via at the nearest legal place to a point, for example a GND via beside a via of a signal that changes its layer: `#{ net, near, radius, diameter, drill, width, via_in_pad }`. It is at most `radius` away, 2 mm by default. With `from: "C19.2"` in place of `net` the via is for that pad.

The via goes where it is connected: on copper of its net, pours as they were last filled, or with a track of `width` to copper within `radius`. `undo()` takes back both. Copper on one layer is enough, although KiCad then warns (`via_dangling`). Its hole stays out of the pads of the net, unless `via_in_pad` is `true`.

```rhai
let d = board().draft();
let size = #{ diameter: 0.6, drill: 0.3 };
let signal = d.via(#{ net: "SIG", at: [21, 18] } + size);
let gnd = d.stitch(#{ net: "GND", near: signal.candidate.at, width: 0.25 } + size);
if gnd.ok { print(`${gnd.distanceMm} mm away, with a track: ${gnd.track != ()}`); } else { print(gnd.why); }
```

The answer is that of `via` with `distanceMm` and `track`, the answer about its track or `()`. When nothing was added, `why` says whether there is no legal place or nothing to connect the via to.

A via of the net near a pad can come to lie in a piece of the pour that the pad is not connected to, and the pad stays in `cutOff`. `from` connects that pad for certain:

```rhai
let d = board().draft();
let via = d.stitch(#{ from: "R1.2", diameter: 0.6, drill: 0.3, width: 0.25 });
#{ ok: via.ok, joins: via.joins }
```

The via then goes into copper that the pad is connected with, the pours as they would be filled now, or gets a track to that copper. When the pad is not connected with the largest part of its net, a place where the via reaches that part comes first, also when it is farther away. `joins` is how many pads the via connects with the pad, 0 when it reaches nothing new. `near` moves the search to another point, for example to one side of the pad. Without it the search begins in the middle of the pad.

With `beside` the call looks for the vias itself: every via of a signal that goes to a layer with another plane beside it and has no via of ground near by gets one, as far as there is room. That is the rule of the test `EMCValidator.return-path`, with one difference: between a plane of ground and one of a supply the test asks for a capacitor. This call lays a via of ground there too, but it does not stand for the capacitor, and the test goes on naming the place.

```rhai
let d = board().draft();
let done = d.stitch(#{ beside: true, net: "GND", radius: 1.0 });
for via in done.missing { print(`${via.net} at ${via.at}: the nearest is ${via.nearestMm} mm away`); }
#{ ok: done.ok, added: done.ids.len() }
```

`beside: true` is about all signals, `beside: ["SCL", "SDA"]` about some. `net` is the ground, without it the one with the most copper in pours. `radius` is how near the via has to be, 1 mm without it. `ok` says that none is `missing`, and `undo()` takes back all of them. After the routing there is often no room left, so rather ask the router for them: `return_vias` of [`route`](#routenet).

### .route(net)

Connect what is still open of a net, and find the way yourself: tracks around what is there, and vias where another layer is better. It works on what the draft and the board have of the net already, and it ends in a pour of the net as well as in a pad. Every piece keeps the same rules as `track` and `via`.

```rhai
let d = board().draft();
d.unroute("SIG");
let answer = d.route("SIG");
#{ ok: answer.ok, vias: answer.vias, mm: answer.lengthMm }
```

`d.route(#{ net, ... })` takes these too:

| Argument | Meaning |
|---|---|
| `from`, `to` | Connect only two places: a pad as `"R1.1"`, or a point `[x, y]` in a pad, track, or via of the net. With `from` alone, that place to the rest of the net |
| `width`, `diameter`, `drill` | Instead of the sizes of the net class |
| `neck` | How narrow the track may get within 1 mm of its own pads, where the full width does not fit. Without it, the least track width of the board, when it has one |
| `layers` | The layers for tracks. Without it, all but the planes: inner layers that pours mostly cover and that have no tracks yet |
| `vias` | `false` for none |
| `via_in_pad` | `true` when a via may be in a solder pad. Ask first: such vias have to be filled and capped |
| `push`, `keep` | `push: true` moves tracks and vias of other nets out of the way and connects those nets again. `keep` is a list of nets that stay |
| `spacing` | Distances in mm that this run keeps from certain nets, more than the rules ask for: see [below](#distances-of-one-run) |
| `avoid_pours` | `true`: never through a filled area of another net. Or the names of the nets whose pours stay whole. `false`: a cut costs nothing. Without it, see [below](#pours-of-other-nets) |
| `cost` | What a bend, a via, a layer, or a place costs: see [below](#what-a-way-costs) |
| `bundles`, `pitch` | Nets that run side by side: see [below](#nets-side-by-side) |
| `return_vias` | `1.0`: a via of ground within 1 mm of each via of a signal that needs one: see [below](#vias-of-ground-beside-signals) |
| `time` | Seconds at most, 60 without it |

The answer has `ok`, how many pieces it `connected`, `lengthMm`, `vias`, `widthsMm`, the `ids` of the changes, and `outOfTime`. All of it is one step for `undo`. What it could connect stays also when the rest finds no way, but in an attempt it is all or nothing.

`missing` has an entry for each part of the net that is still alone:

| Key | Meaning |
|---|---|
| `pads` | The pads in that part |
| `violations` | What is in the way: each object once that the cheapest way through copper of others would come too close to, with the worst gap. `missingMm` says how much farther away it would have to be. `moveTo` is there for up to three vias: `at`, the nearest legal place where the via is out of the way, and `distanceMm`. Its tracks have to follow |
| `movable` | All of it is tracks and vias that `push: true` could move. When not, a part has to move, or the net needs another layer, a narrower track, or a smaller via |
| `ends` | Where that way begins and ends |
| `why` | In place of these three, when nothing is known: the time was over, or there is no way even through copper of others |

`hints` is there when the net stays open and the board does something that the run was not allowed to do: many of its vias are in solder pads while `via_in_pad` is off, or most vias or tracks of the net class are smaller than the sizes that were tried. For other sizes start the draft with [`rules`](Board.md#draftitems). This is often the reason for an open net, and no search finds it.

The route keeps to the [custom rules](../geometry.md#custom-rules) too: the layers and vias that they allow, their widths, and their clearances. When there are any, `forbidden` lists the layers and vias that they close to this net, and `unreadRules` the rules about it that pcbcraft cannot follow. Look there first when no way was found. It goes around a courtyard or an area in which a rule forbids tracks or vias, and stays in the one area outside of which a rule forbids them. Two things are not planned: a rule that allows a net in several areas only, and a width or a clearance that holds only for tracks in a courtyard or an area. A way that breaks such a rule is turned down in the end.


Without `push`, nothing of other nets is touched, but a new track may cut their pours. `cutOff` in the summary says so.

#### Pours of other nets

A track through a filled area of another net divides it, and the current of that net then takes a longer way. Without `avoid_pours` the router pays for each millimetre in the pour of a net that has most of its copper on that inner layer, such as a supply plane, about as much as for four outside. So it goes another way when there is one at that price. Ground on the outer layers, which every track cuts, costs nothing, and neither does a pour of a net that has a larger one elsewhere. On a dense board the ways around such a plane take more vias and more time. `avoid_pours: false` switches that off.

With `avoid_pours: true` a connection without another way is not made, and `violations` in `missing` has the rule `pour` with the net whose pour is in the way. On a board with ground poured over the outer layers that is nearly every connection, so name the nets there: `avoid_pours: ["VCC"]`.

#### Distances of one run

`spacing: #{ "*USB_*": 0.65 }` keeps the new tracks and vias of other nets 0.65 mm away from every net with such a name, and those of such a net away from all others. Nets that match the same pattern keep only their usual clearance to each other, so a pair stays a pair. The patterns are those of the net classes in KiCad: `*` and `?` stand for any letters, and a pattern has to match the whole name, with its sheet: `/usb/USB_DP` needs `*USB_*`. The larger of two distances counts.

It is a wish of this run, not a rule of the board. Copper that is closer already is no violation, `check` and `verify` know nothing about it, and within 1 mm of its own pads a track may come as close as the rules allow. When there is no way with that distance, `violations` in `missing` has the rule `spacing`.

```rhai
let d = board().draft();
d.unroute("SIG");
let answer = d.route(#{ net: "SIG", spacing: #{ "GND": 0.4 }, avoid_pours: true });
answer.ok
```

#### What a way costs

The router takes the way that costs least. `cost` changes the prices of this run:

| Key | Meaning |
|---|---|
| `bend` | A bend of 45 degrees costs as much as so many mm of track: 0.1 without it. One of 90 degrees costs a little more than two of them |
| `via` | The same for a via: 1.5 without it |
| `layers` | How many times dearer a track is on some layers, 1 to 100. To prefer one layer, make the others dearer |
| `avoid` | A list of places that a way goes around unless that is longer by a factor: `#{ at: [x, y], radius, factor }`. Unlike a keepout, it cuts no pad off |

Fewer bends and vias look calmer and take more room. On a dense board more nets stay open with high prices.

```rhai
let d = board().draft();
d.unroute("SIG");
let choke = #{ at: [20, 25], radius: 2, factor: 4 };
let answer = d.route(#{ net: "SIG", cost: #{ bend: 0.8, via: 3, layers: #{ "B.Cu": 1.5 }, avoid: [choke] } });
answer.vias
```

#### Nets side by side

`bundles: [["SDA", "SCL", "INT"], ["*CC1", "*CC2"]]` lets the nets of each list run beside each other, as somebody would draw a bus, instead of each on its own shortest way. The names can be patterns, as for `spacing`. `pitch` is the distance between the middles of two tracks, in mm: one number, or one for some layers, `pitch: #{ "In3.Cu": 0.4, "F.Cu": 0.5 }`. Without it, or where it is too small, they are as close as the rules allow. It is met to within one step of the grid, which is 0.025 to 0.2 mm.

A net of a bundle pays about twice as much where it runs beside none of the others, so it leaves them where it has to, such as at its pads. This is about looks and order. It is no pair: nobody looks at the length, and the nets couple more, so keep fast ones out of it.

`d.route` with `bundles` brings the net to tracks of the others that are there already. `d.autoroute` brings all of them together, which works best when none of them has tracks yet.

With `push`, the answer also has:

- `moved`, the nets that got other tracks. They are connected as before, with the width and the via that most of their copper had.
- `dropped`, the numbers of the changes of the draft that gave way. `undo` does not bring them back, so route on a copy when you may want that.
- `shorter`, those of the `moved` nets that have over 0.5 mm less track than before, with `net` and `byMm`. They are connected, and that is all a router asks. But a second way of a supply can be gone, or a track that ends nowhere on purpose. Put a net into `keep` that has to stay as it is.

Locked tracks, groups, tuned tracks, vias that no track goes to, such as those between two pours, and copper that no pad is connected to stay where they are. So do the nets for which neither a net class nor a track of their own says how wide they are.

A router knows distances, not circuits. Route by hand, or in a set order with `layers` and `width`, what needs a certain way: switching nodes, sense lines, pairs, clocks, and high currents.

#### Vias of ground beside signals

The current of a signal returns in the plane beside its track. When the signal goes to a layer with other planes beside it, that current needs a via of ground close to the via of the signal. With `return_vias: 1.0` the router puts such a via only where one of ground is within 1 mm already, or fits, and lays both together:

```rhai
let d = board().draft();
let done = d.autoroute(#{ nets: ["SIG"], return_vias: 1.0, time: 20 });
#{ ok: done.ok, ground: done.returnVias.vias, missing: done.returnVias.missing }
```

Between two layers beside the same plane no via of ground is needed, and none is laid. Vias of supplies and of ground itself get none either. The ground is the net with the most copper in pours, and its vias are as large as its net class says. While the router works, `push` moves none of them.

`returnVias` in the answer has the `net`, how many `vias` came, and `missing`: vias of these nets that have none and get none, for example those that were there before, with `net`, `at`, and `nearestMm`. A net can stay open that would find a way without this wish. The rule is that of the test `EMCValidator.return-path`. Between ground and a supply the test asks for a capacitor beside the via, and that is yours to place.

### .autoroute(args)

Connect many nets: `#{ nets, keep, layers, vias, via_in_pad, push, spacing, avoid_pours, cost, bundles, pitch, return_vias, time }`. Without `nets` it takes all that are open. It moves tracks of other nets unless `push` is `false`. The sizes are those of the net classes. [`spacing`](#distances-of-one-run), [`avoid_pours`](#pours-of-other-nets), [`cost`](#what-a-way-costs), [`bundles`](#nets-side-by-side), and [`return_vias`](#vias-of-ground-beside-signals) are those of `route`.

First each net has its turn. When much is missing after that, the router plans all nets together: each takes its best way, also through others, and places that several want get dearer until they agree. Then it lays that plan and connects what is left. The better of both results stays.

```rhai
let d = board().draft();
d.unroute("SIG");
d.unroute("GND");
let answer = d.autoroute(#{ keep: ["VCC"], time: 20 });
#{ connected: answer.connected, open: answer.open.map(|one| one.net) }
```

- The answer has `connected`, the names of the nets that are whole, `open`, one entry with `net`, `connected`, `missing`, and maybe `forbidden` and `unreadRules` for each of the others, and `moved`, `dropped`, `shorter`, `lengthMm`, `vias`, `ids`, and `outOfTime` as above.
- `crowded`, when nets stay open after such a plan, names the places that several nets still want: `at`, `layer` or `vias: true`, and `nets`, the worst first. There something has to move, or a net needs another layer.
- A net that was whole before is whole after it, also when a new track cuts its pour or the thermal bridges of a pad. A connection for which that cannot be done is not made. For that a net in `keep` may get a track more, but none of its own is moved. With `push: false` nobody looks after the pours of others.
- `hints`, when nets stay open, says what the board does and this run did not, as for `route`. Read it before you give the run more time.
- It takes 300 seconds at most, or `time`. On a board that is nearly full it uses all of it, because it goes on trying other orders. The script needs a time limit that is longer (`--timeout`, or `timeout` of `script_run`).
- A tenth of the time is kept for `missing` of the open nets, which says what is in the way of each. An entry that got none says so in `why`: then ask `d.route(net)` on the result.
- The same draft gives the same result, unless the time runs out.

### .improve(args)

Connect what `autoroute` left open, by making room for it: `d.improve()`, or `d.improve(#{ parts, stay, within, ... })` with the keys of [`autoroute`](#autorouteargs), such as `nets`, `keep`, `layers`, and `time`. It places and routes in turns:

1. It takes a net that is open, and looks for the places where its cheapest way is too narrow.
2. It tries steps there: only to route the net, to take the tracks and vias around the place away, or to move or turn a small part beside it. After each step it routes the net, puts back what still has its place, and routes the rest again, as wide as it was.
3. The first step that leaves fewer connections open stays, and it begins again. When no step does, another net may stay open instead, as long as those nets were not open together before. The way out can begin there. The best draft on the way is the result.

A step that leaves another net with less track than before is tried once more with that net left alone, and stays only when nothing better is found. The answer names such a net in `shorter`.

```rhai
let d = board().draft();
d.unroute("SIG");
d.autoroute(#{ time: 20 });
let answer = d.improve(#{ within: 0.5, stay: ["C1"], time: 20 });
#{ ok: answer.ok, moved: answer.parts, open: answer.open }
```

| Argument | Meaning |
|---|---|
| `parts` | The parts that may move, as names or patterns such as `"C*"`. Without it: resistors, capacitors, inductors, and beads (`R`, `C`, `L`, `FB`) without holes, up to 4 mm long. Others, such as lamps, buttons, and plugs, only when you name them |
| `stay` | Parts that stay, whatever `parts` says. Locked parts always do |
| `within` | How far a part may be in the end from where it is now, in mm: 1 without it, and 0 for only turning it |

`push: false` is not for it, because it has to move tracks. With `keep` it leaves the tracks of a net alone.

| Key | Meaning |
|---|---|
| `ok` | None of the nets is open any more, and the draft breaks no rule. `open` names the other nets. What is in their way says `d.route(net)` on the result |
| `violations` | The rules that the draft breaks, also those that it broke before, each with the number of the `change` |
| `hints` | What the board does and this run did not, when nets stay open, as for `route` |
| `before`, `after` | How good the draft was and is: `missing`, the connections that are still to be made on the whole board, `lengthMm` of all tracks, and `vias`. Fewer missing ones count first, then length and vias, a via as 1.5 mm |
| `steps` | What it did, in this order: `net`, `did` (`route`, `clear`, or `move`), and `open`, the nets that were open after it. `clear` has `at` and `radiusMm`, `move` has `ref`, `from`, and `to` |
| `parts` | The parts that are somewhere else now, with `at`, `rotation`, `side`, and `movedMm` |
| `moved`, `dropped`, `shorter` | As for [`route`](#routenet) with `push` |
| `narrower` | The nets among them that are not as wide as before somewhere |
| `lengthMm`, `vias`, `widthsMm`, `ids` | What is new, with the length for each width |
| `tried`, `outOfTime` | How many steps were tried, and whether there was more to try |

Run `autoroute` first. It connects many nets at a time, and this one takes them one by one, seconds for each on a dense board. On a board of 231 parts and six layers, `autoroute` left five connections open, and two after another 90 seconds. From the same five `improve` connected all in 85 seconds, and moved one capacitor by 0.5 mm.

It knows distances, not circuits. A capacitor stays within `within` of its pin, but nobody asks whether that is still near enough, so look at `parts` and keep `stay` for a crystal, a feedback divider, and what else has to be where it is. All is one step for `undo`, but like after `autoroute`, tracks of the draft that gave way do not come back. Pairs are routed as two nets, so name them in `keep`.

A step may take 6 % of `time`. The same draft gives the same result as long as no step needs more than that. On a large board it takes a lot of memory: 5 GB for one of 100 × 50 mm with four layers and ten sizes of tracks. When there is more to a board than that, fewer steps are tried at the same time.

### .fix_corners(args)

Cut off sharp corners of tracks, those of the board and those of the draft: `#{ nets, angle }`. `angle` is the largest bend that stays, 45 degrees without it. Without `nets` it looks at all of them. It takes what the test type [`RoutingAngles`](../tests.md#types) reports: bends in the open, not those on a pad, a via, or a pour of the net, nor those where more than two tracks meet. Locked tracks, groups, arcs, and corners between tracks of two widths stay.

```rhai
let d = board().draft();
let answer = d.fix_corners(#{ nets: ["SIG"] });
#{ fixed: answer.fixed.len(), left: answer.left.map(|corner| corner.at) }
```

`fixed` lists the corners with `net`, `layer`, `at`, `degrees`, and the `id` of the new track that is there instead. `left` has those without room for a cut of 0.25 mm, with `violations` that say what is in the way. One track with corners replaces the two that met. `undo` takes back all of it, but does not bring back tracks of the draft that were replaced.

### .widen(args)

Give the tracks of a net a larger width, piece by piece: `#{ net, to, layers }`. `to` is the width they should have, in millimetres. Without `layers` it takes those on all copper layers. It changes the tracks of the board and those of the draft, and never makes one narrower. Where two wide ends of the net would only just touch, or leave a gap that nobody can etch, they stay narrower as well.

```rhai
let d = board().draft();
let answer = d.widen(#{ net: "+5V", to: 1.5 });
for place in answer.narrow {
    print(`${place.widthMm} mm on ${place.layer} from ${place.from} to ${place.to}`);
    print(place.inTheWay);
}
```

Where there is no room for `to`, a track is as wide as the rules allow, in steps of 0.05 mm. A wide piece between two narrow ones is left out when it would be shorter than it is wide. Beside a pad that is soldered the track is not wider than the pad: a wide one would draw the heat out of the joint. Vias are not looked at, so ask `b.current` afterwards whether they carry the current. A pour carries more than any track, so take a [zone](#zoneargs) when there is a free area.

| Key | Meaning |
|---|---|
| `ok` | All of the net is as wide as `to` |
| `ids` | The new tracks. `undo` takes back all of them in one step, but does not bring back tracks of the draft that were replaced |
| `leastMm` | The narrowest track that the net has now on these layers |
| `lengthMm` | `asWide` and `narrower`: how much of the length has the width, and how much has not |
| `narrow` | The places that stayed narrow, the narrowest first, at most 20 of the `narrowPlaces`: `layer`, `from`, `to`, `lengthMm`, `widthMm`, and `inTheWay` |
| `stays` | Tracks that it may not change, with the reason in `why`: `locked`, `in a group`, `part of a length tuning pattern`, or `arc` |

`inTheWay` is a list like `violations`, for the narrowest piece at the width `to`. `missingMm` says how much farther away each thing would have to be. The rule `pad-width` stands for the pad of the net itself: `gapMm` is how wide the track can be there.

### .keepout(args)

Keep an area free while you plan: `#{ points, layers, temporary: true }`, with three or more corners. It is on every copper layer when `layers` is left out. New tracks, vias, and moved parts of this draft that come into it break the rule `keepout`, `route` and `autoroute` go around it, and `d.as_board().find_free(...)` finds no place in it. Pours go through. What the board has there already stays.

It is never written to the board, by `apply` neither. That is what `temporary: true` says, and it has to be there. A keepout that stays is drawn in KiCad, as a rule area. In the picture it is a dashed outline, and `remove(id)` opens the area again.

```rhai
let d = board().draft();
// The place for a part that comes later.
let closed = d.keepout(#{ points: [[20, 21], [22, 21], [22, 23], [20, 23]], temporary: true });
let way = #{ net: "GND", layer: "F.Cu", width: 0.25, points: [[21, 20.8], [21, 22]] };
emit(d.track(way).violations.map(|one| one.rule));     // with "keepout" in it
d.remove(closed.id);
```

### .zone(args)

Add a copper zone: `#{ net, layer, points, priority }`, with three or more corners. `layers` instead of `layer` takes several. It is filled around everything that is there, so it breaks no rule. `d.refill()` and `zones` in the summary say what comes of it.

| Argument | Meaning |
|---|---|
| `priority` | Where zones of different nets overlap, the one with the higher number is filled first. Without it, one more than the highest zone of another net under it, so the new one is there |
| `name` | The name of the zone in KiCad |
| `clearance`, `min_width` | In mm |
| `pads` | How pads of the net are connected: `"solid"`, `"thermal"`, `"thermal_through"` (thermal for through-hole pads, solid for the others), or `"none"` |

What is left out is as in a zone of the same net, or else as in the first zone of the board. The answer says what it is.

```rhai
let d = board().draft();
let zone = d.zone(#{ net: "SIG", layer: "B.Cu", points: [[18, 17], [24, 17], [24, 19], [18, 19]] });
let filled = d.summary().zones[0].filled[0];
#{ priority: zone.priority, islands: filled.islands, areaMm2: filled.areaMm2 }
```

`apply` writes a zone only to [a board that is not open](../kicad.md#a-board-that-is-not-open). When KiCad has the board open, it refuses the draft: close the board there and apply again, or draw the zone by hand.

### .text(words, args)

Print a text on the board, for example the name of a signal beside its test point: `#{ at, layer, rotation, height, stroke, align }`. Only `at` has to be there.

| Argument | Meaning |
|---|---|
| `at` | Where the text is. Its middle in height is there, and across what `align` says |
| `layer` | `"F.SilkS"` without it. Also `"B.SilkS"`, where the text is mirrored as it has to be, the fab layers, and layers for notes such as `"Cmts.User"` |
| `rotation` | In degrees |
| `height`, `stroke` | Of the letters, in mm. 1 and 0.15 without them |
| `align` | `"left"`, `"center"`, or `"right"`. The middle without it |

A text breaks no rule, so it is always added. `covers` in the answer lists what it would be printed on or too near to, each with `what`, `ref`, `pad`, `text`, `at`, and `gapMm`:

- `pad`, `hole`, `text`, or `line`: a fabricator cuts the print off where a pad is, and two texts on each other cannot be read. `gapMm` is 0 when the text lies on it. Otherwise it is nearer than the clearance of the silkscreen in the board setup (`min_silk_clearance`), which `verify` would report.
- `body`: the part `ref` on the same side stands on the text, so nobody can read it once the board is assembled. Its body is the box around its drawing on the fabrication layer, or else on the silkscreen.

So look for a place where `covers` is empty. A try takes some milliseconds and `verify` some seconds, so call `verify` once, when everything is in its place:

```rhai
let b = board();
let d = b.draft();
let pad = b.pad("R1", 1).at;
for dy in [-3, 3, -5, 5] {
    let name = d.text("SIG", #{ at: [pad[0], pad[1] + dy], height: 0.8, stroke: 0.12 });
    if name.covers.is_empty() { break; }
    d.undo();
}
d.items()
```

The size of a text is that of its letters, and a letter counts as a box. So a gap at a round corner of a letter is a little wider than `gapMm` says. Around a text with letters beyond ASCII, or with a bar over some of them, the box has room to spare.

On a board that is open in KiCad, `apply` changes texts and lines there. Only an older [bridge](../kicad.md#the-kicad-bridge) that `PCBCRAFT_KICAD_BRIDGE` names, before version 0.2, cannot do that.

### .line(args)

Print straight lines through two or more points: `#{ points, layer, width }`. The layers and `covers` are those of `text`, and the width is 0.15 mm without it. The first point once more at the end closes a frame.

### .set_text(which, args)

Change a text of the board: `#{ at, rotation, height, stroke, hidden }`. What is left out stays as it is. `which` is `"R1.Reference"`, or a `textId` of [`b.texts`](Board.md#textsfilter). The place and the rotation are those on the board, not those in the footprint. The answer has `covers` too. The lines of its own part count as soon as the text gets another place, rotation, or height.

```rhai
let d = board().draft();
d.set_text("R1.Reference", #{ hidden: true });
let moved = d.set_text("R2.Reference", #{ at: [30, 25], rotation: 90 });
emit(moved.covers);
d.picture()
```

A text of a part goes along when the part moves, whichever of the two comes first in the draft. The words stay: a reference and a value come from the schematic.

### .erase(ids)

Take texts and lines away that belong to no part, by one id or a list of them. The ids of texts are in `b.texts()`. Those of lines have the shapes: `b.shapes(#{ source: "graphic", layer: "F.SilkS" })`. A text of a part is hidden with `set_text` instead.

### .move(reference, args)

Move a footprint: `#{ at, rotation, side, locked, force }`. What is left out stays as it is. The rotation is in degrees, as KiCad shows it. `side` is `"front"` or `"back"`. A part that changes it is turned over about its own position, as with the flip command of KiCad.

Its pads and holes are checked like copper, and its courtyard may touch others but not overlap them (`courtyard-overlap`). When the project makes KiCad's checks "PTH inside courtyard" and "NPTH inside courtyard" errors, no hole of a part may be in the courtyard of another one either (`hole-in-courtyard`). `ownPad` in a violation is the pad of the moved part. A rule area in the footprint, such as the keepout of an antenna, goes with the part and to the other side with it. What it forbids and what lies there already is a violation `keepout`, with the track, via, or pad that is in it. `looseTracks` lists the tracks and vias that no longer reach their pad: they stay where they are. `coversPrint` lists the texts and lines of others that the part would lie on, as in [`text`](#textwords-args). They break no rule. `overlaps` lists the parts, with `ref` and `at`, that it lies on without breaking a rule, because one of the two has no courtyard in its footprint. KiCad's DRC says nothing about them either. In place of the courtyard the box around its pads and its drawing counts. An overlap of some tenths of a millimetre can be fine, because a courtyard has room to spare. `stuck` is `()`, or says why KiCad's API cannot make this move: see [Moving parts](../kicad.md#moving-parts). The move stays in the draft, to plan with it, but `apply` refuses it. Then the user has to move the part by hand.

Moves are checked one after another. So first move the part that is in the way, and then the one that takes its place. A later move of the same part replaces the earlier one.

### .find_place(reference, args)

The nearest places where `move` would take a part, with the draft as it is: moved parts, new tracks, and what was taken away. The same as [`Board.find_place`](Board.md#find_placereference-args).

```rhai
let d = board().draft();
d.unroute(#{ part: "R1" });
let found = d.find_place("R1", #{ near: [20, 17], count: 1 });
if !found.places.is_empty() { d.move("R1", #{ at: found.places[0].at }); }
d.summary().parts
```

### .via_places(args)

How many places for a via each pad has with the draft on the board, as [`b.via_places`](Board.md#via_placesargs) says it. Move parts, ask with `tracks: false`, and compare `total` with that of the board.

### .move_all(moves, args)

Move several footprints at once, all or none. Only the places where they end are checked, so two parts can change places:

```rhai
let b = board();
let d = b.draft();
let answer = d.move_all([
    #{ ref: "R1", at: b.part("R2").at },
    #{ ref: "R2", at: b.part("R1").at, rotation: 180 },
]);
#{ ok: answer.ok, moved: answer.parts.map(|part| part.ref) }
```

Each entry has `ref` and the keys of `move`. The moves of `items()` can be given as they are. `#{ force: true }` as the second argument keeps them although they break a rule. The answer has `ok`, `added`, and `violations`, where `ownRef` is the moved part that is in the way, and `parts` with `ref`, `at`, `rotation`, `side`, `id`, `cutsPours`, `looseTracks`, and `stuck` for each. `undo()` takes back all of them.

### .arrange(args)

Better places for several parts together. It moves and turns the named parts, makes them change places, and keeps what shortens their connections and meets your wishes. All other parts stay. The result passes the check of `move_all`, no part lies on one without a courtyard (`overlaps` of `move`), and one `undo()` takes it back.

```rhai
let d = board().draft();
let answer = d.arrange(#{
    parts: ["R1", #{ ref: "R3", within: 3, rotation: [0, 90] }],
    wishes: [#{ ref: "R3.1", near: "R1.1", within: 4 }],
    time: 10,
});
#{ ok: answer.ok, terms: answer.terms, unmet: answer.wishes.filter(|wish| !wish.ok) }
```

| Argument | Meaning |
|---|---|
| `parts` | References, or maps with `ref` and any of the next five keys. Beside `parts` these keys count for all parts that do not say it themselves |
| `side` | `"same"` (without it), `"any"`, `"front"`, or `"back"` |
| `rotation` | One or several angles in degrees. Without it the four right angles from the one that the part has |
| `within` | How far its position may be from where it is now |
| `window` | Where its position may be: `#{ xMin, xMax, yMin, yMax }`. Without it, on the board |
| `locked` | `true` moves a locked part too |
| `wishes` | `#{ ref, near, within }`: pad `"C12.1"` is at most `within` mm from pad `"U1.23"` or from `[x, y]`, between the middles. With `"C12"` alone it is the pad on the net of the other one, or the position of the part |
| `weights` | What a millimetre of a net costs, by name or pattern: `#{ "USB_*": 3, "LED?": 0.3 }`. Others cost 1. A net with a pour over half of the board costs nothing, because it is connected everywhere |
| `step` | Positions are multiples of it, 0.05 mm without it |
| `time` | Seconds, 60 at most without it. A few parts take one or two |
| `force` | Keep the result although a part breaks a rule |

The answer has the keys of `move_all`, and:

- `terms`, each with `beforeMm` and `afterMm`: `connections`, the estimated length of the counted nets, half of the way around the pads of each; `wishes`, how much is missing of them in all; `moved`, how far the parts went.
- `wishes`, one entry for each, with `ok`, `beforeMm`, and `distanceMm`. One that is not met is no violation.
- `outside`, the parts that found no legal place on their side, at their angles, or in their window, and stayed where they were.
- `uncounted`, the nets that cost nothing, `tried`, the number of moves, and `outOfTime`.

A part whose new place breaks a rule goes back. One that broke a rule before and stays is in `violations`, so `ok` is `false` although nothing got worse.

Tracks do not move along: they are in the way of other nets, and those that lose their pad are in `looseTracks`. For a new placement take the tracks of the parts away first (`d.unroute(#{ part: "R1" })`), and route after it. It knows lengths, not circuits: name wishes for decoupling capacitors, crystals, and feedback dividers, and leave out what has to stay in a certain order, such as a switching regulator.

Use it for parts that have no good place yet, or that had to make room. It does not make a finished placement easier to route, because it does not know where vias and tracks need room. On a dense board of 186 parts, with all tracks taken away, `autoroute` left about as many connections open after it as with the placement by hand. Of 33 capacitors there, 21 were within 2 mm of their pin. It brought that to 32 with a wish for each, and to 19 without wishes.

The same draft gives the same result, unless the time runs out.

### .unroute(what)

Take tracks and vias of the board away, to route a connection anew or to make room for another one. The rest of the draft no longer sees them.

| `what` | Takes away |
|---|---|
| `"SIG"` | All tracks and vias of a net |
| `#{ at: [21, 24] }` | The stretch at this point, from one pad or branch to the next, over vias. `net` and `layer` say which one where tracks cross |
| `#{ pad: "R1.2" }` | The stretches that end at this pad, and those of any other net that lie on it. A pad that got a new net from the schematic still has the tracks of the old one |
| `#{ part: "R1" }` | The same for all pads of this part |
| `#{ ids: [...] }` | Exactly these, by their ids in KiCad. A [`Shape`](Shape.md#id) of a track or via has its `id` |

`locked: true` beside one of these keys takes those that are locked as well.

A via goes with its track when nothing else needs it. Where more than two things meet at a via, it is a branch: tracks, the pad around it, and a pour of its net. So when the track of a neighbour goes to the same via in a ground plane, this track and the via stay. With `pad` and `part`, a track that stops within 0.5 mm of the pad and meets nothing goes as well. Such tracks are left when a part gets a footprint with smaller pads.

A point up to 0.5 mm beside a track means that track, so the place of a violation says what to take away:

```rhai
let d = board().draft();
let way = #{ net: "GND", layer: "F.Cu", width: 0.25, points: [[21, 23], [21, 27]] };
let hit = d.track(way).violations[0];                  // a track of SIG
let old = d.unroute(#{ net: hit.net, at: hit.at });
emit(d.track(way).ok);                                 // true
emit(d.summary().opens);                               // ["SIG"], which needs another way now
#{ tracks: old.tracks, vias: old.vias, lengthMm: old.lengthMm }
```

The answer always has all of these keys:

| Key | What it says |
|---|---|
| `ok` | Always `true`. What cannot be found is an error |
| `added`, `id` | Whether something was taken away, and the number of this change. `false` and `()` when there is nothing left to take |
| `nets`, `tracks`, `vias`, `lengthMm` | What was taken: the nets, how many tracks and vias, and the length of the tracks |
| `alsoAt` | The other pads to which it led, such as `["J2.1"]`. The pads that you named are not in it, and for a whole net it is empty. Look here before you take the tracks of a part away for good: these pads lose a connection too |
| `looseNear` | The ends that stopped beside a pad: `pad`, `at`, `layer`, and `gapMm`, the gap between the copper of both |
| `otherNets` | The nets of copper that was on a pad of another net |
| `stays` | What belongs to the choice and stays on the board, one entry for each net and reason: `net`, `why`, `tracks`, `vias`, `lengthMm`, `at`, the place of one of them, and all their `ids` |

`why` in `stays` is `locked`, `part of a length tuning pattern`, or `in a group`. Only a lock gives way to `locked: true`: KiCad deletes a whole pattern with any piece of it, and cannot put a track back into its group.

For copper that the draft itself added use `remove`.

### .undo()

Take back the last change, for `move_all` all of its parts. Returns its number, or `()` when there is nothing left.

### .remove(id)

Take back one change by its number. The other numbers stay the same, and a number is never used again.

## Attempts

An attempt is a block of changes that stays whole or not at all. The first change that does not fit ends the block and takes back what it did, so one script can try many ways:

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
d.choose();                          // the best one that fits
emit(d.report());
d.picture(#{ attempts: true })
```

The report of this script:

```text
4 attempts: 3 fit, 1 do not. On the draft: 1.
  y=28.0  kept     17.75 mm, 0 vias, 0.857 mm to spare
  y=26.0  fits     17.75 mm, 0 vias, 0.356 mm to spare
  y=18.5  fits     21.53 mm, 0 vias, 0.356 mm to spare
  y=22.0  blocked  piece 1, track of SIG on F.Cu: via of GND at [26.00, 21.88], 0.575 mm too close, and 2 more
```

In the block use the draft that the function is given, here `t`, not `d`. A mistake, such as a net that does not exist, is an error of the script and not a failed attempt. The draft is then as it was before the block.

### .attempt(name, function)

Run one block. `d.attempt(name, options, function)` takes:

| Option | Meaning |
|---|---|
| `joins: "SIG"` | The attempt fits only when all pads of the net, or of each net in an array, are connected at the end, by tracks or by the pours as they were last filled |
| `keep: false` | Take the changes back even when they fit, to compare with others and use `choose` |

It returns what became of the block: `ok`, `name`, `pieces`, the number of its changes, and `result`:

| `result` | With |
|---|---|
| `kept`, `fits` | `lengthMm`, `vias`, `smallestMargin`, `brokenRules`, which counts what `force` let through, and `opens`, the nets it took tracks from and left in more pieces than on the board. `fits` means that it is not on the draft |
| `blocked` | `blockedAt`, the number of the piece that did not fit, `change`, that piece, and `obstacles`, up to three, with `what`, `rule`, `at`, and `missingMm`. `missingMm` of the attempt is the largest: how much farther away the piece would have to be |
| `rejected` | `reason`, from `t.reject` |
| `not joined` | `net` and `separate`, the groups of pads that are still apart |

An attempt can hold another one with `t.attempt(...)`. A failed inner attempt does not end the outer one.

### .variants(functions)

Try every function of a map from the same state and keep none: `d.variants(#{ joins: "SIG" }, #{ front: |t| { ... }, back: |t| { ... } })`. The options come first and can be left out. It returns the results of `attempt` as an array, in alphabetical order.

Write the map out as above. For variants made in a loop call `attempt` with `keep: false`: functions that a loop puts into a map [all see the last value](language.md#functions-made-in-a-loop) of the loop variable.

### .choose(name)

Put an attempt that fits on the draft, and return its result. `d.choose()` takes the best one: no broken rule, then no net left open, then the fewest vias, then the shortest, then the one with the most room. It returns `()` when none fits. The pieces are checked again, and it is an error when they do not fit any more. `undo()` then takes back one step after the other, as they were made in the attempt.

### .reject(reason)

End the attempt because its result is not good enough, though it is legal: `if t.summary("SIG").lengthMm > 20.0 { t.reject("longer than 20 mm"); }`.

### .attempts()

The results of all attempts on this draft, in the order they were made, as data.

### .report()

The same as text for reading: those that fit from the best on, those that failed by least, and the objects that were in the way of more than one attempt. That last part says which part or track to move when nothing fits. With many attempts it lists eight of each kind.

## Reading the draft

### .items()

Every change with its exact place, in millimetres, for whoever edits the board:

- `kind: "track"` has `net`, `layer`, `width`, `points`, and `lengthMm`
- `kind: "via"` has `net`, `at`, `diameter`, `drill`, and `layers`
- `kind: "move"` has `ref`, `at`, `rotation`, `side`, and `from`, the three as the board has them
- `kind: "unroute"` has `nets`, `tracks`, `vias`, `lengthMm`, and `ids`, the ids of everything it takes away
- `kind: "zone"` has `net`, `layers`, `points`, `priority`, `name`, `clearance`, `minWidth`, and `pads`
- `kind: "text"` has `text`, `layer`, `at`, `rotation`, `height`, `stroke`, `align`, and `window`
- `kind: "line"` has `layer`, `width`, and `points`
- `kind: "set_text"` has `textId`, `ref`, `field`, `text`, and what changes. These come last, because a part takes its texts along
- `kind: "erase"` has `ids`
- `kind: "keepout"` has `layers`, `points`, and `temporary: true`. It is not for the board
- `kind: "rules"` comes first, and only in a draft with [rules of its own](Board.md#draftitems): those rules as `b.draft` takes them, without an `id`. It is not for the board either

### .summary(net)

What the draft adds up to for one net. `d.summary()` is about the whole draft: `ok`, `violations`, `looseEnds`, and `freeVias` of everything in it, `lengthMm`, `vias`, the names of the nets it `opens`, this table for every net under `nets`, and the moved parts under `parts`. It also says what happens to the pours, from [`refill()`](#refill): `pours` lists those that the draft divides into more islands, and `cutOff` the nets with the `pads` that lose their connection by that. Both are empty when the pours stay whole. `starved` lists, net by net, the pads that keep fewer thermal bridges to their pour than the board rules ask for (two, unless the board says otherwise). KiCad's DRC reports those as an error (`starved_thermal`). A short track from the pad into its pour counts as a bridge. `zones` has an entry for each new zone: `change`, `net`, `priority`, and `filled`, with `layer`, `islands`, and `areaMm2` for each layer. No islands means that nothing of it is left, for example because another zone goes first. `prints` has an entry for each change of a text or a line, with what it `covers` as everything is now. `narrowGaps` and `narrower` list those of all nets.

`opens` has only what the draft opens. `stillOpen` names the other nets that are in several pieces, with the pours filled again: they were so before the draft. To finish a board both have to be empty. A track that ends beside a smaller pad after an update leaves its net there, and [`unroute`](#unroutewhat) with that part shows the end in `looseNear`.

`alreadyThere` lists the new tracks and vias that the board has already, with the same net, layer, width, and ends: `change`, and the keys of [`items()`](#items). Of a track through several points it can be a part. They are not counted in the lengths, they break no rule, and `verify` and `apply` leave them out. What the draft itself took away is not there any more, so the same track counts as new.

`viasWithoutGround` lists the new vias of signals that go to a layer with another plane beside it and have no via of ground within 1 mm: `change`, `net`, `at`, and `nearestMm`. For a slow signal that does no harm, so `ok` does not count them. For a fast one see [`stitch`](#stitchargs) with `beside`, or `return_vias` of [`route`](#routenet).

| Key | Meaning |
|---|---|
| `ok`, `violations` | Whether the draft keeps the rules as it is now, and what it breaks. `change` is the number of the change |
| `lengthMm`, `tracksMm`, `vias` | What was proposed: the length of the tracks, the same per layer, and the number of vias |
| `removed` | What was taken away: `tracks`, `vias`, and `lengthMm` |
| `narrower` | The new tracks are narrower than those that were taken away: `was` and `now`, each with `usualMm`, the width of most of the length, and `leastMm`. `()` when they are not. Somebody may have made them wide on purpose, for a current or an impedance |
| `narrowGaps` | Gaps between new copper and other copper of the net that are too narrow to be etched, as in the answer of `track`, with `change` |
| `smallestMargin` | The tightest place, with `marginMm`, the room beyond what the rule needs. `()` when nothing is within 1 mm of it |
| `cutsPours` | Pours of other nets that the draft goes through |
| `looseEnds` | Ends of proposed tracks that touch no copper of the net and no pour of it |
| `freeVias` | Proposed vias that no track and no pad of the net touches, with `change`, `net`, `at`, and `pours`, the layers where a pour of the net is around them. One without `pours` connects nothing |
| `joined` | Whether all pads of the net are connected: `byTracks` with tracks and vias alone, `withPours` with the pours as KiCad last filled them. When they are not, `separate` lists the pads of each group |
| `opens` | The net is in more pieces than on the board, also with the pours filled again, because the draft took a track away, moved a pad, or cut a pour. KiCad counts that as a missing connection more, so `apply` would take the draft back |
| `untilFilled` | The net is in more pieces only as the pours are now, for example when a pad was moved to a new via into a plane. Filled again, the pours connect it, and `verify` and `apply` fill them |
| `verified` | What the last `verify` said: `true`, `false`, or `()` when it did not run since the last change |
| `ownRules` | The rules that the draft has instead of those of the project: `rule`, `mm`, `projectMm`, and `class` for one of a net class. Missing when there are none, so `ok` is about the rules of the project |

`ok` means that the rules pcbcraft knows are kept. It is not a passed DRC, and it does not look at `opens`.

### .refill()

The pours as they would be if they were filled now, with the draft on the board. It takes about a tenth of a second on a dense board, and a second or two on a large one with thirty pours. `verify` takes longer, so ask this one in a loop:

```rhai
let d = board().draft();
d.track(#{ net: "SIG", layer: "B.Cu", width: 0.25, points: [[19.175, 18], [23.175, 18]] });
let filled = d.refill();
for pour in filled.pours {
    if pour.islands > pour.before.islands { print(`${pour.net} on ${pour.layer} is cut`); }
}
filled.nets.filter(|net| net.cutOff.len() > 0)
```

| Key | Meaning |
|---|---|
| `pours` | One entry for each `net` and `layer`: the number of `islands`, `areaMm2`, and `largest`, the share of the largest island from 0 to 1. `before` has the same three for the board without the draft |
| `necks` | Where a pour, or what joins it to a track, via, or pad of its net, is narrower than the board or a custom rule for that pour allows: `net`, `layer`, `at`, `width`, `limit`, and `before`, which is `true` when the board without the draft has the place too. Empty when the board sets no least connection width (Board Setup > Constraints) or ignores that check |
| `nets` | Every net with a pour: whether its pads are `joined` by tracks, vias, and pours, in how many `groups` they are, `cutOff`, the pads that are no longer connected to most of those they are connected to on the board, such as `"U3.41"`, and `starved`, the pads that lost thermal bridges and have too few now |

It is an estimate by the settings of the zones: priority, clearance, least width, thermal relief, and which islands are removed. The areas of large pours are within about 1 % of KiCad's. Those of a few square millimetres come out up to 6 % smaller. It keeps the clearances that `.kicad_dru` asks between a pour and other copper. Those between two pours, and hatched fills, are not in it, `verify` knows them.

`necks` are the places that KiCad's DRC reports as `connection_width`, "Connection too narrow", with a corner of the zone as the only hint. The width is within about 0.02 mm, so a place that is nearly wide enough can be missing, or be there although KiCad lets it pass. To see what comes near the limit, ask with a larger one: `b.draft(#{ rules: #{ min_connection: 0.2 } }).refill().necks`. Looking for them takes a second or two on a large board that has such a rule. Without a rule it takes no time.

### .picture(args)

An [`Image`](Image.md) of the proposal: the board faded, new copper in a strong colour per layer, moved parts with an arrow from their old place, new zones as outlines with their net, removed tracks and keepouts as dashed outlines, and broken rules in red. It shows the part of the board with the changes. `around: "SIG"` or `around: "U1"` shows one net or part, and the other keys are those of `geometry_dump`: `window`, `layer`, `labels`, `grid`, `width`.

`via_places: true` colours the pads by how many places for a via they have, as [`b.picture`](Board.md#via_placesargs) does.

`layers: [...]` and `color: "net"` are those of [`b.picture`](Board.md#pictureargs): a picture for each layer on one sheet, and a colour for each net. `before: true` adds the same pictures without the draft. With `color: "net"` the copper of the draft looks like all other copper, and the pours of both are filled as `refill()` estimates them, so that you see what the draft does to them:

```rhai
let d = board().draft();
d.track(#{ net: "SIG", layer: "B.Cu", width: 0.25, points: [[19.175, 18], [23.175, 18]] });
d.picture(#{ layers: ["F.Cu", "B.Cu"], color: "net", before: true })
```

`attempts: true` adds the attempts that are not on the draft: those that fit as thin lines, each in its own colour with its name, and those that do not as dashed lines, red where they were blocked. It draws the 24 best and names 8.

### .verify()

Let KiCad check the draft. It runs the DRC on a temporary copy of the board with the draft on it, and on one without it, with the pours filled again, and returns the difference:

| Key | Meaning |
|---|---|
| `ok` | No new error, no more missing connections than before, `keepsRules`, and nothing in `netChanged` and `stuck` |
| `keepsRules` | The `ok` of `summary()`. KiCad can say nothing about a track laid across another net: loading the board gives the track that net |
| `netChanged` | New tracks and vias that KiCad has on another net than the draft: `change`, `kind`, `at`, `net`, and `became`. They touch copper of that other net |
| `stuck` | Moved parts that `apply` will refuse on a board that is open in KiCad, because its API cannot move them: `change`, `ref`, and `why` |
| `alreadyThere` | New tracks and vias that the board has already, as in `summary()`. The copy does not get them a second time |
| `errors` | The number of new findings that are errors |
| `pours` | The pours as KiCad filled them, with the keys of [`refill()`](#refill) |
| `appeared`, `gone` | Findings that only one of the two has: `rule`, `severity`, `message`, and the objects, with `change`, the number of the change. A new `connection_width` has `at`, the narrow place. KiCad does not say where it is, so pcbcraft looks for two corners of the copper that are as far apart as the message says. Of several places with the same width it can name another one |
| `stayed` | The errors that the board had before and still has: `errors`, how many, and `first`, up to ten of them as in `appeared`. They do not count for `ok`. So a track that is too near since its pad got another net is named here. Warnings from before are only in `total` |
| `unrouted`, `total` | Missing connections and all findings, `before` and `after`. When more connections are missing, `unrouted.appeared` lists the new ones. `total.rules` says how many findings there are of each rule after the change |
| `ownRules` | As in `summary()`, when the draft has [rules of its own](Board.md#draftitems). KiCad then checks the draft by them, and the board without it by those of the project. So `appeared` also has the places where old copper breaks them, without a `change`, and `ok` means that there is no new error by them on the whole board |

This is the only check that knows every rule in `.kicad_dru`, also those under `unreadRules`, solder mask bridges, and the pours as KiCad fills them. It needs `kicad-cli` and takes seconds, 12 to 16 on a dense six-layer board and about 7 for the next draft of the same `Board`. Run it once per finished draft, not in a loop. A part that goes to the other side is turned over in the copy the way KiCad does it. For one with a text box, a picture, a barcode, or pads that differ from layer to layer `verify` ends with an error, and only `apply` can check it.

### .as_board()

The board with the draft on it as a [`Board`](Board.md), to ask it anything a `Board` answers: `d.as_board().find_free(#{ near: [20, 20], net: "GND" })` finds a place that the draft leaves free, or says what is in the way of one. Tracks and vias of the board keep their ids on it. It does not follow later changes of the draft. `unrouted` and `draft` do not work on it.

### .apply(args)

Move the draft into the board, let KiCad confirm it, and save the board. This is the last step of a change. When no KiCad has the board open, the change goes into its file, with the same checks: see [A board that is not open](../kicad.md#a-board-that-is-not-open). Otherwise KiCad gets everything as one undo step, fills the zones, and its DRC is compared with the one before. When it is no worse, KiCad saves the board.

```rhai
let d = board().draft();
d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 18.5], [23.175, 18.5], [23.175, 20]] });
let done = d.apply(#{ name: "SIG from R1 to R2" });
if !done.ok { print(done.problem); }
```

All keys of the argument can be left out:

| Key | Meaning |
|---|---|
| `name` | The name of the undo step in KiCad. Without it, it is made from the changes, for example `SIG: 3 tracks, 1 via, 2 removed` |
| `on_errors` | What happens when KiCad's DRC gets worse: `"take_back"` removes the change again, `"keep"` leaves it in the editor, or beside the file, without saving. The default is `kicad.on_errors` in `pcbcraft.yaml`, otherwise `"take_back"` |
| `force` | Send a draft that breaks rules and let KiCad's DRC decide |
| `dry_run` | Check everything up to KiCad's nets, and change nothing |

It returns `ok`, `applied`, `confirmed`, `saved`, `takenBack`, `kept`, `savesTo` (`"KiCad"` or `"file"`), `problem`, `items`, `violations`, `opens`, `stillOpen`, `alreadyThere`, and `drc`, which has `errors`, `appeared`, `gone`, `stayed`, `unrouted`, `netChanged`, and `total`. [Moving a draft into KiCad](../kicad.md#moving-a-draft-into-kicad) says what each one means. A board that is open in KiCad may not have unsaved edits there, and KiCad's API has to be on: see [KiCad](../kicad.md). When the board is not ready, `apply` throws an error and nothing has changed.

A draft with [rules of its own](Board.md#draftitems) has to keep those of the project as well, because KiCad checks the board by them. The rules of the project stay as they are, and `rules` in the answer says in one line which ones differ. To keep a new rule, set it in KiCad under Board Setup, or that of a class with `board_net_classes_add`.

`apply` runs the same DRC as `verify`, on the board as KiCad has it. Run `verify` first when the answer decides whether to apply at all, or when the user should see a checked proposal. In one script the DRC of the board without the draft then runs only once.
