# What two boards showed right before the order

Status: planned on 2026-12-29, built on 2026-12-30. What waits for a decision is in [Not now](#not-now).

The two agents of [plan 014](014-routing-of-a-dense-board.md) kept writing after that plan was finished:

- **L:** `longfred-v1b`, 6 layers, and its encoder board. Points X7 to X16, Y12 to Y38, Z2 to Z5.
- **D:** the sound decoder of 30 × 16 mm, up to its review before the order. Errors 5 to 14, wishes 6 to 8 and 13 to 22, review 15 to 20.

While the work went on, both reports got more points: L-Y39 to L-Y43, and 21 to 31 of the review of the decoder (**R**).

The new points are mostly about the last steps: does what is ordered match what was checked? One rule holds as before: **pcbcraft does not depend on Python.**

## Reports

Each point is checked against the code before anything is changed. The letter at the end says who does it: see [Phases](#phases).

### Wrong results

| # | Report | Found | Decision | |
|---|---|---|---|---|
| L-Y12 | `update-pcb` writes the keepout areas of a new footprint at a wrong place, and DRC is silent | True. A file of a library has the points of a zone from the middle of the part, a board file has them from the corner of the sheet. `on_board` only writes the place of the part | The points move, turn, and turn over with the part, also when a part is made anew where the old one was | A |
| L-X9 | `d.move` with a turn, on a part that `update-pcb` has just added, is refused with "KiCad did not do only what was asked" | True. Libraries whose things have no ids: 12,052 of the 15,472 footprints of KiCad. Without an id nothing in a part can be found again after a move | A new part gives an id to everything in it | A |
| D-16, D-17 | Nothing checks the turns in the CPL, nor the mark of polarity | True. It is the most expensive mistake in an order | A new test, `CplRotation`: [below](#turns-in-the-cpl) | B |
| L-Y21 | The BOM has rows without a number, and the CPL a part that is not in the BOM | True, both files are made without looking at each other | Both exports compare the two lists. A placed part without a number is an error of the command: [below](#bom-and-cpl) | B |
| R-31 | `export cpl` says nothing about a `corrections.yaml` that lies beside the project | True | `export.corrections` in `pcbcraft.yaml` names the file, for the export and for `CplRotation`. One that nobody named gives a warning | B |
| L-Y40 | The router leaves gaps of some hundredths of a millimetre to copper of the same net | True, KiCad has no rule about them, and nobody can etch them | A gap that is too narrow counts like a neck: the router avoids it, and the answers have `narrowGaps` | me |
| D-13, D-18 | `b.fields` goes on when the result is ready, and after `ABORT` nobody says that the line still rings | Half true. It ends by itself since 29 December, but a run that somebody stopped by hand counted as whole | `ringingLeft` in the answer always, a line in `leftOut` when it is above the limit, and `ringing` to end sooner | me |

### False alarms

They count as much as wrong results: 359 lines that are not true hide the one that is.

| # | Report | Decision | |
|---|---|---|---|
| D-15 | `annular-ring` holds vias against the limit for plated holes | JLCPCB has another rule for vias, and `via-diameter` has it already. `annular-ring` is for pads | C |
| L-Y13 | `npth-to-copper` gives 0.000 mm for a hole inside its own ring-shaped pad | The way is measured to the edge of the copper. A hole in the opening of a ring does not touch it | C |
| L-Y19 | `silk-to-pad` gives 0.000 mm for a circle around a test pad, and for the box of a text | A circle without a fill is a line. A text is measured by its strokes, when the board file gives them, and by its box only as a warning | C |
| L-Y14 | Only `body-to-edge` can leave a part out | `checks: #{ "smd-pad-spacing": #{ allow: ["U4"] } }`, in the form that `EMCValidator` has. `allow` names parts, and a part that is not on the board is an error | C |
| L-Y33 | `body-to-edge` fails for a part that no machine places | A part that is not in the CPL gets a warning | C |
| L-Y18 | The rule "silk clearance" from `board setup jlcpcb` also holds silkscreen against the courtyard, and against copper under the mask | A condition for the second item: the same silkscreen, or an opening of the mask | C |
| D-7 | `board setup custom` refuses because of holes that the profile has no rule for, and leaves an empty `.kicad_dru` | Only the kinds of holes that the profile has rules for are probed. A file that was not there before goes away again | C |
| L-Y15 | `SeriesPassives` fails without any pair in series | Nothing to check is no failure, unless `expect` names a pair | C |
| L-Y17 | `tests run --name` complains about each entry of `tests.skipped` for another test | Only a full run can know that an entry fits nothing | C |
| L-Y29 | A new description is refused because labels overlapped before | A change that moves nothing brings no new overlap | me |
| D-9 | `courtyard-overlap` where KiCad is silent | Repaired already in `25c1af5`, before this plan: half of the drawn line is taken off | |
| R-22 | The same as L-Y29 | As there | me |
| D-11, L-Y27 | `esd-path` counts vias, not the way, and does not see that a line branches off before the clamp | The way to ground is measured in mm of track and via, and the order along the copper is checked: connector, clamp, the rest | C |
| D-12 | `clock-routing` warns about a clock on an outer layer, although it needs no via there | Warn when the outer line has no whole plane below it, or is longer than the limit. A line of 0 vias above a whole plane is good | C |
| D-14 | `plane-gaps` says "no way around the gap" when the line has a whole plane on its other side | A warning with the name of the other plane, not a failure | C |
| D-20 | `export gerbers` warns about a loose rule when nothing on the board uses it | The line says what the smallest one on the board really is | B |

### Command line

| # | Report | Decision | |
|---|---|---|---|
| L-Y38, L-Y16, D | `parts search --query` waits forever | True: `parts search` reads the standard input to its end whenever that is no terminal. It is read only when `--query` and the attributes do not say what to look for | C |
| L-Y16 | `--query C45783` | A number of the catalog is asked for by its number | C |
| L-Y35 | `export 2d --symbol J17 --side front` ignores the side | A side that is given wins | C |
| D-6 | A refusal prints 210 kB of DRC | The first sentences, and the place of the report | C |
| R-23 | `download-model` says the same for HTTP 403 and for a number that EasyEDA does not have | Two answers, and for the second one how to find a part of the same maker and package | B |
| D-10 | `at` in the violations of a schematic has no unit | `atMm` beside it, so that nobody who reads `at` today breaks | me |
| D-22 | `schematic().parts` has no fields | It gets them | me |
| D | `export cpl` prints 110 lines | The parts that a rule has turned, and a count of the others. `--verbose` has them all | B |
| L | `download-datasheet` says "LCSC has no part" for a part that `parts search` finds | Two different answers for "no such part" and "LCSC has no page for it", and the datasheet that JLCPCB has for the number as a second place | B |
| D-19 | `download-model` gets HTTP 403 after 20 parts, and keeps nothing | Answers of EasyEDA are kept in the cache of the user, as the stackups of JLCPCB are | B |
| L-Y25 | `download-model` always writes the footprint too | `--models-only` | B |

### Parts, stock, and order

| # | Report | Decision | |
|---|---|---|---|
| L-Y23 | There is no notion of a spare part | The user decided: the field **`LCSC-Fallback`** is the standard of pcbcraft: [below](#spare-parts) | B |
| L-Y24 | `PartAvailability` does not know what the customer has in stock at JLCPCB | `ownStock` in the test: the number and how many. A file of its own would be one more format for one number | B |
| D-18 | Nobody says that a board of 30 × 16 mm with parts on both sides cannot be ordered with assembly as it is | A warning, `assembly-size`, in `JLCPCBDFM`. It points to panels ([plan 016](016-panels.md)) | C |
| R-24 | `CplRotation` or the datasheet should say when the datasheet numbers the pins in another way than EasyEDA | **No.** A drawing in a PDF cannot be read reliably. `CplRotation` warns when the numbers of the pads differ, and says to look | |
| D-21 | Difference of two BOM or CPL | **No.** Both are sorted text, and `git diff` shows them. What was meant is whether a variant is right, see variants below | |

### Changing a board

| # | Report | Decision | |
|---|---|---|---|
| L-Y37, D-8 | `update-pcb` with another footprint shows a reference that was hidden | A text keeps whether it is seen. It keeps its place only with the same footprint, because the old place means nothing in another one | A |
| L-Y31 | `d.unroute(#{ pad })` finds nothing when the pad has a new net | It takes the copper that touches the pad, and says of which net it was | A |
| L-Y32 | `update-pcb` leaves tracks of the old net on pads, without naming them | `leftOnPads` in the answer, with the ids for `d.unroute` | A |
| L-X8 | A part that is only on the board cannot get another footprint | `replace` of `update-pcb` or `d.replace`, whichever needs less new code. It is the same change as a new footprint from the schematic, without the schematic | A |
| L-X11 | Footprints of a board into a library | `pcbcraft footprint export --from-board --library NAME`. The names on the board and in the schematic change with `d.set` and `update-pcb` as today | A |
| L-X14 | From 2 to 4 copper layers | `stackup apply` is there since plan 015. What is missing is the number of layers: only more of them, or fewer when nothing is on them | A |
| L-X10, D-16 | Texts and lines of the silkscreen can be neither moved nor hidden | [Below](#texts-of-the-silkscreen). Trimming the outlines of footprints: **no**, that is the footprint's own business, and `FootprintSync` would complain | me |
| L-X7, D-13 | A via of a signal gets no via of ground beside it, and after routing there is no room | [Below](#vias-of-ground-beside-signals) | me |
| L-Y20 | A via 1 nm beside the end of a track | The draft takes them as one point, and writes the same number for both | me |
| L-Y28 | `b.impedance` of a draft does not see a zone of the same draft | The zone is filled as `d.refill()` does it, and `leftOut` says that it is an estimate | me |
| L-Y34 | Nobody says that a net got narrower | `narrower` in the summary: net, before, now | me |
| L-Y36 | `find_free` and `move` do not see texts of the silkscreen | A soft note, never a refusal | me |
| L-Y39 | A new part shows its texts as the library has them, although all others of its kind are tidied up | A new part takes over how most parts with its footprint have them | A |
| L-Y41 | A moved part covers texts of others | Done with L-Y36: `coversPrint` | me |
| L-Y43 | `d.route` adds vias of signals without ground, and only `EMCValidator` tells | `viasWithoutGround` in the summary. It does not count against `ok`, because a slow signal needs none | me |
| R-21 | A text of a schematic that is not true any more can only be deleted and written again | `d.set_text(id, #{ text, at, size })` for schematics | me |
| L-X15 | A script outside pcbcraft wiped 237 exclusions of DRC | Not ours, and with L-X9 and L-X10 nobody needs that script. pcbcraft itself never writes that list. **No** note in `kicad status`: it does not know the list of yesterday, and git does | |
| L-Y22 | Mirrored footprints from before 22 December lie in the libraries | `CplRotation` finds them, because mirrored pads fit at no turn, and says so | B |

### Not now

Each of these needs a decision of the user, because it is a feature of its own.

| # | What | Why not here |
|---|---|---|
| D-6 (wish) | Place and route in one loop | The largest step for dense boards, and the most work. `arrange` and `autoroute` stay as they are until then |
| L-Z4 | Two boards that are plugged together | A new kind of project file: which connector meets which |
| L-X13 | A test `Models3D`: a missing file, and a model that is far from its pads or in the board | Where a model stands follows from its solids, so it needs the same reader for STEP and WRL as L-X16. `parts download-model` writes the right place by now |
| L-X16 | Clearance in 3D against a case | Needs a reader for STEP solids |
| D-17 (wish) | Inductance from a pad to ground | A new kind of calculation, or FastHenry as a program of its own |
| L-Y26 | The hot loop of a converter in `EMCValidator` | Needs to know the pins of a converter |
| L-Z5 | Impedance of USB and Ethernet pairs in `EMCValidator` | `b.impedance` calculates it. As a test it needs a target for each net |
| D-20 (wish) | Variants of KiCad 10 | Touches schematic, BOM, CPL, and update of the board |
| D-14, D-7 (wish) | Wider tracks, reasons why a via has no place | The second one is mostly in `via_places` |
| L-Z2 | Copper under a metal nut | A field in the footprint, and a rule for it. Worth it, but alone |
| L-Y30 | The description of a part against its nets | Free text cannot be checked without guessing |
| L-Y42 | Change the type of a pin of a symbol | It needs a writer for symbol libraries, for one word that KiCad's symbol editor changes. `d.refresh_symbol` brings it to the sheets then |
| R-26 to R-30 | Panels: tabs on one side only, all parts near a tab, `inner-via-hole-to-copper` on a panel, 4 or 5 mm for a tab, a hole without a place in "in the way" | Belong to [plan 016](016-panels.md) |

## Spare parts

The standard of pcbcraft is one more field of the symbol:

| Field | Value |
|---|---|
| `LCSC` | The part that is ordered |
| `LCSC-Fallback` | Numbers separated by commas, the best one first: `C2837531, C318884` |

- `domain::parts` has the name of the field, and one function that reads the list. Each number is `C` and digits. Another text, a number that is there twice, and the number of the part itself are mistakes, and the message names the symbol.
- `PartAvailability` asks for the spare parts only when there is too little of the first one. When one of them has enough, the line is a **warning** with both quantities and the option for the export. When none has, it fails, and names them all. A board that can be ordered only with a change must not look like one that can be ordered as it is.
- `export bom --use-fallback SW1,SW2` puts the first spare part into the BOM, and `SW1=C318884` a certain one. Nothing is chosen without being asked. A part without the field, or a number that is not in it, is an error.
- **`export cpl` has the same option**, because the turn of a part belongs to its number.
- `CplRotation` also holds the spare parts against the pads of the board. A spare part that does not fit is worse than none.

## Turns in the CPL

`CplRotation` answers one question: when JLCPCB puts the part of this number at this place with this angle, do its pins hit the pads of the board?

- The footprint of EasyEDA for the number is turned by the angle of the CPL, and each pad has to hit the pad of the same number on the board. The angle comes from the same function as `export cpl`, so what is checked is what is ordered.
- Four answers: it fits; it fits after a turn by 90, 180, or 270 degrees, with the correction to write into the rotation file; it fits only mirrored, so the footprint of the library is an old one; it does not fit at all, or the pads have other numbers, which is a warning, because then nobody has compared anything.
- Parts with two equal pads fit twice. For them the mark counts: a dot or a bar on the silkscreen nearer to one pad. When both footprints have one, and they are at different pads, the test fails. When only one has it, that is a warning.
- The rule belongs to `domain::cpl`, the drawing comes through the port `EasyedaCad`, and the test is in the group `supplier`, because it needs the network.

## BOM and CPL

The use case compares both lists, whichever of them is exported: parts that are placed and have no number, parts in the CPL that are not in the BOM, and the other way round. The files are written, so that one can look at them, and the exit code says that they do not match.

## Texts of the silkscreen

- `b.texts(filter)` lists what is written: id, text, layer, place, size, box, whether it is hidden, and the part and the field that it belongs to.
- `d.text(words, #{ at, … })` and `d.line(#{ points, … })` add. `d.set_text("F1.Reference", #{ at, rotation, height, stroke, hidden })` changes one, by its name or its id. `d.erase(ids)` takes texts and lines that belong to no part.
- They go the way of the other changes of a draft: a picture, `items()`, `undo`, `verify`, and `apply` with the check that only this has changed. `apply` writes them **only to a board that is not open**, like zones.
- What is printed breaks no rule, so nothing is refused. `covers` names the pads, holes, and texts that lie there. `coversPrint` says the same of a part that moves, and of a free place that `find_free` returns.

## Vias of ground beside signals

`d.autoroute(#{ return_vias: 1.0 })`, and the same for `route`: a signal gets a via only where a via of ground fits within that distance, and both are placed together. The distance and the question whether one is needed at all come from the same function as `EMCValidator.return-path`, so that what the router draws passes the test. `d.stitch(#{ beside, net, radius })` does it for vias that are there, as many as fit, with a list of those that got none.

## Phases

Work is divided between three agents and me. Each has a branch from `feedback-3`, and I read and merge them.

| Phase | What | Who | Done |
|---|---|---|---|
| A | Update of a board: L-Y12, L-X9, L-Y37, L-Y31, L-Y32, then L-X8, L-X14, L-X11, L-Y39 | Agent A | 2026-12-30 |
| B | Order: `CplRotation`, `LCSC-Fallback`, BOM against CPL, then stock, cache, datasheets, answers of the exports | Agent B | 2026-12-30 |
| C | False alarms and the command line | Agent C | 2026-12-30 |
| D | Texts of the silkscreen, vias of ground, small things in drafts and schematics | me | 2026-12-30 |
| E | `b.fields` | me | 2026-12-30 |
| F | All suites, trials on copies of both boards, review | me | 2026-12-30 |

## Decisions on the way

Written down as they are made.

**Texts of the silkscreen (L-X10, D-16, L-Y36)**

- One method `set_text` instead of `move_text`, `hide`, and `show`: they differ in one argument only, and a text often changes its place and its size together.
- The words of a text cannot be changed. A reference and a value come from the schematic, and a free text is one `erase` and one `text`.
- A board that is open in KiCad is refused. The bridge does not know texts, and it is a program of its own with a release of its own. Putting it there is worth it when somebody asks for it.
- `Restyle` keeps the place of a text of a part as it is while the part lies where the board file has it. So a move and a change of its text can come in any order, and `undo` of one leaves the other alone.
- The shape of a text was worked out in `crates/kicad` while it read the file. A draft needs the same for a new text, so it is in `domain::geometry::print` now, once.
- Tried on a copy of the longfred board: moved, turned, shrunk, shown, added on the back, framed, and erased, in one `apply` of 20 s. The file changed in these places only, and the new warnings of KiCad's DRC were the overlaps that `covers` had named.
- KiCad turns a text of a footprint that would stand on its head, unless it is `unlocked`. This was measured on 48 texts that KiCad drew, and `Text::outline` does the same now, instead of room for both ways. Of 8 false warnings of `silk-to-pad` on the longfred board 2 are left. They come from the room beside single letters, up to 0.15 mm.

**Vias of ground (L-X7, D-13, L-Y43)**

- One rule, `geometry/returns.rs`, for the test, for `stitch`, and for the router. Between two layers beside the same plane no via of ground is needed, so the test says less than before: on the decoder 3 of 93 lines are gone.
- Pads of a net count as a layer that its via joins, and pads of ground with copper on several layers count as ground.
- Vias of ground that belong to a signal are not pushed aside for other nets, and those that nobody needs at the end are taken away.
- Asking the router costs connections on a dense board. On 24 nets of longfred: 24 connected without, and 14 to 18 vias without ground, which `stitch` could not repair for lack of room; 21 connected with `return_vias`, and no via without ground. On the decoder 10 and 8 of 20. So it is an option and not the default.

**Copper of one net (L-Y20, L-Y40)**

- KiCad's DRC found two things in the trials that pcbcraft had not seen: a via 0.002 mm beside its own pad, and a track that ended at the rim of a via. A via and the end of a track nearer than 0.001 mm are one point since then, and a track to a via goes to its middle.
- A narrow gap is no violation, because no rule of the project asks for it. The router does not make any.

**Drafts (L-Y28, L-Y34)**

- Only the pours that a draft changes are filled anew for `b.impedance` and the others. The rest is as KiCad left it, which is more exact than an estimate.
- `narrower` compares the width of most of the length, and the narrowest place.

**Schematics (L-Y29, D-10, D-22, R-21)**

- A flaw is an old one when the same two things are at the same places. So another value may be longer and still not count, which is right: the place was bad before.
- `atMm` is measured from the corner of the sheet, also in a group, because that is what KiCad shows.
- Only the piece of the text in the file is replaced, so bold, colour, and links stay.

**Update of a board (A)**

- L-Y39: shown, place, layer, and size are judged one by one, and more than half of the parts decide. "All agree" would have failed on longfred: all 65 parts `R_0402` hide the reference, and 8 have it elsewhere.
- L-X8 is an option of `update-pcb`, `--footprint REF=LIBRARY:NAME`, because search, place, texts, DRC, and saving are there. A part with a symbol is refused: its footprint belongs into the schematic.
- L-X14: `stackup apply` adds layers, or takes empty ones away. It is refused when something is on a layer that would go.
- L-X11: `footprint export` has no `--from-board`, because there is no other source. A footprint that is in the library already is never written over. Where parts with one footprint are drawn differently, the drawing of most of them is taken, and `notes` names the others.
- Tried with all 228 parts of longfred, and all 15,472 footprints of KiCad.
- Known gaps: a footprint with an arc in a pad of its own shape, or with a trapezoid pad, cannot be read (190 of KiCad's).

**Order (B)**

- `corrections.yaml` has the key `lcsc`. It wins over `ref`, because a spare part can need another turn than the first one.
- A pin is right when its middle or that of the pad lies on the other. More than 0.2 mm beside the middle is a warning. For parts with two pads the names of the pins decide, then the mark on the silkscreen, and never the numbers.
- `CplRotation` found all 8 turns that were corrected by hand on the decoder, with the same angles. **On longfred-v1b, which has no corrections, 12 of 69 numbers fail**, and each was looked at: they are true.
- A part without a number that is not placed is only named, because somebody solders it by hand.
- `min_connection` is the one rule of which `export gerbers` cannot say what the board really has.
- The datasheet that JLCPCB has is the second source. A PDF without text is saved, and the answer says so.

**False alarms (C)**

- `annular-ring` went from 421, 18, and 359 lines on the three boards to 17, 0, and 0. All that went were vias.
- `esd-path`: 1.5 mm to ground and 1.5 mm before the clamp. A pulse of IEC 61000-4-2 has 30 A in less than 1 ns, and a millimetre has about 0.7 nH, which is 30 to 40 V more. `minVias` is gone, and nobody used it. On two older states of longfred it finds the real mistake at `LN_DATA`.
- `clock-routing` warns on an outer layer only where the plane below is not whole.
- `parts search` reads the standard input only for the file `-`. `--query` is always needed, so there was no safe way to guess.
- A rail with 4.7 µF and nothing smaller gets a warning now, because `4.7uF 10V` was not read as a value before. For `VREG_AVDD` of an RP2350 that may be what its maker wants: `hfMaxUf` in the test says so.

**Together with the panels ([plan 016](016-panels.md))**

- The exports of a panel compare its BOM and CPL as those of a board do. A part that is wrong on every copy is named once, by its name on the board.
- A `corrections.yaml` that nobody named is looked for beside the board of the panel, not in the folder `panel`.
- Tried on a copy of longfred, 1 x 2: 198 parts of each board, 396 rows, and the same report once.

**Ringing in `b.fields` (D-13, D-18)**

- The number is by how much S11 or S21 can still change, and not a share of the energy, because that is what one compares with the difference between two variants.
- The signals decide whether an answer is whole, and not what the log of openEMS says. So it does not matter who ended the run.
- openEMS often ends a clean line by itself before the rest can be measured. The answer has 0.003 then, the voltage that goes with the energy that is left. On two lines a longer run changed S11 and S21 by less than 0.0001 dB.
- `ringing` can only be larger than 0.005. A smaller one would ask for more than the end of openEMS itself gives.
