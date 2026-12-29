# What two boards showed right before the order

Status: in work since 2026-12-29. See [Phases](#phases) for what is done.

The two agents of [plan 014](014-routing-of-a-dense-board.md) kept writing after that plan was finished:

- **L:** `longfred-v1b`, 6 layers, and its encoder board. Points X7 to X16, Y12 to Y38, Z2 to Z5.
- **D:** the sound decoder of 30 × 16 mm, up to its review before the order. Errors 5 to 14, wishes 6 to 8 and 13 to 22, review 15 to 20.

The new points are mostly about the last steps: does what is ordered match what was checked? One rule holds as before: **pcbcraft does not depend on Python.**

## Reports

Each point is checked against the code before anything is changed. The letter at the end says who does it: see [Phases](#phases).

### Wrong results

| # | Report | Found | Decision | |
|---|---|---|---|---|
| L-Y12 | `update-pcb` writes the keepout areas of a new footprint at a wrong place, and DRC is silent | True. A file of a library has the points of a zone from the middle of the part, a board file has them from the corner of the sheet. `on_board` only writes the place of the part | The points move, turn, and turn over with the part, also when a part is made anew where the old one was | A |
| L-X9 | `d.move` with a turn, on a part that `update-pcb` has just added, is refused with "KiCad did not do only what was asked" | It worked for F1 and not for eleven others, so the cause is not known yet | Reproduce it first, with C81, J18, and J19 of the report | A |
| D-16, D-17 | Nothing checks the turns in the CPL, nor the mark of polarity | True. It is the most expensive mistake in an order | A new test, `CplRotation`: [below](#turns-in-the-cpl) | B |
| L-Y21 | The BOM has rows without a number, and the CPL a part that is not in the BOM | True, both files are made without looking at each other | Both exports compare the two lists. A placed part without a number is an error of the command: [below](#bom-and-cpl) | B |
| D-13, D-18 | `b.fields` goes on when the result is ready, and after `ABORT` nobody says that the line still rings | To be read in the code | `ringingLeft` in the answer always, and a line in `leftOut` when it is above the limit. Stop by itself when the asked curve no longer changes, if openEMS allows it | later |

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
| D-9 | `courtyard-overlap` where KiCad is silent | To be measured against KiCad's DRC first | me |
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
| L-X15 | A script outside pcbcraft wiped 237 exclusions of DRC | Not ours, and with L-X9 and L-X10 nobody needs that script. pcbcraft itself never writes that list. **No** note in `kicad status`: it does not know the list of yesterday, and git does | |
| L-Y22 | Mirrored footprints from before 22 December lie in the libraries | `CplRotation` finds them, because mirrored pads fit at no turn, and says so | B |
| L-X13 | Models that stand a metre away from the board | A test `Models3D`: a missing file, and a model that is far from its pads | later |

### Not now

Each of these needs a decision of the user, because it is a feature of its own.

| # | What | Why not here |
|---|---|---|
| D-6 (wish) | Place and route in one loop | The largest step for dense boards, and the most work. `arrange` and `autoroute` stay as they are until then |
| L-Z4 | Two boards that are plugged together | A new kind of project file: which connector meets which |
| L-X16 | Clearance in 3D against a case | Needs a reader for STEP solids |
| D-17 (wish) | Inductance from a pad to ground | A new kind of calculation, or FastHenry as a program of its own |
| L-Y26 | The hot loop of a converter in `EMCValidator` | Needs to know the pins of a converter |
| L-Z5 | Impedance of USB and Ethernet pairs in `EMCValidator` | `b.impedance` calculates it. As a test it needs a target for each net |
| D-20 (wish) | Variants of KiCad 10 | Touches schematic, BOM, CPL, and update of the board |
| D-14, D-7 (wish) | Wider tracks, reasons why a via has no place | The second one is mostly in `via_places` |
| L-Z2 | Copper under a metal nut | A field in the footprint, and a rule for it. Worth it, but alone |
| L-Y30 | The description of a part against its nets | Free text cannot be checked without guessing |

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

`d.autoroute(#{ returnVias: 1.0 })`: a signal gets a via only where a via of ground fits within that distance, and both are placed together. The distance and the question whether one is needed at all come from the same function as `EMCValidator.return-path`, so that what the router draws passes the test. `d.stitch(#{ beside: … })` does it for vias that are there, as many as fit, with a list of those that got none.

## Phases

Work is divided between three agents and me. Each has a branch from `feedback-3`, and I read and merge them.

| Phase | What | Who | Done |
|---|---|---|---|
| A | Update of a board: L-Y12, L-X9, L-Y37, L-Y31, L-Y32, then L-X8, L-X14, L-X11 | Agent A | |
| B | Order: `CplRotation`, `LCSC-Fallback`, BOM against CPL, then stock, cache, datasheets, answers of the exports | Agent B | |
| C | False alarms and the command line | Agent C | |
| D | Texts of the silkscreen, vias of ground, small things in drafts and schematics | me | |
| E | `b.fields` and `Models3D` | whoever is free | |
| F | All suites, trials on copies of both boards, review | me | |

## Decisions on the way

Written down as they are made.

**Texts of the silkscreen (L-X10, D-16, L-Y36)**

- One method `set_text` instead of `move_text`, `hide`, and `show`: they differ in one argument only, and a text often changes its place and its size together.
- The words of a text cannot be changed. A reference and a value come from the schematic, and a free text is one `erase` and one `text`.
- A board that is open in KiCad is refused. The bridge does not know texts, and it is a program of its own with a release of its own. Putting it there is worth it when somebody asks for it.
- `Restyle` keeps the place of a text of a part as it is while the part lies where the board file has it. So a move and a change of its text can come in any order, and `undo` of one leaves the other alone.
- The shape of a text was worked out in `crates/kicad` while it read the file. A draft needs the same for a new text, so it is in `domain::geometry::print` now, once.
- Tried on a copy of the longfred board: moved, turned, shrunk, shown, added on the back, framed, and erased, in one `apply` of 20 s. The file changed in these places only, and the new warnings of KiCad's DRC were the overlaps that `covers` had named.
