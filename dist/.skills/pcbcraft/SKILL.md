---
name: pcbcraft
description: >
  Design knowledge for electronics and PCBs, and the pcbcraft CLI for KiCad.
  Use when the user designs, routes, reviews, or debugs a board, with or
  without a KiCad file: stackup, impedance, grounding, noise, buck or boost
  converter, Li-ion charger, heat, USB, CAN, RS-485, Ethernet, antenna,
  Wi-Fi, roaming, DCC model railway decoder or booster, PluX22, 21MTC. Use
  when a product fails an EMC or ESD test, or is to be sold in the EU: CE,
  RED, RoHS, cybersecurity, a certified radio module. Also use for exports
  (BOM, CPL, Gerbers, drawings), JLCPCB, PCBWay, ERC and DRC tests, board
  setup and fabrication profiles, part search and alternatives, datasheets,
  nets, and pin dumps.
---

# pcbcraft

Use the `pcbcraft` binary. These instructions are bundled in that binary. `pcbcraft skills install cursor` writes them under `.cursor/skills/pcbcraft`. `pcbcraft skills install claude` writes each under `.claude/skills/<skill>`, and `pcbcraft skills install codex` under `.agents/skills/<skill>`. `--global` writes them under the home directory instead. Do not edit `.kicad_sch`, `.kicad_pcb`, or `.kicad_pro` to produce these outputs. `pcbcraft board setup` and `pcbcraft board net-classes add|remove` are the exceptions. `board setup` writes the project rules, `.kicad_dru`, and the solder-mask lines in the board setup, then reloads are required. Read numbers and violations from the command output. MCP tools from `pcbcraft mcp` are the same commands. Each one requires `cwd`, an absolute project directory.

## Design knowledge

Read the file before you propose a schematic, a placement, or a route, and before you review one. One to three files are enough for a task. Do not read them for exports, lookups, or small moves of a part or a track.

| Task | File |
|---|---|
| Start a board, review a whole board, find the right file | [knowledge/design-flow.md](knowledge/design-flow.md) |
| Choose layers; 50, 90, or 100 Ω; termination | [knowledge/stackup-impedance.md](knowledge/stackup-impedance.md) |
| Route, move, or check tracks, vias, pours, pairs | [knowledge/routing.md](knowledge/routing.md) |
| Noise, ground, decoupling, ADC, op-amp, audio, current sensing | [knowledge/grounding-noise.md](knowledge/grounding-noise.md) |
| Choose or replace a part, derating | [knowledge/components.md](knowledge/components.md) |
| Buck, boost, buck-boost, LDO, snubber | [knowledge/power-converters.md](knowledge/power-converters.md) |
| Fuse, reverse polarity, inrush, hot plug, input filter, two supplies | [knowledge/power-input.md](knowledge/power-input.md) |
| Charge or protect a Li-ion cell, power path | [knowledge/battery-charging.md](knowledge/battery-charging.md) |
| Track width, vias, heat, motors, LEDs, relays | [knowledge/thermal-current.md](knowledge/thermal-current.md) |
| USB 2.0, USB-C, VBUS, connector shield | [knowledge/usb.md](knowledge/usb.md) |
| Crystal, reset, boot pins, I2C, SPI, SD, UART, CAN, RS-485, Ethernet | [knowledge/interfaces.md](knowledge/interfaces.md) |
| Radio module, antenna, 50 Ω feed, matching | [knowledge/rf-antenna.md](knowledge/rf-antenna.md) |
| Wi-Fi 6, bands, range, roaming (802.11k/v/r/w) | [knowledge/wifi.md](knowledge/wifi.md) |
| Emissions, ESD, surge, cables, plastic and metal cases, failed EMC test | [knowledge/emc-design.md](knowledge/emc-design.md) |
| First power-up, measuring, fault finding, limits, laboratory | [knowledge/testing.md](knowledge/testing.md) |
| CE, RED, EMC, RoHS, cybersecurity, certified modules | [knowledge/compliance-eu.md](knowledge/compliance-eu.md) |
| DCC decoder, booster, command station, RailCom, turnouts | [knowledge/dcc-electrical.md](knowledge/dcc-electrical.md) |
| PluX22, 21MTC, Next18, E24, SUSI, vehicle board | [knowledge/dcc-interfaces.md](knowledge/dcc-interfaces.md) |
| Footprints, cost, panels, assembly, before ordering | [knowledge/manufacturing.md](knowledge/manufacturing.md) |

