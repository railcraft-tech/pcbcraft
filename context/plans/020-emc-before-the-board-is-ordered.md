# EMC before the board is ordered

Started on 2026-12-30, after [plan 019](019-what-was-left-open.md). It builds what the [engineering review](../reviews/2026-12-30-006-emc/README.md) and [plan 018](018-emc-and-red.md) propose. Those two say why and what. This plan says what is built, what is not, and where things stand.

The order is the wish of the user: everything about EMC as soon as possible, with an installed version after each stage, and RED last.

## Checked before the start

| Claim of the review | Found |
|---|---|
| `tests init type` drops the comments in `pcbcraft.yaml` | Right, tried on a copy |
| A baseline from a run without ngspice makes the next run green, and nothing was simulated | Right: `✓ Simulation: hold`, exit code 0. It is the same for every error of a test, such as a part that does not exist |
| `return-path` is slow and has to run on several threads | Was right. Plan 019 made it look for places side by side: `video` takes 0.8 s, and the aim was 1.5 s |
| 33 proposals fit into four new test types, two extended ones, and an export | A good cut. Checks are grouped by what they take in and which program they need, not by standard |
| The numbers E01 to R16 do not belong into the code | Right. Names of checks say what they do |

## Stages

Each stage can be used by itself. It ends with its tests, the user guide, the skill `emc`, `ARCHITECTURE.md`, `CHANGELOG.md`, and an installed version.

