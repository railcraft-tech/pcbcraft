# Board

[Scripting API](README.md)

The board as it was when the script opened it. Open it once, keep it in a variable, and ask it with methods. A save in KiCad in the middle of the run does not change its answers, while each tool call reads the file as it is at that moment.

The methods give the same answers as the tools they are named after, with less to write: points are `[x, y]` numbers, a window is a map, and one name does where a tool wants a list. Use a tool function when you need an argument that names files, `format: "human"`, or something a `Board` does not have.

```rhai
let b = board();
let r1 = b.part("R1");
let sig = b.rules("SIG");
print(`R1 is ${r1.value} at ${r1.at}, SIG keeps ${sig.clearanceMm} mm`);
for pad in b.pads("SIG") {
    print(`${pad.ref}.${pad.pad} on ${pad.layers} at ${pad.at}`);
}
let ok = b.check(#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22, 20]] }).ok;
```

A failing method throws the same map as a tool, a [`ToolError`](ToolError.md), with `tool` set to the member, for example `Board.check`.

A `Board` only reads. It never changes the KiCad files.

## board

`board()` opens the board of the project directory. `board(path)` opens another one, from a `.kicad_pro`, `.kicad_sch`, or `.kicad_pcb` file, relative to the project directory. Copying a `Board` or opening the same file again costs next to nothing.

## What is on the board

### .path

The `.kicad_pcb` file, as an absolute path.

### .layers

The copper layers from front to back, for example `["F.Cu", "In1.Cu", "B.Cu"]`.

### .outline

The box of the board outline: `#{ xMin, xMax, yMin, yMax }` in millimetres, or `()` on a board without one.

### .parts

Every footprint as a map with `ref`, `value`, `footprint`, `side`, `at`, `rotation`, `courtyard`, and `pads`, the number of its pads. The same list as `footprints` of `board_summary`.

### .nets

Every net with pads: `name`, `pads`, the number of its pads, and `copper`, whether it has a track, via, or pour.

### .part(reference)

One footprint, as `geometry_find_symbol` returns it: `at`, `rotation`, `side`, `courtyard`, `window`, and its `pads` as rows with `pad`, `net`, `layers`, `at`, and `size`. Its outlines are `b.shapes(#{ ref: "U1" })`.

### .pad(reference, number)

One pad as such a row, with `ref`: `b.pad("U1", 24).at`. The number can be text, as in `"A5"`.

### .pads(net)

Every pad of a net as such rows, sorted by part and number.

### .shapes(filter)

The shapes that match every key of the filter, as an array of [`Shape`](Shape.md). `b.shapes()` returns all of them.

| Key | Keeps |
|---|---|
| `source` | `pad`, `track`, `via`, `zone`, `keepout`, `courtyard`, `hole`, `edge`, or `graphic` |
| `layer` | Shapes on this layer. Holes are on a layer named `drill` |
| `net` | Shapes of this net |
| `ref` | Shapes of this footprint |
| `window` | Shapes whose area or clearance reaches into it, by their boxes. A map as `.outline` returns it, or text as `geometry_dump` takes it |
| `blocks` | `true` keeps what blocks new copper or parts, `false` keeps silkscreen, fab, mask, and paste |

`source`, `layer`, `net`, and `ref` take one name or an array. A name the board does not have is an error. Unlike `geometry_dump`, the result has only what matches: the board outline and the holes are not added, and the outlines are not cut to the window.

The filter runs before anything is copied, so this is the fast way to go through a whole layer or net:

```rhai
let b = board();
let width = 0.0;
for track in b.shapes(#{ source: "track", net: "SIG" }) {
    if track.width > width { width = track.width; }
}
```

### .texts(filter)

The texts of the board and of its parts, also those that are hidden: references, values, notes, and names of signals. `b.texts()` returns all of them. The filter takes `layer`, `ref`, and `hidden`.

```rhai
let b = board();
for text in b.texts(#{ layer: "F.SilkS", hidden: false }) {
    print(`${text.ref} ${text.field}: "${text.text}" at ${text.at}, ${text.height} mm high`);
}
```