The datasheet of the exact part comes before these files, and so do the limits of the fabricator. Say which rules you could not check.

### Ready scripts

They measure what no test covers. The last six simulate a few parts of the schematic and need the program ngspice; their answer depends on what you know about the parts, so give `real` values from the datasheets and pass on what `assumed`, `guessed`, and the notes say. With `picture=1` they also draw their curves. Run one with `script_run`, `file` set to its path in the folder of this skill, and `arg` as a list such as `["net=USB_D_P"]`; on the CLI `pcbcraft script run FILE --arg net=USB_D_P`. The comment at the top of each lists its arguments. Fill the zones in KiCad and save first. The answer is data: judge it with the knowledge file, and say what it does not cover.

| Question | Script | Needs |
|---|---|---|
| Does a track cross a gap in the plane beside it, and how far must the return current go around? | [scripts/plane-gaps.rhai](scripts/plane-gaps.rhai) | Nothing, or `net` |
| How long is the way from a chip's pins to each capacitor and back? How many vias are there, and in the exposed pad? | [scripts/cap-loops.rhai](scripts/cap-loops.rhai) | `chip` |
| What differs between two boards, or between the board and a draft: vias and track length of each net, places left for vias, way from each supply pin to its capacitor? | [scripts/compare-boards.rhai](scripts/compare-boards.rhai) | `boards` or `drafts` |
| Is a 50 Ω line even: ground beside it, via spacing, width? | [scripts/rf-line.rhai](scripts/rf-line.rhai) | `net` |
| Do the nets of a decoder connector fit its pin table, and is it mirrored? | [scripts/decoder-pins.rhai](scripts/decoder-pins.rhai) | `ref`, `type` |
| How high does the voltage go when the supply is plugged in, also behind the fuse and the clamp, and would an electrolytic capacitor help? | [scripts/hot-plug.rhai](scripts/hot-plug.rhai) | `net`, `volts` |
| What current flows while the capacitors charge, and what do the fuse and the MOSFET take? | [scripts/inrush.rhai](scripts/inrush.rhai) | `net`, `volts` |
| Can the input filter make the converter oscillate? | [scripts/filter-damping.rhai](scripts/filter-damping.rhai) | `coil`, `net`, `volts`, `watts` |
| How much of the converter's noise does the input filter keep from the cable, and does its resonance make some of it worse? | [scripts/emi-filter.rhai](scripts/emi-filter.rhai) | `coil`, `net`, `hz` |
| Is the impedance of a supply low enough for a jump of the current, and how far does the voltage dip? | [scripts/pdn.rhai](scripts/pdn.rhai) | `net`, `step`, `ripple` |
| What do a dip of the supply, a discharge, a surge, or a burst at a connector do behind its clamp? | [scripts/port-events.rhai](scripts/port-events.rhai) | `pin`, `clamps` |

## Board setup

`pcbcraft project new NAME` makes a project with an empty schematic and an empty board, in the folder that NAME says. It never writes over a file.

`pcbcraft board setup jlcpcb [board.kicad_pro]` and `pcbcraft board setup pcbway` raise KiCad's design rules to that fabricator's floors. Values that are already tighter stay. `pcbcraft board setup custom profile.json` reads a JSON profile with the same fields; `tracks` is required and `name` may contain letters, digits, and a hyphen. `--mask` defaults to `green`. `pcbcraft board setup show` prints the current copper, design rules, net classes, solder-mask clearances, and custom-rule names. It does not write a file. The MCP tool is `board_setup`. Pass `profile` as `jlcpcb`, `pcbway`, `custom`, or `show`, and pass `file` when the profile is `custom`.

The command checks the written files with `kicad-cli`. If the board or the rules do not load, it restores the three files from its own backup. Reload the board afterwards. An open KiCad overwrites the files on save.

