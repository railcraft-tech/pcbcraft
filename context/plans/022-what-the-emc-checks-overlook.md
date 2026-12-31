# What the EMC checks overlook

Started on 2026-12-31, after [plan 021](021-a-review-for-ce.md), and all seven stages are installed since the same day. It repairs what the [final review of the EMC and RED code](../reviews/2026-12-31-010-emc-red-final/README.md) found. That review (in Polish) says for each point what is wrong, how it was shown, and by which source. This plan says what is built, what is not, and where things stand. The numbers Z01 to Z68, N01, and N02 are those of the review. They stay out of the code.

The most common mistake is not a wrong formula. It is a green line for something that was never looked at: a clock called `SPICLK`, a switch node called `3V3_SW`, a clock on two layers above a cut ground. So the first stage makes each check say what it looked at, and teaches it the names. The rest follows the order of the review.

## Before the start

- `make test` on `578ff04`: 2147 passed, none failed.
- 19 boards of the KiCad demos are the measure for false findings and for what is missed. The program of `578ff04` is kept beside the new one, and each stage compares the two.

| Board | Check | Before |
|---|---|---|
| `jetson-agx-thor-baseboard` | `decoupling` | 69 findings, 60 of them about nets that are no supply, such as `I2C0_SDA_1V8` |
| `jetson-agx-thor-baseboard` | `switching-copper` | none of 14 switch nodes recognized |
| all 19 | clocks | at least 60 of 187 nets with a clock in their name not recognized |
| `jetson-agx-thor-baseboard`, `cm5_minima` | `diff-pair-skew` | 4 pairs failed. By the way between the pads only one does |

## Stages

Each stage can be used by itself. It ends with its tests, the user guide, the skills, `ARCHITECTURE.md` where the structure changes, `CHANGELOG.md`, and an installed version.

| Stage | What | Points | Done when | State |
|---|---|---|---|---|
| 1. Names, and what was looked at | A line says how many clocks, pairs, switch nodes, clamps, and so on it looked at, and which. A word such as `SDA` or `BOOT` beats a voltage in a name. A switch node is known by the pin of its converter. More names of clocks and pairs | Z26, Z27, Z28, Z61, Z19, Z43 | No `decoupling` finding on a signal of the Jetson board, and all of its switch nodes known. No rail of the demos is lost | 2026-12-31, installed |
| 2. The way back | The plane at the place of the via counts, with its net, and the nearer of two. Between ground and a supply a capacitor is asked for, no via. A gap below a clock counts on two layers too, inside the board, and for fast pairs | Z20, Z21, Z23, Z24, Z25, Z40, Z41, Z65, N02 | The probes of the review for these points give the right answer. The router still finds the ways of its tests | 2026-12-31, installed |
| 3. Parts and ports | A part that is not fitted and a bead of 0 Ω are no filter, decided once in the model. A decoupling capacitor has at least 10 nF. A bead alone and a capacitor behind the resistor warn at a port | Z10 to Z18, Z30, Z48, Z59, N01 | Each case of the review has a test | 2026-12-31, installed |
| 4. Pairs and crosstalk | Skew by the way between the pads, with vias. The shared length of two nets is added up, on every layer, and the line says how much crosstalk that is | Z07, Z08, Z09, Z32, Z33, Z34 | The seven USB pairs of the demos agree with the way measured by hand | 2026-12-31, installed |
| 5. Simulations and spectra | Harmonics with the tolerance of the converter. A whole burst before a pass, and its energy | Z01 to Z06, Z44, Z46, Z47, Z66 | 2.2 µF behind a diode fails at 100 kHz without a setting | 2026-12-31, installed |
| 6. Smaller rules of the layout | Pieces of ground, copper counted twice, the grid of `via-stitching`, planes that do not overlap, the edge | Z22, Z29, Z31, Z35, Z37, Z38, Z39, Z42, Z64 | Each case of the review has a test | 2026-12-31, installed |
| 7. Radio, and sentences | Several transmitters and chains. What the guides say wrongly or leave out | Z36, Z45, Z49, Z50 to Z54, Z56 to Z58, Z62, Z63, Z67, Z68 | The two rules for several chains and transmitters have tests, and no sentence of the review is left as it was | 2026-12-31, installed |

## Not built

| Point | Why |
|---|---|
| Z55 | Refuted by the review: EN 300 328 allows the highest point of the trace |
| Z60 emission of a cable from its current | From a board alone it cannot be told. The guide has the calculation |

## Decisions on the way

### Names

