# The journal of the decoder, entries 33 to 105

Status: planned on 2027-01-01. See [Stages](#stages) for what is done.

The agent that works on a sound decoder of 30 × 16 mm and on a programming board for it keeps a journal about pcbcraft. Entries 1 to 31 and its wishes were treated in plans [014](014-routing-of-a-dense-board.md), [017](017-before-the-order.md), and [019](019-what-was-left-open.md). This plan is about what came after that, written between 31 December and 1 January with programs of several days. The numbers are those of the journal. They stay out of the code.

Each entry was checked against `a03e14b`: in the code, and with the installed program on copies of both boards. Then somebody who had not seen that work reviewed the plan, see [below](#the-review-of-this-plan). The rule holds as before: **pcbcraft does not depend on Python**, and nothing under the GPL becomes a part of it.

## What the entries have in common

- **Green for something that is not good.** The worst kind. A capacitor that loses its value under voltage, a clamp that never takes anything over, a diode that `CplRotation` wants to have turned the wrong way.
- **The program knows more than it says.** What was open before, what was dropped, how much is missing, what else was taken away. Most of these need one more list in an answer that is there.
- **Few new keys.** Where a better default or a better sentence does it, there is no new setting.

## Entries

The size is S for under an hour, M for some hours. The last column is the stage.

### The order

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 83 | `CplRotation` calls diodes turned that lie well | True, and worse: the rule that it offers would turn them wrong. EasyEDA calls the pins of these diodes `+` and `-`, and `+` counts as the marked end, as on a capacitor | [Plus, minus, and the mark](#plus-minus-and-the-mark) | S | 1 |
| 39 | The common rule `^DFN-` turned a part with a footprint of EasyEDA | True. The common rules are made for the footprints of KiCad's libraries, and a footprint of EasyEDA lies as JLCPCB expects it | Rules by footprint from the common file leave out names in the form of EasyEDA, `…_L1.0-W0.6-…`. Rules by number and those of the project still count. The report names the parts that this spared from a rule | S | 1 |
| 99 | The 3D model of C7502711 is turned by 180° and sunk | True for this part. EasyEDA has two drawings of it, the OBJ and the STEP, that do not agree. pcbcraft measures the OBJ and writes the STEP | Height and middle come from the STEP. When both boxes differ by more than 0.05 mm, a note says that they are two drawings, and to look at pin 1. Parts with pegs through the board keep the height of EasyEDA | M | 3 |
| 57 | `body-to-edge` counts a pad for a wire as a part | True | A footprint without solder paste and without a plated hole has no body: a pad for a wire, a test point, a jumper. `allowOverhang` may still name one | S | 2 |
| 67 | A gap of 0.005 mm is found on the panel and not on the board | True. The limit is 0.005, and the last digits of a distance decide | One helper rounds a distance to a nanometre, the step of KiCad, before it is compared | S | 2 |
| 47 | The board cannot say that its vias are filled and capped | True, and only a note for people: with it, no file for the factory changes | `vias: "filled-capped"` of `stackup apply` writes the two rows, and the sentence for the order | S–M | 3 |

### Values, parts, and runs of tests

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 43 | `CatalogValue` cannot read `1nF 50V` | True. `EMCValidator` can, with code of its own, for capacitors | One function in `domain::parts` reads the value of the wanted unit from the beginning of the text, and all readers use it | S | 1 |
| 44 | `components show` has old stock | By design: the copy beside the project is for what does not change. But nobody says how old it is | `fetchedAt` in the answer, and the help names `parts search` for stock. No request to the network | S | 2 |
| 54 | A resistor without a known power counts as failed, and `withoutResult` stays 0 | True | [Without a result](#without-a-result) | S | 1 |
| 66, 95 | A new version looks like a worse board, and results do not say which version made them | True. `pcbcraft --version` says 0.1.0 for every build, in the evidence as well | [Which program](#which-program) | S | 1 |
| 71 | One headroom for all parts | True. A skip goes for all files of the type, and hides the part | `headrooms: {"C103": 1.5}` in `VoltageRating` and `ResistorPower`. The part is still judged, and its line names the other headroom. A reference that is not there is an error | S | 2 |
| 84 | `export cpl` is silent about a `corrections.yaml` that it does not use | Repaired in plan 017 | | | |
| 41, 65 | Power and voltage of resistors | Repaired in `c7b0c0f` | | | |

### EMC and circuits

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 45 | `keeps` is one number, so the peak of a hot plug is too low | True. Trial on the decoder: 39.1 V with one number and 47.7 V with a curve, at a limit of 42 V. No single number is on the safe side | [A capacitance that falls](#a-capacitance-that-falls) | M | 1 |
| 93 | `port-protection` counts a clamp that never takes anything over | True. With a clamp of 24 V in front of a bridge the line turns green, and 14.3 A still go through the bridge | `PortImmunity` says which share of the charge each clamp takes. `port-protection` names what holds the pin, and that nobody compared its voltage with the chip behind it. So that line stays green, and only `PortImmunity` has the number. A finding would go to every 5 V clamp at a pin | M | 1 |
| 97 | A pair of two single diodes is not seen | True | A diode to ground and one to a net that holds a pulse are a pair. A net holds one when it has 1 µF or a clamp. The direction is checked when the pins have names that say it, and a note says so when they have none. Another note says that nobody looked at the way to the pair | S–M | 1 |
| 68, 56 | "no clamp and no filter" beside 100 nF | True | The capacitor and its volts are named always, with what would be enough. It stays a finding | S | 1 |
| 55, 72 | Beyond the current that is known of a clamp, a result is passed or failed like any other | True | [Where the datasheet ends](#where-the-datasheet-ends) | M | 2 |
| 101 | Nobody sees how much a guessed inductance decides | True: 2.9 A or 5.75 A, at a limit of 4 A | `value` may be a range, `["0.5nH", "2nH"]`, for at most 5 parts. The corners are calculated, the line names the worst, and the verdict is found as for 55 | M | 2 |
| 100 | "not in the circuit" names parts that are in it | True | They get a line of their own: in the circuit, but not directly on this net | S | 2 |
| 86 | A fuse of the schematic is refused | True, also with a value | `F` is a resistor when `value` gives its cold resistance. Without one the error says that the Value is its rating. A diode is taken by its reference too, when somebody says its voltage and its pins have names | M | 2 |
| 87 | `hot-plug` takes no clamp and nothing behind the fuse | True | `more` and `clamps`, as `emi-filter` and `port-events` have them | M | 3 |
| 92 | `emi-filter` measures at the wrong side without a word | True | A warning when `net` has a connector and the other side of the filter has none: this looks like the side of the cable. Not refused, because a header for tests can be inside | S | 3 |
| 58 | `decoupling` wants 1 µF or less beside 4.7 µF in 0402 | True. It is the size of the case that makes a capacitor fast | 0402 and smaller is fast, whatever the value | S | 2 |
| 69 | `inductor-leakage` does not know that an inductor is shielded | True. The card of the catalog beside the project knows | The card is asked too, and a note names what it said. Without a card, the finding says what would settle it | M | 3 |
| 70 | `return-path` fails for a clock of 32 kHz | True, and in part our own fault: a net gets worse by being named in `product.frequencies` | Below 1 MHz it warns, and the line names the frequency. For a clock that is known by its name only, the line says where to write how slow it is | S | 2 |
| 73 | Each run counts one skipped test, because `harmonic-limits` is off by default | True | A check that is off by default, and that nobody turned on, is not counted as skipped. Its line stays, so that a record still says that nobody looked at the harmonics | S | 2 |
| 60 | `spice run` ignores `.meas` | Partly: the words of ngspice are in `printed`, where nobody looks | `messages` names the lines that do nothing here, and the way that works | S | 3 |
| 42 | A ferrite counts as protection | Repaired in plan 022 | | | |

### A draft of the board, and the router

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 33 | `almost` of `find_free` misleads | True, and a plain mistake: the neighbours are collected around the last place that was tried. Of 231 places that should lack 20 µm or less, 220 lack more than 30 µm | The neighbours of the place that is meant | S | 1 |
| 77, 94 | `ends` is empty for tracks of a draft and for drawn lines | True. Once something is unrouted, no track of `as_board()` has ends or an id any more | The ids come along. The ends of any straight piece follow from its shape. An outline of several pieces has `segments` | S | 1 |
| 90 | `unroute` of a part takes the via of its neighbour | True | A via that copper of another pad meets too ends the stretch. A via with this one track goes, as today: it belongs to the part. `alsoAt` names the pads of others that the stretch led to | S | 2 |
| 36 | `unroute` leaves a track that ends beside the pad that got smaller | True | Loose ends of the same net within 0.5 mm are taken too, and named in `looseNear` | S | 2 |
| 34 | A track that is too near since its pad has another net is not named | True. `verify` counts it and does not say where | `stayed` in `verify`, in `apply`, and in the DRC of `update-pcb`: how many, and the first ten | S | 2 |
| 74 | `opens` leaves out what was open before | True | `stillOpen` beside it | S | 2 |
| 79 | `apply` refuses a track that is there already, one at a time | True | What is the same is left out and listed in `alreadyThere`, also by `summary` and `verify`. Nothing of it may enter the record of the change, or taking it back would delete old copper | S | 2 |
| 35 | A part without a courtyard goes below another one without a word | True | `move` and `summary` name it in `overlaps`, by the box of its pads and its drawing. A note, because KiCad allows it. `find_place` and `arrange` avoid it | S–M | 2 |
| 78 | `autoroute` leaves lines open that can be routed by hand | True, but mostly by the settings: with `via_in_pad` and the sizes that the board really has, 15 open nets became 3 | [What the router says](#what-the-router-says). No new router | M | 3 |
| 62 | A place for a new part is worth nothing without a way to its nets | True in part. `improve` does move parts | [A place with its ways](#a-place-with-its-ways) | M | 3 |

### The board file, texts, and panels

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 88 | `--refresh` loses how a pad joins its pour | True, and silent | [Keep it or say it](#keep-it-or-say-it) | M | 1 |
| 98 | A new footprint puts the reference back | True | The same | S–M | 1 |
| 37, 46 | Texts without an id cannot be moved, and `--refresh` gives them none | True, on boards from before 30 December | The new id stays when the old text had none. The error of `set_text` names the cause and the command | S | 1 |
| 89 | The revision of the board stays old | True, and the Gerber job file has it from there | The same as 88: a title block that differs is noted. `title: true` takes that of the main sheet over | S–M | 2 |
| 38 | "project has no schematic" | True, for another reason: always when `board` is given | The schematic comes from the project that was named, or lies beside the board | S | 2 |
| 59 | The outline of a part includes its texts | True for `window` of `geometry find-symbol` | Without texts | S | 2 |
| 80, 91 | `covers` knows neither the bodies of parts nor the distance that the board asks for | True | The body on the same side is named, and what is nearer than the clearance of the silkscreen, with `gapMm`. Lines of its own part count for a text that the draft moved | M | 2 |
| 81 | Looking for the place of a text takes more than 90 s | Not reproduced: 107 tries take 0.5 s, and a `verify` in the loop 3 s each time | The guide says to verify once, at the end, which is enough when `covers` is complete | S | 2 |
| 76 | `panel make` does not say how much is missing | True | "0.05 mm too near" | S–M | 2 |
| 63 | The files of a panel are old after `panel make` | Partly: the next commands are named | A note when a panel that was there has changed | S | 2 |
| 85 | Reading writes 2.3 MB beside the project | True | The folder gets a `.gitignore` of its own, as `.pcbcraft/output` has one. The cache of the user is for what does not depend on a project | S | 3 |

### Schematics and scripts

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 49 | A new project has to be written by hand | True, with a format number that one has to know | `project new NAME` writes the three files of KiCad 10, empty. It never writes over a file | S–M | 3 |
| 50 | `all_sheets` leaves out sheets that come later in the same draft | True | The draft remembers what it says, also for these | S | 2 |
| 51 | A text on the main sheet pushes the boxes off the paper | True, when they all come in one draft: a sheet with a text on it is not empty, so its paper is not chosen | What was on a sheet before the draft decides. When nothing was, the paper grows | S | 2 |
| 52 | `style: "label"` does nothing on the main sheet | True. It goes for the pins that were named, not for those of the boxes above | It goes for the net on every sheet where the net leads | S–M | 2 |
| 75 | A function of Rhai gets a copy of the draft | True, and it stays: this is how drafts are compared. The guide says it for the board only | The guide of schematic drafts and the skill say it too, with the form that works, `fn add() { this.track(…) }` | S | 3 |

### What came while this was built

Entries 102 to 105 are of 1 January, from the review of the programming board before its order. 105 is praise with a wish in it.

| # | Report | Found | Decision | Size | |
|---|---|---|---|---|---|
| 102 | `emi-filter` and `filter-damping` end at a fuse and at a transistor, and do not say so | True. On the programming board two capacitors with 27 µF are behind F1 and Q1, and the margin was 7.8 dB in place of 22.2 dB with a bead of 120 Ω | `notes` names these capacitors, and `through` takes the parts on the way with what each has when it is on | S–M | 5 |
| 104 | A search for coils does not say whether a resistance is the typical one | True, and the catalog does not have it. So no note can tell one from the other | The help of `parts search`, its tool, and the skill say that values are to be compared by the datasheets | S | 5 |
| 105 | `export gerbers` could also say that the revision of the board is old | True: the files take it from the board | A note, for the revision only. Another date or title changes nothing at the factory | S | 5 |

## Not built

| # | What | Why |
|---|---|---|
| 103 | A model of a converter in peak current mode, to see whether it stays stable with another coil | Nobody has the values inside the chip. The comparison with the circuit of the datasheet, which the journal proposes, is one line of arithmetic: it stands in the knowledge about boost converters now |
| 56, half | Diodes inside a chip | No file says what they stand. `bare` is for that |
| 78 | Another router | The planner of plan 014 negotiates already. What is missing is the reason |
| 81 | `find_text_place` | The slow search could not be reproduced, and what made it necessary is repaired with `covers` |
| Wish 5 | Swap equal pins | As in plan 014: only the firmware knows which pins are equal |
| 69 to 71 | A way to accept one finding with a reason, `tests.accepted` | The repaired defaults take away what led to this wish. Look again when they are in use |
| | A clamp that snaps back, with `clamp` below `breakdown` | Such diodes exist, and a switch in the model is a task of its own. The refusal stays |

## Designs

### Plus, minus, and the mark

`fit.rs` asks whether a name marks a pin. Instead the name says plus or minus: `A`, `ANODE`, and `+` are plus, `K`, `C`, `CATHODE`, and `-` are minus. One function in `domain` reads them, for this test, for the pair of diodes, and for a diode in a circuit.

Where a symbol has no such names, the libraries of KiCad have rules for their footprints: pad 1 is the plus of `CP_…`, and the cathode of `D_…` and `LED_…`. Ink would be wrong there. All 33 kinds of `CP_Radial_D…` are hatched at the minus.

When both drawings know plus and minus, only that is compared, whatever the silkscreen shows. When one knows it and the other has only ink, the mark is the minus of a diode and the plus of anything else. A part is a diode when one of both has `A` or `K`, or its reference begins with `D` or `LED`.

### Without a result

`NoResult` gets a third reason, `NoData`: a fact is missing that somebody can write down. Findings that say "has no power rating", "has no voltage rating", "has no catalog …", "has no tolerance", and "has no LCSC part number" have it. They still fail, and are counted in `withoutResult`. `CatalogValue` joins several into one text today. They become findings of their own, so that a wrong value does not hide behind a missing tolerance.

A baseline treats it in another way than the two others. A missing program can be there tomorrow, so its line never belongs into a baseline. A missing fact stays missing, so it is a finding like others. In JUnit XML all three are an `error`.

### Which program

- The build writes the commit into the program: `pcbcraft 0.1.0 (a03e14b)`, with `+` when files were changed. Without a repository only the number is there. The evidence, the JSON of a run, and a baseline have it.
- When the program of a baseline and the one that runs are not the same, one note names both, and says how to tell a worse board from a stricter check: run the new program on the board as it was, and save that as the baseline. Older baselines do not name their program, and the note says so.
- This comes before everything else, because other entries change the texts by which a baseline knows its findings.
- A number for each check that goes up with every change of it was left out. It would be exact, but somebody has to remember it each time, and a forgotten one says "the same check" where it is not.

### A capacitance that falls

`keeps` takes one number as now, or points: `{"0V": 1, "22V": 0.2}`, straight lines between them, and flat outside. Only a capacitor takes points, because a ferrite loses by the current. ngspice gets the charge as a function of the voltage, `Q='…'`, because a capacitance that depends on the voltage does not keep the charge. The transient, the frequency response at its bias, and `c.disturb` use it. `start` together with points is refused: ngspice takes no start value then.

A sweep looks at a capacitor at the voltage that it stands at. In many circuits of today the source is 0 V there, and then a curve would count every capacitor in full, which is more than one number did. So points are refused in a sweep when no source has a voltage, and a note names each capacitor with points that stands at 0 V.

`hot-plug` uses points by default: all at 0 V, the share that it takes today at the plugged voltage, and half of that at twice the voltage. The last one matters, because the peak is above the plugged voltage. With a curve that is flat from there on, the peak of 10 µF at 24 V came to 44 V instead of 49 V. It says so. The guide says that one number gives too low a peak, and where a datasheet has the curve.

### Where the datasheet ends

A clamp is known up to the largest current in `clamp_at`. When a calculation goes beyond it, two more follow: the voltage stays flat from there on, and it rises twice as steeply. When all three pass, the line passes, with the note that is there today. When all three fail, it fails. Otherwise nobody knows, and the line has no result (`NoData`). It says to replace `clamp` and `clamp_at` by a point at a larger current, from the curve of the datasheet. The factor of two is our own number, and the line says so.

### Keep it or say it

`update-pcb` makes a part anew and takes over its texts only. Now it also takes over what somebody set on a pad with the same number, when the library says nothing about it: how it joins a pour, the gap and the bridge of a thermal, clearance, and the margins of mask and paste. A list in the answer names what was kept, and what the library overruled. `reset_pads` takes the pads as the library has them: somebody who corrected a footprint by taking such a setting out of it has no other way, and neither KiCad nor `FootprintSync` would say that the board still has it. With another footprint these are not taken over, and the same list names what was lost.

A text that stood at another place than in the library was moved by somebody. With another footprint it keeps place, layer, and size when the part is as large as before, within 0.5 mm. Otherwise the notes name it.

### What the router says

- `autoroute` keeps a tenth of its time for reasons, as `route` does.
- What is in the way has `missingMm`, and the `id` of the track or via. When no reason was found, the answer says that.
- When nets stay open, `hints` says what the board does and this run did not: half of its vias are in pads and `via_in_pad` is off, or it has smaller vias and tracks than the classes ask for, so `rules` of the draft would help. In the trial these two made most of the difference. It costs no search.
- For a via in the way, the nearest free place and how far it is.
- `improve` names violations that are left, and is not `ok` with them.

### A place with its ways

`find_place(ref, #{ over_tracks: true, reach: true })`. With the first, tracks and vias close no place, they are named in `crosses`. With the second, each place says for each net of the part whether a track gets there, and what is in the way and by how much. The places are sorted by the least that has to move. When nothing fits, `almost` names the parts that close the nearest places. It looks at few places, because each net of each place costs a search.

## Small things on the way

- Two messages have Polish words.
- `EMCValidator` reads the Value from the schematic first in one place, and from the board first in another. Plan 022 decided for the board.

## The review of this plan

Taken over: the third point of the curve and what happens in a sweep (45), the rules of KiCad's libraries for plus and minus (83), a way to get rid of kept settings (88), which via stays (90), findings of their own (54), a warning instead of a refusal (92), the line of `harmonic-limits` (73), a `.gitignore` instead of another place (85), and no `find_text_place` (81).

Taken over in part: the review asked for a number of the revision of each check in a baseline. [Why not](#which-program).

Points that are a matter of judgement, and how they are decided here:

- **39 changes position files of projects that are there.** Parts with a footprint of EasyEDA lose a turn that was wrong. The export names them, and `CplRotation` shows that they lie well.
- **55: "nobody knows" is a failed run**, as it is in `SpectrumLimits`. What was green because nobody looked at the end of the datasheet turns red.
- **93: a clamp that nobody compared stays green** in `port-protection`, with a note.

## Stages

Each stage is a version that can be used. It ends with its tests, the guide, the skills, `ARCHITECTURE.md` where the structure changes, `CHANGELOG.md`, and an installed program.

Work is divided between three agents, who checked these entries, and me. Each has a branch from `main`. I read and merge them. From the second half of stage 2 on, all of it is in one hand. What several need comes first and from one hand: which program, without a result, and the reader of plus and minus.

| Stage | What | Done |
|---|---|---|
| 1 | Wrong answers: 33, 37, 39, 43, 45, 46, 54, 66, 68, 77, 83, 88, 93, 94, 95, 97, 98 | 2027-01-01 |
| 2 | Answers that leave something out: 34, 35, 36, 38, 44, 50, 51, 52, 55, 57, 58, 59, 63, 67, 70, 71, 72, 73, 74, 76, 79, 80, 81, 86, 89, 90, 91, 100, 101 | 2027-01-01 |
| 3 | New ways: 47, 60, 62, 69, 75, 78, 85, 87, 92, 99 | 2027-01-01 |
| | 49, after the user had allowed a trial of KiCad on an empty board | 2027-01-02 |
| 4 | All suites, a run of both boards before and after, a review of the code | 2027-01-01 |
| 5 | What came in the meantime: 102, 104, 105 | 2027-01-01 |

| Who | Entries |
|---|---|
| Drafts | 33, 34 in `verify` and `apply`, 35, 36, 59, 62, 74, 77, 78, 79, 80, 81, 90, 91, 94 |
| Board file | 34 in `update-pcb`, 37, 38, 46, 47, 57, 63, 67, 76, 85, 88, 89, 98, 99 |
| EMC | 45, 55, 58, 60, 68, 69, 70, 72, 73, 86, 87, 92, 93, 97, 100, 101 |
| Lead | 39, 43, 44, 49, 50, 51, 52, 54, 66, 71, 75, 83, 95 |

## Decisions on the way


- **39.** A footprint is known as one of EasyEDA by the sizes in its name, `_L1.0-W0.6`. No footprint of KiCad's libraries has them. Files of `--corrections` count as the project's own, so their rules still hold. The report names a part only when the common rule would have turned or moved it. On the decoder `CplRotation` failed for U102 and Q608 without the two lines that somebody had written against this rule, and passes now with them or without.
- **43.** The reader was there already: `circuit::read_written`, for the values of a simulation. Two others went.
- **44.** Only `components show` needs the moment, so the port gives it there, as a `StoredCard`. A card of a supplier has none.
- **51.** The paper also grows when the draft took away everything that was on the sheet, as before.
- **52.** A style goes for the boxes when the named pins are on two sheets or more and all have the same style. For a pin on one sheet it stays there, because a line to a box can lead to many others.
- **54.** A baseline keeps a missing fact. Otherwise a board with one unknown rating could never have a baseline that is complete.
- **71.** Both tests judge a part with the same code now, `Headroom::judged`.
- **83.** The three false alarms on the programming board are gone, and so is the rule that would have turned these diodes wrongly.
- **33.** `almost` takes the neighbours that the search has found around the point already. Collecting them a second time was the mistake. Of 231 places on the decoder that were said to lack 20 µm or less, 220 lacked more than 30 µm.
- **77, 94.** Saved tracks keep the ends of the board file, which are exact. What has none there takes them from its shape, when the shape is no wider than its pen: an oblong cutout is no line. `segments` is for closed outlines on Edge.Cuts only. `BoardGeometry::only` is the one way to leave out shapes of a board, because its lists of tracks, vias, and texts have to be numbered anew each time.
- **37, 46.** A text without an id cannot be changed, because nothing in the file says which one is meant. It is listed, and the error names the command that gives it one.
- **88.** More is kept than the plan said: also the angle of the bridges, teardrops, length and delay in the package, and what was set on the whole footprint. All of it was lost in the same way. What the library says itself wins. With another footprint the list leaves out what the old library said too, because nobody set that.
- **98.** "As large as before" is half a millimetre for each edge, seen from the place of the part, and for both sizes. The edges count because a footprint whose place is at pin 1 would take the text to somewhere else.
- **Left open, seen on the way:** drawings that somebody added to a footprint on the board are lost with a new footprint, without a word.
- **45.** Not the charge as an expression of the voltage, as the plan said: ngspice gave up on a pulse with it. Now an ordinary capacitor counts the charge, and a source gives the voltage at that charge. So `start` works together with a curve, which the plan had refused. Over frequency a curve is refused when no source gives a voltage, because the capacitor would count in full. A calculation without ngspice gave 35.8 V where pcbcraft gives 35.7 V.
- **90.** A via where more than two things meet is a branch, and not only one in a pour. With the narrower rule 68 ends of other parts on the decoder still lost their via. Now 41 of 90 do, and there only one layer is left at the via.
- **34.** `stayed` lists errors only. Warnings from before stay in `total`.
- **74.** `stillOpen` is about the whole board, and not only about the nets of the draft.
- **79.** A draft with nothing new ends with an error. So does one whose board got the same copper after the draft was made.
- **67.** A length is below a limit when more than one nanometre is missing. With plain rounding two vias with a distance of 0.199999 mm became a false alarm, because the file rounds both places. On 29 boards with 30,214 findings nothing else changed but the gap of the journal, which is found now.
- **38.** The project of the working directory is not asked. A board from somewhere else would silently be compared with the wrong schematic. The error says what to name.
- **89.** A row that is empty in the sheet says nothing about the board, so it is no difference and is not taken over. The key in the answer is `titleBlock`.
- **88, drawings.** They are counted by layer, as far as the library of the old footprint is there. Without it nobody knows what was added.
- **57.** Only `body-to-edge` leaves them out. For the distance between parts, and for a panel, they still count by their drawings.
- **76.** The number is that of the place where the least is missing, each thing for itself.
- **35.** `find_place` and `arrange` search on a copy of the draft where parts without a courtyard have one. So both keep away with the checks that are there. A frame around other parts is left out, because nothing would fit in it. On the decoder ten parts have no courtyard, and two of them reach into that of a neighbour by 0.04 to 0.12 mm.
- **80.** The body is the drawing on the fabrication layer or the silkscreen, and not the courtyard: that of a test point would hide its own name.
- **91.** The box of a text was wider than its letters. With 0.15 mm of clearance some 50 texts of the programming board were too near by it, where KiCad finds nothing. So the letters were measured in a Gerber file of KiCad: now it is 10, all at round corners or between lines. The hole of a via counts only when the text lies on it, because solder mask is around it. A `silk_clearance` in the `.kicad_dru` is not read. The profile of a fabricator sets both.
- **59.** A footprint that is only a text keeps its box.
- **81.** The pages and the skill say to verify once.
- **45, the other scripts.** `port-events` takes the curve when it knows the supply. Without one nobody knows the working voltage. `pdn`, `emi-filter`, and `filter-damping` stay with half of the value: their voltage hardly moves, so one share is right, and only its size is a guess. They say so.
- **Arcs.** `EMCValidator` had its own reader for an arc track beside that of `domain::geometry`, and now takes `arc_axis` from there. It still cuts an arc into twelve pieces itself: with the points of `centre_line`, which are fewer, one finding of crosstalk got lost on a board of KiCad's demos.
- **55, 72, 101.** Both are one question, so one module judges them: `validate/cases.rs`. For ranges the worst case is shown, because somebody gave its values. For a clamp the straight line is shown, and the two others only decide whether there is an answer. All clamps of a circuit went on in the same way at first. Since the review of the pull request each goes on by itself, see below. The spec makes the corners, so the parts of a circuit know nothing of ranges, and a script makes its own loop. `FrequencyResponse` takes ranges too, because it has the same `parts`.
- **47.** The rows are written only into a board in the format of KiCad 10, because KiCad 9 would not open the file any more. `--vias open` takes them back.
- **69.** A card counts when it says "shielded" anywhere, or when its category is "Molding Power Inductors". The word "molded" alone does not: it is also said of an open coil in plastic. All four coils of both boards have such a card, and their findings are gone.
- **62.** A way is looked for with the router's own search through copper of others, one net at a time, and nothing is laid. A place with ways costs 0.1 to 0.3 s on the decoder, so four times as many places are looked at as asked for. The places are ordered by what has to move, and a millimetre farther away counts as 0.02 mm, as in `almost` of `find_free`. For R206 of the decoder, one of the two resistors of the entry, there is one place within 3 mm when tracks may move, and it names two tracks and a via there, and two tracks in the way to BEMF_A. Without that there is none, and `almost` says that two parts are 0.13 and 0.18 mm in the way. On the way a mistake came out: where a thing lay on another, `missingMm` could leave out the way out of it, because the gap was not exactly 0.
- **78.** The place for a via (`moveTo`) is looked for with the whole way laid, within 1 mm. On the decoder with twelve nets taken away it was 0.05 mm for two of the vias, and 0.15 mm for a third. A hint needs a fifth of the vias or of the track length of the net class, counted on the board as the file has it, so the copper that the draft took away counts. Vias in a pad with more than two are for the heat and do not count. The `id` is in every list of violations, not only in this one, because `unroute` takes it.
- **99.** KiCad reads the file, because STEP is too large a format to be read here. It takes about a second for each part. Of 18 parts of the programming board 16 are where they were, and two LEDs moved by 0.005 mm. C7502711 is 0.26 mm higher, as the journal had found. That it is turned cannot be seen from the sizes, so the note stays a question to the user.
- **85.** One `.gitignore` in `.pcbcraft` itself, and not one in each folder: `net.json` lies there without a folder. It does not name the cards of the parts and the downloaded footprints.
- **87.** The capacitors behind a part of `more` are found, as those of the net are. `hot-plug` and `port-events` have one function for clamps, in `real-parts.rhai`. On the programming board 11.8 V without them become 9.6 V at the clamp and 12.0 V behind the bead, and 6.4 V with a damping capacitor.
- **58.** The case is read from the name of the footprint: 0402, 0201, and 01005. 0603 stays with the value: a larger case adds more inductance, and the entry was about 0402.
- **70.** `board-edge` has the same rule now, because it failed slow clocks in the same way. `crosstalk` has not: a slow clock has fast edges, and the line beside it is measured. The note about clocks that are known only by their names stands once, and not in each line.
- **73.** It is a status of its own, `off`, and no mark on a skipped line. So it cannot be counted by mistake, and every place that reads a status had to decide. JUnit leaves it out, because its readers count each case.
- **100.** A part counts as being there by its name, also by a longer one such as `U4 leads`. That is how people name the pieces of a part that they describe by hand.
- **86.** The circuit says that a fuse neither gets warm nor opens. A diode with other pin names than A and K, or plus and minus, is refused: a diode the wrong way round would give a wrong answer without a word.
- **68, 97.** Two diodes are as good as the net they lead into. That net needs 1 µF or a clamp, which takes up 1.2 µC of a pulse of 8 kV with 1.2 V. The same holds for a BAV99 now.
- **102.** The note looks through fuses, beads, transistors, resistors below an ohm, and diodes that conduct away from the filter, and stops at a coil, because behind that is the converter. The user says what each part has when it is on: for a transistor no value in the schematic says it. The helper is in `real-parts.rhai`, and both scripts use it.
- **103.** The formula of the journal was derived again before it was written down: it is the crossover of the loop against the zero in the right half plane. A buck has no such zero, so it holds for a boost only.
- **105.** The record of `export evidence` had its own reader of a title block, and takes that of the sheets and boards now. A panel is asked by its boards, because its own project has no schematic.
- **49.** The files are those of KiCad: it saved a new project itself, and after it had loaded and saved ours, the board was the same letter by letter, and the settings but for the name of the main sheet. For KiCad a project with nothing but its version would have been enough, and not for pcbcraft: `board setup`, `net-classes`, and the checks look for the rules and the net class in the file, so they are written out. The ending is added to the name and replaces nothing, so `amp.v2` keeps its dot.
- **Stage 5, all suites.** 2386 tests without a program passed, those with KiCad (19, 6, 12, 1, and 8), and the six that change a board open in KiCad. Those that open a schematic need KiCad 11 and were not run. `improve` takes 3 to 4 GB on the trial board, before this plan as after it: it tries up to four steps at a time and plans 3 GB for them. The guide says that it takes a lot.
- **Stage 4, both boards.** All tests of both projects with `9b8d176` and with `565d4c2`: the programming board has 20 failed tests in place of 55, the decoder 15 in place of 16. Every line that changed belongs to an entry here. None turned from green to red.
- **93.** The note names clamps only, and not capacitors, whose voltage the line has already. The shares in `PortImmunity` count charge in both directions, so together they can be more than 100 %.

## The review of the pull request

Pull request [#5](https://github.com/railcraft-tech/pcbcraft/pull/5) got 21 comments on 2027-01-02, and all of them were right. What was decided while they were put in order:

- **Clamps in every mixture.** One clamp that stays flat takes the current of a steep one beside it. Two clamps that both pass 4 A when they go on alike had 5 A in one of them when they did not. Up to 4 clamps are 16 calculations more. For more of them a limit that only holds in two of the many ways has no result.
- **Each limit by itself.** `min` and `max` of one signal have different worst cases, and one line for both hid one of them. So `validate::cases` gets a `Bound` for each.
- **Poles and marks.** `CplRotation` compared the plus of one drawing with the ink of the other, and the ink of an electrolytic capacitor of EasyEDA is at its minus. All of those that were looked at have a plus of two strokes, which is now read. Ink says a pole on a diode only, and whether it is one is asked of the symbol too, because `TVS1` and `DS1` are diodes with other letters. Seven drawings were held against KiCad's footprints, in both directions.
- **The share of a pulse.** Only the current at the first moment is taken off. A source that pulses by itself during the event still counts, because nothing tells its current from that of the event.
- **A capacitor with a curve and no resistance.** ngspice did not end with three of them on one net, each behind a resistor of next to nothing. Without this resistor it does, and the charge is counted all the same.
- **Letters in other looks.** Italic letters were measured in KiCad: they lean by an eighth of their height, around a line one step above their feet. Nobody knows the letters of a font of the system, so its texts keep the estimated box.
- **Half a turn.** KiCad turns a text on its head by half a turn and swaps its alignment. That is no change by hand.