`board setup` does not write a stackup. `pcbcraft stackup list --provider jlcpcb --layers 4` lists those of the factory, and `pcbcraft stackup apply JLC04161H-7628 --provider jlcpcb` writes one into the board, which has to be closed in KiCad. A board with another number of copper layers gets that of the stackup, and only empty layers go. Then run `board setup` again. Name the stackup in the order too. `pcbcraft impedance --provider jlcpcb --ohms 90 --pair --gap 0.15` then says how wide the tracks are. `--provider` is `jlcpcb`, that factory's own calculator over the network, or `elmer` on this computer. It is required, and neither stands in for the other. The MCP tools are `stackup_list`, `stackup_apply`, and `impedance_calculate`. The knowledge file about stackups says when to use which.

## Net classes

`pcbcraft board net-classes list [board.kicad_pro] [--format json]` prints the classes, the patterns and assignments that put nets in them, and the nets that more than one class claims, with the one that wins. `pcbcraft board net-classes add NAME --track-width 0.5mm --clearance 0.2` adds a class to `.kicad_pro`. A length you leave out comes from `Default`. Other flags: `--via-diameter`, `--via-drill`, `--microvia-diameter`, `--microvia-drill`, `--diff-pair-width`, `--diff-pair-gap`, `--diff-pair-via-gap`, and `--priority`. `--pattern "VBUS*"` (repeatable) assigns nets to the class through `netclass_patterns`. `add` then says how many nets of the board each pattern catches. A pattern is matched against the whole name, sheet path included, so read its warnings: nets that match only through their sheet path, unconnected pins, and nets where another class wins. An existing name is refused unless you pass `--replace`, which changes only the given fields and adds new patterns. `pcbcraft board net-classes remove NAME` refuses `Default`, and refuses a class that patterns or assignments still name unless you pass `--force`. The MCP tools are `board_net_classes_list`, `board_net_classes_add`, and `board_net_classes_remove`.

## Export

- `pcbcraft export bom <project.kicad_pro>` writes a JLCPCB BOM. A symbol names its spare parts in the field `LCSC-Fallback` (numbers separated by commas, the best one first). `--use-fallback SW1,SW2` orders them, `SW1=C318884` a certain one. Give `export cpl` the same option. The `lcsc` skill says how to choose spare parts.
- `--variant NAME` on `export bom|pos|cpl|gerbers|2d` takes a variant of KiCad 10: one board, fitted in another way. Give the BOM and the CPL the same one. When the board does not know it yet, run `kicad update-pcb --apply`. Tests of parts take `"variant": "NAME"` in their spec. To make a variant, see the `pcbcraft-schematic` skill.
- `export bom` and `export cpl` compare the two lists and exit with 1 when they do not match: a placed part without an LCSC number or outside the BOM, or an ordered part that is not placed. The files are written. Do not pass them on before that is repaired in the schematic: a number in `LCSC`, or *Exclude from position files* or *from bill of materials*.
- `pcbcraft export pos <project.kicad_pro>` writes the raw KiCad position CSV.
- `pcbcraft export cpl <project.kicad_pro>` writes the five-column JLCPCB CPL. A second run on an already corrected file mirrors the bottom again. Pass a fresh KiCad position file, not the previous CPL.
- `pcbcraft export gerbers <project.kicad_pro> -o board.zip`. A note names rules of the project that are looser than the fabricator's, and the smallest thing on the board that each limits. *But nothing on the board is so small* needs no repair. Otherwise DRC was silent about it: run `board setup` for the fabricator the user orders from, then DRC again, before the files go out.
- `pcbcraft panel make <project.kicad_pro> --rows 2 --columns 3` makes a panel: a board of its own in `panel/`, held by tabs, or cut with `--cut v-cut`. **Ask first whether one is needed**: JLCPCB makes panels of rectangular boards itself from the files of one board. The exports then take `panel/<board>-panel.kicad_pro`. Tabs go where no part is near. `--tab-sides left` keeps them to one side, and `--tab-at left=104.5` puts one by hand. When only one side can have tabs, or a connector reaches over it, `--outside right` turns half of the boards by 180°, so that this side is at the frame on every board. Several projects make a panel of different boards, and `--rows relay:3` is then for the board `relay` alone: they need the same layers, thickness, and stackup, and JLCPCB takes extra for it. A panel that is made more than once belongs into `pcbcraft.yaml` under `panels:`, with the flags as keys, and `pcbcraft panel make order` makes the one called `order`. A refusal names what is in the way and the flags that work. Read `notes`, `fabricator`, and `drc.new` in the answer to the user. After every change of the board make it again, and never edit it.
- `pcbcraft export drawing <project.kicad_pro>` puts front above back on one A4 page. `--side front` or `--side back` selects one face. `--full` asks for color.
- `pcbcraft export 2d <project.kicad_pro>` writes a square PNG of the orthographic 3D view. `--side front` or `--side back` selects the face. `--symbol J1` frames that footprint and shows its own side, or the one that `--side` names. `--around-space` defaults to 5 mm.
- `pcbcraft export evidence` runs the tests and writes a page and JSON for the documentation of the product: results with limits, what has no result, the SHA-256 of the files, and the versions of the programs. Read the [pcbcraft-evidence](../pcbcraft-evidence/SKILL.md) skill first: it says what the record must not claim.

