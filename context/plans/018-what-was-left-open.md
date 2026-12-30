# What was left open

Status: in work since 2026-12-30. See [Phases](#phases) for what is done.

The plans before this one ended with lists of things for later. The user asked for all of them, except for two that are refused now. pcbcraft still does not depend on Python, and nothing under the GPL becomes a part of it.

## Points

### Group 1: panels

From the first panel of a real board, the decoder of 30 × 16 mm (R-26 to R-30 of [plan 017](017-before-the-order.md)).

| # | Point | Decision | |
|---|---|---|---|
| R-28 | A via of ground on a panel "touches" the poured ground | A `gr_poly` on copper that has a net is copper of this net, on any board | A |
| R-26 | Tabs only on one side | `tab_sides` also takes `top`, `bottom`, `left`, `right`, and several of them, and `tab_at` places a tab by hand. A tab holds a copy only when something is on its other side, so one side is allowed and named in the notes | A |
| R-27 | Only the nearest part to a tab is named | All parts closer than 3 mm, ceramic capacitors first, because they are what cracks | A |
| R-29 | A tab of 4 mm passes in silence | A limit of the fabricator in `PanelLimits` | A |
| R-30 | "in the way: a hole at the edge" | Which one, where, and the widest tab that fits | A |

### Group 2: single functions

| # | Point | Decision | |
|---|---|---|---|
| L-Z5 | A USB pair with 160 Ω, and `EMCValidator` is silent | `pair-impedance`: the pairs whose names or connectors say what they are (USB 90 Ω, Ethernet 100 Ω, HDMI 100 Ω, CAN and RS-485 only when the test names them), or that the test names. The number comes from the use case behind `b.impedance`. Without a stackup in the file, or without a solver, the line is a warning that says so, never a pass | B |
| L-Y26 | The loop of a converter is not looked at | `converter-loop`: input and output capacitors of a converter, how far the loop goes, and whether a small ceramic is there. Which pins these are follows from the nets around the inductor and from the names of the pins | B |
| L-Z2 | Copper under a metal nut | The field **`Metal-Diameter`** of a part, in millimetres, on both sides or `front 8, back 6`. `JLCPCBDFM` stays about the factory, so this is `metal-clearance` beside `body-spacing`, for copper of another net, tracks, and vias under it | B |
| D-14 | Wider supply tracks | `d.widen(#{ net, to })`: as wide as the rules allow, piece by piece, and the places where it stayed narrow, with what is in the way | me |
| D-7 | Why is there no place for a via? | `d.why_no_via(at, #{ net })`: the nearest places that are almost legal, what limits each, and how much is missing | me |
| | 190 footprints of KiCad cannot be read | Pads with an arc in their own shape, and trapezoid pads | me |

### Group 3: large functions

| # | Point | Decision | |
|---|---|---|---|
| L-X13 | Models that stand a metre away | The test `Models3D`: a file that is missing, a model that is far from the pads of its part, one that is sunk into the board or floats above it | C |
| L-X16 | Clearance against a case | `b.clearance_3d(#{ step, at, parts })`: the distance of parts, pads, and pins to solids from a file | C |
| L-Z4 | Two boards that are plugged together | A file that says which connector meets which, and how the boards lie. The test `BoardStack` checks that the pins that meet have nets that belong together, that the connectors lie on each other, and where the ground is far from a signal | B |
| D-20 | Variants of KiCad 10 | `--variant` for the exports, `CplRotation`, `PartAvailability`, and pictures; `schematic().variants`; `d.set(ref, #{ variant, dnp, … })` in a draft of a schematic | A |
| D-17 | Inductance from a pad to ground | `b.inductance(from, net)`, and a table for a whole part. Straight pieces of copper with the known formulas for partial inductances, over a plane as a mirror. No program is needed | B |
| D-6 | Place and route in one loop | `d.improve(#{ … })`: takes a net that stays open, moves small parts beside the place that is too narrow, takes the tracks there away, routes again, and keeps what is better by a number that the answer shows | me |

### Group 4: what waited for use

| Point | Decision | |
|---|---|---|
| Turned copies in a panel | `turn: 180` for every second row or column | A |
| Different boards in one panel | `panel make` takes more than one project. Refused with a reason when layers, stackup, or thickness differ | A |
| Panels in `pcbcraft.yaml` | `panels:` with a name, like `scripts:` | A |
| A test of logic that stays with the project | The test type `Logic`: a testbench beside the project, run by GHDL | C |
| Is a test of logic any good? | `mutate: true`: swaps lines on a part, one after the other, and lists the swaps that the test did not notice | C |
| Texts on a board that is open in KiCad | The bridge has to know texts. It is a program of its own, in a repository of its own | me |
| An order of a panel | Only a person can place it | the user |

### Refused

Decided by the user on 2026-12-30.

| # | Point | Why |
|---|---|---|
| L-Y30 | The description of a part against its nets | Free text cannot be checked without guessing |
| L-Y42 | Change the type of a pin of a symbol | KiCad's symbol editor does it. `d.refresh_symbol` brings it to the sheets |

## Solids without a reader for STEP

Plan 017 put `Models3D` and the case off, because both needed a reader for STEP. They do not: `kicad-cli pcb export glb` reads the models, turns them into triangles, and names each node after its part. Tried with KiCad 10.0.9: `--no-board-body --component-filter "J17"` gives one part in half a second, and a scratch board with one footprint whose model is the file of a case gives the case. So KiCad reads the solids, and pcbcraft reads GLB: a JSON text and a list of numbers.

## Phases

Work is divided between three agents and me. Each has a branch from `open-points`, and I read and merge them. After each group the program and the skills are installed, so that others can try them.

| Phase | What | Done |
|---|---|---|
| 1 | Panels | |
| 2 | Single functions | |
| 3 | Large functions | |
| 4 | What waited for use | |
| 5 | All suites, trials on copies of real boards, review | |

## Decisions on the way

Written down as they are made, each worker under a heading of their own.

### Panels and variants (A)

### Converters, pairs, and stacks of boards (B)

### Solids and logic (C)

**How KiCad reads solids** (KiCad 10.0.9)

- The plan wanted to export the board of the user and to find a part by the name of its node. The names are not unique, and one unreadable model makes the whole run fail. So a small board of our own has every file once. This is also faster: the 231 parts of a real board share 49 files.
- kicad-cli says that a model is missing, with exit code 0 and in the language of the user. For a file that it cannot read it says nothing in some cases. So a model is judged by whether it is in the result.
- Its triangles are up to 0.07 mm off a round face, for a small part as for a large one. At five times the size it is 0.014 mm. A few files cannot be made larger (one of the potentiometers of KiCad's library), and the packed ones stay as they are whatever the board says, so both are read as they are.
- KiCad 10 has no `.wrl` files any more. Its 3D view takes the `.step` beside them, its export does not, so the endings are tried here.
- Several runs at once need a folder each: kicad-cli writes to one fixed name in the folder of the result first, and two runs in one folder mixed up their parts.
- Those 49 files take 13 s the first time, with four programs at once, and 0.4 s from the cache.

**The limits of `Models3D`** come from the models of KiCad's demo boards (3700, of which 2400 can be read here, because the others lie on somebody's own disk), of the two real boards, and of three older states of one of them.

- Position: the report proposed 0.2 mm from the middle of the pads. That would report 77 good parts, because a connector or a module has its pins at one end. The middle is compared with that of the pads, the courtyard, and the body on `F.Fab`, and the closest one counts. Then every good model is at most 0.12 of its own size beside its part, and the wrong ones start at 0.31. The limit is 0.25 of the size.
- Height: the lowest point says nothing about a part with pins. So 16 by 16 places under the part are looked at, just below the surface, and those in a hole, a cutout, or beside the board do not count. Of a part without holes nothing may be there. A toggle switch that goes through the board has 0.125 of its area there, a sunk body all of it; the limit for parts with holes is 0.25.
- State e2e0f08 of the real board has the 7 models that were a metre away (1143 and 1206 mm), 5 that are 0.5 to 1.4 mm beside their part, and 4 that are half in the board. The test finds these 16 and nothing else. On the boards as they are now it finds one thing: the balls of two WLP-9 chips are 0.26 mm in the board. Of the demo boards only the CM5 board has a finding: a module that is drawn as two footprints, one of which has the models of both.
- vme-wren and jetson-agx-thor could not be read when the limits were made, because of rectangles and arcs in their custom pads. Now they can, and the limits stay. On vme-wren (1508 footprints, 164 models packed into the board) every model that is there lies on its part, and two files are missing that KiCad 10 no longer has, for four chips. On jetson-agx-thor nothing can be judged but that: all its models are on the disk of its author, behind the variable `ANT3DMDL`.

**`b.clearance_3d`**

- The keys are `step`, `at`, `turn`, `parts`, `to`, `ignore`, `board`, `pin_length`, `within`, and `limit`. The report had only `step`, `parts`, and `pin_length`: without a place for the file the case and the board would need the same zero, which is only so when the case was drawn around a STEP file from KiCad.
- Every solid of the file is measured on its own. A part that stands on the bottom has the distance 0, and that would hide how close it is to the lid.
- `pin_length` counts from the other side of the board, because that is what a ruler shows. A pin is as thick as its hole, which is a little too much. It is used only when the model has nothing under the board, and the answer names the parts for which it would have been needed.
- A STEP file of the real board from KiCad, put at `[0, 0, -thickness]`, has the same distances to other parts as the parts on the board themselves: 19.942 and 44.490 mm on the front, and 82.685 instead of 82.682 mm for a part on the back, which KiCad draws 0.1 mm lower.
- All 231 parts of that board against each other take 1.9 s in a build for debugging, the whole board against a case of three solids 1.3 s, once the models are read.
- A test with a limit is part of `Models3D` as `cases`, because it was little work and needs the same models. Parts have to keep the distance. The board only has to stay out of the case, since it lies on it.
- Not done: STL files. KiCad finds no solids in them, and the error says which files it reads. FreeCAD and every CAD program that makes them writes STEP too.

**The test type `Logic`**

- It is the use case behind `ghdl run` with other clothes, not a second one: the same `connect`, the same checks of the nets, the same judgement of what GHDL prints. What works on the command line is copied into the file.
- `schematic` is a map of the parts, as in `Simulation`, and `benches` are the tests, each a line of its own. `high`, `wire`, `settle`, `top`, `time`, and `option` have the names that they have in `ghdl run`.
- The schematic is read from its files, not from KiCad's netlist as `Simulation` does. The netlist would need `kicad-cli`, and a second way to find the connections could disagree with the first. For this `Basis` was divided: `Sheets` answers questions about parts and nets, and `Basis` adds the libraries that a draft needs.
- An assertion with the severity `warning` warns, but only one in a file of the project: the libraries of VHDL warn of every level that is not known at the start.
- A test needs parts of the schematic. VHDL that knows nothing of the board would pass whatever happens to it, and `pcbcraft ghdl run` has an exit code already.
- Tried on KiCad's demo interf_u, an ISA card with a '245, a '688, and a '541: addresses, both directions of the bus, and the strobes, in 0.1 s with the models of the skill.

**Is a test of logic any good? `mutate`**

Mistakes that are made, because people make them and ERC is silent:

| Mistake | Where |
|---|---|
| Two lines swapped on one part | Pins whose nets, or whose own names, differ only in their numbers or in an inversion: D0 and D5, 1A and 2A, Q and ~Q. All pairs, not only neighbours: a test with 55 and AA finds each swap of neighbours and none of D0 and D2 |
| Two controls swapped on one part | Inputs that are no line of a bus: enable and direction, read and write |
| The same input of two equal parts exchanged | Two chip selects |
| A pin open | Every pin with a net but the supplies |
| A pull-up or pull-down missing | Every one that `connect` found |
| An input tied to the wrong supply | Active low taken for active high |

Not made, because one of these finds them too: a bus in reverse order or shifted by one (pairs), one label twice (the open pin and the pair), a short between two nets (a matter of the board, and DRC finds it), a pull-up that pulls down (the missing one).

Mistakes that change nothing are told apart in two ways:

- By the connections alone: when the parts with their nets, and the pulls, are the same as before, nothing is tried. This finds equal pull-ups in parallel, two pins on one net, and an address pin exchanged between two equal chips on one bus. A net that no other pin of the board is on, and that the test does not name, counts as no net. Without this the unused outputs of a '138 were most of what nobody noticed.
- By the model: pcbcraft does not know what a chip does, but GHDL does. For a mistake that the test did not notice, the part runs once as it is and once with the mistake, beside each other, with 20,000 random steps on its nets. A difference means that the test has a gap. No difference means that the pins are equal, but only for a swap, and only when each pin alone had an effect often enough: an input that is inverted changes something, an output was seen high and low. This finds the inputs of a gate. In all other cases nobody knows, and the answer says so (`unsure`).

Checked with the 17 models of the skill, with every pair of pins swapped on each: the pins that are called equal are those that are equal by the datasheet, the inputs of a '08, the two low enables of a '138 and of a '541, each pair of a '688, and clock and inhibit of a '165. One more is equal only for a model: input and enable of a regulator.

What was decided:

- An unnoticed mistake is a warning, and there is no key to make it a failure. It says that a test is weak, not that the board is wrong, and a mistake that no test can notice, such as a pull-up that only matters while a controller starts, would keep the test red for ever. `--baseline` shows those that are new.
- `unsure` is a note, not a warning, because an equal pin would warn for ever as well. It has to be read, though: see the flash below.
- It is off by default, also in the test type. A good test needs it once, and again when the board changes.
- When a test has more than one bench, one of them is enough to notice a mistake.
- At most 1000 mistakes, eight at once, and no new one after 30 s. The kinds take turns, so a limit leaves out some of each. How many of all were tried is always in the answer.

| Tried on | Mistakes | Noticed | Time | What the rest says |
|---|---|---|---|---|
| The example of the skill, '138 and '245 | 99 | 96, and 3 change nothing | 2 s | With 55 and AA in place of one bit at a time 72 are noticed. The 24 others are the swaps of two lines with the same level |
| interf_u: '245, '688, '541 | 224 | 191 | 3.5 s | 32 swaps of address lines or jumpers at the comparator. The test tried one setting of the jumpers. With four it notices 223, and the last one is a spare input whose output is not connected |
| Copy of the DCC decoder: flash and two amplifiers | 38 | 35 | 0.7 s | `unsure`: the lines IO2 and IO3 of the flash, swapped or open. The test only asks for the ID, which uses neither. Random levels never send the command for four lines, so the comparison cannot know |
| vme-wren: 32 data lines through two 16-bit transceivers | 561 | 560 | 7 s | The pull-up R99 at the enable, which only matters before the FPGA is ready |
| The same with a test that asserts nothing | 561 | 68 | 15 s | The longest case. The 68 are nets that float or have two drivers |

The times are those of a build for debugging, on 16 cores. Most of the time is GHDL.

Found on the way: on vme-wren the transceiver IC17 connects `VMEF.D8` to `VMEPX.D7`, `D9` to `D6`, and so on, while IC25 goes straight. KiCad's netlist and the board say the same. The lines end at an FPGA, which can put them back in order, so it may be on purpose.

### Drafts and the router (me)

- There is no `d.why_no_via`. The question is asked where a place is looked for, so `geometry find-free` answers it itself: `almost`, on the command line, over MCP, and in scripts, for the board and for a draft (`d.as_board()`). Without being asked it is there only when nothing is free, so that a good answer stays short.
- `d.improve` is a loop around the router, not a part of it: `route/improve.rs` takes copper and parts out of the way and calls the same `connect_all` as `route` and `autoroute`. Four steps are tried at a time, and the best of them counts, so the result does not depend on which is ready first. The first version stopped when no step left less open. On the trial board one net stayed open then, because its way cut a pour and nothing was "in the way". Now it clears places along the way in that case, and may leave another net open instead when nothing helps.
- Measured on a copy of longfred-v1b (231 parts, six layers, all tracks taken away): `autoroute` left five connections open after 110 s, and two after 90 s more. `improve` came from five to none in 85 s, with one capacitor moved by 0.5 mm. KiCad finds no error in it.
- `d.improve` takes no wishes as `arrange` does. `within` bounds how far a part goes, and `stay` names those that must not. Wishes can follow when somebody misses them.
- `d.widen` tries the widths with the same check that new tracks get, instead of working them out from the gaps. Rule areas and custom rules that ask for a width need no code of their own that way. It holds a track to the width of a soldered pad beside that pad, which no rule of KiCad asks for. It does not change the width in a via, because KiCad warns of a track that ends beside the middle of one.
- `d.fix_corners` did not say that it had changed the draft, so `verified` in the summary was still that of an older `d.verify`. It says `added` now.
- Texts and lines on a board that is open in KiCad need two new edits of the bridge, `print` and `restyle`. They are on the branch `texts` of its repository, as version 0.2.0, which is not released yet. pcbcraft still names 0.1.0 in `kicad-client/release`, because the checksums of a release are known only after it. It asks the bridge for its version and refuses texts with an older one, so nothing breaks until then. After the release: copy its `SHA256SUMS`, change `VERSION`.
- KiCad does not turn over what the same commit has changed before: a part came back with its old text. So the bridge has the part turned over first, and works out where the text is to be on the other side.
- Tried with KiCad 10.0.9 in a window that nobody sees: all 1610 texts of a copy of longfred-v1b, moved, turned, resized, and hidden or shown at once, were as asked for, and came back as they were. `make test-kicad-window` does the same on the board of the tests.
- Found on the way: KiCad gives a keepout of a footprint the settings that the *project* has for new zones, not its own defaults, when the part comes back through the API. `kicad::geometry::snags` compares with KiCad's defaults, so with other defaults in the project a move is not refused before. `apply` finds it afterwards and undoes it. To say it before, the snags would have to know the project, which `parse_board` does not get. Left as it is.
- All 15,472 footprints of KiCad 10.0.9 can be read now. The shapes of trapezoid pads, and of arcs, rectangles, and curves in pads of their own shape, are those of a plot by KiCad. A test with the installed KiCad reads the libraries.
