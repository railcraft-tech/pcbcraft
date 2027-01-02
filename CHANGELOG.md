# Changelog

What changes for whoever uses pcbcraft, newest first. There are no numbered releases yet, so a section is the day on which something came to `main`. Why something is as it is stands in [context/plans](context/plans).

## 2027-01-02

What the [review of plan 023](context/plans/023-the-journal-of-the-decoder.md#the-review-of-the-pull-request) found.

### Changed

- `Simulation`, `PortImmunity`, and `FrequencyResponse` judge `min` and `max` of a limit each by itself. When different cases of a range miss them, both are named.
- `Simulation` and `PortImmunity` let each clamp go on by itself beyond its datasheet, in every mixture of up to 4 of them. Before, all went on in the same way, and a limit could pass that one clamp alone breaks. For more than 4 a limit that seems to hold has no result.
- A limit that holds, and that one of these clamps leaves open, names the case in its warning.
- `CplRotation` reads the plus that is drawn beside a pad, and takes a mark for the cathode on diodes only, also on those called `TVS1`, `ZD1`, or `DS1`. An electrolytic capacitor that lies right is no longer to be turned.
- `impedance`, `gain`, and `FrequencyResponse` say when a capacitor has a higher voltage than the last one of its `keeps`.
- The scripts that simulate stop when a part that you name is not fitted.

### Fixed

- `PortImmunity` counted a current that flows all the time as a share of the pulse, so a diode far from the port could take 100 %.
- Three or more capacitors with a curve as `keeps` and `esr: 0` on one net did not come to an end.
- A limit of 0 was never the worst case of a range.
- `EMCValidator` read the `10u` of a coil as 10 µΩ and took it for a wire, or for a shield that lies on ground.
- `unroute` took a track away whose round end still touches another pad or track, and kept a blind via for a pour that it does not reach.
- `find_place` with `reach` took another pad of the same part for the rest of its net.
- `stackup apply --vias open` left a board as it was that had only one of the two rows for filled and capped vias.
- `kicad update-pcb`: a footprint file that cannot be read no longer stops an update that replaces this footprint. A new footprint that is drawn like the old one does not take over the settings of the old library. A text that KiCad turned by half a turn does not count as moved by hand.
- The box of a text knows italic letters, and no longer takes the letters of a font of the system for those of KiCad. `covers` counts the lines of its own part also after a second change to a text that was moved.
- `d.summary()` takes much less time for a draft with many nets.

## 2027-01-01

Built after [plan 023](context/plans/023-the-journal-of-the-decoder.md), among others.

### Added

- `project new NAME`, and `project_new` over MCP, make a KiCad project: an empty schematic, an empty board, and KiCad's usual rules. Nothing that is there is written over. See [A new project](docs/user-guide/kicad.md#a-new-project).
- `pcbcraft --version`, the JSON of `tests run`, a saved baseline, and the record of `export evidence` say which build it is: `0.1.0 (a03e14b)`. When another build than the one of the baseline finds something new or gone, a note says so.
- `ResistorPower` and `VoltageRating` take `headrooms`, a headroom for single parts: `{"C103": 1.3}`. The part is still judged, and its line says so.
- `Simulation`, `PortImmunity`, and `FrequencyResponse` take a range as a value: `"value": ["0.5nH", "2nH"]`, for up to 5 parts. Every combination is calculated, and a limit that only holds in some of them has no result.
- `Simulation`, `PortImmunity`, `FrequencyResponse`, and scripts take a fuse and a diode of the schematic, when you say what they do: `"F1": { "value": "0.3Ω" }`, `"D1": { "forward": "0.5V", "at": "1A" }`. The names of its pins say which way a diode conducts.
- `export gerbers` says when the schematic has a revision that the board does not have, because the files for the factory take it from the board.
- The scripts `emi-filter` and `filter-damping` take `through`, the fuse and the transistor between the filter and the converter: `{"F1": "0.2Ω", "Q1": "50mΩ"}`. Without it, `notes` names the capacitors behind such parts, which are not in the answer.
- `stackup apply --vias filled-capped` writes into the board that its vias are filled and capped, and the answer says what to ask for in the order.
- `components show` says with `fetchedAt` of which day the stock and the price of the card are.
- `keeps` takes the share of a ceramic capacitor at several voltages, such as `{"0V": 1, "12V": 0.5, "25V": 0.2}`, in `Simulation`, `PortImmunity`, `FrequencyResponse`, and scripts. One number for all voltages made the peak of a hot plug too low. A note says when the voltage goes beyond the last one.
- `PortImmunity` says which share of a pulse each diode takes.
- `kicad update-pcb` lists in `padSettings` what somebody had set on the pads of a part that gets a footprint, such as a solid connection to a zone, and whether it was kept. `--reset-pads` takes the pads as the library has them.
- `kicad update-pcb` lists in `titleBlock` where the title block of the board is not that of the main sheet, such as an old revision, which the Gerber job file has from the board. `--title` takes it over.
- `kicad update-pcb` names the errors that the DRC had before (`drc.stayed`), and counts in `notes` the lines that somebody drew on a part and that went with its old footprint.
- Scripts: `d.summary()`, `d.verify()`, and `apply` list with `alreadyThere` the new tracks and vias that the board has already.
- Scripts: `d.verify()` and `apply` name with `stayed` the errors that were there before the draft, and `d.summary()` and `apply` name with `stillOpen` the nets that were.
- Scripts: `unroute` names the pads of other parts that its tracks led to (`alsoAt`), and the tracks that stopped beside a pad and went too (`looseNear`).
- Scripts: `covers` of a text also names the part that will stand on it (`what: "body"`), and what is nearer than the silkscreen clearance of the board, with `gapMm`. The lines of its own part count for a text that was moved.
- Scripts: `move`, `move_all`, and `d.summary()` name with `overlaps` the parts that a part lies on without breaking a rule, because a footprint has no courtyard.
- Scripts: `find_place` takes `over_tracks: true`, so that tracks and vias close no place, and `reach: true`, which says of each place whether tracks get from there to the nets of the part. The answer names what has to move, and how far, and begins with the place where that is least.
- Scripts: when nothing fits, `find_place` lists with `almost` the places where least is missing, and the parts that close them.
- Scripts: the `violations` of a part that is moved have `missingMm`, how much farther away each thing would have to be.
- Scripts: `route` and `autoroute` say for each thing in the way of an open net how much is missing (`missingMm`), and for a via where it would be out of the way (`moveTo`). When no reason is known, `why` says it.
- Scripts: `hints` of `route`, `autoroute`, and `improve` names what the board does and the run was not allowed to do, such as vias in pads or smaller vias than the net class has. On a dense board these settings decided more than the time.
- Scripts and `geometry check`: an entry of `violations` has the `id` of the track or via of the board.
- Scripts: a `Shape` of a closed board outline or cutout has `segments`, its lines and arcs with their ends. `ends` is there for every line and arc that somebody drew, on any layer.
- `board summary --overview` returns the outline, layers, and counts. Use `--limit` and `--offset` to page through footprints and nets. MCP accepts the same options through `board_summary`.
- `tests run` and `tests single-run` accept `--summary` for JSON counts and a sample of findings, and `--report-json FILE` to save the complete report from that run. MCP uses `summary` and `report_json`.
- `script api` and MCP `script_api` accept section links such as `Board.md#padreference-number`.

### Changed

- `EMCValidator` estimates inductance for `converter-loop` when `estimateInductance: true` is set in the check settings. The check still judges loop length and nearby capacitance. Older baselines with estimates continue to match their findings.
- `export cpl` and `CplRotation`: the common rules by footprint, such as `^DFN-`, leave out a footprint with EasyEDA's name, such as `DFN-3L_L1.0-W0.6-P0.65-BR`. It lies right already, and was turned wrongly. The report names these parts. Rules for an LCSC number, of `--corrections`, and of `corrections.yaml` hold for it as before. **The CPL of a board with such parts changes.**
- `CplRotation` knows the plus and the minus of more parts: pins called `+` and `-`, and pad 1 of KiCad's `D_…`, `LED_…`, and `CP_…`. It no longer asks to turn an LED or an electrolytic capacitor that lies right.
- `CatalogValue` reads a value with more in it than the number, such as `1uF 50V`, and names everything that is wrong with a part, not only the first thing.
- A part without a tolerance or a rating in the catalog is a test without a result, and a baseline keeps it, because the next run misses the same fact.
- The script `hot-plug` lets the capacitance of a ceramic capacitor fall while the voltage rises, before it took half of the value. Its peaks are higher now: 13.1 V instead of 9.9 V on one board at 5 V. Give it the curve of your capacitor, because the usual one is an estimate.
- The script `port-events` does the same when it knows the `supply`, before it took half of the value at every voltage. Its peaks at a supply input are higher now. `pdn`, `emi-filter`, and `filter-damping` keep to half of the value and say so.
- `EMCValidator`, `port-protection` no longer says "nothing before" a chip when a capacitor or two diodes are there. It names what is there and what would be enough.
- `EMCValidator`, `port-protection`: two diodes, one to ground and one to a supply, protect a pin when that supply has 1 µF or a clamp. That also holds for two in one body, such as a BAV99, for which the name of the supply was enough before.
- `EMCValidator`, `port-protection` names the clamps whose voltage nobody compared with what the chip bears. The line stays green; `PortImmunity` makes the comparison.
- `Simulation` and `PortImmunity` no longer pass or fail by a guess. When a clamp carries more than its datasheet speaks of, its voltage is also taken as flat from there on and as rising twice as steeply. When the answer depends on that, the test has no result, which counts as failed: a run that was green can turn red. The line says which point of the datasheet would settle it.
- `EMCValidator`, `decoupling` takes a capacitor in 0402 or smaller for a fast one, whatever its value. It asked for 1 µF or less beside 4.7 µF in 0402.
- `EMCValidator`, `return-path` and `board-edge` only warn for a clock below 1 MHz that `product.frequencies` names, and say its frequency. When one fails that is known only by its name, a note says where to write how slow it is.
- `EMCValidator`, `inductor-leakage` leaves out a coil with a shield by its catalog card (`components sync`), and a note names these. For any other coil that it finds, a note says how to settle it.
- `EMCValidator`, `harmonic-limits` no longer counts as a skipped test when nobody turned it on. Its line says `off by default`, its `status` in the JSON is `off`, and JUnit leaves it out. A record of `export evidence` lists it under "Nobody asked for".
- Simulations say of a part that you described by hand on other nets that it is "in the circuit only on other nets", before it was "not in the circuit".
- `kicad update-pcb --refresh` keeps how pads join a zone, their clearances, margins, and teardrops, where the library says nothing about them. They were lost without a word.
- `kicad update-pcb`: with another footprint of the same size, a text that was moved or changed on the board stays as it is. Otherwise `notes` names it.
- `b.texts()` also lists texts without an id, with `textId: ()`. `set_text` says what is wrong with such a text, and `kicad update-pcb --refresh` gives it an id.
- `find_free` with `almost` names everything in the way of a place. It left out what lay on one side of the point, so places looked nearly free that were not. `missingMm` was also too small for some things that the via would lie on: only the clearance, without the way out of them.
- `apply` leaves out a track or via that the board has already, before it refused the whole draft.
- `unroute` of a part leaves the vias that a neighbour needs to reach a plane.
- `JLCPCBDFM` and `panel make` judge a gap at a limit alike wherever it is on the board. A gap of exactly 0.005 mm was found on a panel and not on its board.
- `JLCPCBDFM`, `body-to-edge` leaves out what has no body: a pad for a wire, a test point, a jumper.
- The box of a text is as large as its letters, before it had up to 0.15 mm to spare. `JLCPCBDFM`, `silk-to-pad` finds fewer texts beside pads that are far enough. Findings about texts have another place, so save your baseline again.
- `.pcbcraft/` gets a `.gitignore` with its first file, so a command that only reads a board leaves nothing that Git shows. The cards of the parts and downloaded footprints are still seen, because a project may keep them. A `.gitignore` of yours stays as it is.
- `parts download-model` places a 3D model by its own file, which KiCad reads. Before, it took the other drawing that EasyEDA has of a part, and a model such as that of C7502711 was 0.26 mm deep in the board. Where the two differ, a note says to look at pin 1.
- `spice run` names in `messages` the lines that do nothing there, such as `.meas`, and how to write them. Before, the answer came without their number and without a word.
- The script `hot-plug` takes what is behind the net, `more=["F1","FB1"]`, and `clamps`, and says with `behind` how high each of the next nets goes. Before, it only knew the net itself, which a chip behind a fuse or a clamp never sees like that.
- The script `emi-filter` warns in `notes` when `net` looks like the side of the cable, because a connector is on it and none on the other side.
- Scripts: `autoroute` keeps a tenth of its time to say what is in the way of each net that stays open. Before, a run that used all of its time named only the pads.
- Scripts: `improve` lists in `violations` the rules that the draft breaks, and is not `ok` with them.
- Scripts: `find_place` and `arrange` keep away from parts without a courtyard.
- `geometry find-symbol`: `window` is as large as the part, without its texts.
- A board that is named by itself, with `--board` or as the file, finds its schematic: that of the project that was named too, or the one beside it. It was "project has no schematic".
- `panel make` says of each thing in the way of a tab how much is missing, such as `0.05 mm too near`, and when it replaces another panel, that the exports of that one are old.
- `panel make` with tabs no longer says that a part is "closer than 0 mm to a V-cut".
- The board of a draft (`d.as_board()`) keeps the `id` of tracks and vias, and new tracks have `ends`.
- Schematic drafts: `all_sheets` also fills in the title blocks of sheets that later steps make.
- Schematic drafts: a text on the empty main sheet no longer pushes the boxes of new sheets off the paper. The paper grows, as it does without the text.
- Schematic drafts: `style` for pins on two sheets or more goes for the boxes between them too, and not only for the lines at the pins.
- MCP gives the answer priority within its 256 KiB text limit and shortens long notes. Inline JSON from `geometry_dump` uses compact output.
- Repeated net queries reuse the parsed graph, and `net dump` uses a per-layer point index to find copper contacts.

## 2026-12-31

Built after [plan 022](context/plans/022-what-the-emc-checks-overlook.md).

### Added

- `EMCValidator`: each line that depends on the names of nets and parts says what it looked at, such as `clocks: SCK, XIN and 3 more`, or that it recognized nothing.
- `EMCValidator`, `switching-copper`: a switch node is known by the pin of its converter and the inductor at it, whatever the net is called. `nets` can name a net as it is, such as `3V3_SW`.
- `product.frequencies` with a crystal makes clocks of its two nets.
- `product.frequencies` and `harmonics_of` take how far a frequency may be off: `500kHz ±20%`. `FrequencyResponse` and `SpectrumLimits` then judge the worst value in the whole range of each harmonic. Without it a note says that only the exact multiples were looked at.
- `EMCValidator`, `board-edge`: a clock or a fast pair nearer to the edge than `fastMm` (2.3 mm) warns, also on a thin dielectric, where three times the height are 0.6 mm.
- `EMCValidator`, `ground-plane`: when the ground is in more than one piece, a note says how many there are and where the smaller ones are, also below `maxIslands`.
- `EMCValidator`, `pair-impedance` warns when the mean of a pair is right and a long stretch of it is not.
- `EMCValidator`, `esd-path` says how many more vias beside a clamp are enough.
- `PortImmunity` and `c.disturb`: a `dip` with `open: true` cuts the supply off, so that nothing flows back into it.
- `product.radio` takes `chains`, the number of outputs that send at the same time. `power` is then that of one of them, and `RadioIntegration` adds the others: 3 dB for two. Without the key a note says that `power` has to be the sum.
- `RadioIntegration`, `exposure-distance` says how much of its limit each radio takes, adds that up for radios of different parts, and warns when together they take more than 100 %.

### Changed

- `EMCValidator`, `port-protection` is `skipped` without `product.ports`, no longer passed.
- `EMCValidator` knows more clocks by their names: words that end or begin with `CLK`, such as `SPICLK` and `CLKOUT`, and `TCK`, `EXTAL`, `XTALI`. `CLKREQ`, `CLK_EN`, and `CLK_SEL` are no clocks any more. The default of `nets` in `clock-routing` is shorter, because `CLK` covers `SCLK`, `MCLK`, and the like.
- `EMCValidator` knows more pairs: `ETH_TXP`, `USBDM`, `LANE_P0`, `Net-(J1-D+)`, `CANH`, `RS485_A`. `diff-pair-skew` only names CAN, RS-485, audio, and SBU, and judges them no more: picoseconds do not matter to them.

- `EMCValidator`, `return-path` looks at the planes at the place of each via, and at their nets. Between a plane of ground and one of a supply it asks for a capacitor of 10 nF or more within `capacitorMm` (5 mm), because no via can lead the current there. The farther of two planes does not count.
- `EMCValidator`, `clock-routing` finds gaps of the plane on two-layer boards, on inner layers, and for fast pairs such as USB and PCIe. `outerFraction` is 0 by default, so a gap counts wherever the clock runs. The clearance around a via is no gap any more, and a narrow slot is one.
- `EMCValidator`, `stackup` only warns about two signal layers between two solid planes also when one plane is a supply.
- `EMCValidator`, `crosstalk` looks at every layer, not only at the outer ones, and adds up all pieces in which two nets run side by side. Each line says about how much of an edge of 1 ns gets over, the most first. `minPercent` (1) leaves out what hardly matters, and a note counts it.
- `EMCValidator`, `diff-pair-skew` follows a pair from pad to pad with its vias, and says from where to where. A branch to a test point counts no more. A USB-C socket is judged for both ways to plug in. HDMI warns above 5 ps and fails above 25 ps, before it failed above 5 ps.
- `EMCValidator`: the height of a line is that to the next layer that is a plane, not to the next layer. On a board without a plane right below, `board-edge` and `crosstalk` ask for more distance.

- `EMCValidator`, `port-protection`: a ferrite or a choke alone warns, because it takes nothing off a discharge. So do 100 nF behind the resistor, beside the chip: before the resistor, on the side of the connector, they are a filter. A capacitor whose value cannot be read is named. A resistor to a supply counts only when that supply has 100 nF.
- `EMCValidator`, `port-protection`: the shield of a connector needs ground itself or 1 nF or more. A resistor of 1 MΩ or a clamp alone warns. The notes about long cables also name radio frequency on the cable (IEC 61000-4-6), and surges at a supply or a cable outdoors.
- `EMCValidator`, `decoupling` counts only capacitors of 10 nF or more, and warns when a large one stands at the pins and the nearest of up to `hfMaxUf` is `missingMm` or more away.

- `PortImmunity` and `c.disturb` calculate a whole burst of 75 pulses, before it was 3. A capacitor behind a diode goes up with each pulse: 2.2 µF at 24 V came to 27 V, and with all pulses to 46 V. It takes a second or a few, and `pulses` still asks for fewer.
- `FrequencyResponse` looks again with close points around the highest and the lowest value, so it finds the top of a narrow peak, and calculates exact harmonics at their own frequencies.
- `SpectrumLimits`: a trace with another bandwidth than the limit leaves more open within a bandwidth of an end or a step of the limit. `harmonics_of` refuses a bandwidth that is wider than the frequency itself.
- `EMCValidator`, `harmonic-limits` takes no `designMarginDb` below 0.
- `RadioIntegration`, `exposure-distance` gives no result closer than half a wavelength, before it was a sixth. That is 6.2 cm at 2.4 GHz and 35 cm at 433 MHz. The field of a small antenna can be stronger there than the estimate.

- `EMCValidator`, `via-stitching` names the limit and the frequency also when it passes, and a note says what a band of `product.radio` above it would ask for.
- `EMCValidator`, `cavity-resonance` calculates with the area that two planes have in common, and names its size. It says when that area is far from a rectangle and the numbers are rough.

### Fixed

- `SpectrumLimits` with `from` at a step of the limit forgot that the lower limit counts there. With `swept` it took a factor only at the point itself, and not on the way to its neighbours.
- A line with a voltage in its name, such as `I2C0_SDA_1V8` or `12V_BOOT`, was taken for a supply. So `decoupling` asked for a capacitor at it, and `board-edge`, `return-path`, and `crosstalk` left it out.
- `EMCValidator` took parts that are not fitted for filters, clamps, and decoupling capacitors, and a ferrite of 0 Ω for a filter.
- `EMCValidator`, `esd-path` counted a via in the middle of the pad of a clamp twice, so the way to ground seemed half as long.
- `EMCValidator`, `port-protection` depended on the names of two resistors that lie side by side.
- `EMCValidator`, `crosstalk` took a net with `MAIN` in its name for an analog input (`AIN`).
- `RadioIntegration`, `antenna-keep-out` looked at one side of the board only when the area of the antenna was drawn differently on the two sides, or with its corners in another order.
- The guides and skills said some things wrongly: the shape of the current of a surge with 12 and 42 Ω, the energy that a clamp takes in a pulse of 8/20 µs, and that a slow clock with fast edges is worse than a fast clock with slow ones. They also name the standards for what is worn or used at the ear, and what a burst, a surge, and a single sweep do not show.
- `EMCValidator`, `switching-copper` counted a track in a pour of its own net twice.
- `EMCValidator`, `via-stitching` looked at the ground in steps of 2 mm, so it missed corners by up to 2 mm, and a board that was turned around could have another answer.
- `EMCValidator`, `cavity-resonance` gave a board that is turned by 30° other frequencies, and planes beside each other a cavity.
- An inductor called "Unshielded" was taken for a shielded one, and `converter-loop` did not look at shielded ones at all.
- `ResistorPower` said "has no power rating" for each resistor whose rating JLCPCB calls `Power(Watts)`. `parts alternatives` found none of these parts for an item with `power`.
- `VoltageRating` left out each resistor whose highest voltage JLCPCB calls `Voltage-Supply(Max)`. It checks them now, so a board can have new lines that fail. `parts alternatives` found none of these resistors for an item with `voltage`. In other parts, such as a thermistor with a chip in it, this name is the limit of the supply and still no rating.
- `VoltageRating` took the gap between two rails for the voltage over a link. A resistor under 0.1 Ω is left out.

## 2026-12-30

Built after [plan 019](context/plans/019-what-was-left-open.md), [plan 020](context/plans/020-emc-before-the-board-is-ordered.md), and [plan 021](context/plans/021-a-review-for-ce.md).

### Added

- The end of a test run names the tests that have no result because a program such as ngspice, GHDL, Elmer, or `kicad-cli` is missing, and how to get it ([guide](docs/user-guide/tests.md#a-test-without-a-result)). In the data that is `missing`, `noResult`, and `needs`, and in JUnit XML an `error`.
- `tests list` and `tests init type` say when the program of a test is missing.
- The block [`product`](docs/user-guide/product.md) in `pcbcraft.yaml` says which connectors and buttons lead outside, how long and shielded their cables are, and which parts and nets have which frequency. `EMCValidator` reads it.
- `EMCValidator`, `port-protection`: each pin of a port that reaches a chip without a clamp or a filter, and a shield that leads nowhere.
- The test [`FrequencyResponse`](docs/user-guide/tests/FrequencyResponse.md): an impedance or a gain of a few parts stays inside its limits from one frequency to another. With `without` it compares a filter with a piece of wire and finds a resonance that makes noise worse. `harmonics_of` looks only at the frequencies of a converter.
- `Simulation`: `longest` with `above` or `below` limits how long a signal may be beyond a level, and `energy` limits what a part takes in.
- The test [`PortImmunity`](docs/user-guide/tests/PortImmunity.md): a dip of the supply, a discharge, a surge, or a burst at a pin of a connector, and what comes through the clamp and the filter behind it.
- The test [`RadioIntegration`](docs/user-guide/tests/RadioIntegration.md) and `product.radio` in `pcbcraft.yaml`, for a board with a radio module: copper in the area of the antenna on every layer, an antenna far from the edge, the radiated power of each antenna, and the distance at which its field is below a limit. The limits are yours, with their source.
- Units dBm, dBi, W/m², V/m, and cm.
- `"layout": "D1.2"` for an inductor in the file of a simulated test: the way from this pad to the plane, as the board has it.
- `c.disturb(nets, args)` in scripts, and the ready script `port-events`, for the same disturbances.
- The ready scripts `emi-filter`, for what an input filter does to the noise on the cable, and `pdn`, for the impedance of a supply and its dip after a jump of the current.
- `c.without(names)` in scripts: the same circuit without a filter.
- Ferrite beads in simulated circuits: `FB1` is taken from the schematic by its impedance at 100 MHz, such as `600R`, and `c.bead` or `"kind": "bead"` describes one ([guide](docs/user-guide/scripting-api/Circuit.md#beadname-nets-value)).
- `coupling` for a burst says through which capacitance it comes. Into a line of signals the default is that of a thin cable, and a note says so.
- `both_ways` for a diode in a simulation: a clamp for both directions.
- The test [`SpectrumLimits`](docs/user-guide/tests/SpectrumLimits.md): the CSV file of an analyser, an EMI receiver, or a simulation against a limit line that you give with its source. It adds the factors of probe, cable, and limiter, says where the margin is smallest and which converter a peak fits, and has no result where the detector, the bandwidth, or a gap between the points could hide something.
- [`export evidence`](docs/user-guide/evidence.md) runs the tests and writes a page and JSON for the documentation of a product: what failed, what has no result, what was skipped or left out, and what is in order, with values and limits, the SHA-256 of the files, and the versions of the programs. The skill `pcbcraft-evidence` says how to get there and what the record must not claim.
- `product.documents` in `pcbcraft.yaml` names what only a laboratory or a document can show, for that record.
- `tests run --format json` has in `held` each value that a simulated test measured inside its limit, and in `line` the whole printed line.
- `d.improve()` connects what `d.autoroute` left open: it clears narrow places, moves small parts beside them, and routes again. What it took apart goes back to its place where it can, and is as wide as before where it cannot.
- `d.route`, `d.autoroute`, and `d.improve` name in `shorter` the nets that have less track than before, because a second way of a supply may be gone.
- `d.widen(#{ net, to })`: wider tracks for a net as far as there is room, and what is in the way where there is none.
- The test `Models3D`: a 3D model that is missing, lies beside its part, or is in the board or above it. With `cases` it checks parts, pins, and the board against a STEP file of a case.
- `b.clearance_3d()` in scripts, also for a draft: how close parts, their pins, and the bare board come to a STEP file or to other parts, where, and whether they go through each other.
- `EMCValidator`, `pair-impedance`: the impedance of USB, HDMI, SuperSpeed, and Ethernet pairs, calculated with Elmer and compared with what they need.
- `EMCValidator`, `converter-loop`: the hot loop of each switching converter, its nanohenries when it is routed, and whether a small ceramic capacitor or the place for a snubber is missing.
- `b.inductance("U1.6", "GND")` in scripts: the inductance between a pad and the plane of a net, through the capacitors between them, through the parts that `through` names, or back to the pad in `to`. With a part, a table of all its pads. No program is needed, and a draft can be asked as well.
- The test `BoardStack` compares two boards that are plugged together: the nets on both sides of the connectors, a connector that is mirrored, turned, or beside its place, the holes for screws, and a ground that is far from a fast pair or a socket on the other board. With `standoffMm` it also checks the room between the parts. A module without a project is a list of its pins ([guide](docs/user-guide/tests/BoardStack.md)).
- The test `MetalClearance`: copper of another net under a nut, a washer, or the head of a screw. The field `Metal-Diameter` of a part says how wide the metal is.
- `geometry find-free` for a via says in `almost` why there is no place: where one nearly fits, what is in the way, and how much is missing.
- `d.apply()` changes texts and lines on a board that is open in KiCad too. It comes with version 0.2.0 of `pcbcraft-kicad-bridge`, which replaces an older one by itself.
- `panel make --tab-sides` takes single sides and several of them, and `--tab-at` puts tabs where you want them. A panel in which a board hangs on nothing is refused, with the pieces it would fall into.
- `panel make` says when a tab is narrower than the fabricator asks for: 5 mm at JLCPCB, 2 mm at PCBWay.
- `panel make --outside right` turns half of the boards by 180°, so that this side of the boards is at both ends of the panel. A refused panel suggests it when it helps.
- `panel make` takes several projects and puts [different boards](docs/user-guide/panels.md#different-boards) into one panel. `--rows relay:3` is for one of them. The BOM and the CPL come from the schematic and the corrections of each board.
- `panels:` in `pcbcraft.yaml` names panels, and `pcbcraft panel make order` makes one. Flags replace what the file says.
- Variants of KiCad 10: `--variant` for `export bom`, `pos`, `cpl`, `gerbers`, and `2d`, and the key `variant` for all tests that look at parts ([guide](docs/user-guide/exporting.md#variants)).
- `schematic().variants`, `d.variant()`, and `d.set(ref, #{ variant, … })` read, make, and change variants in a script. `kicad update-pcb` brings them to the board.
- The test `Logic`: tests in VHDL that stay with the project run on the connections of the schematic with the other tests, by GHDL. Each finding has the message, the time, and the line.
- `mutate: true` for `Logic` and `ghdl_run` (`--mutate`): makes mistakes in the connections, one after the other, and lists those that the test did not notice.
- `pcbcraft skills install codex` writes the skills for Codex into `.agents/skills`. [MCP](docs/MCP.md#codex) says how Codex starts the server.
- `panel make`: several copies of a board in one piece, with rails, marks, and tabs or V-cuts. All exports take the project of a panel ([guide](docs/user-guide/panels.md)).
- The field `LCSC-Fallback` of a symbol names its spare parts. `PartAvailability` asks for them when there is too little of the first part, and `export bom` and `export cpl` order them with `--use-fallback`.
- The test `CplRotation`: does each part of the CPL come to lie on its pads? It gives the rule for `corrections.yaml` when not.
- `export.corrections` in `pcbcraft.yaml` names the file with the corrections of the CPL.
- Texts and lines of the silkscreen in a draft: `b.texts()`, `d.text`, `d.line`, `d.set_text`, `d.erase`.
- Vias of ground beside those of signals: `return_vias` of `d.route` and `d.autoroute`, and `d.stitch(#{ beside })`.
- `kicad update-pcb --footprint REF=LIBRARY:NAME` for a part that is only on the board, `footprint export` for the footprints of a board, and `stackup apply` changes the number of copper layers.
- `d.set_text` for schematics, `atMm` in what a schematic reports, and `schematic().parts` with the fields.
- `ringingLeft` in the answer of `b.fields`, and the argument `ringing`.
- `parts download-model --models-only`, and a cache for what EasyEDA answered.
- `JLCPCBDFM`: `assembly-size`, and `allow` for single parts of a check.
- [`export evidence`](docs/user-guide/evidence.md) draws a chart of each curve that `Simulation`, `PortImmunity`, `FrequencyResponse`, and `SpectrumLimits` judged, with its limit, into a folder beside the page, and the page shows them.
- [`export report`](docs/user-guide/report.md) sets one or more Markdown files as one PDF for a customer or a laboratory: a title, a table of contents with pages, bookmarks, tables whose head comes again on each page, PNG pictures with their caption, call-outs, and links. In MCP and scripts it is `export_report`.
- The skill `pcbcraft-certification`: how to prepare a board for EMC and radio approval, from the questions about the product to `pcbcraft.yaml`, the tests for each kind of connector, what their results mean, and the plan for the laboratory.
- The command `/review-pcb-ce` for an agent: a complete review of a board for CE that ends in a PDF, with findings, numbers, charts, and the record of the tests. Only a person starts it.
- `tests init type --group NAME` puts a new test into a group of your choice instead of those of its type.
- `script api PortImmunity`, and the same for every other type of test, prints the page of the type with all keys of its `spec`.
- `real` in [`s.circuit`](docs/user-guide/scripting-api/Schematic.md#circuitreferences-args) says what parts are in use. A bead whose value in the schematic is a part number gets its ohms there, and in the file of a test under `schematic`.
- A note says when a signal still moves at the end of a `Simulation` or a `PortImmunity`, so that its highest or lowest value is not known yet.

### Changed

- A test that could not find anything out is never saved in a baseline, and a baseline never makes it pass. Before, a run without ngspice turned green when its baseline was made without ngspice too.
- With `product.ports`, `EMCValidator.io-filtering` asks only the ports for a filter, and a connector inside the product is left alone.
- `tests init` keeps the comments, blank lines, and order of `pcbcraft.yaml`.
- Each line of `Simulation` notes what the circuit does not know, and not only the first.
- `Simulation` warns when the time ends while a signal is still on its way to its limit, or still beyond the level of `longest`. Before, such a line passed.
- A diode and a coil that carry tens of amperes no longer end a simulation with "Timestep too small". A diode in a simulation has up to 5 mΩ in series for that, inside the voltage that it was given.
- A net called `P3V3` or `N12V` is a supply for `EMCValidator` and every other check.
- `PartAvailability` no longer asks for parts that are not fitted or not in the bill of materials.
- `b.impedance`, `b.current`, and `b.heat` are much faster on boards with large pours.
- `EMCValidator.return-path` looks for places of vias side by side: 20 s in place of 53 s on a large board.
- The names of pins come from the schematic when the board file has none.
- `panel make` names all parts too near a tab, ceramic capacitors first, and keeps tabs away from capacitors behind a connector.
- When no tab fits, `panel make` names what is in the way and where, and the flags that work. It also finds places between vias that it missed before.
- `export bom` and `export cpl` end with the exit code 1 when the two lists do not match. The files are written.
- `export cpl` names only the parts that a rule has turned. `--verbose` has all.
- `EMCValidator.esd-path` measures distances and no longer counts vias: the setting `minVias` is gone.
- `EMCValidator.io-filtering` fails a port of `product.ports` only when it has a `cable`, or a footprint such as USB. Others warn. `clock-routing` no longer counts a button that is a port as a connector.
- `tests single-run` takes a whole test file as well, and not only its `spec`.
- The chart of a discharge in `PortImmunity` has decades of time, so its peak of some nanoseconds can be seen.
- The ready script `port-events` simulates the beads at a port too.
- `parts search` reads the standard input only for the file `-`.
- The skill `pcbcraft-evidence` is only about the record: how to make, read, and compare it. What a product has to show, and which tests that needs, is in `pcbcraft-certification` now.

### Fixed

- The parts of a sheet that is left out as a whole count as not fitted everywhere.
- Several pcbcraft programs that work on one project at the same time no longer break the cache of the nets. It is one file now, `.pcbcraft/net.json`.
- `ghdl_run`: a part that is not fitted is on no net, as on the board. `notFitted` names such parts.
- A part with variants that `d.move` puts on another sheet keeps them.
- All footprints of the libraries of KiCad can be read, also those with trapezoid pads, and with arcs, rectangles, and curves in a pad.
- `verified` of `d.summary()` is no longer about a `d.verify()` from before `d.fix_corners`.
- A line or a shape drawn on a copper layer with a net is copper of that net everywhere. A ground via in the pour of a panel is no longer an error.
- Copper that is drawn on two layers, without solder mask, is read.
- Texts with variables print on a panel as on the board. `${PROJECTNAME}` was the name of the panel there, and `${R1:VALUE}` an error.
- Dimensions inside a part are at each copy in a panel, and no longer all at the first one.
- A test or a command that needs a schematic names the board when it is given a panel.
- `export cpl` of a panel: `x` and `y` of `corrections.yaml` go the other way on copies that are turned by `--outside`. Make such a panel again if it is from before, because the old one does not say which copies are turned.
- `export cpl` of a panel of several boards never takes the corrections of one board for another one, and names the board that each file is for.
- `export pos` and `export gerbers` of a panel name the boards that do not have the variant.
- Barcodes in a part are at each copy of a panel, and `d.move` takes them along. Variables in the texts of a part say what they say on the board, also when a property of the project has the same name.
- `panel make` of three or more boards compares all of them, and not each one with the first only. It also compares V-cuts that are drawn on the boards, plated edges, and impedance control.
- With different boards, the flags that `panel make` suggests name the board that they are for.
- `rows: 2,relay:3` in `pcbcraft.yaml` and over MCP means the same as behind the flag.
- `d.widen` no longer leaves ends of the net that only just touch, which KiCad calls a connection that is too narrow.
- `MetalClearance` fails when the metal lies on two pads of its own part that have different nets.
- `Models3D`: a case names the parts that were not measured because they have no 3D model, and a part with a socket and a module in it is not beside its place.
- `b.clearance_3d` and the cases of `Models3D` look at every board of a file with several outlines.
- `EMCValidator.pair-impedance` warns when it could calculate less than half of a pair, and says how much it was.
- `EMCValidator` judges `MIC_USB_DP` and `USB_AUDIO_DP` as USB again.
- `find-free` is faster when there is no free place.
- A hidden reference stays hidden when a part gets another footprint.
- `update-pcb` names the tracks that it leaves on pads of another net, and `d.unroute(#{ pad })` finds them.
- `JLCPCBDFM.annular-ring` no longer holds vias to the limit for pins, `silk-to-pad` measures a text where KiCad draws it.
- Fewer false alarms of `EMCValidator` (`clock-routing`, `return-path`, `decoupling`) and of the script `plane-gaps`.
- A run of `b.fields` that somebody stopped no longer counts as finished.
- `b.fields` no longer warns by chance of ringing that is left, when it was quiet enough as the run ended.
- The corners of a `gr_rect` with a radius are round.
- Pictures and charts have `−`, `≤`, and `Δ`, which were left out without a word. A letter that the font does not have is an empty box.
- `port-events` no longer ends with an error at a port with a capacitor to a net that nothing else feeds.
- `EMCValidator` knows a clamp, a Zener diode, a bead, or a common mode choke by its symbol too. A diode drawn as `D_TVS`, with an order code that says nothing, was taken for no clamp by `port-protection`.

## 2026-12-29

### Added

- The stackups of JLCPCB and its impedance calculator: `stackup list|apply` and `impedance`.
- Routing of whole boards: `d.autoroute` plans all nets together, `d.arrange` places parts, `d.via_places` counts the places for vias, and `b.draft(#{ rules })` tries other rules.
- Changes to a schematic that is there, and to a board that nobody has open.
- The tests `FootprintSync`, `PadMask`, and `ThermalVias`.

### Changed

- pcbcraft is under the PolyForm Noncommercial licence, or a commercial one ([COMMERCIAL.md](COMMERCIAL.md)). KiCad's API is spoken by a program of its own, `pcbcraft-kicad-bridge`.

## Before

Exports, geometry, tests, scripts, simulations with ngspice, GHDL, Elmer, and openEMS, and the MCP server. `git log` has the details.