Each is a map with `text`, `textId`, KiCad's id, `layer`, `at`, `rotation`, `height`, `stroke`, `align`, `hidden`, `locked`, and `window`, the box around its words. A text of a part has `ref`, and `field` when it is one, such as `Reference`. `textId` is `()` when the board file has no id for the text, and then nothing can change it: [`update-pcb --refresh`](../kicad.md#update-the-board-from-the-schematic) gives the texts of a part one, and so does KiCad when it saves the board. The box is worked out from the usual width of KiCad's letters, so it is not exact. To change a text, see [`d.set_text`](Draft.md#set_textwhich-args).

## Questions

### .rules(net)

What the net has to keep to: its classes, clearance, track width, and via size. The same as `board_rules`.

### .check(args)

Whether a new via or track may go somewhere on the board as it is. For several pieces that must also fit each other, use a [`Draft`](Draft.md). The keys of `geometry_check`, with points as numbers: `#{ net: "SIG", via: [20, 20] }` or `#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22, 20]], width: 0.2 }`.

### .find_free(args)

The nearest places where a via or a part fits. The keys of `geometry_find_free`: `#{ near: [20, 20], net: "SIG" }` or `#{ near: [20, 20], size: [3, 2], side: "back", ignore: "R1" }`.

When there is no place for a via, `almost` lists those that nearly fit, with `missingMm` and with `inTheWay`, what would have to move and how far ([geometry.md](../geometry.md#may-i-put-this-here)). `almost: 5` asks for more of them, or for some beside free places. About the way out of one pad ask [`escape`](#escapereference-pad).

With `size` it looks for a box, the courtyard of a part that has no pads yet. Tracks and vias do not make a place less free: `crosses` lists those in the box, by `source` and `net`, and `coversPrint` the texts and lines of the silkscreen there, as `covers` of [`d.text`](Draft.md#textwords-args) does. For a part of the board use `find_place`.

### .find_place(reference, args)

The nearest places where a part of the board fits as it is, with its own pads, their nets, and its courtyard. Everything counts, also tracks and vias, by the same rules as [`d.move`](Draft.md#movereference-args), so the draft takes the part at each of these places. It also keeps away from parts without a courtyard, which break no rule ([`overlaps`](Draft.md#movereference-args)). Nothing is moved.

```rhai
let b = board();
let found = b.find_place("R1", #{ near: [21, 17], rotation: [0, 90] });
let d = b.draft();
if found.places.is_empty() {
    print(`no room: ${found.violations.map(|v| v.rule)}`);
} else {
    let place = found.places[0];
    d.move("R1", #{ at: place.at, rotation: place.rotation });
}
d.items()
```

| Argument | Meaning |
|---|---|
| `near` | The point to look around. Without it, where the part is now |
| `rotation` | One rotation in degrees, or a list of them, of which the first that fits a place is taken. Without it, the one it has |
| `side` | `"front"` or `"back"`. Without it, the one it is on |
| `radius`, `step`, `count` | How far to look (5 mm), the distance between tried places (0.1 mm), and how many places at most (5) |
| `over_tracks` | `true`: tracks and vias close no place, unless they are locked or in a group. The answer says which of them have to go |
| `reach` | `true`: say of each place whether tracks get from there to the nets of the part. Or how to route them, with keys of [`route`](Draft.md#routenet): `reach: #{ via_in_pad: true }` |

The answer has `places`, nearest first, each with `at`, `rotation`, `side`, and `distanceMm`. When there is none, `violations` and `overlaps` say what is in the way at `near`, and `almost` lists the three places where least is missing, with `missingMm` and `inTheWay`: the parts that would have to move, and how far. The tracks of the part itself stay where they are and so can be in its way: take them away in a draft with `d.unroute(#{ part: "R1" })`, and ask `d.find_place`, or take `over_tracks`.

On a dense board a free place is worth nothing when no track gets there, and the best place is often one where a track has to move a little. So ask for both together:

```rhai
let d = board().draft();
let found = d.find_place("R1", #{ over_tracks: true, reach: true, radius: 3, rotation: [0, 90] });
for place in found.places {
    print(`${place.at}: ${place.mustMoveMm} mm to move`);
    for track in place.crosses { print(`  a ${track.source} of ${track.net} by ${track.missingMm} mm`); }
    for way in place.ways.filter(|way| !way.ok) { print(`  ${way.net}: ${way.violations}`); }
}
```

| Key of a place | Meaning |
|---|---|
| `crosses` | With `over_tracks`: the tracks and vias that have to go or move, each once, as in `violations`, with `id` or `draft` and `missingMm` |
| `ways` | With `reach`: for each net of the part the cheapest way from its pads to the rest of the net, with `net`, `pads`, `ok`, `lengthMm`, and `vias`. When it is not `ok`, `violations` and `movable` say what is in it, as in `missing` of [`route`](Draft.md#routenet), or `why` says that there is none. A net without another pad is left out |
| `mustMoveMm` | All that is missing in `crosses` and `ways` together, each thing once |

With these two keys the places come in another order: the one with the least `mustMoveMm` first, where a millimetre farther away counts as 0.02 mm, and last those with something in a way that nobody can move. With `reach` only the nearest places are looked at, or those with the least in `crosses`, four times as many as `count`, because each costs a search for each net. That takes some tenths of a second for a place on a large board. Each way is looked for alone, so two of them may want the same gap.

### .escape(reference, pad)

Whether a pad can be left at all by copper of its net, by the rules of `.check`, and if not, what is in the way. Ask before you route a dense part: no router finds a way out of a closed pad, and the answer says what to move. It takes some milliseconds for each pad.

```rhai
let b = board();
let sizes = #{ width: 0.25, via: #{ diameter: 0.6, drill: 0.3 } };
let one = b.escape("R1", 1, sizes);
if one.ok {
    print(`R1.1: tracks leave on ${one.layers}, a via fits at ${one.via?.at}`);
} else {
    for place in one.blocked {
        let things = place.violations.map(|v| `${v.source} of ${v.net} ${v.ref} ${v.pad}`);
        print(`${place.kind} at ${place.at}: ${place.missingMm} mm missing, ${things}`);
    }
}
let part = b.escape("R1", sizes);          // every pad, those that are closed first
part.pads.filter(|pad| !pad.ok).map(|pad| pad.pad)
```

A pad can be left when a track from it gets to open space, or when a through via fits beside it, or in it with `via_in_pad: true`, and a track gets from the via to open space on another layer. Open space begins `distance` away from the pad. Copper of the net on the way counts too when it goes on beyond that distance, has all other pads of the net, or can be left itself. Copper that is joined to the pad already, such as a short track with a via, counts as a part of the pad. Pours of other nets do not block, because KiCad refills them. What lies farther away than `distance` is not looked at, so a pad that can be left is not always one that can be routed.

| Option | Meaning |
|---|---|
| `width`, `via` | The track width, and `#{ diameter, drill }` of the via. Without them those of the net class |
| `via_in_pad` | `true` when the hole of the via may be in a pad of the net. Ask first: such vias have to be filled and capped. The default is `false`, as in `d.route` |
| `layers` | The layer or layers that tracks may use. The default is all of them |
| `distance` | How far a way has to get, 1 mm by default. A larger one looks at more and takes longer |

The answer about one pad has:

| Key | Meaning |
|---|---|
| `ref`, `pad`, `net`, `at`, `width` | The pad, and the width of the track that was asked about |
| `ok` | It can be left, or it is connected already |
| `connected` | Tracks, vias, or pours as they were last filled join it with another pad of the net |
| `layers`, `track` | The layers on which a track leaves it, and the shortest one, as `d.track` takes it. `()` when copper of the net is there already |
| `via`, `viaInPad`, `viaTrack`, `viaLayers` | The nearest via that leads on, as `d.via` takes it, whether its hole is in a pad, the track from the pad to it or `()`, and the layers on which a track leaves the via |
| `viaInPadHelps` | The pad is closed, but a via in a pad of the net would open it. Ask again with `via_in_pad: true` to get that via |
| `forbidden` | What a [custom rule](../geometry.md#custom-rules) does not allow this net at all: tracks on some `layers`, or vias. Missing when there is nothing |
| `blocked` | For a closed pad the narrowest place of the best way out by track and of the best one by via, the one with the least missing first |

A place in `blocked` has:

| Key | Meaning |
|---|---|
| `way` | The way it is on: `track`, or `via` for the way to a via and on from it |
| `kind`, `layer`, `at` | What does not fit there, a `track` on a layer or a `via` |
| `missingMm` | How much farther away the worst object would have to be. In a gap both sides are that much too close |
| `fitsWidth` | The width of a track that would fit through, or `()`. It is mostly right to 0.01 mm, but where narrow places lie side by side it can be 0.1 mm off, so ask again with that `width` before you count on it |
| `violations` | The objects there, as `.check` lists them, the worst first |
| `fixed` | The part's own pads and rule areas, the board edge, or a rule area of the board close it, so moving other things does not help. The best way on which something can move is then another entry |

`b.escape("U1")` asks for every pad of a part. The answer has `ok`, `closed`, the number of pads that cannot be left, `alone`, the number of pads that need no connection because they have no net or are the only one of it, and `pads` with the answers, without the exact tracks and vias.

On `d.as_board()` it says whether a pad is still open with a draft on the board, for example after a part has moved.

### .via_places(args)

How many places for a via each pad has, over the whole board in one go. With parts on both sides these run out before the layers do, so ask while you compare placements, before you route. It takes about half a second for 500 pads.

```rhai
let b = board();
let now = b.via_places(#{ tracks: false });
print(`${now.total.none} of ${now.total.pads} pads have no place, ${now.total.one} have one`);
for pad in now.pads.filter(|pad| pad.places < 2) {
    print(`${pad.ref}.${pad.pad} ${pad.net} on ${pad.layer} at ${pad.at}`);
}
let d = b.draft();
d.move("R1", #{ at: [21, 17] });
d.via_places(#{ tracks: false }).total      // the same with the part somewhere else
```

A place is where a via of the net is legal and a track of the net gets to it from the pad on the layer of the pad, with everything that is on the board. The middle of the via is at most `distance` from the edge of the pad, and the track does not go farther away than that either. Places count from the pad outwards, and one counts only when it is so far from those before it that vias of different nets could be in both. So `places: 2` means that two vias fit at once, the one of the pad and one of somebody else, and `places: 1` that the pad needs this one for itself. Every pad is counted alone: two pads can have the same place.

The sizes and distances are those that `d.route` uses. A via does not touch pads that are soldered, also not its own, and pours of other nets are not in the way, because KiCad refills them. A way or a place that is tighter than a step of the grid, 0.025 mm on a small board, can be missed. For the exact answer about one pad, and for what is in its way, ask `b.escape`, which also takes a via that overlaps the edge of its pad.

| Option | Meaning |
|---|---|
| `parts`, `nets` | One name or several. Without them all pads |
| `tracks` | `false` leaves all tracks and vias out, so that only the placement counts. Use it to compare placements of a board that is routed, or partly routed. The default is `true` |
| `distance` | How far from the pad a via may be, 1 mm by default |
| `width`, `via` | The track width, and `#{ diameter, drill }` of the via. Without them the narrowest track that the board allows, or that of the net class when the board has no minimum, and the via of the net class |
| `via_in_pad` | `true` when a via may be in a pad. The default is `false` |
| `limit` | How many pads the answer lists, 20 by default |

The answer has `total`, with the number of `pads` that were asked and of those with `none`, `one`, `two`, or `more` places. `pads` lists them, those with the fewest places first: `ref`, `pad`, `net`, `layer`, `at`, `places`, and `vias`, the first three places. `notAsked` counts the pads that need no via:

| Key | Meaning |
|---|---|
| `alone` | The pad is the only one of its net |
| `through` | It has a plated hole itself |
| `connected` | Tracks, vias, and pours join all pads of the net, as the pours would be filled now |
| `withVia` | Its copper reaches a via or a plated hole, so it has left its layer. It may still wait for a track on another layer |

With `tracks: false` nothing counts as `connected` or `withVia`. The number of pads then stays the same whatever is routed.

`b.picture(#{ via_places: true, layer: "F.Cu" })` colours the pads: red without a place, orange with one, yellow with two, and blue with more. It draws the places of those with one or two, and a ring around the small red ones. Give one `layer`, because the pads of two sides cover each other. Instead of `true` it takes a map with the options above.

### .nearest(net, point)

The nearest pads, tracks, vias, pours, and drawn shapes of a net, as an array with the nearest first. Each has `source`, `net`, `layers`, `ref` and `pad` for a pad, `id` for a track or via of the board, `distanceMm` from the point to its copper, and `at`, the place where a track from the point would end: on the middle line of a track, in the middle of a pad or via, and a little inside the edge of a pour or a drawn shape.

`b.nearest("GND", [20, 20], #{ layer: "F.Cu", source: "via", count: 3 })` takes one layer or kind, or an array of them. Without `count` it returns up to five.

```rhai
let b = board();
let near = b.nearest("SIG", [21, 24], #{ source: ["pad", "track"], count: 1 })[0];
b.check(#{ net: "SIG", layer: near.layers[0], width: 0.25, track: [[21, 24], near.at] }).ok
```

### .is_occupied(point)

What is at a point and how far the free space reaches, as `geometry_is_occupied` returns it. `b.is_occupied(point, #{ layer: "F.Cu", size: 20 })` takes its other keys.

### .distance(from, to)

The distance between two footprints and what is around them, as `geometry_get_distance_between` returns it. `b.distance("R1", "R2", #{ neighbours_dist: 5 })` takes its other keys.

### .clearance_3d(args)

How close parts, their pins, and the bare board come to the solids of a file, such as a case or the glass of a display, or how close parts come to each other. `d.as_board()` of a [`Draft`](Draft.md) takes it too, with the parts where the draft has them.

```rhai
// needs: kicad-cli
let b = board();
let near = b.clearance_3d(#{ parts: ["R1"], to: ["R2", "R3"] });
[near.distanceMm, near.through, near.withoutModel]
```

With a case, and pins that the model of the header does not show:

```rhai
let b = board();
fn against(b, height) {
    b.clearance_3d(#{ step: "case/lid.step", at: [100, 80, height], turn: 90, parts: ["J17"], pin_length: 2.0 })
}
```

| Key | Meaning |
|---|---|
| `step` | The file with the solids: STEP, or another one that KiCad takes as a 3D model. Relative to the project |
| `at` | Where the zero of the file is on the board, `[x, y]` or `[x, y, z]` in millimetres. `z` goes up from the top of the board, 0 by default. The file has y up, as CAD does; the board has it down |
| `turn` | Degrees counter-clockwise, seen from above. `[x, y, z]` turns the file about its own axes, x first |
| `parts` | The parts that are measured, one name or several. All of them by default |
| `to` | Parts that these are measured against. Without `to` and `step`, `parts` are measured against each other |
| `ignore` | Parts that are left out, such as a connector in its opening |
| `board` | Whether the bare board is measured against the file too. True when `parts` is left out |
| `pin_length` | How far pins stick out on the other side of the board, in millimetres, for parts with holes whose model ends inside the board. A pin is as thick as its hole |
| `within` | What is farther apart is not listed, 5 mm by default |
| `limit` | How many pairs are listed, 20 by default. `total` counts them all |

`pairs` begins with what is deepest in each other, then comes the closest. `from` and `to` say what it is: `kind` is `"part"`, `"pin"` (with `ref` and `pad`), `"board"`, or `"case"` with the `name` of the solid in the file. Each solid of a file has a pair of its own, because a part that stands on the bottom of a case can still be too close to the lid. `at` is the place on `from` and `toAt` the one on `to`, as `[x, y, z]`. `through` says that they go into each other, and `depthMm` how far, measured at the deepest place that is known. Two solids that only touch have the distance 0 and are not through. `distanceMm` and `through` of the answer itself are about all pairs.

Parts that are marked "do not populate" count like the others; put them in `ignore`. Three lists say what is not in the answer: `withoutModel` has parts without a 3D model, `unreadModels` models that are missing or cannot be read, and `withoutPins` parts with holes for pins, whose model shows none under the board while there was no `pin_length`. A model that lies beside its part gives a wrong answer without a word, so run the test [`Models3D`](../tests.md#types) first. The same test checks a case in every run.

A case that was drawn around a STEP file of the board from KiCad has its zero at the bottom of the board. When that file was exported with the origin of the page, `at` is `[0, 0, -1.6]` for a board of 1.6 mm.

Distances are right to 0.03 mm, because KiCad turns round faces into flat ones. It needs `kicad-cli` and takes some seconds for models that it has not read before. When the board was saved after the script opened it, the call is an error.

### .picture(args)

The geometry picture as an [`Image`](Image.md), with the keys of `geometry_dump`: `b.picture(#{ window: b.part("U1").window, layer: "F.Cu", labels: true })`. It is drawn at the size a reply has, up to 2048 px, or `width` pixels wide. For a larger file use `geometry_dump(#{ format: "png" })`. `via_places` colours the pads by [how many places for a via](#via_placesargs) they have.

`color: "net"` gives each net a colour in place of each layer, which shows where a pour or a wide track of a net goes. The twelve nets with most copper in the picture have a colour of their own and are named below it. The others have paler ones, which repeat. Clearances are left out. It is best with one layer at a time, so `layers` draws a picture of each on one sheet:

```rhai
let b = board();
b.picture(#{ layers: ["F.Cu", "B.Cu"], color: "net" })
```

The other keys hold for each picture of a sheet, and `width` is that of the whole sheet. A net has the same colour on all of them. A sheet has no positions in millimetres, so draw with `mark` in the arguments and not on the result.

### .unrouted()

The connections that are still missing, as `board_unrouted` returns them. It needs `kicad-cli` and takes seconds the first time. The answer is kept in the `Board`. When the board was saved after the script opened it, the first call is an error, because KiCad would answer about another board.

## Fields

These five calculate what happens in the copper as the file has it, also in a proposal: `d.as_board()` of a [`Draft`](Draft.md) takes them too. Fill the zones, set the physical stackup ([`stackup_apply`](tools.md#stackup_apply) writes that of a factory), and save first. Every answer has `leftOut`, the list of what was assumed and what the calculation does not see. They count against the time limit of the script.

The pours of a proposal are those of the file, except the ones that the draft changes: these are filled as [`refill()`](Draft.md#refill) estimates them, and `leftOut` names them. A new zone counts as well.

See [fields.md](../fields.md) for the programs and for what the numbers are worth.

A place is a part, `"J1"`, which means all of its pads on the net, or one pad, `"U2.3"`. Amounts are numbers in volts, amperes, watts, hertz, and ohms, or text with a unit, `"500mA"`.

### .impedance(net, args)

The impedance of the straight tracks of a net, or of a pair when you pass two nets. Needs the program Elmer.

```rhai
// needs: elmer
let b = board();
let pair = b.impedance(["USB_P", "USB_N"]);
let line = b.impedance("RF", #{ sections: 12 });       // calculate up to 12 different cuts, 8 by default
[pair.ohms, line.ohms]
```

| Key | Meaning |
|---|---|
| `ohms`, `minOhms`, `maxOhms` | The mean by length, and the ends |
| `kind` | `single` or `differential` |
| `lengthMm`, `psPerMm` | The length of the net's tracks, and the mean delay |
| `sections` | Tracks with the same surroundings, the longest first: `ohms`, `lengthMm`, `layer`, `widthMm`, `gapMm` of a pair, `planes`, `nearestCopperMm`, `epsilonEff`, and `at`, one place |

### .current(net, args)

What a direct current does to the copper of a net. Needs the program Elmer, except with `estimate: true`.

```rhai
// needs: elmer
let b = board();
let own = b.current("+5V", #{ from: "J1", to: "U2.1", amps: "1.5A", heat: false });
[own.milliohms, own.vias.mostAmps]
```

| Argument | Meaning |
|---|---|
| `from`, `to` | A place, or an array of places. `to` can be a map from a place to its current. No pad can be in both |
| `amps` | The whole current, shared evenly by all of `to`. Not when `to` is a map |
| `heat` | `false` leaves out how warm the copper gets, which is faster |
| `estimate` | `true` starts no program and answers at once: a network of resistors in place of the field. For tracks and vias it is right within some per cent. Through pours it can be wrong by half, because it does not see all necks and thermal spokes. It says nothing about heat |
| `ambient` | Temperature of the air in °C, 25 by default |
| `air` | What each side gives to the air, in W/(m²·K), 10 by default |

The answer has `drops` with `millivolts` for each sink, `milliohms` when there is one sink, `watts`, `densest` (`ampsPerMm2` as the mean over about the width of the narrowest track, `at`, `layer`), `vias` (`count`, `mostAmps`, `at`), and with heat `riseK` and `hottest`. Branches of the net that carry no current are left out before the calculation.

When Elmer fails at the copper, the answer is the estimate. It then has `estimate: true`, and `leftOut` says what Elmer said, and which track to look at first. When Elmer fails only at the heat, the drops are exact, `riseK` is missing, and `leftOut` says why.

```rhai
let b = board();
let net = b.shapes(#{ source: "track" })[0].net;
let ends = b.pads(net).map(|p| `${p.ref}.${p.pad}`);
let quick = b.current(net, #{ from: ends[0], to: ends[1], amps: 0.5, estimate: true });
[quick.milliohms, quick.estimate]
```

### .inductance(from, net, args)

The inductance between a pad and the plane of a net, usually ground: whether a decoupling capacitor is any good where it is, whether one via is enough, and how much an ESD diode or a snubber has in series. It needs no program and takes 0.1 to 0.5 s for each pad.

```rhai
// needs: planes
let b = board();
let now = b.inductance("U1.6", "GND");                  // a supply pin: through the capacitors to ground
let d = b.draft();
d.move("C1", #{ at: [34.2, 17.4] });                    // nearer to the pin
d.track(#{ net: "+3V3", layer: "F.Cu", width: 0.5, points: [[33.5, 16], [33.45, 17.4]] });
d.track(#{ net: "GND", layer: "F.Cu", width: 0.5, points: [[34.95, 17.4], [36, 17.4]] });
d.via(#{ net: "GND", at: [36, 17.4] });
if !d.summary().ok { throw d.summary().violations; }
let then = d.as_board().inductance("U1.6", "GND");
[now.nh, then.nh]                                       // 11.2 and 1.64 nH
```

- `from` is a pad, `"U1.6"`. A pad on `net` itself goes through its tracks and vias into the plane. A pad on another net goes through parts first: without `through` these are all fitted capacitors between the two nets, side by side, as the current finds them.
- A capacitor, resistor, inductor, or diode between the two nets, asked about itself, is the way: `b.inductance("C1.1", "GND")` is what this capacitor has on its own, from its pad through it into the plane.
- `from` can be a whole part, `"U1"`. The answer is then a table, `pads`, with one row for each pad, and `without`, which says why the others have none: `[#{ pads: ["1", "2"], why: "no capacitor joins the net to GND. ..." }]`.

| Argument | Meaning |
|---|---|
| `through` | The parts that the current goes through, one name or an array: `"D1"` for the clamp of a line, `["R1", "C4"]` for a snubber. The net between two of them is found |
| `to` | The pad where the current goes back, `"U1.7"`, in place of a plane: the whole loop from pin to pin. It also answers on a board without a plane |
| `plane` | The copper layer of the plane, or an array. By default the inner layers on which the net fills a quarter of the board, and on a board without them the other side |

| Key | Meaning |
|---|---|
| `nh` | The inductance in nanohenries |
| `tracksNh`, `viasNh`, `poursNh`, `partsNh` | What each kind of copper has in it. They add up to `nh`. One can be a little below zero, when its current runs back beside that of another |
| `vias` | Where the current goes into the plane, `at` and `share`, the largest five |
| `through` | The parts and their `share`, the largest five |
| `planes`, `from`, `to`, `net` | What was calculated |
| `leftOut` | What was assumed |

It is an error when no copper leads there, when no capacitor joins the two nets, and when the net has no plane and `to` is missing. All supply pins of a board, the worst first:

```rhai
// needs: planes
let b = board();
let rows = [];
for own in b.parts.filter(|own| own.ref.starts_with("U")) {
    rows += b.inductance(own.ref, "GND").pads.filter(|row| "through" in row);
}
rows.sort(|a, b| if a.nh > b.nh { -1 } else { 1 });
rows.map(|row| [row.from, row.nh, row.through[0].part])
```

To compare two boards or two versions, ask both: `board("a.kicad_pcb")` and `board("b.kicad_pcb")`.

### .heat(parts, args)

How warm the board gets under parts whose power you know, long after they are turned on. `parts` is a map from a place to its watts, and `args` takes `ambient` and `air` as above. Needs the program Elmer.

```rhai
// needs: elmer
let own = board().heat(#{ "U2.2": 0.6, "U1": 0.1 }, #{ ambient: 40 });
[own.hottest.celsius, own.parts.map(|p| [p.part, p.riseK])]
```

The answer has `riseK` and `hottest` of the whole board, and `parts`, each with `watts`, `celsius`, `riseK`, and `meanRiseK`, and `kelvinPerWatt` when there is one. These are temperatures of the board and not of the chip.

### .fields(net, args)

How much of a fast signal arrives at the other end of a net, and how much comes back. Needs the program openEMS, and from half a minute to some minutes.

```rhai
// needs: openems
let own = board().fields("RF", #{ from: "U1", to: "J2", points: 5 });
[own.worst.s21Db, own.matchedToHertz, own.delayPs]
```

| Argument | Meaning |
|---|---|
| `from`, `to` | A place each. The signal starts at `from` |
| `along` | `[0, 5]` takes only the part of the line between these places, in millimetres along it from the middle of `from`. The whole line by default |
| `hertz` | Up to which frequency, 5 GHz by default. A lower one takes longer |
| `points` | How many frequencies, evenly spaced, 20 by default |
| `ohms` | The resistance at both ends, 50 by default |
| `solid` | `true` closes all gaps in the planes, to see what they cost |
| `ringing` | The run ends when what still rings changes S11 or S21 by less than this, 0.005 by default and at least, and up to 0.1. `0.02` is enough for a first look, and takes less time |
| `run` | `false` starts no program. The answer is `cells`, `steps`, `aboutSeconds`, `leftOut`, and `xml`, the input of openEMS |

The answer has `points` (`hertz`, `s11Db`, `s21Db`), `worst`, `matchedToHertz`, `delayPs`, `lineOhms`, `lengthMm`, `planes`, `cells`, and `ringingLeft`. `delayPs` and `lineOhms` are those of an even line that would do the same as all that is between the ends, so a gap in the plane raises both; they are `()` when nothing there behaves like a line. When there is less time left than it takes, it is an error at once.

With `along` the line is cut across its track, and the port of a cut end is there, against the plane under it. A cut moves by up to 2 mm to a place where the track is the only way between the ends; the answer has the places in `along`, and the length of the whole line in `wholeMm`. Branches of the part stay on it, and all other nets are as they are. To look at the other end of the line, swap `from` and `to`.

`ringingLeft` is by how much S11 or S21 could still change if the run went on: 0.03 is 3 % of the voltage. It is below `ringing` when the run ended by itself. When it is not, because the board rang for longer than the most steps or somebody stopped openEMS, `leftOut` says so, and `delayPs` and `lineOhms` are no numbers to compare variants with. It is `()` when somebody stopped it before the pulse was over.

On the command line, stderr says every now and then how far it is, how much still rings, and about how long it still takes.

## Proposals

### .draft(items)

Start a [`Draft`](Draft.md): the board with proposed tracks, vias, and moved parts on it, which see each other. The `Board` itself stays as it is.

`b.draft(items)` starts with changes that are known already: the list that `items()` of another draft gave, for example read from a file. They keep their numbers and are all added, also one that no longer fits, so ask `summary()` what it breaks. This is how a draft goes on in another script, or on another copy of the board:

```rhai
let d = board().draft();
d.via(#{ net: "SIG", at: [19.175, 18], diameter: 0.6, drill: 0.3 });
write_text("route.json", #{ items: d.items() }.to_json());
let again = board().draft(parse_json(read_text("route.json")).items);
again.summary().ok
```

`b.draft(#{ rules, items })` starts one with other rules than the project has, to see what a stricter or a looser one would do. Both keys can be left out, and the files of the project stay as they are.

```rhai
let b = board();
let d = b.draft(#{ rules: #{
    min_hole_clearance: 0.3,                                    // a minimum of the board
    classes: #{ Default: #{ clearance: 0.2, track_width: 0.25 } },
} });
for own in d.summary().ownRules { print(`${own.rule}: ${own.mm} mm, not ${own.projectMm}`); }
d.as_board().rules("SIG").minimums.hole_clearance               // 0.3
```

- The minimums are those of `b.rules(net).minimums` with `min_` before the name: `min_clearance`, `min_track_width`, `min_via_diameter`, `min_via_drill`, `min_annular_width`, `min_hole_clearance`, `min_hole_to_hole`, `min_edge_clearance`, and `min_connection`, the least width where copper of one net meets.
- `classes` sets `clearance`, `track_width`, `via_diameter`, and `via_drill` of net classes that the project has.
- All of the draft goes by them: its checks, the router, `d.as_board()`, and the copy that KiCad checks for `d.verify()`. A [custom rule](../geometry.md#custom-rules) still wins over them, as it does in KiCad.
- Without any change on the draft, `verify()` lists every place where the board as it is breaks them.
- `d.apply()` writes copper and no rules: see [there](Draft.md#applyargs).
