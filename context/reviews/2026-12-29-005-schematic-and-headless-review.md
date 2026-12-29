# Review of plan 013: changes of a schematic, and a board without a window

- **Date:** 2026-12-29
- **Scope:** the commits of [plan 013](../plans/013-schematic-and-headless-feedback.md) on `main`, `git diff 7126c10..39a3efa`, in three parts: schematic and board files (8aab6f7), custom rules, tests, and fields (1cc5573 to c9e623d), and routing with the repairs of the first part (39a3efa, 68c74ca).
- **Method:** the code was read, and the program was run beside `kicad-cli` 10 and Elmer: on copies of KiCad's demo projects, on small boards made for one question, and about 215 custom rules through `geometry check` and `pcb drc`. The reviewer is Claude Fable 5.2, who had not written the code. The repairs are by Claude Opus 5.6, who repeated each case that could be reproduced.
- **State:** each finding names the commit with its repair. All cases that were reproduced give the right answer now.

Severity: **major** = a wrong file or a wrong "passed" in a usual case; **minor** = an edge case, or an answer that says too little.

## Part 1: schematic and board files

Repaired in 68c74ca.

| # | Severity | Finding | Repair |
|---|---|---|---|
| 1 | major | A board saved without a window lost the distance between teardrops and pours: 33 new clearance errors on a demo board | Zones without an id come from the filled copy as a whole |
| 2 | major | A further unit on a sheet that is used twice had the same reference on both pages | It gets the reference of its part on each page |
| 3 | major | Symbols of libraries from before KiCad 10 brought `~` as a text | An empty text, as KiCad reads it |
| 4 | minor | Another symbol was refused for a neighbour that was as near before | Only what is nearer than before counts |
| 5 | minor | A net that has another name after a change was not named | `renamedNets` |
| 6 | major | A new part made from another one of the board took its fields along | Left out |
| 7 | minor | A cross on a pin of the type `no_connect` was swept away | It stays |
| 8 | minor | An old ERC finding looked new when KiCad named another unit of the part | Compared by the part too |
| 9 | minor | `refresh_symbol` did not see that only the drawing is new | The drawing counts, and the answer has `isChanged` |
| 10 | major | A note about a pin without a pad excused a wrong net of another part | It excuses only the part that it names |
| 11 | minor | A box with a pin for a bus gave an error that nobody understands | Refused with the reason |
| 12 | minor | A board of KiCad 9 was refused only at the end | At once, also by `kicad status` |
| 13 | minor | Pins with another number or type after an exchange were not named | `renumberedPins` and `retypedPins` |
| 14 | minor | `sweep` had to be called again for what the first one left | It goes on until nothing is left |
| 15 | – | `style: "line"` gives a label where no line is possible | No mistake: a label with a reason is what the guide says |
| 16 | minor | `page("")` found the first sheet | Refused |
| 17 | minor | Of several board parts of one symbol, `delete_extra` kept one by chance | All stay, and a note names them |

## Part 2: custom rules, tests, and fields

Repaired in f51e939.

| # | Severity | Finding | Repair |
|---|---|---|---|
| 1 | major | `FootprintSync` passed without a word when it could compare almost nothing | The notes of a line that passes are printed |
| 2 | major | `ThermalVias` passed a ground pad without vias as long as no plane was drawn | A warning. For another net only a note, because a switching node is small on purpose |
| 3 | major | `PadMask` passed a covered part that is neither in the BOM nor in the position file | A warning, unless it is one pad or the type of the footprint is "other" |
| 4 | minor | `FootprintSync` did not turn a slot with its pad | It does |
| 5 | major | The estimate of a current took a track without a width for a perfect joint | Such a track joins nothing |
| 6 | minor | A class name in another case was not found, unlike in KiCad | Found. Eight cases compared with KiCad |
| 7 | minor | `PadMask` wanted paste on jumpers and test points | Not any more, and only on parts that a machine places |
| 8 | minor | A library of the project whose folder is missing counted as not installed | A warning, once for all parts |
| 9 | minor | The estimate gave a share of the current to a pad without copper | Only to pads that the current can reach |
| 10 | minor | A current from a pad to itself was 0 mΩ | Refused |
| 11 | – | One explained part excuses all others in `update-pcb` | The same as finding 10 of part 1, repaired there |
| 12 | – | `b.fields` does not say that a run ended early | The guide says when a run ends, and that what is left changes S11 and S21 by at most 0.005 |
| 13 | minor | A sheet in a folder of its own that has sheets below it was not found, so a mark on the board stayed (suspected) | Right, found from the sheet above now |
| 14 | major | A `_ThermalVias` footprint could count 0 vias, because the pour reaches its back pad with spokes (suspected) | Right, the vias in such a pad count |
| 15 | major | `along` with a cut on an arc could put the port at the wrong end (suspected) | Right, the port is at the cut |

## Part 3: routing, and the repairs of part 1

No route broke a rule of KiCad that pcbcraft called good, and no file was damaged. `d.zone`, `d.keepout`, and `spacing` did what the guide says, and 14 cases of narrow connections were judged as KiCad does it. Repaired in the commit that adds this part.

| # | Severity | Finding | Repair |
|---|---|---|---|
| 1 | minor | With `avoid_pours` a connection that was not made did not name the pour, and said that something can be moved | The end of a line in a pour counts as a cut, so the pour is named. Without a finding nothing is `movable` |
| 2 | minor | A new via beside the end of an old track was not joined in its middle: four warnings `track_not_centered_on_via` | A short piece leads from the old end to the middle. No warning is left in this case |
| 3 | minor | The guide said that teardrops stay as they are | They come from the filled copy, and the guide says so |
| 4 | minor | A finding with two things in it was excused only by the first (read) | Each of them is looked at |

## Not looked at

- The higher price of a pour on an inner layer where tracks may go: the board of the report has none.
- A board or a schematic that is open in KiCad. The tests `open_board` and `open_schematic` need a KiCad with a window.
- `RoutingAngles`, body to edge, gaps of one net, and `VoltageRating` with boards made for them, beyond the unit tests.
