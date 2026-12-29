# What a second revision of a schematic showed

Status: all phases are done since 2026-12-29. See [Phases](#phases), and [what came out](#what-came-out).

An agent made a new revision of a board with six sheets from the command line, with KiCad 10.0.9, and wrote down where pcbcraft stopped it. New circuits went well: groups with frames, `d.report()`, pictures of groups, and an `apply` that checks the netlist. What was missing is about changing what is there already: other symbols for old parts, what is left over after a change, the title blocks, the boxes of sheets, and a board without a KiCad window. For these the agent wrote Python on the side.

One rule for all repairs: **pcbcraft does not depend on Python.** What the report wants from the module `pcbnew` is done with the text of the files and `kicad-cli`, as everything else here.

Each point was checked against the code.

## Reports

Priority A: the agent had to leave pcbcraft. B: it cost time. C: small.

### Schematic

| # | Pr. | Report | Found | Repair |
|---|---|---|---|---|
| S1 | A | Loose texts, rectangles, and graphics cannot be deleted | True. `delete` knows parts only | `d.clear()` by sheet or group and kind, or by id. `s.sheets` lists them |
| S2 | A | Lines, labels, and supply symbols that no part is connected to stay for ever | True. They come from changes in KiCad, or from a symbol that got other pins | `d.sweep()`, and the rule `orphan` in `s.problems()` |
| S3 | A | A part cannot get another symbol, or the new state of its symbol. Deleting and placing it loses its id, and with it the link to the board | True | `d.set("U1", #{ symbol: "lib:name" })` and `d.refresh_symbol("U1")`. The id, the fields, and the nets by pin number stay |
| S4 | B | No revision, date, company, and comments in the title block | True, only `title` | `rev`, `date`, `company`, `comments` of `d.sheet`, and `all_sheets: true` |
| S5 | B | "is a pin that is made to stay open" does not say what is meant | True. It is the type of the pin in the symbol, not the cross | Say so, and what to do. The type is changed in the library and taken over with `refresh_symbol` |
| S6 | B | No way to choose a label or a line for one connection | True | `style: "label"` or `"line"` for `net` and `connect` |
| S7 | B | A GND pin between two pins with labels has no room, because the symbol only points down | True | The symbol may lie on its side when there is no other way |
| S8 | B | "no room for a line or a label at U4.2" does not say what is in the way | True. The reason was a pin that points into its own symbol | `near` names what is in the way. A symbol with such a pin is reported by itself |
| S9 | C | The size of the box of a sheet and the sides of its pins cannot be changed | True | `size` and `pins` of `d.sheet` |
| S10 | C | No way to draw or change a symbol of the project library | True | Not now, see below |
| S11 | B | `place` and `set` know `dnp` only, not "exclude from BOM" and "exclude from position files". Both marks were lost with another symbol | Half true. The marks could not be set. `set` with `symbol` keeps them; they were lost because the part was deleted and placed again | `in_bom` and `in_pos` of `place` and `set`, and in `part` |

### Reports of a draft

| # | Pr. | Report | Found | Repair |
|---|---|---|---|---|
| E1 | C | `check.gone` lists dozens of warnings, 60 kB, and three entries counted | True | `gone` lists errors. Warnings that are gone are counted by rule |
| E2 | A | Moving a box lost the GND symbol at its pin, and the draft said "complete" | True, and a mistake of pcbcraft. The net has its name from a symbol on the sheet below too, so nothing seemed to be missing at the pin. KiCad wants something at every pin of a box | The pin gets its symbol again. Without room for it, it is in `noRoom` |
| E3 | B | A box keeps its pin when the last label on the sheet below is gone, and such a pin has no name | True | The pin goes with the label. `oled.GND` names a pin of a box in `net`, `power`, `connect`, and `delete` |

### Command line and scripts

| # | Pr. | Report | Found | Repair |
|---|---|---|---|---|
| C1 | B | `write_text` writes beside the board, not into `--output-dir` | True | With `--output-dir` it writes there, and `read_text` finds it there |
| C2 | C | A text that a script returns is printed as JSON | **Not true.** `"a\nb"` prints two lines. Only a text inside an array or a map is JSON, as it has to be | None. The guide says it |
| C3 | C | `board summary` writes a sentence after the JSON | **Not true.** The sentence goes to stderr, and stdout is plain JSON. `2>&1` mixes them | None. The guide says it |

### Board

| # | Pr. | Report | Found | Repair |
|---|---|---|---|---|
| P1 | A | `d.apply()` needs a running KiCad, so there is no way on a server or for a copy | True, a decision of [plan 008](008-kicad-api.md) for a board that is open | When no KiCad has the board open, the change goes into the file |
| P2 | A | No "Update PCB from Schematic" | True | `pcbcraft kicad update-pcb` |
| P3 | A | A draft cannot add a zone or a keepout for a while, and `autoroute` has no larger distance for some nets | True | `spacing` of `autoroute`, `d.keepout` for the draft only, `d.zone` |
| P4 | A | The rules of `.kicad_dru` are not read | True | The usual conditions and `disallow`, `clearance`, `track_width`, and the via rules are read. A rule that is not understood is named |
| P5 | B | `autoroute` leaves narrow necks at pads, short ends, and tracks that end beside the centre | True | Ends go to the centre of the pad or via, and `connection_width` is a violation |
| P6 | B | `find_free` with `size` calls a place free although a track of another net runs there | True for the pads of a part, which have nets | Tracks count for a part's place, and `d.find_place("R56", ...)` |
| P7 | B | A track on an inner layer cuts the pour of another net | True, it was only in `cutOff` | Cutting a foreign pour costs, and `avoid_pours: true` forbids it |
| P8 | B | No check of the mask layer: a pad without `*.Mask` passes here and in KiCad | True | Test `PadMask` |
| P9 | C | The shape of a via has no documented centre, and arrays have no `to_json` | True | `at` for a via, `to_json` for arrays |
| P10 | A | No comparison of the footprints on the board with their library, and no "Update Footprints from Library" | True | Test `FootprintSync`, and `kicad update-pcb --refresh J6` |
| P11 | B | A thermal pad without a single via passes every test | True | A check for it in the thermal tests |
| P12 | B | `RoutingAngles` counts joints on a pad or at a branch as sharp bends | True | Points under a pad, a via, or a pour of the net do not count |
| P13 | A | `JLCPCBDFM.body-to-edge` reports parts outside that lie well inside | True | The real outline counts instead of its box |
| P14 | C | `JLCPCBDFM.same-net-spacing` mixes gaps in copper with holes that are too near | True | Two checks with their own limits |

### Analyses and tests

| # | Pr. | Report | Found | Repair |
|---|---|---|---|---|
| A1 | A | `b.current` did not converge for a net with a long thin branch | True | Branches without current are left out, and the error names the place |
| A2 | A | `b.fields` calculates from pad to pad only, 15 minutes for a line of 60 mm, without progress | True | A window, and the expected time |
| A3 | B | EMC `decoupling` takes sense pins for supplies | True | The type of the pin counts, and `sensePins` names exceptions |
| A4 | B | EMC `return-path` does not say whether it can be repaired | True | The nearest free place for a ground via |
| A5 | C | GHDL: an `inout` port of the board takes no constant | True, a rule of VHDL | The guide says what to do |
| A6 | B | `VoltageRating` needs every rail by hand, and old net names are no error | True for the names | An unknown net is an error of the configuration |

## Not now

**S10, a symbol editor.** KiCad's own editor does this well, and the pain in the report was what comes after it: the part on the sheet kept the old symbol. `refresh_symbol` ends that. A generator from a table of pins would need rules for a good-looking symbol, a writer for a third kind of file, and a check for what other parts use the symbol. If agents keep writing symbols by hand after this, it is worth a plan of its own.

## Design

### A box of a sheet is a thing with pins

- `oled.GND` is the pin `GND` of the box of the sheet `oled`. A part with the same name comes first. The box of a sheet that the draft made has no pins yet, they follow from its nets.
- `delete("oled.GND")` takes the pin away, its line, and the label below. The net is then two nets, one on each side, unless its name holds in the whole project.
- After each step, a pin of a box whose label below is gone goes too, when the net has nothing to do on one of the two sides. One that had no label before the draft stays, `sweep` takes it.
- A pin of a box that a step freed of its line is remembered. When no line reaches it, it gets a label or a supply symbol, whatever its net has elsewhere.

### What is an orphan

Things that are connected with each other and with no pin of a part and no pin of a box. Kept are:

- two different names that are joined, because they join two nets,
- a source (`PWR_FLAG`) at a supply symbol,
- buses.

`sweep` also takes pins of boxes that no label on the sheet below belongs to. Nothing is swept without being asked for, because a sheet that somebody still works on is full of orphans.

### Another symbol for a part

Pins are matched by their number, then by their name. A pin that is where it was keeps its lines. The others are cut and drawn anew. Pins that are gone leave their nets, and the answer names them with the nets that they were on. New pins are open. In the file the symbol keeps its id and its fields, and gets the new `lib_id` and definition. When the old definition is used by nobody any more, the new one takes its name.

### A board without a window

`d.apply()` and `kicad_apply` ask for a KiCad that has the board open, as before. When there is none:

1. A lock file beside the board refuses the change: KiCad has it open without the API, or crashed.
2. The changes go into the text of the board. All other text stays byte for byte.
3. `kicad-cli pcb drc` looks at a copy, with zones filled. New errors refuse the change, as they take it back in the editor. `on_errors: "keep"` works the same.
4. The board is replaced in one step, if it is still the file that was read. A copy of the old one stays in `.pcbcraft/kicad/`, because there is no Ctrl+Z.

### The board follows the schematic

`kicad-cli sch export netlist` says what the board should have. The parts are matched by the id of their symbol, or by reference with `by_reference`. Then, as text:

- missing footprints are added from the libraries, in rows beside the board,
- references, values, fields, `dnp` and the like, and the nets of the pads follow the schematic,
- another footprint takes the place, the side, and the angle of the old one,
- copper of a net that has only a new name gets the new name,
- parts that the schematic does not have are named, and deleted with `delete_extra`.

The result is checked with `kicad-cli pcb drc --schematic-parity` on a copy. Without `apply: true` the command only says what it would do. It works on the file only: in an open KiCad, `Tools > Update PCB from Schematic` does the same with a preview.

## Phases

| Phase | What | State |
|---|---|---|
| 1 | Boxes: E2, E3, S9 | done |
| 2 | Leftovers: S1, S2 | done |
| 3 | Another symbol: S3, S5, S11 | done |
| 4 | Title block: S4 | done |
| 5 | Drawing: S6, S7, S8 | done |
| 6 | E1, C1 | done |
| 7 | A board without a window: P1 | done |
| 8 | The board follows the schematic: P2, and `--refresh` of P10 | done |
| 9 | Rules and free places: P4, P6 | done |
| 10 | Routing: P3, P5, P7 | done, but for zones on a board that is open in KiCad |
| 11 | Tests: P8, P10 to P14, A3, A4, A6 | done |
| 12 | Fields and scripts: A1, A2, A5, P9 | done |
| 13 | Guide, skills, `ARCHITECTURE.md` | done |

## What came out

**Reports that were only partly true.** C2 and C3 did not happen here. P6 holds for the pads of a part: a place for a pad with a net already saw tracks. The place of a via had been in the guide as `at`; `to_json` for arrays was missing (P9). The net of A1 came to an end here, slowly, with the version of Elmer on this computer; the long sense branch of another net did not.

**Fields.** A supply net with long sense branches takes 0.5 s, where Elmer gave up before. The estimate without Elmer is within 5 % for tracks and vias, and 0.6 to 1.45 times the exact value through pours. A line of 60 mm took about half an hour by the estimate of openEMS; `along: [0, 5]` takes 15 s.

**Routing** on the dense board of the report, one run before and one after: places where copper of one net is narrower than the least connection 2 and 0, new loose ends 1 and 0, tracks below 0.15 mm 27 and 6. All 54 nets are connected in both.

**KiCad's demo boards** followed their schematic after `update-pcb`, and `kicad-cli` found nothing more to change. Where a library is not installed the update is refused, with the reason.

Found on the way:

- **A new sheet without a paper size had a paper of 0 × 0,** so nothing on it got a label before the size was chosen.
- **Teardrops lost their distance to the pours** when a board was saved without a window: they have no id, so the filled copy could not be matched with them. They now come from the filled copy as a whole.
- **Custom rules** were compared with `kicad-cli` in about 215 cases. The value and the rule that wins are the same. Where the two differ, pcbcraft is stricter, or names the rule under `unreadRules`.

Added afterwards, on the same day: conditions on areas (`intersectsArea`, `enclosedByArea`), the constraint `connection_width`, a router that goes around places closed by a rule, and tests with a window that start KiCad themselves. The rules about areas were compared with `kicad-cli` on 165 places.

Left out:

- `d.zone` on a board that is open in KiCad. It is refused with a message.
- The rules `length` and `skew`. They are named, and KiCad's DRC checks them in `verify` and `apply`.
- The router does not plan for widths that depend on a courtyard or an area. The check at the end refuses such a route.
- `find_place` as a command. It is there in scripts only.

The changes were reviewed by another model in three parts. What was justified is repaired, with a test for each: see [the review](../reviews/2026-12-29-005-schematic-and-headless-review.md).

## Tests

- Rules on small drawings in `domain`, with the existing test that draws random circuits and compares connections.
- Text edits in `kicad`, read back and compared.
- `make test-kicad` lets the installed `kicad-cli` load what was written: ERC, netlist, DRC, schematic parity.
- The schematic of the report, on a copy.