`corrections.yaml` holds the project's own fixes, applied after JLCPCB's rotation database and winning over it. Name it in `pcbcraft.yaml` (`export:` / `  corrections: corrections.yaml`), so that `export cpl` and the test `CplRotation` read it; `--local FILE` is for one time. Never pass on a CPL after the warning that the file is not used. `x` and `y` are millimetres in the position-file axes (X right, Y up), `rotation` is degrees counter-clockwise added after the bottom is mirrored, and an entry names an `lcsc` number (wins), a `ref` (exact), or a `footprint` (that name, or it followed by `-` or `_`). Take the rules from the test `CplRotation` instead of guessing them:

```yaml
transformations:
  - lcsc: C15127
    rotation: 180
  - ref: [Q1, Q2]
    rotation: -180
  - footprint: USB
    x: 1.24
```

`--dry-run` prints the moves without writing. The report has the parts that a rule has turned; `--verbose` has all. A footprint with EasyEDA's name, such as `DFN-3L_L1.0-W0.6-P0.65-BR`, needs no turn: the common rules by footprint leave it out, and the report says so. `--db` uses another rotation database CSV, `--corrections` lays more CSVs of that format over it, and `--update` downloads it again.

## Geometry

Coordinates are millimetres in the board file. Y grows downward, as in pcbnew. pcbcraft reads the saved board: changes in an open pcbnew count after a save. Each MCP answer names the file and when it was saved, and says when KiCad has it open. In that case ask the user to save before you rely on positions, and do not write the board file: the next save in KiCad replaces it.

- For orientation use `pcbcraft board summary --overview` (MCP `board_summary` with `overview: true`) for outline, layers and counts. Use `limit` and `offset` to page through footprint references and net names. If you already know the reference or net, query it directly.
- `pcbcraft board rules --net /USB_P` (MCP `board_rules`) prints the clearance, track width, via, and differential pair sizes that hold for that net, and which net class each comes from. Call it before routing a net.
- `pcbcraft board unrouted` lists what is left to route, with both ends of each missing connection. It runs a DRC.
- `pcbcraft geometry check --net GND --via 20.5,17`, or `--layer F.Cu --track 10,20 --track 15,20`, says whether new copper of that net may go there and what forbids it. Use it before placing a via or a track; `is-occupied` does not know the net. `pcbcraft geometry find-free --near 20,17 --net GND` gives the nearest legal places for a via, or in `almost` what is in the way and how much is missing, and `--size 2.4x1.2 --side front` for a part.
- `pcbcraft geometry is-occupied --x 12.5 --y 8` says whether that point sits inside a blocking shape, what blocks it (`blockedBy`), and how far the free space reaches in each direction. `--size` is the square around it, 10 mm by default. `--layer F.Cu` counts only those layers; the board edge and drills always count. `--nearby` adds the shapes in the square, which are large.
- `pcbcraft geometry find-symbol J1` prints where that footprint sits and its pads table. `--outlines` adds every shape.
- `pcbcraft geometry get-distance-between R1 R2` prints the edge-to-edge gap and the centre-to-centre distance between two footprints, plus the parts, keepouts, and board edge within `--neighbours-dist` (2 mm by default) of either one, split into same side, opposite side, both sides, and inner layers. `--all-objects` adds tracks, vias, and pours. A symbol's edge is its courtyard, or its body bounding box when it has none. Overlapping outlines report `0.00 mm` and how far one must move to come clear. `--format json` gives the numbers alone.
- `pcbcraft geometry dump` prints blocking outlines. A whole board is megabytes: give a window such as `10-30x0-20`, `--layer F.Cu` (plus edge and drills), or `--net GND`, or use `--format png`. Over MCP a reply above 256 kB is refused. To look at a picture yourself, add `--labels --grid 1`, and `--highlight NET` for one net; `export 2d` takes them too.