- **The place of a word counts, not only the word.** The review said that a word such as `CLK` beats a voltage. The names of the demos say otherwise: `SPI_CLK_3V3` is a signal with a level of 3.3 V, and `P3V3_CLK` is the supply of a clock chip. So a word for a line beats a voltage only when it stands before it. A word that is never a supply, such as `SDA`, `BOOT`, or `ISET`, beats it anywhere.
- **`VCC`, `VDD`, and a leading `+` stay a supply**, whatever stands beside them: `VDD_CLK`, `VCC_INT`, `+3V3_SW`.
- **`3V3_SW` is not decided by its name.** It is a switch node in one design and a supply behind a switch in the next. The pin of the converter and the inductor at it decide.
- **A check that found nothing to look at still passes**, and says so in its line. A board without a clock has no fault. Only `port-protection` without `product.ports` is `skipped`, because there somebody has to say something first.

### The way back

- **A capacitor is only named by the test.** The router and `d.stitch` go on laying vias of ground, because a capacitor takes a part from the schematic. The rule itself, which plane is beside which layer at a place, is the same for all three.
- **A capacitor may be 5 mm away**, a via 1 mm. The review names no number with a source, and a capacitor needs more room. So `capacitorMm` is a setting, and the guide calls it a rule of thumb.
- **Every gap of the plane counts**, so `outerFraction` is 0 now. With 0.5 a clock with 40 % of its way outside, all of it above a slot, was in order.
- **A hole is no gap, a slot is one, by the way around and not by the length.** The first version named five PCIe pairs of the Jetson board for 0.4 to 0.5 mm at the clearance of a via. A larger limit would have hidden a slot of 0.5 mm. Now a short piece without a plane does not count when the plane goes on within 1 mm beside the line, from before the piece to after it. A slot cuts that way too.
- **The height of a line is that to the next plane.** Z65 asked only for the stackup check, but `crosstalk` and `board-edge` used the height to the next copper layer, whatever was on it.

### Parts and ports

- **A connector counts even when it is marked as not fitted.** It is often soldered by hand and marked so for the assembler. Everything else that is not fitted is gone from the model, so no check can forget to ask.
- **Order beats value at a port.** 100 nF count before a resistor and not behind it, because behind it they stand beside the chip at 12 V. 1 µF counts anywhere: there the pulse makes 1.2 V.
- **A choke is followed to all of its other lines**, because its numbering says nothing about which coil is which. The other line of a pair comes along, and what is on it holds the same pulse.
- **No key `outdoors` in `product.ports`** (Z48). The program judges nothing by it, so it would be a key for one sentence. The note says it at every port with a supply or a long cable.
- **The value on the board decides what a part is, and the schematic when the board has none.**

### Pairs and crosstalk

- **A pair is judged between the two parts that are farthest apart**, and every other part on the way is a branch. A clamp beside the socket is no end, except when nothing else is there.
- **Two resistors or capacitors side by side are an end.** A PCIe pair changes its nets there, and so does USB behind its series resistors.
- **Both rows of a USB-C socket are judged**, not only the better one, because a cable can be plugged in both ways. This is the reason for most of the new warnings: the rows are joined by 2 to 6 mm of track, and usually only one of them was matched.
- **The estimate of the crosstalk is a formula, not Elmer.** It costs nothing, and against the method of moments it is at most a fifth too low. For the order of the lines that is enough.
- **1 % is the least that is named.** With all layers and the lengths added up, the Jetson board had 214 lines instead of 41, and 128 of them were below 1 %. They are counted in a note now. A clock beside a line that is measured is always named.
- **The limit for two layers stays** (Z09). The sources do not agree, and a limit of three heights is 4.8 mm there, which nobody can keep. The note says what is left at the limit instead.
- **Two tracks that touch at their sides have a gap between their middles.** Without it the way through a tight meander was 5 ps too short.

### Simulations and spectra

- **The whole burst is always calculated**, when nobody asks for fewer pulses. The plan was to calculate 3 pulses, and all 75 only when something still moves, and to multiply the energy by 25. The measurement was against it: a clamp behind a diode took 15 nJ from 3 pulses and 1.46 mJ from 75, a hundred thousand times as much, because it begins to conduct only on the way. And 75 pulses with both signs take 1.2 s.
- **The tolerance stands behind the frequency**, `500kHz ±20%`, and is no key of its own. It is a fact about the part, so it belongs to `product.frequencies`, and there one line per part is enough. The same text works in `harmonics_of`.
- **Without a tolerance nothing fails**, but a note says that only exact multiples were looked at. A default of 20 % would be wrong for each clock from a crystal.
- **From the second harmonic on 20 % cover everything.** That is no fault of the calculation. Whoever does not know the frequency any better knows no more.
- **A narrow resonance is found by looking twice**, not by more points for all. This also helps where no harmonics are asked for.
- **Near an end of a limit another bandwidth decides less** (Z04). The review asked to leave such points open. They are open only when the side of a filter can make the difference, 7.4 dB for 100 kHz instead of 120 kHz.