| Stage | What | Done when | State |
|---|---|---|---|
| 1. Honest results | A missing program is an error of its own (`ports::ProgramMissing`). It never gets into a baseline and is never known. The end of a run says once which tests have no result and how to install the program. `<error>` in JUnit. Comments in `pcbcraft.yaml` stay | With `NGSPICE=/nope` a mixed run fails only the simulated tests and never turns green with a baseline | 2026-12-30, installed |
| 2. The product and its ports | `product.ports` and `product.frequencies` in `pcbcraft.yaml`, read by `EMCValidator`. The check `port-protection`: each pin that leaves the product has a clamp or a filter, or is named as bare | A project without `product` gives the same output but for a note. A bare pin beside a protected one is found | 2026-12-30, installed |
| 3. Filters and supplies | The test `FrequencyResponse`: an impedance or a transfer stays below a limit from one frequency to another. `Simulation` gets the longest time beyond a level, and energy. The scripts `emi-filter` and `pdn` | The experiments 1 and 4 of the review give the same numbers as tests. Without the damping branch the filter test fails near 340 kHz | 2026-12-30, installed |
| 4. Disturbances at a port | The test `PortImmunity` with `dip`, `esd`, `surge`, and `burst`, and a script for each. The inductance of the return comes from the layout, by `b.inductance` | The experiments 2, 3, 5, and 6 are repeated. Each generator is tested open and shorted before it meets a circuit | 2026-12-30, installed |
| 5. Measured traces | The test `SpectrumLimits`: a CSV file of an analyser or a simulation against a limit line with its source. `harmonic-limits` uses the same comparison | A peak trace that is above a limit for quasi-peak has no result, and neither has a band without points. A peak trace below that limit passes, for the reason [below](#measured-traces). `harmonic-limits` gives its old output | 2026-12-30, installed |
| 6. Evidence | `pcbcraft export evidence` for the results of a run, and the skill `pcbcraft-evidence` | Failed, passed, skipped, and missing results are all in the file. No missing value becomes a zero | 2026-12-30, installed |
| 7. RED | `product.radio` and the test `RadioIntegration`: the keep-out of the antenna on every layer, the radiated power by mode and antenna, and the distance for exposure. What only documents can show goes into the export | The table of plan 018 is repeated: 18 dBm passes, 21 dBm fails, an unknown gain warns and gives no number | 2026-12-30, installed |

Stage 5 comes before RED, because the power density, the bandwidth, and the unwanted emissions of a transmitter are traces against a limit too.

## Not built

| Proposal | Why |
|---|---|
| E07 conducted emissions, E09 conducted RF immunity | The linear part is `FrequencyResponse`. The rest needs an artificial network and a receiver that were compared with a real one. After stage 5 a measured trace can be compared with the simulation, and then it is worth it |
| The receiver of E08 with a quasi-peak detector | Nothing here to test it against. `SpectrumLimits` reads what a real receiver measured |
| E11 to E14 as tests | A run takes minutes to hours, and no scene was compared with a measurement yet. A test would give a number that nobody can judge |
| E15 magnetic field of the mains, E16 harmonics of the mains current, E17 flicker | They wait for the first product that needs them. A trace for E16 can be judged with `SpectrumLimits` |
| R08 to R10 and R12 to R16 as tests | They are logs, documents, and decisions of the manufacturer. A test could only ask whether a file exists |
| `scenarios`, `environment`, `enclosure`, and a list of standards in `product` | A key comes with the first code that reads it |

## Decisions on the way

### Honest results

- Every error of a test means "no result", not only a missing program: a part that does not exist or a supplier that does not answer says as little about the board. So `Finding::no_result` is set in one place of the scheduler, and by the three checks that turn an error into a finding themselves: `pair-impedance`, `PartAvailability`, and `CplRotation`.
- The exit code stays 1. A code of its own would be a third meaning for whoever reads it today, and `missing` in the data says more.
- When one line of a test has no result, only what a baseline holds about this line stays. When a whole file has none, everything of its type stays, because nobody knows the names of the lines that it would have had.
- `tests init` adds its lines to the text of `pcbcraft.yaml` (`config/edit.rs`), reads the result again, and compares it with what it should say. A way to write that it does not know is written anew when there is no comment to lose, and is an error that names the lines to add when there is one. A YAML library that keeps comments would be a new dependency for a single command.
- `Simulation` still calculates before the scheduler knows which of its lines are skipped. All limits of a file share one run, and an error is one line then and not one for each limit. The new tests with a run for each event make one `Job` for each, so a skipped event costs nothing.


### The product and its ports

- `ports` and `frequencies` were all of `product` at this stage. Both have readers: ports in `port-protection`, `io-filtering`, `esd-path`, and `clock-routing`, frequencies in the four checks that know clocks.
- **Without `ports` the new check judges nothing.** On a copy of longfred-v1b 14 parts are called like a connector, and six of them are inside the product. Guessing would have failed those. The note names the parts that could be ports, so an agent finds the key.
- **Every pin is followed to the first chip**, through up to three parts that let a pulse through. A clamp or a filter on the way ends the search, and so does 1 µF to ground, the limit that `esd-path` already has, or a resistor with a capacitor behind it. What counts as a chip is every part that is not passive, a contact, or mechanical, so an unknown letter is asked about instead of passed over.
- Nothing before a chip fails, and a resistor alone warns: 1 kΩ limits the current of a pulse, but a small one sparks over.
- With named ports, `io-filtering` leaves the other connectors alone. That takes away the warnings that people skipped.
- On the copy with eight ports named, the check found nine pins: three lines of a display, the encoder behind 2.2 kΩ without a capacitor, and the terminals of the battery. USB with its clamps passed. All nine are true, and a battery that is soldered in needs no entry under `ports`.
- The old output of that board is the same but for the note.
- A name that the board does not have stops only the tests that read the block, with the names of the same kind as a hint.

### Filters and supplies

- The experiments of the review as tests: 10.2 dB at 339 kHz without the damping branch, −0.158 dB with it, −17.6 and −18.5 dB at 1 MHz, 47.7 mΩ and 49.4 mΩ at 10 kHz, and 3.27838 V five microseconds after the step. All are the numbers of the review.
- **`without` instead of a second circuit in the file.** The review compared its filter with a reference that somebody wrote beside it. Two descriptions of one circuit grow apart, so the test makes the second one itself: wire in place of coils and resistors in the line, nothing in place of what leads to the ground.
- Each limit of `FrequencyResponse` has its own `from` and `to`, and is a run and a `Job` of its own, because each asks something else. `Simulation` keeps its single run.
- `harmonics_of` is the reader of `product.frequencies` for a part. Between two points the curve is read as a straight line on logarithmic scales.
- A level that may be passed for a while has the keys `above` or `below`, and `longest`. The time counts without a break: what recovers between two events starts anew.
- `emi-filter` and `filter-damping` stay two scripts. One asks about the cable and needs the frequency of the converter, the other asks about its stability and needs its power. What four scripts did in the same way is in `real-parts.rhai` now.
- `pdn` makes the regulator out of a coil and a resistor, so that its impedance meets that of the capacitors at its bandwidth. A plain voltage behind a coil would ring with the capacitors in a way that no regulator with a phase margin does.
- The new test joins `quick`, as `Simulation` does. A run without ngspice says so by name since stage 1, so a group of its own would only hide the test.

### Disturbances at a port

- The generators alone, for 1 kV: 1000 V open with 1.5 and 50 µs, shorted 482 A for 2 Ω, 83 A for 12 Ω, and 22 A for 42 Ω, all within the 10 % of the standard. A discharge of 4 kV gives 14.9 A. The generator of the review gave 450 A through its 18 µF, so between the lines it has 0.19 Ω less.
- The interruption of the review gives its numbers: 4.14 V, 907 µs below 4.5 V, 2.81 A when the supply returns, and 4.59 V with 1000 µF. The energy in a resistor is the same for both signs. More inductance behind a clamp gives more voltage at the pin: 23, 47, and 108 V for 0.5, 2, and 5 nH.
- **`layout` belongs to the circuit and not to the port.** It is a way to say the value of an inductor, so all three simulated tests have it, and the test sees when somebody moves the clamp.
- Every event is a line with all its limits, because one simulation answers all of them. A limit names its `events` when it is not for all.
- An event begins at the time 0. ngspice looks for the point of rest before that, so the board is fed and quiet.
- There is one script, `port-events`, and not one for each event: they differ only in the generator, and `c.disturb` has all four.
- **Not built: a note for a port that no test looks at.** A test knows only its own file, and in a run of a group the others are missing, so the note would be wrong there. `port-protection` looks at every named port without a file.
- A dip pulls the port down. A supply that is unplugged leaves it open, which is easier for the circuit. The guide says how to describe that with a diode.

### After a review of the stages 1 to 4

- **ngspice gave up on 385 of 1296 usual ports** with "Timestep too small", among them a real one with 18 V and a surge of 500 V. It counts 1 pA and 0.01 pC by itself, which no number holds beside 100 A, and a diode had nothing in series. `reltol=1e-4 abstol=1e-9 chgtol=1e-11`, up to 5 mΩ in a diode, and 1 mΩ in the generator of a surge end that. A peak at 5 pF stays the same within 0.1 %.
- **A calculation that ends too early is a warning.** Each tenth of the time is taken to go on by the same share of the tenth before. When a signal gets beyond its limit like that, the line warns. A note would not do: nobody reads the notes of a line that passes.
- An event has `time` for whoever wants to look longer. The current of a discharge ends after 200 ns, when the 150 pF are empty.
- An event without a limit is a mistake in the file, because it can only be green.
- `both_ways` is one part, not two diodes against each other: ngspice does not find the voltage between those.
- `port-protection` takes the pin on the other side of a row of resistors, as RN1 to RN4 of longfred-v1b are wired. A row in a single line of pins and a switch with three nets are not followed, and it says so.

Then the points that the review left open:

- **`port-protection` took any capacitor behind a resistor for a filter.** With 1 nF a pulse of 8 kV brings 1.04 kV to the chip. The charge is what counts: 1.2 µC. So 100 nF are wanted, which it charges to 12 V, on either side of the resistor, and the finding names the voltage. It warns and does not fail, as it does for a resistor alone.
- The search ended after three parts in a row and said nothing about a chip behind them. The nets of a board are few, so now it goes to the end.
- A Zener diode to ground and a pair of diodes to ground and supply are clamps. Of the pair only a body with exactly three nets counts, or an addressed LED would protect a pin.
- **A ferrite bead is one part, known by its impedance at 100 MHz.** That is what schematics say (`600R`, `120R 2A`, `FB220R`), and real input filters could not be simulated without. The model is that of AN-1368 of Analog Devices: a core, a winding, and a capacitance side by side. The winding has twice the ohms of the core at 100 MHz, which gives 3.2 nH for each ohm. The note has about 3.3 nH/Ω for a bead of 100 Ω and 3 A and 5.5 for one of 70 Ω and 6 A, read from its figure 7, and 1.2 for one of 1000 Ω. A BLM18AG601SN1 has about 3.7. The capacitance is 0.6 pF; measured ones have 0.2 to 1.7 pF. The first version had none, and a bead of 1000 Ω held a discharge off far better than a real one. What a bead loses under current is not in it. Each result notes that, and `keeps` in a test takes the share that is left.
- **`coupling` for a burst.** Into a signal it came through 100 pF, the mildest of the 100 pF to 1 nF that a clamp has. That stays the default, because most cables on such boards are thin, but the line says it and names the key.
- The lines of a `Simulation` after the first did not say what the circuit leaves out. When somebody skipped the first, nobody heard of it.
- Left as it is: `without` makes a coil to ground a piece of wire. Such a coil is nearly always in the way back, as between two grounds, and not across the line. And `longest: "100 ohms"` is found when the test runs, not before.

### Measured traces

- **A peak trace is not refused at a limit for quasi-peak, it is answered as far as it goes.** The plan wanted to refuse it. But the usual way in a laboratory is a quick scan with the peak detector first, and quasi-peak only where that is too high, because peak never reads less. To refuse would take away the one good answer that a designer with a cheap analyser can get. So below the limit passes, and above it has no result, with the frequency and what to measure there. The other way round, an average trace above a limit for quasi-peak fails, and below it has no result. Quasi-peak and RMS say nothing about each other.
- **What is open has no result, and is no warning.** A warning would leave the run green, and a failure could get into a baseline. No result does neither, since stage 1.
- **Another bandwidth counts with 20·log₁₀ of the ratio**, the most that it changes, for short pulses. A steady tone reads the same in both. 10 kHz for 9 kHz is 0.9 dB, and 100 kHz for 120 kHz is 1.6 dB. So analysers without the filters of CISPR are of use. Two tones at the edge of a filter can differ by some tenths of a decibel more, because filters have different shapes.
- **Points may be half a bandwidth apart**, the usual step of a receiver. Where they are farther apart, or a band has none, there is no result. An analyser shows some hundred points and would never keep to that, so `swept` says that each point is the highest value on the way to the next one. It is accepted for the peak detector alone. Where such a way touches two limits or leaves the limit, the lower one has to be kept, and only what is above the higher one fails.
- A band narrower than the step passed at first, because no point was in it and the points around it were close enough. Now each band needs a point.
- `harmonics_of` looks only at multiples of a frequency, for a list of harmonics such as those of the mains current. There a harmonic without a point has no result.
- **`limits` are bands and nothing else.** Two levels at the ends of a band make a slope, two bands that meet make a step, and what lies between two bands has no limit. At a step the lower one counts, as 47 CFR 15.107 says.
- **`gives` is there so that a forgotten factor is found.** A voltage behind a current probe is no current. Without `gives` the test refuses to compare the two, and `gives` without a factor is a mistake in the file.
- What a CSV file leaves unclear is an error and no guess: a third column with numbers, or a unit in its header that is not the one of the test. Of two points with the same frequency the higher one counts.
- **A peak is named after a source only when that means something.** With a wide filter or a low frequency some harmonic fits everywhere. A name comes only when a peak anywhere would have fitted by chance in at most one case of five.
- The example in the guide is the American rule, 47 CFR 15.107(a), because anybody can read it. The numbers of CISPR 32 were not found in a public source, so they are not there.
- `harmonic-limits` uses `Band::smallest_margin` of `domain::spectrum`. The old and the new code gave the same bytes for 4000 made-up inputs.
- A test file is read through the new port `TextFiles`, because analysers write UTF-16 and Latin-1 too.
- **Not built: a list of final values beside a scan.** A laboratory scans with peak and then measures quasi-peak at six frequencies. The test wants a whole trace with the right detector before it turns green. Two files for one limit would be the next step, when somebody has such a list.
- Not built either: limits in watts, V/m, and dB alone, such as S11 of an antenna.
- **Found on the way: rules between two keys did nothing in a run.** The scheduler read the schemas as draft 7, which does not know `dependentRequired` and `dependentSchemas` and says nothing about it. So `FrequencyResponse` took a `source` without a `gain`. The unit tests used a newer draft and saw no mistake. Now both ask `validator::compiled`, with draft 2020-12.
- With `export evidence` merged first, a passing line has the level that is closest to its limit in `held`, and the CSV files are among the files with a SHA-256.

### Evidence

- **The export runs the tests itself, once, in the way of `tests run`.** A saved report of `tests run --format json` does not say which files it is about, when it was made, and with which programs. Hashes that are taken later could belong to another state of the board. So the JSON of the export is what somebody keeps, and there is no second way in.
- The page and the data come from the same run, so both are written by default. An ending or `--format` asks for one of them.
- Exit code 0 means that the record is written, also when tests failed. `tests run` judges, and an export that fails with the tests would keep people from recording failures. A file that changed during the run gives 1, because then nobody knows what the results are about.
- **The record knows no test type.** It takes the lines and findings as they are. For values of passed tests, which nobody had as data, a line got `held`. `Simulation`, `FrequencyResponse`, and `PortImmunity` fill it, and `limits::within` is there for the next one.
- The page counts "without a result" apart from "failed", and `run.summary.failed` in the data counts both, as `tests run` does. Changing that would break whoever reads the data today.
- The project, its rules, all sheets, the board, the test files, `pcbcraft.yaml`, and every other file that a spec names get a SHA-256. Libraries do not: KiCad copies what it uses into the sheets and the board.
- The version of pcbcraft is the same for every build so far, so the program has a SHA-256 too.
- **`product.documents` is the only new key**, a name and maybe a file. What only a laboratory or a paper can show, such as R08 to R16, is one line there. pcbcraft reads none of these files and says so.
- Not taken from the proposal: states of a review and names of reviewers, modes and scenarios, versions of firmware, margins as a verdict, identifiers for each result, a list of standards, and the draft of a second program that writes the report. Nothing here reads them, and some of them would look like a judgement that nobody made. A PDF is not there either: the PDF writer of pcbcraft draws the page of `export drawing` and sets no text, and every viewer of Markdown prints.
- No sentence of the page has the words "compliant", "CE", or "passed" of its own, and a test holds that. Names and messages from the design stand as they are.
- The skill links the text of the directives and says when it was read. Which of them apply is a decision of the manufacturer.

### RED

- The table of plan 018 is repeated: 18 dBm passes, 21 dBm fails and leaves 16 dBm for the transmitter, and an unknown gain warns without a number. An unknown power or loss does the same. A missing loss could count as 0 dB on the safe side, but then a number would stand there that nobody gave.
- **The limits are in the file of the test, and `source` is required.** The starter file has none, so a new test warns until somebody looks one up. A number in the starter file would be kept by whoever does not read it.
- `product.radio` got two keys that the review does not have. `name` tells two antennas of one module apart, and `external` says that the antenna is on a cable. Without it a board with a socket would be asked for an area for ever.
- **The area of the antenna is the rule area that is on the side opposite to the module too.** In KiCad's library most modules have it on all layers. Several have another one only on their own side. In `Digi_XBee_SMT`, which has no other, it is marked as the area below the module. Footprints for one or two inner layers are looked at on every layer that the board has.
- All copper in the area fails, also what the rule area allows. Modules often allow pads there, and the pads of the module itself never count.
- One finding for each net and not for each layer: a via through eight layers is one mistake.
- `antenna-edge` needs the area, so it is left out without one. Nothing else on the board says where the antenna is.
- Closer than λ/2π the distance gets no result. The formula would give 0.5 cm for 5 dBm and 10 W/m², and at 2.4 GHz that is inside the near field, which reaches 2 cm.
- Tried on copies: `RoyalBlue54L-Feather` passes with the area of its footprint, and a buried via between two of its eight layers is found. `One-Air-Max` has its module on the back, turned by 180°, and the antenna beyond the edge. Its footprint has no area, so the test asks, and passes with the one of the drawing under `keepOut`. longfred-v1a has a socket for an antenna and is asked for gain and loss. longfred-v1b has no radio.
- **Not built:** the area as a named rule area of the board, a sum over radios that send at the same time, and arrays of antennas. What only documents show is a list in the guide.
