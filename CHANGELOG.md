# Changelog

What changes for whoever uses pcbcraft, newest first. There are no numbered releases yet, so a section is the day on which something came to `main`. Why something is as it is stands in [context/plans](context/plans).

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