## Changing the board or the schematic

Tracks and vias go onto the board through a draft in a script, and from there into the running KiCad, or into the file when no KiCad has the board open: `d.apply()`, or `pcbcraft kicad apply` (MCP `kicad_apply`) with the list that `d.items()` returned. Plan and check with the geometry commands first, because they answer in milliseconds and name what is in the way. KiCad comes last, as the final check. See the pcbcraft-kicad skill before you change anything in KiCad. `pcbcraft kicad status` (MCP `kicad_status`) says whether KiCad is ready for it.

Parts, connections, groups, and sub-sheets go into the schematic in the same way, with `schematic().draft()` in a script, and pcbcraft draws them. See the [pcbcraft-schematic](../pcbcraft-schematic/SKILL.md) skill before you draw or change a schematic.

## Tests

`pcbcraft tests run` reads `tests/pcbcraft/**/*.json`. `pcbcraft tests run <directory>` selects another directory. `pcbcraft tests run --name erc-test` runs that one file, including its subtests. The name has no extension and is the path relative to the test directory. `pcbcraft tests run --group quick` runs the files named under `tests.groups.quick` in `pcbcraft.yaml`. `supplier` is what needs the network, the availability check first: it warns when a part is gone but a spare part has enough, and `ownStock` in its spec counts what the customer has at JLCPCB. `quick` is every other local check except ERC, DRC, and availability. The MCP field on `tests_run` is `group`. `--junit-xml report.xml` writes a JUnit XML report. The console output stays. Before an edit, run with `--save-baseline FILE`; after it, `--baseline FILE` prints only what is new and does not fail on what was known. `--format json` prints every finding as data; the text cuts long lists. Do not pass `group` and `name` together. `pcbcraft tests init defaults` creates the directory and the default `erc-test.json`, `drc-test.json`, and `availability-test.json` when they are missing, and writes `tests.groups` into `pcbcraft.yaml` whether or not that file already exists. `supplier` lists `availability-test`. `quick` starts empty. The generated availability file sets `defaultMinimum` to 10. `pcbcraft tests init type ERCValidator my-erc` writes `my-erc.json` and does not add it to a group. `pcbcraft tests init type PartAvailability stock` adds `stock` to `supplier`. `Enumeration` and `NetNames` are added to `schematics` and `quick`. `RoutingAngles` is added to `quick` and `pcb`. Any other type is added to `quick`. The type and the file name, without an extension, are both required. `pcbcraft tests list` prints the tests in that directory, then the types the program can run. `pcbcraft.yaml` in the current directory may set `tests.skipped` to line ids such as `VoltageRating.C21`. A skipped line does not fail the run. `PartAvailability` fails a part when its stock is below `defaultMinimum`, which defaults to 100 when the field is omitted. `part` maps a catalog number to its own minimum. Each part is printed as `PartAvailability.{part number}`. Each file is:

```json
{
  "type": "ERCValidator",
  "spec": { "project": "../board.kicad_pro" }
}
```

`DRCValidator` uses the same `spec`. Paths are relative to the JSON file. Exit code 2 means that a test file could not run, because of an unknown key or a net that the design does not have. The others ran. The message has the closest names. Exit code 1 means a test failed.

