# Draft

[Scripting API](README.md)

The board with proposed tracks, vias, and moved parts on it. Every new piece is checked against the board and against everything proposed before it, which `check` of a [`Board`](Board.md) cannot do. Use it to work out a route or a placement, to compare options, and to show the user a proposal.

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

A function gets a copy too, so return the draft from a function that changes it: `d = add_vias(d);`.

## Changing the draft

`track`, `via`, and `move` answer at once. The change is kept only when it is legal. `force: true` keeps it anyway: the summary then lists what it breaks, and the picture marks it red. The answer has:

| Key | Meaning |
|---|---|
| `ok` | No rule is broken |
| `added`, `id` | Whether the change is in the draft now, and its number, or `()` |
| `violations` | What is in the way: `rule`, `gapMm`, `requiredMm`, `at`, and the object with its `net`, `ref`, and `pad`. `draft` is the number of a change of this draft that is in the way |
| `cutsPours` | Pours of other nets it goes through. KiCad refills them around it |
| `customRules` | The project has a `.kicad_dru` file. pcbcraft does not read it, only `verify` sees it |

### .track(args)

Add a track: `#{ net, layer, points, width, angle, force }`, with two or more points `[x, y]`. Without `width` it takes the one of the net class. The answer is that of `geometry_check`, so it also has `connects`, the copper of the net that it touches.

Between the points the track runs as KiCad routes it. `angle` is the mode:

| `angle` | The track |
|---|---|
| `45`, the default | Horizontal, vertical, and diagonal pieces. A line at another angle gets a bend, and a right angle is cut by up to 1 mm, less where there is no room |
| `90` | Horizontal and vertical pieces |
| `"free"` | Straight from point to point, exactly as given |

So give the pads and the points to pass, not every bend. The first and the last point always stay, and so does a corner on a pad, via, or track of the net. Of the possible bends the smoothest legal one is taken. When none is legal, `violations` is about the smoothest. `candidate.points` in the answer and `points` in `items()` are the track as it really runs. `b.check` does not add bends: it checks the points it gets.

### .via(args)

Add a via through the whole board: `#{ net, at, diameter, drill, force }`. Without `diameter` and `drill` it takes those of the net class.

### .move(reference, args)

Move a footprint: `#{ at, rotation, force }`. What is left out stays as it is. The rotation is in degrees, as KiCad shows it. A part stays on its side of the board.

Its pads and holes are checked like copper, and its courtyard may touch others but not overlap them (`courtyard-overlap`). `ownPad` in a violation is the pad of the moved part. `looseTracks` lists the tracks and vias that no longer reach their pad: they stay where they are.

A later move of the same part replaces the earlier one.

### .undo()

Take back the last change. Returns its number, or `()` when there is nothing left.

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
  y=22.0  blocked  piece 1, track on F.Cu: via of GND at [26.00, 21.88], 0.575 mm too close, and 2 more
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
| `kept`, `fits` | `lengthMm`, `vias`, `smallestMargin`, and `brokenRules`, which counts what `force` let through. `fits` means that it is not on the draft |
| `blocked` | `blockedAt`, the number of the piece that did not fit, `change`, that piece, and `obstacles`, up to three, with `what`, `rule`, `at`, and `missingMm`. `missingMm` of the attempt is the largest: how much farther away the piece would have to be |
| `rejected` | `reason`, from `t.reject` |
| `not joined` | `net` and `separate`, the groups of pads that are still apart |

An attempt can hold another one with `t.attempt(...)`. A failed inner attempt does not end the outer one.

### .variants(functions)

Try every function of a map from the same state and keep none: `d.variants(#{ joins: "SIG" }, #{ front: |t| { ... }, back: |t| { ... } })`. The options come first and can be left out. It returns the results of `attempt` as an array, in alphabetical order.

Write the map out as above. For variants made in a loop call `attempt` with `keep: false`: functions that a loop puts into a map [all see the last value](language.md#functions-made-in-a-loop) of the loop variable.

### .choose(name)

Put an attempt that fits on the draft, and return its result. `d.choose()` takes the best one: no broken rule, then the fewest vias, then the shortest, then the one with the most room. It returns `()` when none fits. The pieces are checked again, and it is an error when they do not fit any more.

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
- `kind: "move"` has `ref`, `at`, `rotation`, `side`, and `from`, where the part is on the board

### .summary(net)

What the draft adds up to for one net. `d.summary()` has the same for every net under `nets`, the moved parts under `parts`, and the totals.

| Key | Meaning |
|---|---|
| `ok`, `violations` | Whether the draft keeps the rules as it is now, and what it breaks. `change` is the number of the change |
| `lengthMm`, `tracksMm`, `vias` | What was proposed: the length of the tracks, the same per layer, and the number of vias |
| `smallestMargin` | The tightest place, with `marginMm`, the room beyond what the rule needs. `()` when nothing is within 1 mm of it |
| `cutsPours` | Pours of other nets that the draft goes through |
| `looseEnds` | Ends of proposed tracks that touch no copper of the net |
| `joined` | Whether all pads of the net are connected: `byTracks` with tracks and vias alone, `withPours` with the pours as KiCad last filled them. When they are not, `separate` lists the pads of each group |
| `verified` | What the last `verify` said: `true`, `false`, or `()` when it did not run since the last change |

`ok` means that the rules pcbcraft knows are kept. It is not a passed DRC. When the draft cuts a pour, `withPours` can change once KiCad fills it again.

### .picture(args)

An [`Image`](Image.md) of the proposal: the board faded, new copper in a strong colour per layer, moved parts with an arrow from their old place, and broken rules in red. It shows the part of the board with the changes. `around: "SIG"` or `around: "U1"` shows one net or part, and the other keys are those of `geometry_dump`: `window`, `layer`, `labels`, `grid`.

`attempts: true` adds the attempts that are not on the draft: those that fit as thin lines, each in its own colour with its name, and those that do not as dashed lines, red where they were blocked. It draws the 24 best and names 8.

### .verify()

Let KiCad check the draft. It runs the DRC on a temporary copy of the board with the draft on it, and on one without it, with the pours filled again, and returns the difference:

| Key | Meaning |
|---|---|
| `ok` | No new error, no more missing connections than before, and `keepsRules` |
| `keepsRules` | The `ok` of `summary()`. KiCad says nothing about a track laid across another net: loading the board gives the track that net |
| `errors` | The number of new findings that are errors |
| `appeared`, `gone` | Findings that only one of the two has: `rule`, `severity`, `message`, and the objects, with `change`, the number of the change |
| `unrouted`, `total` | Missing connections and all findings, `before` and `after` |

This is the only check that knows the rules in `.kicad_dru`, solder mask bridges, and refilled pours. It needs `kicad-cli` and takes seconds, 12 to 16 on a dense six-layer board and about 7 for the next draft of the same `Board`. Run it once per finished draft, not in a loop.

### .as_board()

The board with the draft on it as a [`Board`](Board.md), to ask it anything a `Board` answers: `d.as_board().find_free(#{ near: [20, 20], net: "GND" })` finds a place that the draft leaves free. It does not follow later changes of the draft. `unrouted` and `draft` do not work on it.