### Smaller rules of the layout

- **Pieces of ground are a note, not a finding.** `maxIslands` still decides what fails. The note tells a piece that nothing joins, which is a small antenna, from one that only tracks or pads join.
- **`via-stitching` calculates the farthest place** and no longer samples it. Finer steps would only have made the mistake smaller, and a board that is turned around still had another answer.
- **A band of `product.radio` above `frequencyMHz` is a note.** λ/20 at 2.4 GHz is 3 mm. That matters around the module and its antenna. On the whole board it would be hundreds of vias for nothing.
- **2.3 mm from the edge for clocks and fast pairs, as a warning** (Z42). Three times the height stays the limit that fails. The first version mostly named lines that come out of a connector at the edge, where nobody can do anything about it. So the first 3.3 mm from such a pad do not count.
- **A stretch of a pair counts from the length on from which a whole pair does**: 15 mm for USB, 3 mm for the faster ones, 25 mm for Ethernet and for a pair whose name says nothing. What is too high and what is too low are not added up.
- **The cavity is what two planes have in common.** That a line is "rough" below 80 % of a rectangle, that holes up to 5 mm count as copper, and that less than a tenth of the board is no cavity are numbers of our own, without a source. They only change a line that passes in any case.
- **A finding about the way to ground says what is enough.** On two layers one via is 1.5 mm long by itself, so "shorten the way" was no advice.

### Radio

- **`chains` counts only what is known.** The power of the outputs adds up in any case, so the program does it. Beamforming adds up only in one direction and only when the module does it, so it belongs into `gain`, and a note says how much it can be. EN 300 328 V2.2.2 counts the same way (5.4.2.2.1.2).
- **The entries of one part are ways to choose from**: bands, modes, and antennas. Only the strongest one of each part goes into the sum. A module that does send in two of them at once is left to the reader, and a note says so.
- **A sum above 100 % warns and does not fail**, because nobody has said that the parts send at the same time.
- **The estimate begins at half a wavelength** and not at a sixth. The exact field of a very short antenna is up to 2.8 times as strong as the estimate at a sixth, and below it from half a wavelength on. The price is that 433 MHz at the usual 20 cm has no result any more. That is a warning with the standard to use, and no failure.
- **An area that only touches that of the antenna is not part of it.** Three modules of the KiCad library have one for the body of the module right beside that of the antenna.

## Measured

The demos, before and after. Numbers are findings. The scripts are [beside the review](../reviews/2026-12-31-010-emc-red-final/po-naprawie/README.md).

| Stage | Board | Check | Before | After | Why |
|---|---|---|---|---|---|
| 1 | `jetson-agx-thor-baseboard` | `decoupling` | 69 | 13 | 53 nets with a voltage in their name are lines, all of them looked at one by one |
| 1 | `jetson-agx-thor-baseboard` | `switching-copper` | 0 | 3 | 8 switch nodes known, all called `*_SW`. The other 6 of the 14 are `*_PHASE` and go to a capacitor for the driver, not to an inductor |
| 2 | `cm5_minima` | `return-path` | 31 | 54 | 40 of 103 vias go from ground to `+5V`, and the capacitors are 5 to 19 mm away |
| 2 | `kit-dev-coldfire` | `return-path` | 110 | 75 | A capacitor beside the via now counts, a via of ground between two nets does not |
| 2 | `video` | `return-path` | 590 | 480 | The same |
| 2 | `One-Air-Max` | `clock-routing` | 1 | 2 | Two USB pairs run 3 and 11 mm without ground below; one line of a crystal had only the clearance of a pad |
| 2 | `One-Air-Max` | `board-edge`, `crosstalk` | 0, 8 | 8, 15 | Four layers without a plane right below: the height is 0.94 mm, not 0.2 mm |
| 2 | `interf_u`, `pic_programmer`, `sonde` | `clock-routing` | 0, 1, 0 | 1, 2, 2 | Clocks of two-layer boards above cut ground |
| 3 | `One-Air-Max` | `decoupling` | 7 | 11 | Four chips with 22 µF at the pin, and the next small capacitor 11 to 24 mm away |
| 4 | `jetson-agx-thor-baseboard` | `crosstalk` | 41 | 84 | Inner layers. Another 130 below 1 % are counted |
| 4 | `vme-wren` | `crosstalk` | 180 | 405 | The same |
| 4 | `video`, `kit-dev-coldfire` | `crosstalk` | 816, 155 | 651, 197 | Short pieces count together, and less than 1 % does not |
| 4 | `jetson-agx-thor-baseboard`, `cm5_minima` | `diff-pair-skew`, USB | 4 failed | 2 failed, 5 warn | See below |
| 5 | 24 V, a diode, 2.2 µF, 5 mA | burst of 500 V at 100 kHz, limit 36 V | passed, 26.7 V | failed, 45.6 V | All 75 pulses |
| 5 | The same at 5 kHz | the same | passed | passed, 31 V | The load takes the charge away between the pulses |
| 5 | Filter of 2.2 µH and 100 nF | its resonance | 339 kHz | 340 kHz | Close points around the top |
| 6 | `cm5_minima` | `board-edge` | 0 | 5 | The clock of PCIe 1.28 mm, a USB pair 0.76 mm, one line of Ethernet 2.15 mm from the edge |
| 6 | `video` | `board-edge` | 20 | 22 | Two clocks along the upper edge |
| 6 | `One-Air-Max`, `vme-wren` | `switching-copper` | 28.0, 26.7, 32.1 mm² | 28.6, 27.7, 31.9 mm² | Round ends of tracks count, copper on copper once |
| 6 | `multichannel_mixer`, `StickHub` | `via-stitching` | 42.8, 12.3 mm | 44.7, 14.2 mm | The farthest corner. `StickHub` still passes, the limit is 14.3 mm |
| 6 | `StickHub`, `One-Air-Max` | `esd-path` | 5, 2 | 5, 2 | The same, and now they say that one more via is enough |
| 7 | Two chains of 17 dBm, 2 dBi, limit 20 dBm | `radiated-power` | passed, 19 dBm | failed, 22 dBm | 3 dB for the second chain |
| 7 | Two parts, each 36 dBm at 20 cm, limit 10 W/m² | `exposure-distance` | passed | warns, 158 % | Each alone takes 79 % |