`pcbcraft tests single-run ERCValidator` reads the spec object from stdin and does not write a file. `project` is relative to the current directory. The MCP tool is `tests_single_run`. Both test tools accept `summary: true` for a short JSON result. Set `report_json` to a new path when you need the full report from the same run. Pass the object as `spec`. There is no stdin on the tool.

These types are not created by `tests init defaults`. `tests init type` writes one of them. `Attributes` checks mounting holes and fiducials: `in_bom` and `in_pos_files` must be no, and the LCSC and PCBWay fields must be empty. `Enumeration` checks that every placed symbol, including a power symbol, has a numbered reference. `R?`, `#PWR?`, and a prefix with no digit each fail on their own line. `NetNames` checks that every schematic net has a name. Each net is its own subtest. KiCad's automatic `Net-(…)` fails. An `unconnected-(…)` pin is left out. `RoutingAngles` checks track bends. Up to `max` passes, up to `minError` warns, and a sharper bend fails. Those default to `45deg` and `90deg`. `nets` sets `min`, `max`, and `minError` for one net. One subtest per net, so a skip is `RoutingAngles.GND`. Each one is its own file:

- `FootprintSync` compares the footprints on the board with those of the library. Other pad numbers, places, sizes, or holes fail: the board has an old footprint. `pcbcraft kicad update-pcb --refresh J6 --apply` (MCP `kicad_update_pcb`) takes the one of the library. Other drawings and texts only warn. `ignore` lists parts.
- `PadMask` checks that every soldered pad is open in the solder mask, and that every SMD pad has paste. `ignore` lists parts and pads, such as `BT1.2`.
- `Models3D` checks that every 3D model is there, lies on its part, and is neither in the board nor above it. `cases` checks the parts, the pins, and the board against a STEP file of a case in every run. Run it before a picture or a STEP file of the board.
- `ThermalVias` counts the vias in the large pad under a chip that reach a pour on another layer. Below `failVias` (1) it fails, below `warnVias` (4) it warns.
- `MetalClearance` finds copper of another net under a nut, a washer, or the head of a screw, where only solder mask would be between them. It needs the field `Metal-Diameter` in millimetres on the hole, switch, or jack: `7`, or `front 6, back 7`, by the sides of the board. That is the width of the head or washer, not of the thread: 7 for M3 with a washer, 6 without. When you place a mounting hole, or the test names holes without the field, ask the user what is screwed on, and do not guess it. With a symbol: `d.set("H1", #{ fields: #{ "Metal-Diameter": "7" } })`, then `kicad_update_pcb`. Without one the user adds it to the footprint in KiCad.
- `BoardStack` compares two boards that are plugged together: `"boards": [{"project": "../../../io/io.kicad_pro"}]` in the spec of one of them. Connectors with the same name and pads meet, others go under `connectors`. It finds swapped nets, a supply on a ground, a connector that is mirrored or turned, holes that are beside each other, and a ground that is far from a fast pair or a socket on the other board. With `standoffMm` it also checks the parts between the boards. For a module without a project give `pins` instead: `{"J1": ["GP0", "GP1", "GND"]}`, from pad 1 on, taken from the datasheet and not from memory. When it asks for `faces`, ask the user which sides are inside. Put a warning about two names in `nets` only when the user or both schematics say that they are one.
- `CplRotation` places every part as JLCPCB does with the CPL, and fails when its pins miss their pads, with the rule for `corrections.yaml` that repairs it. Run it before every order with assembly. A warning means that nobody could compare: look into the datasheet, tell the user what you found, and then add the number to `tests.skipped`. After HTTP 403 run it again in five minutes.
- `CatalogValue` compares each `R`, `C`, and `L` value on the schematic with the LCSC card, inside the catalog tolerance, and with the cards of its spare parts.
- `ResistorPower` checks a resistor between two declared rails against its power rating. `powerHeadroom` defaults to 2. `"headrooms": {"R602": 1.3}` is for a single part that may have less, in `VoltageRating` too. Write down why, and do not skip the part: a skip hides it.
- `VoltageRating` checks a capacitor, or a resistor that publishes a voltage rating, between two declared rails. `voltageHeadroom` defaults to 2.
- `Divider` reports the output of two resistors between two rails. `expect` maps the output net to a voltage window.
- `TimeConstant` reports `τ` for one resistor and one capacitor across the same two nets. `expect` uses times such as `1ms`.
- `ParallelPassives` reports the equivalent of resistors that share both nets.
- `SeriesPassives` reports the equivalent of two resistors or two capacitors whose middle net has only those two pins.
- `Simulation` calculates a few parts over time with ngspice and fails when a signal leaves its limits, stays beyond a level for too long, or a part takes too much energy. Find the answer with a script first, and make a test of it when a later change must not break it. For a ceramic capacitor write `keeps`, the share that voltage leaves of it, and no `value`: a value hides later changes of the schematic. Where the voltage moves far, as at a hot plug or a surge, `keeps` needs points from the datasheet, `{"0V": 1, "12V": 0.5, "25V": 0.2}`: with the share at the working voltage the peak is too low.
- `FrequencyResponse` calculates an impedance or a gain over frequency with ngspice. With `without` it compares a filter with a piece of wire, and `max: "0dB"` then finds a resonance that makes noise worse. `harmonics_of` looks only at the frequencies of a converter, with `500kHz ±20%` in the whole range that its oscillator may have. Run `emi-filter` or `pdn` first, and keep the answer with this test.
- `PortImmunity` puts a dip, a discharge, a surge, or a burst on a pin of a connector and calculates what comes through the clamp and the filter. `"layout": "D1.2"` for an inductor takes the way of the clamp to ground from the copper of the board. Run `port-events` first. Never say that a passing line means that the product passes the standard.
- `SpectrumLimits` holds a measured or calculated trace, a CSV file, against a limit line that the user gives with its source. It needs the detector and the bandwidth of both, and has no result where the trace does not show enough. See the `emc` skill.
- `Logic` runs tests in VHDL on the connections of the schematic and fails when chips do not work together. Find out with `ghdl_run` first, as the `pcbcraft-ghdl` skill says, and keep the test when it passes. It needs GHDL, and fails without it.
- `RadioIntegration` finds copper in the area of an antenna on any layer, and compares power, gain, and loss of each antenna with a limit. It needs `product.radio` in `pcbcraft.yaml`: the knowledge file `rf-antenna` says how.
- `EMCValidator` is the EMC risk screen. See the `emc` skill.

