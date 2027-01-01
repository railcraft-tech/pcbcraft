# Tests

`pcbcraft tests run` runs every JSON file under `tests/pcbcraft/`. `pcbcraft tests run checks` uses another directory. `pcbcraft tests run --name erc-test` runs one file: the path inside that directory, without `.json`. A nested file `electrical/power.json` is named `electrical/power`. `pcbcraft tests run --group quick` runs the files named in that group. Exit code 1 is a failed check. Exit code 2 is a setup error, or a [test file that cannot run](#a-file-that-cannot-run). `--junit-xml report.xml` writes that same run as JUnit XML. The console output stays. A relative path is from the current directory.

![A passing test run](images/tests.png)

`pcbcraft tests list` prints the files, then the types this program can run.

## A file that cannot run

Some files cannot run as they are written: broken JSON, an unknown type or key, or a net that the design does not have, for example under its old name. The others run all the same, and these come at the end, with the closest names that exist:

```text
angles: no key 'minErr'; did you mean 'minError'?
voltage: rails: no net '/VBAT'; did you mean '/VBATT'?
Time: 12259 ms, Memory: 88.42MB
FAILURES! (162 tests, 162 assertions, 2 files could not run)
```

The exit code is 2 then, also when a check of another file failed, because nobody knows what the broken files would find. No baseline is saved. `pcbcraft tests list` finds everything but the nets without running a test.

## A test without a result

A test can need a program besides KiCad: `Simulation`, `FrequencyResponse`, and `PortImmunity` need ngspice, and `Logic` needs GHDL. When it is not there, or something else goes wrong, such as a part that does not exist or a supplier that does not answer, or a trace that does not show enough, the test fails, but it says nothing about the board. The end of the run names these tests and what to do:

```text
No result, because there is no program ngspice: Simulation: hold-up, Simulation: hot-plug
  install ngspice, or set the variable NGSPICE to the program
FAILURES! (19 tests, 31 assertions, 2 without a result)
```

A test has no result either when a fact is missing that somebody can write down: a part without a tolerance, without a power rating, or without a voltage rating in the catalog. `CatalogValue`, `ResistorPower`, and `VoltageRating` name the part and the fact.

A [baseline](#what-did-my-edit-break) keeps a missing fact like every other finding, because the next run misses it too. The other tests without a result are never in it, and it never makes them pass: the program or the supplier can be there next time. What it holds about such a test from an earlier run stays. In JUnit XML it is an `error` and not a `failure`. `EMCValidator.pair-impedance` only warns without Elmer, so that a computer without it does not fail a good board, and is named here too.

`pcbcraft tests list` and `tests init type` say at once when the program of a test is missing.

## One run

`pcbcraft tests single-run ResistorPower` reads the spec JSON from stdin and does not write a file. It takes a whole test file as well, with `type` and `spec`. `project` is relative to the current directory. A check without subtests is named after the type. Exit codes match `tests run`.

```text
pcbcraft tests single-run ResistorPower <<'EOF'
{
  "project": "board.kicad_pro",
  "rails": {
    "+3V3": { "min": "3.0V", "max": "3.6V" },
    "GND": { "min": "0V", "max": "0V" }
  }
}
EOF
```

## The findings as data

`--format json`, on `tests run` and `tests single-run`, prints the same run as data. The text cuts a long list of findings, the data has all of them. The exit codes are the same.

```json
{
  "ok": false,
  "summary": { "tests": 15, "failed": 1, "warnings": 0, "skipped": 1 },
  "tests": [
    { "test": "EMCValidator", "subtest": "return-path", "file": "emc", "status": "failed" }
  ],
  "findings": [
    {
      "test": "EMCValidator",
      "subtest": "return-path",
      "file": "emc",
      "severity": "error",
      "message": "SPI_CLK via at 40.00,40.00 has no ground via within 1.0 mm; the nearest is 2.35 mm away",
      "net": "SPI_CLK",
      "at": [40.0, 40.0],
      "value": 2.35,
      "limit": 1.0,
      "unit": "mm"
    }
  ]
}
```

`ok` is false when a test failed or a file could not run; warnings do not change it. A test [without a result](#a-test-without-a-result) has `noResult: true`, `summary.withoutResult` counts them, and `missing` lists each missing `program` with a `hint` how to get it and its `tests`. `broken` lists those files, each with its `problems`, and is missing when there are none. `tests` has one entry per printed line. Its `status` is `passed`, `failed`, `warning`, `skipped`, or `off`. `off` is a check that runs only when somebody asks for it: it counts nowhere in `summary`, and JUnit does not have it. And `notes` holds what the test says besides its findings, such as what it could not check. The terminal shows the notes under the line, also when it passes. `line` is the whole line when it says more than the name, usually what was measured: `peak VIN 0 V to 12 V`. The simulated tests also list in `held` each value that is inside its limit: `{ "what": "VIN", "value": 12.0, "max": 25.0, "unit": "V" }`, with `min` or `max`. `subtest` is the name `tests.skipped` takes; a line about the whole file has none. `file` is the test file, or the type for a single run.

`program` is the build of pcbcraft that ran the tests, such as `0.1.0 (a03e14b)`: the version and the commit, with a `+` when the sources had changes that were not committed. `pcbcraft --version` prints the same.

Every finding has `test`, `file`, `severity` (`error` or `warning`), and `message`. The rest is there when the test knows it:

| Key | Meaning |
| --- | --- |
| `net`, `otherNet` | the net, and the second one when the finding is about two |
| `ref`, `pad`, `otherRef` | the part, its pad, and the second part |
| `sameSide` | whether the two parts are on the same side of the board |
| `layer` | the copper layer; several are separated by commas |
| `at` | the place, `[x, y]` in millimetres; on the sheet for ERC |
| `body` | the rectangle of the part that was measured: `xMin`, `xMax`, `yMin`, `yMax` |
| `value`, `limit`, `unit` | what was measured, what it is measured against, and the unit of both. A distance to something that does not exist has no `value` |
| `needs` | the program that is missing, so that nothing was measured |
| `repair` | how to repair it, as the board is now: a `message`, and the place `at` where something fits. A baseline does not compare it |

`EMCValidator` fills most of them. `JLCPCBDFM` has the values, and the place for `body-to-edge` and the gaps between copper; the other places are in `message`. `RoutingAngles`, `ERCValidator`, and `DRCValidator` give the place. With `--baseline`, `findings` has only the new ones, and `baseline` counts `new`, `known`, and `gone`.

In a [script](scripting-api/tools.md#tests_run) this is what `tests_run()` returns. Use `--summary` for JSON counts and a small sample of findings. Add `--report-json reports/run.json` to save the complete report from the same run. These options work with `tests run` and `tests single-run`. The report destination must be a new file.

## Create

`pcbcraft tests init defaults` writes `erc-test.json`, `drc-test.json`, and `availability-test.json` when they are missing. The availability file sets `defaultMinimum` to 10. Omitting that field later means 100. One `.kicad_pro` in the current directory is written into `spec.project` as a path relative to the JSON file. Zero or several projects leave `project.kicad_pro` for you to set. It also writes `tests.groups` in `pcbcraft.yaml`, creating the file when it is missing and keeping `skipped` when it is already there. `supplier` lists `availability-test`. `quick` is created empty.

`pcbcraft tests init type ResistorPower power` writes one skeleton. The type and a file name, without an extension, are both required. `tests init defaults` creates only the three files above. Any other type starts from `tests init type`. The new file is added to a group in `pcbcraft.yaml`, where your comments and blank lines stay as they are: `PartAvailability` and `CplRotation` go to `supplier`, `Enumeration` and `NetNames` go to `schematics` and `quick`, `RoutingAngles`, `FootprintSync`, `PadMask`, `ThermalVias`, `MetalClearance`, and `BoardStack` go to `quick` and `pcb`, `Models3D` goes to `pcb`, and every other type except `ERCValidator` and `DRCValidator` goes to `quick`. ERC and DRC are not added to a group. `--group NAME` puts the file into that group alone.

## Types

- [`ERCValidator`](tests/ERCValidator.md) — KiCad ERC.
- [`DRCValidator`](tests/DRCValidator.md) — KiCad DRC.
- [`JLCPCBDFM`](tests/JLCPCBDFM.md) — JLCPCB process limits.
- [`FootprintSync`](tests/FootprintSync.md) — the footprints on the board against those of the library. Other pad numbers, places, sizes, or holes fail, other drawings and texts warn.
- [`PadMask`](tests/PadMask.md) — every pad that gets solder is open in the solder mask, and every SMD pad has paste.
- [`Models3D`](tests/Models3D.md) — every 3D model is there, lies on its part, and is neither in the board nor above it.
- [`ThermalVias`](tests/ThermalVias.md) — the large pad under a chip has vias to a pour on another layer. `failVias` and `warnVias` are the limits.
- [`MetalClearance`](tests/MetalClearance.md) — no copper of another net under a nut, a washer, or the head of a screw. The field `Metal-Diameter` of a part says how wide its metal is.
- [`BoardStack`](tests/BoardStack.md) — two boards that are plugged together, or a board and a module: the nets on both sides of the connectors, a connector that is mirrored or beside its place, the holes for screws, a ground pin beside what needs it, and the parts between the boards.
- [`RoutingAngles`](tests/RoutingAngles.md) — track bends. Up to `max` passes, up to `minError` warns, and a sharper bend fails. `nets` overrides `min`, `max`, and `minError` for one net.
- [`Attributes`](tests/Attributes.md) — mounting holes and fiducials stay out of the BOM, the position file, and the catalogs.
- [`Enumeration`](tests/Enumeration.md) — every placed symbol has a numbered reference. `R?`, `#PWR?`, and a prefix with no digit fail.
- [`NetNames`](tests/NetNames.md) — every schematic net is a subtest. KiCad's automatic `Net-(…)` fails. An `unconnected-(…)` pin is left out.
- [`PartAvailability`](tests/PartAvailability.md) — stock below `defaultMinimum` fails. `part` maps a catalog number to its own minimum, and `ownStock` names what you have at JLCPCB. A spare part that has enough makes it a warning.
- [`CplRotation`](tests/CplRotation.md) — the pins of every part come to lie on their pads when JLCPCB places it as the CPL says. A wrong angle fails, with the rule that repairs it.
- [`CatalogValue`](tests/CatalogValue.md) — schematic R, C, and L values against the LCSC card, inside the catalog tolerance.
- [`ResistorPower`](tests/ResistorPower.md) — a resistor between two declared rails against its power rating. `powerHeadroom` defaults to 2, and `headrooms` has another one for single parts.
- [`VoltageRating`](tests/VoltageRating.md) — a capacitor, resistor, or inductor between two rails against its voltage rating. `voltageHeadroom` defaults to 2, and `headrooms` has another one for single parts.
- [`Divider`](tests/Divider.md) — the output of two resistors between two rails. `expect` maps the output net to a voltage window.
- [`TimeConstant`](tests/TimeConstant.md) — τ of one resistor and one capacitor on the same two nets. `expect` uses times such as `1ms`.
- [`ParallelPassives`](tests/ParallelPassives.md) — the equivalent of resistors that share both nets.
- [`SeriesPassives`](tests/SeriesPassives.md) — the equivalent of two resistors or two capacitors whose middle net has only those two pins.
- [`Simulation`](tests/Simulation.md) — a few parts over time, calculated by ngspice. `expect` maps a name to a signal and its limits, the longest time beyond a level, or the energy of a part. Needs the program ngspice.
- [`FrequencyResponse`](tests/FrequencyResponse.md) — a few parts over frequency, calculated by ngspice: an impedance, a gain, or what a filter changes. Finds a filter that makes the noise worse at its resonance. Needs the program ngspice.
- [`PortImmunity`](tests/PortImmunity.md) — what a dip of the supply, a discharge, a surge, or a burst at a connector does behind its clamp and its filter, calculated by ngspice. Needs the program ngspice.
- [`SpectrumLimits`](tests/SpectrumLimits.md) — a trace of an analyser, an EMI receiver, or a simulation in a CSV file, against a limit line that you give with its source. Says where the margin is smallest, and what the trace does not show.
- [`Logic`](tests/Logic.md) — whether chips work together: tests in VHDL on the connections of the schematic, run by GHDL. `benches` has one or more of them, each a line. Needs the program GHDL.
- [`RadioIntegration`](tests/RadioIntegration.md) — copper in the area of an antenna on any layer, and the radiated power of each antenna under [`product.radio`](product.md) against limits that you give.
- [`EMCValidator`](tests/EMCValidator.md) — geometric EMC risk screen. The [product](product.md) says which connectors lead outside. `checks` turns each subtest on or off and overrides its defaults.

Run [`pcbcraft components sync`](parts.md#parts-of-the-project) before the catalog and electrical checks, and again when a part number changed. It fetches only the cards that are not there yet. A rail is an object with string `min` and `max`, both required (`"3.3V"`). A bare number is a schema error.

## Edit

Each file is one check. Change `spec`. Paths inside it are relative to the JSON file.

```json
{
  "type": "ResistorPower",
  "spec": {
    "project": "../../board.kicad_pro",
    "rails": {
      "+3V3": { "min": "3.0V", "max": "3.6V" },
      "GND": { "min": "0V", "max": "0V" }
    }
  }
}
```

### One variant

A test that looks at parts takes the key `variant` in its `spec`, the name of a variant of KiCad 10: `"variant": "Lite"`. It then sees the parts and values of that variant. Without the key it sees the usual way to fit the board. To check several, write a file for each. A name that the schematic does not have is a [file that cannot run](#a-file-that-cannot-run).

These types take it: `PartAvailability`, `CplRotation`, `CatalogValue`, `ResistorPower`, `VoltageRating`, `Divider`, `TimeConstant`, `ParallelPassives`, `SeriesPassives`, `Simulation`, `FrequencyResponse`, and `PortImmunity`. The copper is the same in every variant, so the tests of the board do not.

### Skipped lines and groups

`pcbcraft.yaml` in the current directory names lines that stay in the report and do not fail the run. The id is the type, a dot, and the line, for example `VoltageRating.C21`. A run without `--name` and `--group` names each entry that fits no line.

```yaml
tests:
  skipped:
    - VoltageRating.C21
  groups:
    supplier:
      - availability-test
    quick:
      - power
```

`tests.groups` selects files for `pcbcraft tests run --group`. The key is the group name. Each entry is a test file without `.json`, the same name `--name` takes. `supplier` is the supplier stock check. `quick` is the local checks other than ERC, DRC, and that stock check, so `availability-test` is not in `quick`. `--group` and `--name` are not used together. An unknown group, an empty group, or a missing file stops the run with exit code 2 before any check starts.

## What did my edit break?

A board under way has findings nobody will fix today, and a new one hides among them. Save them once, then compare:

```text
pcbcraft tests run --save-baseline baseline.json
pcbcraft tests run --baseline baseline.json
```

The second run prints only findings that are not in the file, and ends with `Baseline: 2 new, 345 known, 1 gone`. Known failures do not fail the run: its exit code is 1 only when something new fails. All findings are compared, also those the text leaves out. A finding is known by its text, so one whose position or measured value changed counts as new.

A baseline says which build of pcbcraft made it. When another one compares and finds something new or gone, a note says so: a check that became stricter looks like a board that got worse. Save a baseline of the board as it was before with the new program to tell one from the other.

Both options work together: compare with the old file, then replace it. A baseline keeps the entries of test types that did not run, and of tests [without a result](#a-test-without-a-result). `tests single-run` takes both options too, and so do the MCP tools, as `baseline` and `save_baseline`.
