# A record of what was checked

[User guide](README.md)

The documentation of a product should say what was calculated and checked, and for which revision of the board. `pcbcraft export evidence` runs the [tests](tests.md) of the project once and writes down what came out:

```text
$ pcbcraft export evidence
23 tests: 3 failed, 4 with a warning, 1 skipped, 15 in order. 2 test files could not run
Wrote /home/me/power-meter/board-evidence-charts/plug-peak.png
Wrote /home/me/power-meter/board-evidence.md
Wrote /home/me/power-meter/board-evidence.json
```

- `board-evidence.md` is a page to read. What failed stands first, then what has no result, and what is in order comes near the end.
- `board-evidence.json` has everything, for machines and for the archive. Where the page cuts a long list, it says so, and the rest is here.
- `board-evidence-charts` has a chart for each curve that a test judged, with its limit. The page shows them.

All of them come from the same run. Keep them together with the project as it was, for example under the same tag of git.

`pcbcraft export report board-evidence.md` makes a PDF of the page, alone or behind a [review](report.md).

**The record proves no conformity.** It has calculations and checks of design files, and no measurement. It does not say that the product meets a law or a standard. That is for the manufacturer to decide, and usually needs a laboratory too.

## What to run

Without an option all tests in `tests/pcbcraft` run. `--group quick` and `--name emc` take a part of them, as with `tests run`, and the record then names the test files that it left out.

`-o out/rev-C` writes `out/rev-C.md`, `out/rev-C.json`, and the folder `out/rev-C-charts`. With `.md` or `.json` at the end only that file is written, and so with `--format human` or `--format json`. The charts belong to the page, so the data alone has none. `-o -` prints the page, without charts. A page alone still points to the JSON file for what it cuts, so keep both for the archive.

The exit code is 0 when the record is written, also when tests failed, because a record with failures is a good record. Use `tests run` in CI. The exit code is 1 when a file of the project changed while the tests ran: nobody knows then which state the results belong to, so make the record again. A mistake in the question, such as an unknown group, is 2, and no file is written.

It does not take a saved report of `tests run --format json`. Such a report does not say which files it is about, and nobody can find that out later.

## What stands in it

| Part of the page | What it means |
| --- | --- |
| Failed | A test found something beyond its limits |
| Without a result | Nobody knows what the test would find, for example because ngspice is not installed or a supplier did not answer. It says nothing about the board, good or bad |
| Missing programs | How to get the results that are missing |
| Test files that could not run | An unknown key, or a net that the design does not have |
| Files in an uncertain state | A file that is open in KiCad, could not be read, or changed during the run |
| Documents that are not there | See [below](#what-no-test-can-show) |
| Not part of this run | Test files that `--group` or `--name` left out |
| Warnings | Somebody has to judge these |
| Skipped | `tests.skipped` in `pcbcraft.yaml` names the line, or the file of the test turns it off. Write down why |
| Nobody asked for | Checks that are off until the file of a test turns them on, such as `harmonic-limits`. They do not count as tests |
| In order | What each test measured, and its limit where it knows both. "Nothing found" is only about what the test looks at |
| Charts | What [`Simulation`](tests/Simulation.md), [`PortImmunity`](tests/PortImmunity.md), and [`FrequencyResponse`](tests/FrequencyResponse.md) calculated and [`SpectrumLimits`](tests/SpectrumLimits.md) read, over the time or the frequencies that the test looks at. The dashed line is the limit. Energy has no curve |
| What the tests say about themselves | What they left out or assumed |
| Files | The project, its sheets, the board, the test files, `pcbcraft.yaml`, and what else a test names, each with its SHA-256 and the revision and date of its title block |
| Programs | The versions of pcbcraft, KiCad, ngspice, GHDL, and Elmer. They are what a test could ask, and not what it did ask |

A part without anything to say is left out. Not in the list of files are the libraries of KiCad and the answers of suppliers, which change from day to day.

The SHA-256 tells whether a file is still the one that was tested: `sha256sum board.kicad_pcb` prints the same number, or the file was changed since.

## The data

`run` is the same as the output of [`tests run --format json`](tests.md#the-findings-as-data). Around it stand:

| Key | Content |
| --- | --- |
| `version` | `1`. It grows when the meaning of a key changes |
| `name`, `made` | The project, and when the run began, in universal time |
| `programs` | `name`, and `version`, or `missing` with the reason. pcbcraft also has the `sha256` of its program |
| `asked` | `directory`, `only` for a part of the tests, `notRun`, and in `tests` each file with its `type` and `spec`, so with its limits |
| `files` | `path`, `sha256`, `title`, `revision`, `date`, and `openInKicad` or `changed` when that is so |
| `documents` | `name`, `file`, `sha256` |
| `pictures` | The charts: `test`, `subtest`, and `file` as in `run.tests`, and in `picture` the path of the chart from the JSON file |

A key without a value is left out. No missing value is written as 0 or as `null`. `run.summary.failed` also counts the tests without a result, as in `tests run`; the page and the message count them apart.

A message of a test can name a folder of your computer. Read the files before you give them away.

## What no test can show

A discharge into the finished device, the emissions in a chamber, or the certificate of a battery are not in the files of the board. Name them in `pcbcraft.yaml`, with the file when there is one:

```yaml
product:
  documents:
    radiated emissions, measured: lab/emissions.pdf
    discharge at the housing:
```

The names are yours, and the paths are relative to `pcbcraft.yaml`. The record lists a file with its SHA-256, and names what is still missing. pcbcraft does not read these files: whether one shows what its name says is for a person to judge.

The skill [`pcbcraft-evidence`](ai.md#skills) tells an agent how to make, read, and compare such records. Which tests and documents a product needs for EMC, a radio, or CE is in the skill `pcbcraft-certification`.