Rails are objects with string `min` and `max`, both required, for example `"3.3V"`. A bare number is a schema error. Run `pcbcraft components sync` before these tests.

## Parts

`supplier` is required on every item. LCSC parameters and PCBWay parameters are different structs. A key from one supplier is an error on the other. See `reference.md`.

`pcbcraft parts alternatives spec.yaml` prints one block per item. `--format yaml` prints YAML. `--format human` is the default, and `text` is an older name for it.

`pcbcraft parts search --supplier jlcpcb --query resistor` searches the JLCPCB assembly catalog and prints a JSON array of LCSC parts. Product attributes are a JSON file as the last argument, `-` there for JSON on stdin, or repeated `-p key=value`. `package` and `manufacturer` filter those fields. Any other key is a catalog attribute in the catalog's own spelling, for example `Resistance=10kΩ` and `Tolerance=±1%`. A list, or a repeated key, is OR. Different keys are AND. `--limit` defaults to 10 and is at most 50. The MCP tool is `parts_search`. Pass the object as `attributes` and the `-p` entries as `param`. There is no stdin on the tool.

`pcbcraft parts download-model C2040` saves the EasyEDA footprint under `.pcbcraft/EasyEDA.pretty` and the STEP model, when EasyEDA has one, under `.pcbcraft/EasyEDA.3dshapes`. A missing model still saves the footprint. `--models-only` writes the STEP files alone, and leaves changed footprints as they are. `--library` changes the parent directory. `--project board.kicad_pro` registers the library in that project's `fp-lib-table`. The MCP tool is `parts_download_model`, with `lcsc` as the list of numbers. Footprints saved before 2026-12-22 are mirrored; download them again.