The seven USB pairs, in picoseconds. The second way is a script that shares no code with the program.

| Pair | From, to | Program | By hand | Judged |
|---|---|---|---|---|
| `USB_C.D` | `J101` (A6, A7), module | 29.6 | 31.5 | fails |
| `USB2P.D` | module, `USB701` (A6, A7) | 15.9 | 15.9 | warns |
| `USBC0_D` | `J7` (A6, A7), `R147` and `R148` | 46.6 | 44.4 | fails |
| `USB0.D` | `J1`, `J3` (A6, A7) | 19.9 | 19.7 | warns |
| `USB1.D` | `J1`, `J9` (B6, B7) | 17.5 | 18.4 | warns |
| `USBC3_D` | `J6` (B6, B7), `U21` | 22.0 | 22.0 | warns |
| `USBC4_D` | `J5` (B6, B7), `U21` | 23.5 | 24.6 | warns |

They agree within 2.2 ps, which is 0.4 mm of track: the two count the copper inside a pad differently.

Small boards made for one point each, with the program before and after stage 5:

| Board | Before | After |
|---|---|---|
| A clock goes from ground to `+3V3`, nothing beside the via | asks for a via of ground | asks for a capacitor |
| The same with a via of ground beside it | passes | fails: it joins the wrong planes |
| The same with a capacitor, 1.9 mm to its via | fails | passes |
| Two pours of 13 % each, of two nets, on one layer | the layer counts as a plane | it does not, and the via is found |
| A clamp whose via lies in the middle of its pad | passes | warns, as with the via 0.1 mm beside it |
| `FB1` of 0 Ω at a connector | counts as a filter | does not |
| No `product.ports` | `port-protection` passes | is skipped |

No demo says what its ports are, so `port-protection` has nothing to show there.

The distances of stage 6 agree with a script that reads the KiCad files by itself. No demo has a pair with a long wrong stretch, so that part of `pair-impedance` has only its unit tests.

Time for all checks but `converter-loop` and `pair-impedance`, on all 19 boards: unchanged up to stage 5. Stage 6 makes the two largest boards about 5 % slower (13 to 13.5 s for `vme-wren`).

## The last check

On 2026-12-31, with all seven stages:

| What | Result |
|---|---|
| Unit tests | 2227 passed, 2147 before the start |
| Integration tests without another program | 46 passed |
| With ngspice, KiCad, GHDL, Elmer, openEMS | all passed |
| Clippy, `cargo fmt` | nothing to say |
| Not run | what needs KiCad with a window, and what asks suppliers or GitHub |

## Left open

- `board-edge` does not judge inner layers.
- `RadioIntegration` has no answer for 433 MHz at 20 cm, only the names of the standards to use.
- The pulse of 10/700 µs for telephone lines outdoors is not there. The guide says so.
