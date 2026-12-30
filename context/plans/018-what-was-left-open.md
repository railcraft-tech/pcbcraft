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

**R-28, the net of drawn copper.** A line or a shape of the board on a copper layer can have a net in KiCad. Two demo projects have such shapes, and KiCad counts them as connected: its DRC names one as the end of a missing connection. So this is not about panels. Decided:

- The reader gives the net to the shape, and `Shape::is_area_of_net` means pours and drawn shapes together. It is asked for planes, for ground in `EMCValidator`, for the heat of a pad, for what a track can end in, and for the gaps in `JLCPCBDFM`. The code that fills pours, or goes through them because they are filled again, still asks for `Zone`: a drawn shape stays where it is.
- Copper without solder mask is `(layers "F.Cu" "F.Mask")`. The reader knew only `(layer …)` and lost such a shape. Now it is on both layers. The margin of the mask is not added.
- Shapes in a footprint have no net in the file, so nothing changes for a net tie.

| Board | `JLCPCBDFM` before | after |
|---|---|---|
| Decoder, 2 x 2 | 972 errors of `inner-via-hole-to-copper` | none, like the board itself |
| `RoyalBlue54L-NFC-Antenna`, a demo of KiCad | 4 errors of `via-hole-to-copper` | none |
| `One-Air-Max`, a demo of KiCad | 11 errors of `pth-to-copper` | 7 |

**R-26, sides of a tab.** `tab_sides` is a list now, and one word still does. Decided:

- A tab between two boards is one bridge with a row of holes at each end, so it stands on a place that **both** sides have. `left` alone therefore gives the boards at the left rail a tab, and none between two boards. The other reading, a tab at the left of every board that ends at the right of its neighbour, was not taken: it would put a tab on the side that the person has just excluded.
- So what hangs on what is asked of the panel as it was built: boards and rails that are joined by tabs are one group, and more than one group is refused. The message names the pieces, `3 pieces: the frame with B1, B3; B2; B4`.
- A side that was asked for and has no tab is said, and so are boards that are held at one side only.
- `tab_at` replaces the search, so it does not go together with `tab_sides`. Its numbers are places on the board, as the answer gives them.
- `auto` never chooses one side by itself.

**R-27, parts near a tab.** The note names every part that is too near, once, with the tab that is nearest to it, and `tabs.onEachBoard` lists them for each tab as `tooNear`. Too near is what the search already goes by: 3 mm, and 5 mm for a ceramic capacitor. A capacitor counts as ceramic when its footprint does not begin with `CP`, KiCad's sign for one with a plus and a minus. Before, every reference with a `C` counted.

The list showed that the search was blind behind a connector. It compared places by the worst part alone, and on the decoder J1 is 0.3 mm from every place of its side, so all places were equal and the middle won, 0.59 mm from C603, a 1206. Now the lacks of all parts are added up, as squares, so that one part that nearly touches weighs more than several at half the distance. The same side now gets its tab of 4 mm at 103, with no ceramic capacitor closer than 5 mm.

**R-29, the width of a tab.** `PanelLimits.tab_mm`, reported in `fabricator.breaks`. Read on 2026-12-30:

| Fabricator | Least | Source |
|---|---|---|
| JLCPCB | 5 mm with holes, 4 mm without | [PCB capabilities](https://jlcpcb.com/capabilities/pcb-capabilities): "The minimum width of breakaway tab is 4mm." and "For breakaway with mouse-bites, the minimum width is 5mm." |
| PCBWay | 2 mm | [Panel requirements for assembly](https://www.pcbway.com/pcb_prototype/Panel_Requirements_for_Assembly.html): "Tab width has to be at least 2mm" |

Tabs of pcbcraft always have holes, so 5 mm holds at JLCPCB. It is a line in the answer and no refusal: a panel of 4 mm tabs can be the only one that a board allows, and then a person asks the factory.

**R-30, what is in the way.** A refusal names the things at each side, first those that close most places, with the place of a pad or a via: `a via of GND (100.45, 102.35)`. Then it names flags that hold all boards. Each was built before it is named, so the hint is no guess: other sides at the same width, and the widest narrower tab at the same sides, in steps of 0.5 mm down to 2 mm. Only when neither holds are both changed.

With names the decoder showed that the refusal itself was wrong. A row of holes passes between two vias at 105.1, and the search went in steps of 0.5 mm. Now it looks again in steps of 0.1 mm where the long steps find nothing, and **the decoder gets the tabs of 5 mm that it was refused**, without a word about flags. KiCad's DRC finds nothing new in this panel, and `JLCPCBDFM` nothing that the board does not have.

To look at more places, the search had to become faster. The edges of a pour are sorted into a grid now (`EdgeGrid`):

| Demo of KiCad | Search without the grid | with it |
|---|---|---|
| `video`, three tabs for each long side | 30 s | 0.4 s |
| `royalblue54L_feather`, refused | 12 s | 0.4 s |
| `tiny_tapeout` | 2.9 s | 0.1 s |

The hints of a refusal took 0.1 to 1.7 s on these boards. `stickhub` stays refused and says that nothing down to 2 mm helps. `royalblue54L_feather` is told that 2 mm would fit, and that JLCPCB asks for 5.

### Converters, pairs, and stacks of boards (B)

### Solids and logic (C)

### Drafts and the router (me)
