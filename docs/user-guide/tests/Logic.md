# Logic

[Tests](../tests.md)

Whether the chips of the schematic work together, checked by [GHDL](https://github.com/ghdl/ghdl) in every run: address decoders, the direction of a bus, enables, swapped lines. You write in VHDL what each chip does and what the board has to do. pcbcraft takes the connections from the schematic as it is now, so the test fails when somebody swaps two lines later. Find the answer with [`pcbcraft ghdl run`](../ghdl.md) first. A test that works there is kept by writing the same names into a file:

```json
{
  "type": "Logic",
  "spec": {
    "project": "../../board.kicad_pro",
    "schematic": { "U1": "ls138", "U2": "ls245" },
    "high": ["+3V3"],
    "models": ["logic/models.vhd"],
    "benches": {
      "bus": { "file": "logic/bus.vhd" }
    }
  }
}
```

| Key | Meaning |
|---|---|
| `schematic` | Parts of the schematic, by reference, and the entity that describes each. Two parts can share one. This is `--part U1=ls138` of `ghdl run` |
| `high`, `wire`, `settle` | As in `ghdl run`: the supplies that are on from the start, the parts with two pins that are a wire here, and how long a net may float or be unknown |
| `models` | VHDL files that every test needs, such as those with the chips, in the order in which one needs the other |
| `benches` | The tests, each with a name without spaces. `file` is its VHDL. `top` is the entity to run, `test` by default. `time` is when to stop, for a test without an end of its own. `option` has more options for GHDL |
| `mutate` | `true` also asks whether the tests are any good, as `ghdl run --mutate` does. `false` by default |

The files are relative to the JSON file, as all paths in it. Files that the VHDL itself reads are relative to the folder of the project. All tests of one file have the same connections. For another position of a jumper, or a supply that comes later, let the test drive that net, or write a second file.

Every test is a line with its name, so a skip is `Logic.bus`. It fails when an assertion of the severity `error` or `failure` fails, when a net floats or has no clear level, or when the test does not come to its end. Each finding has the message, the time, and the line in the VHDL:

```text
Logic (1)
✗ Logic.bus (0.05s)
  write 00100000: the device sees 01000000 at 3250ns (bus.vhd:32)
  read 00100000: the processor sees 01000000 at 3400ns (bus.vhd:36)
```

An assertion of the severity `warning` only warns.

The first line also notes the parts on these nets that have no model. **A line that passes says nothing about them**, and nothing about voltages and delays. A part that has a model and is marked *do not populate*, or is on a sheet that is, does nothing in the test, as on the board. The first line names it: `not fitted, so it does nothing here: U2`.

## Mistakes that no test notices

`"mutate": true` beside `benches` adds one line. pcbcraft swaps lines, opens pins, and leaves out pull-ups, one after the other, and runs all tests of the file with each mistake. It is noticed when one of them fails:

```text
! Logic.mutate (1.77s)
  72 of 96 mistakes noticed
  no test notices: U2.2 (A0) and U2.4 (A2) swapped: /D0 and /D2
  no test notices: U2.3 (A1) and U2.5 (A3) swapped: /D1 and /D3
```

**This is a warning and never a failure.** It says that a test is weak, and not that the board is wrong. Some mistakes no test can notice, such as a pull-up that only holds a line while a controller starts. To see only what is new, take a [baseline](../tests.md#what-did-my-edit-break).

Mistakes that may change nothing, pins that no model looks at, and how many were tried when it was not all of them, stand there too. Mistakes that change nothing for sure are not counted. No mistake is tried when a test fails without one. [Is the test any good?](../ghdl.md#is-the-test-any-good) says which mistakes are made and how they are judged.

It takes some seconds, so it is off by default. A skip is `Logic.mutate`, and no test can have this name.

## When it cannot run

A part or a supply that the schematic does not have is a mistake in the file: the run stops before any test, with exit code 2 and the closest names. When a net has another name now, GHDL says `no declaration for "\/A7\"`, and the test fails. Often this is a finding: the net is on none of these parts any more.

Without GHDL the test fails. Leave the file out of the group that runs on a computer without it: `pcbcraft tests init type Logic card` writes a skeleton and adds it to `quick`. It needs neither `kicad-cli` nor a board.

A test that must hold for VHDL alone, without a schematic, is no test of a project. `pcbcraft ghdl run` ends with exit code 1 when it fails.
