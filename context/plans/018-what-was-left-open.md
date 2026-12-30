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
| L-Z2 | Copper under a metal nut | The field **`Metal-Diameter`** of a part, in millimetres, on both sides or `front 8, back 6`. `JLCPCBDFM` stays about the factory, so this is a test type of its own, `MetalClearance`, for copper of another net, tracks, and vias under it | B |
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
| 1 | Panels | 2026-12-30, installed |
| 2 | Single functions | 2026-12-30, installed |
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

**R-27, parts near a tab.** The note names every part that is too near, once, with the tab that is nearest to it, and `tabs.onEachBoard` lists them for each tab as `tooNear`. Too near is what the search already goes by: 3 mm, and 5 mm for a ceramic capacitor. A capacitor counts as ceramic when its footprint does not name another kind, by the same rule as in `converter-loop`. Before, every reference with a `C` counted.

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

**Turned copies.** The flag is `--outside right`: the side that looks out of the panel at both ends. Decided:

- It names the wish and not the way. Which half is turned follows from it: for the right side the first column, for the left one the last. `turn: 180` with rows or columns would have needed a second word for which one starts, and the usual wish would have been a guess. The side across from it is "face each other".
- **Half of the boards are turned, and not every second one**, as the plan had it. With two columns this is the same. With more, every second one shows the same side at both ends only when their number is even, and connectors that reach over the edge meet each other in the gaps between. A side that alone can have tabs holds two columns either way, and never more.
- Sides and places stay those of the board. In the middle left meets left, so one tab there needs two places on the board, as far from the middle of the side on both ends. The search looks for such pairs. With two columns left and right no longer meet, and each side looks for its own place.
- A refusal tries `--outside` as well, and names it first, because it keeps the sides that somebody asked for. `auto` turns nothing by itself.
- Only 180°. A turn by 90° would need rows and columns of different sizes, and nobody asked for it.

The text of the board is turned once, and the copies are made of it like all others. What KiCad does with angles was measured: a board with one of each kind of item was plotted alone and in a panel, and the plots compared line by line. Found that way: KiCad draws a text of a part so that it can be read, so in a turned copy each gets `unlocked` and the angle that it is drawn with. The same holds for dimensions, whose text KiCad also moves. A text box in a part counts its angle from the part, and all others from the board. A dimension in a part has places of the board, which **a copy that is not turned had wrong as well**: all copies had them at the first board.

Compared were the lines, flashes, and areas of 12 layers of a copy that is turned and one that is not, for seven demos of KiCad: `ecc83` (1,900 for each copy), `interf_u` (5,800), `pic_programmer` (9,800), `CM5_MINIMA_3` (25,200), `One-Air-Max` (32,900), `video` (37,500), and `tinytapeout-demo` (38,800). Everything is there but some pours. KiCad fills those again before a panel is made, so they are others than in the files of these demos, and they are the same in both copies. Letters differ by up to 3 nm and the ends of arcs by up to 70.

The case of the report works: the decoder, 2 x 2, `--outside right --tab-sides right`, has four tabs of 5 mm at 103.5, all at the frame. KiCad's DRC finds nothing new. All 179 parts are in the CPL of each copy at their place, on the same face, and with 180° more in the turned ones. `JLCPCBDFM` finds four times what it finds on the board. And `interf_u`, whose courtyards overlap when its copies stand beside each other, has nothing new with `--outside right`.

**Texts with variables.** Found on the way to different boards in one panel, where `${REVISION}` can only be that of one of them. It was wrong with one board as well: `${PROJECTNAME}` and `${FILENAME}` printed the name of the panel on the silkscreen, and `${R1:VALUE}` printed `<Unknown reference: R1>`. Now the copies get the values of their board. Tried with 13 variables, plotted from the board and from its panel. On the demos of KiCad and on our own boards only one text has such a variable, the `${REVISION}` of the Jetson board.

**Different boards in one panel.** `panel make main.kicad_pro relay.kicad_pro --rows relay:3`. Decided:

- The copies of one board stay together, as a block in a window of its own, and all blocks are in one frame with a strip between them. A tab needs something to stand on, and beside a board of another size there is not always one. PCBWay asks for the same: "we suggest add tab routes between boards instead of V-scoring". So there are only tabs, and only a frame. Of all ways to break the blocks into rows the one with the smallest area is taken.
- **The copies are numbered through the whole panel**, so what a copy is called says its board as well. `B3/GND` and `R1_B3` never meet another one, and nothing has to be refused because of names. A second mark for the board, such as `relay.R1_B3`, would only have made the designators longer. `copies` in the answer has the table.
- One way to say for which board something is: `relay:3`, `relay:left`, `relay:left=104.5`. Without a name it is for all.
- Refused are other numbers of layers, a thickness of the board, the copper, or the insulation that differs by more than 5 %, a permittivity by more than 15 %, and other values in Board Setup that hold for the whole file, such as `pad_to_mask_clearance`. In a panel they would change one of the boards in silence. A colour or a finish that differs is a note. Embedded files of one name with different contents are refused too.
- **Each board is measured by its own rules.** The project of a panel can only have one set, that of the first board. So `panel make` lets `kicad-cli` check the panel once for each board, with its project and custom rules, and takes from each run what is about this board. KiCad's own window measures all of them by the rules of the first, and the documentation says so.
- The BOM is made from the schematic of each board, and rows with the same part become one. The corrections are those of each project.

