---
name: pcb-automated-tests
description: >
  Runs pcbcraft test groups after board work. Use when a KiCad project's
  BOM, parts, or catalog numbers change, and when a task that edits the
  board, or one stage of a multi-step board task, is finished. Supplier
  stock checks run after a BOM change. Quick local checks run at the end
  of that task or stage, not after every small edit.
---

# PCB automated tests

Use `pcbcraft tests run --group`. The MCP tool is `tests_run`. Pass `group` and `cwd`, the absolute project directory. Group names come from `tests.groups` in `pcbcraft.yaml`.

## Supplier

Run `pcbcraft tests run --group supplier` when the BOM changes: a part is added or removed, or an LCSC or PCBWay number changes. This group checks stock at the suppliers, and with `CplRotation` whether JLCPCB would solder the parts the right way round. Run it before an order too, because a moved or turned part changes the CPL.

- A **warning** of `PartAvailability` with `--use-fallback SW1,SW2` in it: the part is gone, and a spare part from the symbol field `LCSC-Fallback` has enough. The board can be ordered, but not as it is. Tell the user, and when they agree, give `export bom` and `export cpl` this option.
- A **failure** without spare parts: look for a replacement as the `lcsc` skill says, and write it into `LCSC-Fallback`.
- The user has the part in stock at JLCPCB: `"ownStock": { "C45783": 120 }` in the spec of the test. Ask for the number, and do not guess it.

Run it once the BOM change is in the project. During a series of part edits, wait until that change, or that stage of a larger task, is done.

## Quick

Run `pcbcraft tests run --group quick` when a task that changes the board is finished. When the task has several stages, run it at the end of a stage. Do not run it after every small edit inside the work.

Quick is the local checks. ERC, DRC, and the supplier stock check are not in this group.

## Result

Read the command output. Exit code 1 is a failed check. Exit code 2 is a setup error, such as an unknown or empty group, or a test file that cannot run: an unknown key, or a net name that the design does not have. The other files ran, and the broken ones stand at the end (`broken` in the data) with the closest names. Correct them, for example after a net was renamed, and run again: until then their checks are missing. Report failures from the output. A long list is cut there; `--format json` (`format: "json"` over MCP) gives every finding with its place and its numbers.

"no directory tests/pcbcraft" means that the project has no tests. Say so, and offer `pcbcraft tests init defaults`, which adds ERC, DRC, and the stock check. Do not add tests to a project unasked. When the user wants more for a board, `FootprintSync` (an old footprint on the board), `PadMask` (a pad under solder mask), `ThermalVias` (a hot chip), `MetalClearance` (copper under a screw), `Models3D` (a 3D model that is missing or beside its part), and `JLCPCBDFM` find mistakes that ERC and DRC do not. When two boards are plugged together, or a module sits on headers, offer `BoardStack`: no other test sees both. For a board with a parallel bus, a decoder, or a chain of chips offer `Logic` too: a test in VHDL that finds swapped lines and a wrong bus direction, see the `pcbcraft-ghdl` skill. With `mutate: true` it warns of mistakes in the wiring that its tests would not notice: a gap in the test, not a fault of the board. A change that went through `d.apply()` was still checked by KiCad.

A project with variants (KiCad 10) needs a file for each one that is ordered: `"variant": "NAME"` in the spec of `PartAvailability`, `CplRotation`, and the electrical tests. Without it they see the usual way to fit the board.

## Only what your edit changed

A board under way fails checks that have nothing to do with the task. Save the findings before the edit, and compare after it:

```text
pcbcraft tests run --group quick --save-baseline /tmp/before.json
pcbcraft tests run --group quick --baseline /tmp/before.json
```

The second run lists only new findings, and exit code 1 then means the edit added one. When the run says that the baseline is from another pcbcraft, something new can come from the program and not from the edit: save a baseline of the board before the edit with this program, and compare again. A finding whose position or value changed counts as new. Do not commit the file unless the user asks.

## A test without a result

`No result, because there is no program ngspice` at the end of a run (`missing` in the data) means that these tests said nothing about the board. Tell the user which ones, and the hint that stands under it. Do not install a program unasked, do not put the test into `tests.skipped`, and do not call the board good. A baseline does not hide them either. Only a missing fact, such as a part without a power rating, is known to a baseline: look for it in the datasheet, and tell the user.

## Scripts

A check that combines many values or positions, such as divider ratios and RC constants from the BOM or the distance from each decoupling capacitor to its IC, can run in one `script_run` call. In a script `tests_run(#{ group: "quick" })` returns data: `ok` is `false` when a test failed, and `findings` lists all of them. Only a setup error throws. See the pcbcraft-scripting skill.