`pcbcraft parts download-datasheet --supplier lcsc C55266 --output-dir=datasheets/C55266` writes `datasheet.md`, `datasheet.pdf`, figures under `images/`, and the other LCSC files under `extra/`. The markdown links figures as `images/…`. The first run creates `~/.pcbcraft/venv/download-datasheet` and installs `pymupdf==2.1`. Later runs reuse it. The MCP tool is `parts_download_datasheet`.

`pcbcraft components sync <project.kicad_pro>` writes used LCSC and PCBWay parts, including electrical parameters, to `.pcbcraft/components.sqlite3`. It uses the same supplier catalog as the alternative search. A card that is already there is kept, so after a changed part only the new number is fetched. `--refresh` fetches every number again. `pcbcraft components show C12345` prints that card, including every stored attribute, as JSON.

## A changed footprint

`pcbcraft footprint compare own:EC11E Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm` (MCP `footprint_compare`) says what a copy in the library of the project has in another way than its original: pads that are new, gone, elsewhere, or have another size or hole. Run it after you changed a copied footprint, and before you give a net to a pad that only the copy has. ERC, DRC, and `FootprintSync` cannot see such a mistake, because board, library, and schematic agree.

`pcbcraft footprint export --library mine` (MCP `footprint_export`) writes the footprints of the board into a library of the project, for a board whose libraries are missing. The schematic gets the new names with `d.set(ref, #{ footprint: ... })`, and the board with `kicad_update_pcb`.

## Nets

`pcbcraft net GND dump` prints track widths, the pin count, the routed length by layer with the via count, and the direct pin-to-pin joins. A join is tracks, arcs, and vias between two pins with no other pin between them; a track or via joins a pad when its copper touches the pad. A pour is not a join, so `no track join:` lists the pins nothing routed reaches: unrouted pins, or pins tied by a pour. The pin list is cached in `.pcbcraft/net.json` and rebuilt when a schematic or the board changes. The same net name can appear as more than one component.

## Scripts

`pcbcraft script run FILE` (or `-e SOURCE`, or `-` for stdin) runs a Rhai script in which every command is a function with its MCP name and arguments. The MCP tools are `script_run` and `script_api`. Use a script when an answer needs a loop over parts, nets, or points, more than a few dependent calls, or a picture with marks drawn on the board. See the pcbcraft-scripting skill, and use `script_api` for unfamiliar functions and arguments.

## Simulation

Take a formula, a table of the knowledge files, or a test first. When they do not answer, choose by the question:

| Question | Way | Program | Read first |
|---|---|---|---|
| How high does this voltage or current go, does it ring, is the filter damped, what does this transistor stage do? | A ready script above, then `schematic().circuit([...])` in a script | ngspice | [pcbcraft-spice](../pcbcraft-spice/SKILL.md) |
| How wide is 50 or 90 Ω, before routing? | `impedance_calculate` | Elmer, or JLCPCB's server | The knowledge file about stackups |
| Has this line 50 Ω, or this pair 90 Ω, as it is routed? | `b.impedance` in a script | Elmer | [pcbcraft-fields](../pcbcraft-fields/SKILL.md) |
| Is this decoupling capacitor any good, is one via enough, what does the clamp have in series? | `b.inductance` | None | the same |
| How much voltage is lost in the copper, and how warm does it get? | `b.current` | Elmer | the same |
| How warm does the board get under this part, and do more vias help? | `b.heat` | Elmer | the same |
| What does a gap in the plane or a via do to a fast signal? | The ready script `plane-gaps` finds gaps, and `b.fields` says what one costs | openEMS | the same |
| Do these chips work together: addresses, bus direction, enables, swapped lines, resets? | `ghdl_run` with `part` | GHDL | [pcbcraft-ghdl](../pcbcraft-ghdl/SKILL.md) |

A simulation does not see everything. Pass on what it says under `leftOut` or in its notes, compare variants instead of trusting one number, and give two digits. `spice_run`, `elmer_run`, and `openems_run` take an input that you write by hand. They know nothing of the board or the schematic, so they are the last resort. A program that is not installed, or that the server turned off, is named in the error: say so to the user, and estimate with the knowledge files.