What the fabricators say, read on 2026-12-30:

| Fabricator | Designs | Cost |
|---|---|---|
| JLCPCB | [Up to 10](https://jlcpcb.com/help/article/instructions-for-ordering): "the number of designs in the panelized Gerber file should be no more than 10" | [Extra](https://jlcpcb.com/help/article/in-what-cases-will-there-be-charged-extra): "If there is more than 1 design in your file, an extra cost will be applied." How many are free differs from page to page |
| PCBWay | No number found | [Extra](https://www.pcbway.com/blog/Engineering_Technical/Why_is_there_additional_cost_for_panel_PCBs_.html), and "if something wrong with just one kind board, the entire board has to be scrapped" |

So `PanelLimits.boards` is 10 for JLCPCB and unknown for PCBWay, and `fabricator.cost` is said for both. A turned copy is no design of its own.

Tried with KiCad 10.0.9:

| Panel | Result |
|---|---|
| The decoder and its programming board | Refused: 6 and 4 copper layers |
| `ecc83-pp` and `microwave` | Refused: `pad_to_mask_clearance` is 0 and 0.2 |
| `ecc83-pp` twice and `interf_u` twice, one turned | Every line and flash of the Gerbers of each board is there, each part in the CPL at its place, each value in the BOM, and the DRC finds nothing new |
| `complex_hierarchy`, `interf_u` twice, and `pic_programmer` | 174 x 429 mm, nothing new in the DRC, 179 parts in the CPL. One DRC of the panel takes 10 s. The three run at the same time, which took 26 s in all instead of 34 |

### Converters, pairs, and stacks of boards (B)

**`pair-impedance` (L-Z5).**

- A pair that the test names fails, a guessed one only warns. No name says whether USB runs with 480 or with 12 Mbit/s, and the fields of a board from the factory are ±10 % themselves.
- A pair is guessed by the name of its net, by its sheet, or by a connector: its footprint says USB, HDMI, RJ45, or type C, and either the names of the pins or those of the nets make a pair. A bus with a slow name (CAN, RS-485) on an RJ45 is not guessed.
- A guessed pair counts from a length on: 15 mm for USB, a sixth of its edge of 500 ps, 3 mm for HDMI and SuperSpeed, 25 mm for Ethernet. What is shorter is named in a note.
- The number is the mean along the line. First come the cuts with the most track, at most 8. A line that looks wrong is then calculated up to 90 % of its length before it is reported: two of the demo boards of KiCad looked wrong by the first 8 cuts (80.6 and 104.2 Ω) and are right as a whole (82.0 and 97.7 Ω).
- Four cuts are calculated at once, also for `b.impedance`, because each run of Elmer keeps one processor busy. The check is work that starts when its line is asked for, so a skipped line costs nothing.
- Without Elmer it warns with the reason, also for a pair that the test names. The same when Elmer crashes or a minute is over.

| Board | Pairs | Result | Time |
|---|---|---|---|
| longfred-v1b, 6 layers | `USB_A`, `USB_DP`/`USB_DN` | 91.5 and 82.1 Ω, right | 2.7 s |
| its encoder board on 2026-12-29, 2 layers, no stackup | `USB_A` | 169 Ω, and no stackup: the case of the report | 5.7 s |
| the same board today, 4 layers | `USB_A` | 97.0 Ω, right | 1.9 s |
| plux22-decoder, its programming board | USB of 5 to 11 mm | too short | 0 s |
| CM5_MINIMA_3 (demo) | 4 Ethernet, 4 HDMI, 2 USB | 98 to 100, 98 to 100, 87 and 91 Ω, right | 10.7 s |
| tiny_tapeout, One-Air-Max, RoyalBlue54L (demos) | 1 USB each | 83 to 98 Ω, right | 1 to 4 s |
| StickHub (demo), 2 layers | upstream port of a USB hub | 125 Ω, true: 0.15 mm wide with 1.5 mm to the ground | 9 s |
| jetson-agx-thor-baseboard (demo, pads rewritten) | 40 USB, most of them SuperSpeed | 83 to 96 Ω, right | 44 s |

On the Jetson board the first version took 9 minutes and calculated nothing: a cut across a large pour asked at each crossing whether it is inside. Now it asks once for a cut, the pairs are prepared side by side, and a pair that is not prepared within half of the minute is named as not calculated. That makes `b.impedance` faster on every board with pours.

Measured while three other builds ran on the same 16 processors. jetson-agx-thor-baseboard and vme-wren cannot be read at all, because pcbcraft does not know `gr_arc` and `gr_rect` in a pad.

**`converter-loop` (L-Y26).**

- It only warns. What a converter is follows from names, and a wrong guess must not fail a build.
- The nets around the inductor do not tell a buck from a boost, the names of the pins do: a chip fed from the far end of the inductor steps up, one fed from elsewhere steps down. Both boards of dcc-hardware have no names of pins in the board file, so they are read from the schematic as well.
- Not judged, but named: transistors outside of the chip, an inductor to ground, and names that fit both ways.
- The way is straight from pad edge to pad edge, as in `cap-loops`. So it is never too long, and a detour of the track is not seen.
- A missing small capacitor is only reported when the nearest one is farther than 3 mm there and back. On the Jetson board two converters have 22 µF at 2.5 mm and no 100 nF, which is what their datasheet draws. The inductance is the one of the package, not of the value. For the same reason small means up to 1 µF, as in `decoupling`, and not 100 nF.
- A capacitor below 10 nF does not count: without this rule 47 pF for the radio at `U1` of longfred-v1b hid that the next one is 4.3 mm away.

| Board | Converters | Result |
|---|---|---|
| longfred-v1b on 2026-12-29 | charger U3, boost U9, buck in U1 | U3: 5.5 mm from PMID through 22 µF, U9: 4.2 mm from VOUT through 22 µF, no small one, no place for a snubber: all three points of the report |
| longfred-v1b today | the same | 1.8, 1.8, and 4.3 mm, right. The places for the snubbers are found |
| plux22-decoder, its programming board | 2 bucks; 1 boost with a diode, 1 buck | 1.0 to 3.5 mm, right |
| CM5_MINIMA_3, One-Air-Max, RoyalBlue54L (demos) | 4 bucks, 1 buck-boost charger | 0.9 to 3.2 mm, right |
| jetson-agx-thor-baseboard, vme-wren (demos, pads rewritten) | 16 bucks, 4 of them in one chip | 0.8 to 4.8 mm, nothing to report |
| pic_programmer (demo) | 1 boost with a diode | 32 mm through an axial 22 µF: true |
| 12 other demos | none | nothing said, also not about filters with an inductor |

**`MetalClearance` (L-Z2).**

- It is a test type and not a line of `JLCPCBDFM`: no factory has a limit for it, and a board for PCBWay needs it too. `PadMask` stands beside `JLCPCBDFM` for the same reason.
- A pour of ground under metal that is not connected is no finding. Most boards that were tried have one there, and the case is ground on most devices. A second ground is one, and so is every other net.
- Head and nut are one piece of metal, so the pad on one side gives its net to both.
- What is closer than 0.2 mm to the edge only warns: M3 has 0.1 to 0.2 mm of play in its hole.
- Nothing is guessed. The note names the holes without the field, which are the footprints `MountingHole` and those that are nothing but a hole of at least 1.6 mm with one pad.
- The metal is round. The frame of the switch at `H3` is 7.9 × 13.2 mm, so its field says 7.9 and the corners are not looked at.

| Board, with the field added to a copy | Result |
|---|---|
| longfred-v1b before the ring of ground, `H3` with `front 7.9, back 11` | 8 nets under the nut, 1 under the frame: the case of the report |
| longfred-v1b on 2026-12-29 and today, `H3` | right, on GND |
| the same boards, `H1` with 6 mm | a via of `/EPD_RST` 2.82 mm from the middle of the hole, 0.18 mm under the head: true, when the head has 6 mm |
| plux22-programming-board, CM5_MINIMA_3, ecc83, pic_programmer, RoyalBlue54L, tiny_tapeout, vme-wren: 32 holes with the usual head | nothing to report |
| jetson-agx-thor-baseboard, 13 holes with the usual head | 5 warnings for copper 0.00 to 0.13 mm beside the head |
| all boards without the field | nothing said beside the note |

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
- Two demo boards (vme-wren and jetson-agx-thor) cannot be judged, because pcbcraft cannot read the rectangles and arcs in their custom pads.

**`b.clearance_3d`**

- The keys are `step`, `at`, `turn`, `parts`, `to`, `ignore`, `board`, `pin_length`, `within`, and `limit`. The report had only `step`, `parts`, and `pin_length`: without a place for the file the case and the board would need the same zero, which is only so when the case was drawn around a STEP file from KiCad.
- Every solid of the file is measured on its own. A part that stands on the bottom has the distance 0, and that would hide how close it is to the lid.
- `pin_length` counts from the other side of the board, because that is what a ruler shows. A pin is as thick as its hole, which is a little too much. It is used only when the model has nothing under the board, and the answer names the parts for which it would have been needed.
- A STEP file of the real board from KiCad, put at `[0, 0, -thickness]`, has the same distances to other parts as the parts on the board themselves: 19.942 and 44.490 mm on the front, and 82.685 instead of 82.682 mm for a part on the back, which KiCad draws 0.1 mm lower.
- All 231 parts of that board against each other take 1.9 s in a build for debugging, the whole board against a case of three solids 1.3 s, once the models are read.
- A test with a limit is part of `Models3D` as `cases`, because it was little work and needs the same models. Parts have to keep the distance. The board only has to stay out of the case, since it lies on it.
- Not done: STL files. KiCad finds no solids in them, and the error says which files it reads. FreeCAD and every CAD program that makes them writes STEP too.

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
