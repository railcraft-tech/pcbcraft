# Design knowledge in the pcbcraft skill

Status: implemented on 2026-12-22, all phases at once. The three decisions are answered below, and [Results](#results) says what was tested and what is left.

The request:

1. The `pcbcraft` skill learns how to design a board, not only how to run pcbcraft: routing, power, noise, USB, production, RF, DCC, Wi-Fi, and conformity (EMC, RED, RoHS).
2. The knowledge is split into between eleven and nineteen Markdown files by topic, inside the skill.
3. The skill stands alone. It does not name the sources it was written from, because they are not shipped with it.

## Verdict

| Question | Answer |
|---|---|
| Where | `dist/.skills/pcbcraft/knowledge/`, 19 files. `build.rs` embeds them without a change |
| How an agent finds the right file | A table in `pcbcraft/SKILL.md`: task, file. An agent reads one to three files for a task, never all |
| What blocks it | **Claude Code does not see any pcbcraft skill today.** The installer has to be fixed first |
| Are the sources enough | For layout, EMC, USB 2.0, and the DCC signal, yes. For choosing parts, Li-ion charging, USB-C, antenna keep-out, and the law, no. See [Gaps](#gaps) |
| Can the sources be copied as they are | No. They contradict each other, contain mistakes, and some are outdated. See [One position per question](#one-position-per-question) |
| New checks in the code | Not here. The review found good candidates, listed for a separate plan |

## First: the installer

`pcbcraft skills install claude` writes `.claude/skills/pcbcraft/<skill>/SKILL.md`. Claude Code looks one level deep, in `.claude/skills/<skill>/SKILL.md`.

Tested on 2026-12-22 with Claude Code 2.1.354, in an empty project, reading the list of skills that a session reports at its start:

| Layout | Skills found |
|---|---|
| As installed today | none |
| The same files one level higher | `emc`, `lcsc`, `pcb-automated-tests`, `pcbcraft`, `pcbcraft-scripting` |

Cursor's documentation says that it searches folders recursively, so its layout stays. That was not tested.

The fix: for the target `claude`, write each skill to `.claude/skills/<skill>/`, and remove the nested copies of an older install. Only folders with the names of bundled skills are touched. A folder `.claude/skills/emc` that pcbcraft did not write must not be overwritten silently: the command refuses and names it, and `--force` replaces its files. Comparing with the bundled text is not enough to recognise an own folder, because every update changes the text. The install therefore leaves a list of its folders in `.claude/skills/pcbcraft/.installed-skills`.

The subfolder is called `knowledge` and not, for example, `emc`, because the nested install used the names of the skills as folders inside `pcbcraft/`.

## The files

Each file answers one kind of task. "Sources" says how much of it the reviewed material covers.

| File | Read it when | Contents | Sources |
|---|---|---|---|
| `design-flow.md` | Starting a board, or reviewing a whole one | Questions to ask first (voltages, currents, cables, case, market, fabricator), number of layers, order of work, review list, which file comes next | Good |
| `stackup-impedance.md` | Choosing layers, any 50, 90, or 100 Ω line | 2, 4, and 6 layers, which side the fast nets go on, geometry tables, when a track is a line, terminations | Partial |
| `routing.md` | Routing anything | Order, return path, plane gaps, vias, necking, stubs, pairs, length matching, crosstalk, thermal reliefs | Good |
| `grounding-noise.md` | Noise, ADC, audio, sensors, decoupling | How noise couples, one plane, decoupling and bulk, ADC and codec grounding, op-amp inputs, guard rings, Kelvin sensing, ferrites | Good |
| `components.md` | Choosing a part | Ceramic capacitors under DC bias, derating, inductor saturation, TVS, ferrites, FETs, connectors, crystals, stock and second source | Weak |
| `power-converters.md` | Buck, boost, buck-boost, LDO | Choosing L and C, the hot loop of each topology, placement with distances, feedback, snubber, two-layer variant, which datasheet page to open | Layout good, equations none |
| `power-input.md` | Anything between the supply connector and the first converter | Fuse, reverse polarity, TVS, inrush and hot plug, input filter and its stability, sequencing, supply from two sources | Filter only |
| `battery-charging.md` | Li-ion | Charge profile, linear and switching chargers, sense resistor, NTC, power path, cell protection, USB current limits, layout | One charger family |
| `thermal-current.md` | More than 1 A, motors, LEDs, hot parts | Width and via tables, voltage drop, copper area, thermal vias, H-bridges, inductive loads | Partial |
| `usb.md` | USB in any form | USB 2.0 schematic and layout, what is different at 12 Mbps, USB-C with CC resistors, VBUS, ESD, shield, native USB of a microcontroller | USB 2.0 good, USB-C none |
| `interfaces.md` | Crystal, reset, I2C, SPI, SD, UART, CAN, RS-485, Ethernet | For each: schematic, layout, protection, usual mistakes | Ethernet good, others weak |
| `rf-antenna.md` | Wi-Fi or BLE module, chip antenna, 50 Ω feed | Module placement and keep-out, coplanar line, via fence, matching network, tuning with a VNA, noise that deafens the receiver, coexistence | RF good, keep-out none |
| `wifi.md` | A device in a Wi-Fi network | What Wi-Fi 6 changes for a device, 20 MHz stations, TWT, clock and power needs, sensitivity by rate, channels and bands, roaming with 802.11r/k/v/w on the device and in the network | Good, device side weak |
| `emc-design.md` | Making a board pass, before layout and after a failure | Common mode, cables, filters at the connector, ESD, EFT, surge, RF immunity, chassis and plastic cases, clocks | Good |
| `testing.md` | The board has arrived, or a measurement went wrong | First power-up, ripple and ringing, near-field probes, cable current, home scan, emission limits, immunity levels, order of fault finding | Radiated good |
| `compliance-eu.md` | A product for sale in the EU | Which directive applies, RED, EMC, EN 18031, Cyber Resilience Act, what a certified module covers, RoHS, REACH, WEEE, technical file, declaration, marking | Checked on the web |
| `dcc-electrical.md` | A decoder, a booster, or a command station | Signal timing and voltage, decoder input and supply, buffer capacitors, motor and function outputs, RailCom, acknowledgement | Signal good, circuit weak |
| `dcc-interfaces.md` | A decoder or vehicle board with a connector | PluX22, 21MTC, Next18, E24, SUSI: pins, sizes, currents, logic levels, rules for vehicle boards | Good |
| `manufacturing.md` | Before ordering, and when choosing a footprint | What costs money, footprints, tombstoning, mask and paste, panels, fiducials, test points, silkscreen, assembly on one or two sides, files for JLCPCB and PCBWay | Partial |

Schematic drawing is not here. It belongs to the skill planned in [plan 008](008-kicad-api.md#skills).

### Beyond the request

The request asked for other important topics. Added for these reasons:

- `design-flow.md`: without it an agent starts routing before it knows the current or the market.
- `components.md`: a 10 µF capacitor that has 3 µF left at its working voltage breaks a converter with a perfect layout.
- `thermal-current.md` and `power-input.md`: most field failures of small boards happen there, and motor outputs need both.
- `testing.md`: conformity is found out on the bench, before the laboratory.
- `interfaces.md`: crystals and RS-485 cause as much trouble as USB.

## The shape of a file

1. **Read this when**, one line, and which neighbouring file covers the rest.
2. **Ask or look up first:** the inputs without which the rules give nothing, for example the ripple current or the length of the cable.
3. **Rules**, in the order of work: schematic, placement, routing. Each has a number, a unit, and the reason in half a sentence, because an agent follows a rule better when it knows why, and can judge an exception.
4. **Tables** for values that are looked up.
5. **Check it with pcbcraft:** the command or test for each rule that can be measured, and a plain statement of what is not measured.
6. **Usual mistakes.**

Every rule has one of three strengths:

| Strength | Meaning |
|---|---|
| Must | Physics, law, or a standard. Breaking it breaks the board or the claim |
| Default | Good practice. Leave it when there is a reason, and say the reason |
| Start value | A number to begin with. The datasheet of the part wins |

Order of authority, stated once in `design-flow.md`: datasheet of the part, limits of the fabricator, this skill.

Further rules for writing:

- Metric units. At most 2,500 words a file, so that three files still leave room for the board.
- No links out of the skill, no titles, authors, application notes, or paths. A **standard is named with its edition only where the user has to meet it**: EN 55032, S-9.1, NEM 660. The required values are written out, so nobody has to look elsewhere to do the work.
- Own words and own tables. No copied passages or figures: most of the sources are protected, and pcbcraft is GPL.
- Law and standards carry the date of the last check, and the sentence that they must be checked again before a declaration is signed.
- A threshold of `EMCValidator` stays in the `emc` skill. The knowledge file gives the design goal and names the subtest. One fact has one place.

### Example

From `power-converters.md`:

> **Must: close the hot loop on one layer.** In a buck it is input capacitor, high-side switch, low-side switch, and back. Its current is switched on and off within nanoseconds, and every millimetre of track adds about 1 nH: 5 A in 5 ns over 20 nH is 20 V of overshoot. In a boost the loop is switch, diode, and **output** capacitor. A capacitor under the chip is fine when that makes the loop shorter.
> *Start value:* track from the capacitor to the VIN pin and from its ground back to the chip, together under 6 mm.
> *Check:* `geometry_get_distance_between` for the capacitor and the chip. No test measures the loop.

## Changes to the existing skills

| File | Change |
|---|---|
| `pcbcraft/SKILL.md` | A section "Design knowledge" near the top: the table task to file, and the sentence "Read the file before you propose a schematic, a placement, or a route." The description also names design tasks: routing, power supply, charger, noise, USB, antenna, Wi-Fi, DCC, EMC, RED, RoHS. Together under 1,024 characters |
| `emc/SKILL.md` | Points to `emc-design.md`, `testing.md`, and `compliance-eu.md` for the reasons and the fixes. Stays the manual of the check |
| `pcbcraft-scripting/SKILL.md` | The recipe for a route points to `routing.md` |
| `lcsc/SKILL.md` | Points to `components.md` before a substitute is accepted |

The branch `kicad-api` also adds a section to `pcbcraft/SKILL.md`. The two do not overlap. The one that is merged later resolves the text.

## One position per question

The sources disagree on these. The skill gives one answer and says when it does not hold.

| Question | Position in the skill |
|---|---|
| Split analog and digital ground? | No. One solid plane, order by placement. Exception: a converter or charger whose datasheet joins AGND and PGND at its pad |
| Capacitors of 100 nF, 10 nF, and 1 nF side by side? | No, they resonate against each other. The largest value in the smallest package that can be assembled, one at each supply pin, plus bulk |
| Pull the power plane in by 20 times the spacing (20-H)? | Left out. Later work found little effect. Stitch the ground along the edge |
| Guard traces? | A driven guard ring around nodes above about 1 MΩ. A grounded guard track only between a fast and an I/O track, with vias. None at the inputs of fast amplifiers |
| Copper under the inductor? | None on the top layer under an unshielded one. The ground on layer 2 stays whole |
| Ground under a filter? | Yes under a π filter. No copper on any layer under a common-mode choke |
| Stitching capacitor over a plane gap? | Only when no way around exists. One works to about 100 MHz |
| When is a track a transmission line? | Above about 50 mm for each nanosecond of rise time. For RF, above 1/20 of the wavelength in the board |
| Length matching of USB 2.0? | Not at 12 Mbps. At 480 Mbps short and symmetric comes first. The limit is 25 ps. A serpentine for the last tenth of a millimetre does harm |
| Current of a via? | 1 A for a 0.25 mm drill as a start value. The sources range from 0.2 to 3 A |
| Thermal relief? | Yes on hand-soldered and small two-pin parts. Solid on power pads with vias and on RF ground |
| 45° bends? | Yes, as good order in the layout. Not as an EMC rule: the effect of a right angle starts far above the frequencies of these boards |

Mistakes found in the sources, which must not get into the skill:

- A formula for the field of a cable with the wrong sign in the exponent. The right one: E in V/m at 10 m = 1.26 × 10⁻⁷ × MHz × m × µA. With 5 µA on 1 m at 100 MHz that is 36 dBµV/m, and the limit is 30.
- A 10 mm track given as 1 nH. It is 4 to 10 nH.
- HDMI at 90 Ω and Ethernet at 95 Ω. Both are 100 Ω.
- ESD levels of 8 and 15 kV as the requirement for CE. The usual standards ask for 4 kV contact and 8 kV air.
- SUSI at 5 V only. The present text allows 3.3 V, with rules for mixing.
- The draft of 802.11ax lost its digits in the conversion. The numbers were recovered from the PDF. They come from a draft, so limits are compared with the published standard.

## Gaps

What the sources do not give is written from primary documents: datasheets, the manufacturer's hardware guidelines, the published standard, EU law. A number that cannot be confirmed is left out, and the file says what to look up.

| Topic | Filled from |
|---|---|
| Inductor, capacitor, and FET selection, loop stability | The standard equations, each tried on a published reference design |
| Capacitance under DC bias | Manufacturers' curves for the common sizes, as a table with the date |
| Li-ion charging, NTC, cell protection, power path | Datasheets of a linear, a switching, and a power-path charger |
| USB-C: CC resistors, capacitance on VBUS, inrush, two supplies at once | The USB specifications |
| Antenna keep-out, supply peaks, crystal, strapping pins | The module maker's hardware guidelines, ESP32 family first |
| 50, 90, and 100 Ω on real 4 and 6 layer stackups | Published stackups of JLCPCB and PCBWay, calculated and compared with their calculators |
| Roaming on the side of a microcontroller | Documentation of its Wi-Fi library |
| CAN, RS-485, I2C, SD, crystals | Datasheets and the bus specifications |
| Conducted emissions, EFT, surge, and what helps against them | Free ETSI standards for the levels. Measures from makers of protection parts |
| RailCom, service mode, configuration variables, fail-safe, booster | The NMRA and RailCommunity texts. Two downloads failed and need a browser |
| Decoder circuit: rectifier, buffer, input, motor | Own design rules calculated from the limits: a decoder must survive 27 V on the track |

## Law and standards change

Checked on 2026-12-22. These points are missing in the sources and matter most:

- **Cybersecurity is part of RED since 2025-08-01** for every radio device that reaches the internet, directly or through another device. EN 18031-1 gives no presumption of conformity when the user can skip the password. The firmware has to force one, otherwise a notified body is needed.
- **Cyber Resilience Act:** reporting duties since 2026-09-11, everything else from 2027-12-11.
- **A certified module covers its radio, under the same antenna conditions.** It does not cover the EMC, safety, RF exposure, and cybersecurity of the product, or the declaration.
- **RoHS exemptions for lead** in copper alloys, high-melting solder, and ceramic parts end on 2027-06-30 or 2027-12-31, unless they are renewed.
- **NEM 658 and 660 have new editions of 2025** with changed pin functions and rules for vehicle boards. Next18 and E24 have standards of their own.

`compliance-eu.md` and both DCC files start with the date of the last check. Every release of pcbcraft that is more than six months after that date checks them again.

## Tests

In `crates/cli/src/commands/skills.rs`, without network and KiCad:

- Every file in `knowledge/` is in the table of `SKILL.md`, and every file in the table exists.
- No knowledge file contains `http`, `.pdf`, `ISBN`, `app note`, `application note`, `AN-` with digits, `context/`, or `knowledge-sources`.
- Every link between skills leads to a file, in the nested and in the flat layout.
- No file has more than 2,500 words, and every description stays under 1,024 characters.
- Every command and test type named after "Check" exists in the registry. A renamed command then breaks the test, not the agent.
- Installing for `claude` gives the flat layout, removes a nested one, and leaves other skills alone.

Then with a fresh agent that has only the installed skill, once with and once without the new files:

| Task | Passes when the answer |
|---|---|
| 12 V to 3.3 V, 2 A, choose the parts and place them | Has the hot loop, the DC bias of the capacitors, and distances |
| Review the layout of a boost converter | Looks at the output capacitor, not the input |
| USB-C for power and 12 Mbps on two layers | Has two separate 5.1 kΩ resistors and does not ask for length matching |
| Place an ESP32-C6 module | Asks for the case and keeps the antenna area free on all layers |
| Li-ion charger with the load running | Chooses a power path and places the NTC at the cell |
| Input stage of an H0 decoder | Chooses parts for more than 27 V and buffers the RailCom cutout |
| Vehicle board for 21MTC | Gets the pins right and adds pull-downs at the load switches |
| The board fails at 125 MHz with a cable attached | Measures the cable current first |
| Sell a Wi-Fi sensor in the EU | Names EN 18031 and the limits of the module's certificate |
| Move this resistor by 1 mm | Reads no knowledge file |

The last one matters as much as the others: the knowledge must not slow down small work.

## Order of work

| Phase | Result | Size |
|---|---|---|
| 0. Installer | Flat layout for Claude Code, tests, `docs/user-guide/ai.md`, `docs/MCP.md` | Small |
| 1. Frame and three files | Table and description in `SKILL.md`, the tests above, `design-flow.md`, `routing.md`, `power-converters.md`. **You read these three and correct the style before the rest is written** | Medium |
| 2. Board | `stackup-impedance`, `grounding-noise`, `components`, `thermal-current`, `power-input`, `battery-charging`, `manufacturing` | Large |
| 3. Signals and radio | `usb`, `interfaces`, `rf-antenna`, `wifi` | Large |
| 4. Conformity | `emc-design`, `testing`, `compliance-eu` | Medium |
| 5. DCC | `dcc-electrical`, `dcc-interfaces`. Pin tables compared with the drawings, pin by pin | Medium |
| 6. Trial | The ten tasks above, corrections, links from the other skills | Medium |

Phases 2 to 5 do not depend on each other. If DCC is needed first, phase 5 can follow phase 1.

Every phase updates `ARCHITECTURE.md` ("Skills and docs") and `docs/user-guide/ai.md`, whose list of skills is already missing `pcbcraft-scripting`.

For every number the origin and the way it was checked are recorded in the working notes, outside the repository. A second reader, who did not write the file, compares the numbers with the origin.

## For a separate plan: checks

The review compared the sources with the checks. Nothing changes here. Until then the knowledge files give the stricter value as the goal and the check as the limit.

| Finding | Today |
|---|---|
| A track that crosses a gap in its reference plane. The strongest layout effect in the sources: more than 20 dB | Not checked. Measured by a script since the second round, see below |
| Filter at the connector: 10 mm, better less | `io-filtering` allows 25 mm |
| Ground change through a via between a ground and a supply plane needs capacitors | `return-path` accepts a ground via |
| Stitching at 2.45 GHz: about 3 mm along the RF line | `via-stitching` counts with 500 MHz for the whole board |
| An antenna keep-out at the edge | `board-edge` probably warns about the missing ground |
| Distances in a converter: 6 mm input loop, 4 mm switch node, 4 mm feedback, 10 mm sense line to the inductor | Not checked |
| Length and stubs of the USB pair, vias for each ampere, copper under an unshielded inductor | Not checked |

## Decisions

1. **Flat layout for Claude Code:** yes.
2. **Three files first, then comments:** no, everything at once.
3. **USB connector shield:** the boards at hand have plastic cases, but others use pcbcraft too. The files cover both: plastic, straight to the ground plane at the connector; metal, to the case at the connector.

## Results

**Installer.** `pcbcraft skills install claude` in an empty project, then a session of Claude Code 2.1.354: all five skills are found.

**Trial.** The ten tasks, each with a fresh session of a smaller model, once with the knowledge files and once without:

- In the first round eight of ten used the right file or rightly none; "fails at 125 MHz" and "sell in the EU" were answered without opening any file. The description now names both cases, and the `emc` skill points to `emc-design.md` at its top. Repeated, both read the right file.
- Each design task read one or two knowledge files. "Move this resistor" read none.
- Without the files the answers were already good on buck, boost, and conformity. The files made the difference where memory is weak: the mirrored variant and the logic outputs of 21MTC, limits and buffer of the decoder input, distances that can be measured, and stating what was not checked. A single run for each task shows the direction, not a measured gain.

**Second readers.** Three independent readers compared all numbers with the originals. All pins of the four DCC connectors are right. About forty corrections were made, among them: a 28 V clamp needs a converter for more than 45 V, terminals of the MOSFET that shares the load with a cell, the acknowledgement load of a function decoder, vias whose clearances touch, 500 m of CAN at 100 instead of 125 kbps, and restrictions of 5 GHz devices on the packaging.

**Weak spots**, marked in the files as start values:

- Capacitance under DC bias and thermal resistance by package are typical ranges, not data of named parts.
- The impedance tables come from an own field calculation. It agrees with the closed formula within 1.5 %, but was not compared with the calculators of the fabricators.
- Cursor's search in subfolders was not tested.
- One EMC source could not be opened and was not used.

## Second round

The files were to say more: more detail, more tips. Before this round they had 29,000 words, now they have about 40,000. The limit of 2,500 words for a file stays, because an agent reads one or two whole files for a task.

**What was added.** Worked examples with every step (buck, boost, LDO, MOSFET, input filter, inrush, charger, crystal, link budget, exposure), tables to look up (capacitance left under DC bias, thermal resistance by copper area, more stackups, net classes to start with, wiring for each connector), symptom tables that lead from what one sees to the cause, the order of repairs in the lab, and what to do about each DFM finding.

**Scripts.** What the knowledge asks for and no check measures is now measured by scripts in `dist/.skills/pcbcraft/scripts/`. They are installed with the skill and run with `script_run`:

| Script | Measures |
|---|---|
| `plane-gaps` | Tracks over a gap in their reference plane, and the way the return current has to take |
| `cap-loops` | Way from the supply pins of a chip to each capacitor and back, vias at the capacitors and in the exposed pad |
| `rf-line` | Ground beside an RF line, and the spacing of the vias along it |
| `decoder-pins` | Pins of a decoder connector with function and net, direction of the numbers |

They are scripts and not validators, because their limits depend on the signal and the converter, and a finding needs a reader. `crates/cli/tests/skill_scripts.rs` runs all four on a board made for them.

**Corrected from the first round.** The table of capacitance under DC bias was too optimistic. It now comes from the curves of 27 parts of one manufacturer and is sorted by volume, which decides more than the rated voltage. The advice for decoder buffers relied on the old table.

**Trial.** Four tasks with a fresh session of a smaller model, on copies of real boards: gaps in the planes, input capacitors of a converter, pins of a PluX22 connector, and capacitance at 12 V. The first three found and ran the right script without being told that there is one, the fourth used the table.

**Still open.**

- Not measured by anything: length and stubs of the USB pair, vias for each ampere, copper under an unshielded inductor, creepage around a slot.
- The impedance tables are still not compared with the calculator of a fabricator.
- The way that `plane-gaps` finds is a way in the plane. It does not know that a capacitor or a via next to the gap may close the loop.
