# Review of branch `circuit-simulation`

- **Date:** 2026-12-28
- **Scope:** `git diff main...HEAD` on `circuit-simulation` (merge base 4e38fda, 6 commits, 143 files, about 22k added lines): circuits with ngspice (from the schematic and from netlists by hand), the test type `Simulation`, charts, logic with GHDL, fields with Elmer (current, heat, impedance) and openEMS (waves), and the skills and docs that come with them. Reviewed for four things: correctness of the calculations, assumptions, run time, and tokens over MCP.
- **Method:** the calculation code was read in full (`domain/src/{circuit,field,logic}`, `application/src/{circuit,field,logic}`, `simulators`, the four `*_run` commands, `script/fields.rs`); chart rendering, `script/circuit.rs`, and the second half of `validate/simulation.rs` were skimmed. Then the release binary of the branch was run against cases with a known answer: RC, LC, diode, MOSFET, clamp, and load circuits in ngspice 47; straight, diagonal, and via tracks, a heated plate, and five line cross-sections in Elmer 26.2; VHDL tests in GHDL 6.1.0. MCP sizes were measured with a small stdio client against the branch binary and a binary built from `main` in a separate worktree. Boards and scripts were in a temp directory outside of the repo.
- **Baseline:** `cargo test -p pcbcraft --test spice --test simulation --test skill_scripts --test ghdl --test fields -- --ignored` with the real programs on the path: 14 of 16 pass. The two that fail are the openEMS tests, because the openEMS installed on this machine is broken (see "Not verified"). The unit tests (`--lib`, `--bins`) and clippy were **not** run: the disk had no room for the test build.
- **Evidence labels:** *measured* means reproduced with the binary. *read* means it follows from the code at the quoted lines and was not run. *derived* means a formula was worked out and checked numerically, without the solver. *plausible* is said where it applies.
- **The check against the shell in netlists** (`RawNetlist`, commit 8d1e1f9) is not in the branch any more: f113572 removed it, and plan 011 records why (whoever calls the tool has a shell anyway; a server that must not start programs gets `--no-ngspice`, `--no-ghdl`, `--no-elmer`, `--no-openems`). So there is nothing to break. What was checked instead: with the four switches the tools are gone from `tools/list` and `spice_run`, `circuit().transient`, `ghdl_run`, and `elmer_run` inside `script_run` refuse too (*measured*); the netlist that `Circuit` writes takes no text from outside (*read*, and the unit test `names_that_somebody_gave_stay_outside`); no doc or tool description still promises the check.
- **Second pass, the same day:** openEMS was rebuilt and works. Its tests were repeated, S-parameters, delay, and the grid were measured (section 7), and the fixes were made (section 8). Corrections to the first pass are marked **Second pass** where they belong. The author of the first pass is Claude Fable 5.2, of the second pass and the fixes Claude Opus 5.6.

## Summary

The physics is right where it could be compared: ngspice circuits agree with the formulas to four digits, Elmer's resistance, heat, and impedance agree with analytic values within 0.5 to 2 %, and the layering rules of `CLAUDE.md` hold. Run times are short (0.1 s for a circuit, 0.2 to 0.4 s for an impedance, 2 to 7 s for a large net). The new tools add 7.8 kB to `tools/list`, and their replies are small by default.

What is worth changing:

1. **Values read from the schematic can be wrong by a factor of 10 without a word** (W1, W2): `4,7k` becomes 47 kΩ, `0.1` in a capacitor becomes 0.1 F. This feeds `schematic().circuit()`, the three ready scripts, and the test type `Simulation`.
2. **Two numbers of the field answers are not what the skill says they are**: `delayPs` grows with the mismatch of the line (W3), and a neck behind a pour is off by 7 % and more once the grid has to be coarser than four cells across it, which begins at 3 cm² of copper (W4).
3. **Small things in how programs are stopped and in what comes back over MCP** (R1, T1 to T3).

Severity: **critical** = a wrong answer that looks right; **major** = wrong or unusable in a common case, or a recurring cost; **minor** = edge case or local debt.

| ID | Severity | Evidence | One line |
|---|---|---|---|
| W1 | critical | measured | Decimal comma and a number after the value are misread in schematic fields: `4,7k` is 47 kΩ, `1k 2512` is 1.25 kΩ |
| W2 | major | measured | A bare number in a capacitor or inductor is farads or henries: `0.1` is 0.1 F, `104` is 104 F, `100f` is 100 F |
| W3 | major | derived, then measured | `delayPs` is the line delay times (Z0/R + R/Z0)/2; the skill reads the surplus as a gap in the plane |
| W4 | major | measured | Copper share of a cell is rounded to eighths: a 0.2 mm neck behind a pour of 36 cm² is 7 % low, without a note |
| W5 | minor | measured | `densest.ampsPerMm2` depends on the direction of the track: +27 % at 45° |
| W6 | minor | read, crash measured; half of it refuted | `b.fields` drops the warnings of openEMS; a solver that crashes is reported with its last three log lines |
| W7 | minor | read | `hot-plug` and `filter-damping` take every capacitor from 47 µF on for an electrolytic with 0.3 Ω |
| R1 | minor | measured | A time limit or cancel kills the direct child only; what a wrapper started runs on |
| R2 | minor | read | Local costs: curve copies, files read to be listed, a limit that is never reached |
| T1 | minor | measured | `spice_run` returns every signal; with `points` the reply is built in full and then refused |
| T2 | minor | measured | `ghdl_run` repeats one warning 200 times (32 kB) |
| T3 | minor | measured | A chart is 190 to 330 kB of PNG and passes the reply limit unseen |

---

## 1. Wrong results

### W1. Decimal comma and a trailing number in a value field
- **Severity:** critical. *Measured.*
- **Location:** `crates/domain/src/circuit/value.rs:88-109` (`read_written`), `:49-60` (`read`); called from `crates/application/src/circuit/arguments.rs:103-110`, so it serves `schematic().circuit([...])`, the ready scripts, and the test type `Simulation`.
- **What happens:** two paths, both silent.
  1. *Comma.* `read("4,7k")` fails, then the field is split at whitespace, `/`, `,`, and `;`. The first word `4` is a number, so it is glued to the second: `47k`. Measured on a copy of the fixture `small-schematic` with the value of R2 edited: `4,7k` → 47 000 Ω (right: 4 700), `1,5k` → 15 000, `0,1R` → 1.0 Ω, `0,1uF` → 1 µF, `4,7u` → 47 µF. Always 10 times too much. A comma is the usual decimal sign in German and Polish schematics.
  2. *Number after the value.* `read` takes all whitespace out before anything else (`:52`), and the catalog parser reads a letter between digits as the decimal point. So `1k 0603` → `1k0603` → 1 060.3 Ω, `1k 2512` → 1 251.2 Ω, `100n 50` → 100.5 nF, `10u 0805` → 10.08 µF. With a unit or a word behind it the same field is right (`100n 0402 X7R`, `10uF 50V`, `10 kΩ 1%` were checked).
- **Fix:** in `read_written`, split first and glue only what the unit test wants: join the second word to the first only when the second word begins with a prefix or unit letter (`10 kΩ`), never when the first word alone is not the whole number. Treat `,` between two digits as a decimal point when no `.` is in the word (`4,7k` → `4.7k`); `1,000` stays ambiguous and should be refused with a message that names the field. In `read`, do not remove whitespace inside the text; trim it, and allow one space between number and unit.
- **Test:** `("4,7k", Ohm, 4700)`, `("0,1uF", Farad, 1e-7)`, `("1k 0603", Ohm, 1000)`, `("1k 2512", Ohm, 1000)`, `("100n 50", Farad, 1e-7)`, `("10 k", Ohm, 1e4)`, and `"1,000"` refused.

### W2. A bare number in a capacitor or an inductor
- **Severity:** major. *Measured.*
- **Location:** `crates/domain/src/circuit/value.rs:62-86`, the guard at `:82`; unit endings at `:20-31`.
- **What happens:** a value without a prefix is taken in the SI unit, and the guard refuses only 1000 and more. Measured through `schematic().circuit()`: capacitor `0.1` → 0.1 F (meant: 0.1 µF, the old convention), `100` → 100 F (meant: pF), `104` → 104 F (the code for 100 nF), `100f` and `1f` → 100 F and 1 F (`f` is cut off as the unit farad, never femto); inductor `4R7` → 4.7 H (meant: 4.7 µH), `100` → 100 H. The list of gaps then says only "capacitance as written, without what is lost under voltage: C3" (`gaps.rs:21`), without the value. An inrush script with 0.1 F on a rail gives a peak and an I²t that look like a result.
- **Fix:** for a value *from a schematic field* refuse a capacitor or an inductor that has neither a prefix nor a unit, and one of 1 F or 1 H and more unless the unit is written out (`1F`, `1H`); say what was read and how to write it (`100n`, `4u7`). Do not take a lone `f` after a number as farad. `4R7` for an inductor is a known way to write 4.7 µH: either read it so or refuse it, but not 4.7 H. In scripts (`c.capacitor("c", nets, 0.1)`) a plain number in farads is the documented meaning and can stay. Put the values that were read into `c.parts` (they are there already) and name the largest capacitor in the gaps when it is above 10 mF.
- **Test:** each of the inputs above through `written(PartKind::Capacitor | Inductor, …)`.

### W3. `delayPs` is not the delay of the line
- **Severity:** major. *Derived and checked numerically; measured in the second pass.*
- **Location:** `crates/application/src/field/waves.rs:163-166`; what is said about it in `dist/.skills/pcbcraft-fields/signals.md:109`, `:141`, `:164`, `SKILL.md:91`, and `docs/user-guide/scripting-api/Board.md:262`.
- **What happens:** the delay is `-phase(S21) / (2π·f)` at `hertz / 40`. For a line with impedance Z0 and delay τ between two ports of R ohms, S21 = 2 / (2·cos θ + j·(Z0/R + R/Z0)·sin θ) with θ = 2π·f·τ, so at a low frequency the phase is −θ·(Z0/R + R/Z0)/2. The answer is τ·(Z0/R + R/Z0)/2: the mean arrival time between 50 Ω ends, with all the reflections in it, and not the time of the first arrival. With R = 50:

  | Z0 of the line | 50 | 60 | 75 | 83 | 100 | 125 | 30 |
  |---|---|---|---|---|---|---|---|
  | `delayPs` / true delay | 1.000 | 1.017 | 1.083 | 1.13 | 1.25 | 1.45 | 1.13 |

  A clean 0.25 mm track on a 1.6 mm two-layer board has about 125 Ω (Hammerstad: 136 Ω without thickness and mask, εeff 2.9) and would be reported with more than 8 ps/mm in place of 5.8. The skill says "A clean outer line has about 6 ps/mm", "Delay longer than 6 to 7 ps/mm: the return current takes a detour, look for the gap", promises 2 % for the delay, and gives the number to ngspice as `TD` of a line together with Z0 from `b.impedance`, which counts the mismatch twice. `leftOut` does not mention it. The Samtec handbook (`context/knowledge-sources/pcb-analysis/samtec-signal-integrity-handbook/01-content-pages-001-028.md:378`) defines propagation delay as the time through the path, which is what a reader expects. A second, smaller point: above a delay of 20 / `hertz` (4 ns at 5 GHz, a line of 0.6 m) the phase wraps and the number is wrong; no line on a board is that long.
- **Fix:** take the reflection into the formula. With A = Im(1/S21), B = Im(S11/S21), and C = Re(1/S21) at the same low frequency: θ = atan2(√(A² − B²), C), delay = θ / (2π·f), and Z0 = R·√((A + B)/(A − B)) comes with it. For a line without loss this is exact for every Z0 (checked numerically for 30 to 100 Ω at θ = 0.047 and 0.6: ratio 1.000000), and it is well conditioned at small θ, unlike cos θ from S11² and S21². Return the impedance as `ohmsSeen` or similar: a second opinion on `b.impedance` that includes the ends. The formulas of the skill for a spot (L = 2·Z0·extra delay, C = 2·extra delay / Z0) stay right with the new number, to first order. If the present number is kept instead, name it for what it is and put the factor into `leftOut` and into signals.md.
- **Second pass:** measured with openEMS, and the error is as large as derived. 20 mm of 0.25 mm track on a two-layer board of 1.6 mm: `delayPs` 185.9, that is 9.3 ps/mm; Elmer gives 115.8 ps. The formula proposed above is not complete, though. The insulation has a constant conductivity in this model, so at `hertz / 40` its loss tangent is 0.4 and not 0.02, and the term is not small: on a lossy line of 125 Ω the proposed formula is 0.9 % high at 60 ps, 4 % at 300 ps, and 10 % at 900 ps. With g = −Re(S11/S21) taken out (b = (A + B)/(1 + g), c = A − B − b·g, θ = atan2(√(b·c), C − g), Z0 = R·√(b/c)) it is right to 0.01 % up to 60 ps, 0.2 % at 300 ps, and 3 % at 900 ps. It also stays the same from 62 MHz to 1.5 GHz in a real run (60.09 to 60.14 ps), while the old number moves from 65.3 to 64.2. And the formulas of the skill do **not** stay right with the new delay: for the gap of its own example L = 2·Z0·extra delay gives 2.0 nH in place of 2.3. The two numbers together give it exactly: L = Z0·τ, C = τ/Z0, and the difference of two runs is the spot.
- **Test:** a unit test on `Waves::scattering` output made from the closed form above for Z0 = 75 and τ = 60 ps: the delay is 60 ps within 0.1 %. With a working openEMS: the fixture line at 0.15 mm and at 0.35 mm width gives the same ps/mm within 3 %.

### W4. The copper in a cell is rounded to eighths
- **Severity:** major. *Measured, and traced to the line.*
- **Location:** `crates/domain/src/field/plate.rs:14` and `:66-68` (`SHARES = 8`, `step_of`), used at `flow.rs:172` and `heat.rs:200`; the grid step at `flow.rs:105-112`; the note at `crates/application/src/field/current.rs:187-191`.
- **What happens:** the grid has four cells across the narrowest track, unless that takes more than 120 000 bricks; then the step grows. With a narrowest track of 0.2 mm the step is 0.05 mm, and the limit is reached at 0.05² · 120 000 = 300 mm² of copper: any net with a thin track and a pour. The copper in each cell is a share of the conductivity, and the share is rounded to 1/8; less than 1/16 is no copper at all. With a whole number of cells across a track the errors of its two edges cancel; otherwise up to 1/8 of a cell is added or lost. Measured, 1 A from a pad in a square pour through a neck of 23 mm:

  | Pour | Step | Neck | Expected (squares × 0.4926 mΩ + about 1.4 mΩ of spreading) | `milliohms` | Error | Why | Note in `leftOut` |
  |---|---|---|---|---|---|---|---|
  | none | 0.05 mm | 0.2 mm | 59.11 (24 mm) | 58.81 | −0.5 % | 4 cells | |
  | 40 mm | 0.115 mm | 0.2 mm | 58.0 | 57.29 | −1.3 % | 1.73 cells become 1.75 | none |
  | 60 mm | 0.173 mm | 0.2 mm | 58.0 | 53.81 | −7 % | 1.155 cells become 1.25 | **none** |
  | 100 mm | 0.288 mm | 0.2 mm | 58.1 | 53.81 | −7.5 % | share 0.694 becomes 0.75 | "details of the copper smaller than 0.2887 mm" |
  | 100 mm | 0.288 mm | 0.3 mm | 39.3 | 40.85 | +4 % | shares 0.02, 1, 0.03 become 0, 1, 0 | the same |

  Each error follows from the rounding alone (1.155/1.25 = 0.924; 0.694/0.75 = 0.925; 1/1.041). The worst case is 1/8 of a cell on a track of one cell: 12.5 %, and a track that covers less than 1/16 of each of two cells is cut. The note comes only above a step of 0.25 mm (`current.rs:187`), so the 60 mm case has none, and the skill promises "about 1 %" for the drop (`SKILL.md:88`). The neck is exactly what such a question is about, and the error is on the side of too little drop as often as not.
- **Second pass:** there is a second cause that the first pass missed. `cover` looks along 16 lines through each row of cells (`copper.rs`, `LINES`), so the share of a track that runs along x is a multiple of 1/16 before `step_of` sees it. With `SHARES = 64` alone a track of 0.2 mm on a grid of 0.173 mm was still 3.6 % low.
- **Fix:** the least change is `SHARES = 64` (the kinds of material stay far below what `u16` holds): the error of an edge falls from 1/16 to 1/128 of a cell. Better, because it also keeps tracks across the current right: put grid lines on the edges of tracks narrower than two steps (the lines need not be evenly spaced; `cover` takes any lines). And give the note whenever the step is larger than a quarter of the narrowest track, not only above 0.25 mm, with the width in it: "the track of 0.2 mm is 1.2 cells of 0.17 mm wide".
- **Test:** a straight track as a unit test in `flow.rs` with `with_step` at 0.173 and 0.288 mm: the resistance within 2 % of squares × sheet resistance, for a width of 0.15, 0.2, and 0.3 mm.

### W5. `densest.ampsPerMm2` depends on the direction of the track
- **Severity:** minor. *Measured.*
- **Location:** `crates/domain/src/field/flow.rs:289-290`.
- **What happens:** the highest density of a single brick is reported. 1 A in 0.2 mm × 35 µm is 142.9 A/mm². Measured: 147 for a straight track, 182 at 45° (+27 %), and 36.9 in place of 28.6 for a 1 mm track, beside the pad where the current enters. The steps of a diagonal and the corner of a terminal each make a peak. `power.md` warns that the number grows with a finer grid at a corner, so a reader is told not to trust it alone; the direction of the track is not a corner.
- **Fix:** report the mean over the cells across the track at the densest place (or the median of the top 1 % of bricks), and leave out the bricks that touch a terminal. (Second pass: the bricks of the terminals themselves are left out already, `is_terminal`; only their neighbours are not.)

### W6. What openEMS says is lost on the way to `b.fields`
- **Severity:** minor. *Read; the crash message measured.*
- **Location:** `crates/simulators/src/openems.rs:60-84`; `crates/simulators/src/program.rs:79-97`.
- **What happens:** `solve` reads the probe files and whether the end criterion was reached. Warnings in the log are not looked at. The skill itself says for `openems_run` that "Unused primitive" means "it is not there" (`openems.md`); when that is the resistor or the probe of a port of `b.fields`, the S-parameters are of another circuit and come back without a note. Second: on this machine openEMS dies with SIGSEGV (a broken install), and the error is "openEMS cannot calculate the waves:" with the last three lines of the log, which are ordinary progress lines. Nothing says that the program was killed by a signal.
- **Fix:** in `solve`, fail when the log has `Unused primitive` for a property that pcbcraft wrote (`r1`, `r2`, the probes, the excitation), and pass other warnings into `leftOut`. (Second pass: not the others. The four raw runs on plain boards had one to three lines such as "Unused primitive: Box (ID: 7) of 'copper'!" each. In the two inputs that were looked into, these are plates of the ports that lie in other copper. They cost nothing, and a note on each would teach the reader to skip `leftOut`.) In `Program::run`, when the status has no exit code, say "ended by signal N" (`ExitStatusExt::signal`) before the tail of the log.

### W7. The ready scripts decide by value what is an electrolytic capacitor
- **Severity:** minor. *Read.*
- **Location:** `dist/.skills/pcbcraft/scripts/hot-plug.rhai:46-47`, `filter-damping.rhai:48-51`.
- **What happens:** without `real`, a capacitor from 47 µF on gets an ESR of 0.3 Ω and keeps its value; below that it is a ceramic with 5 mΩ and half of its value. A ceramic of 47 or 100 µF (1206, 1210) is common, and with 0.3 Ω it damps the ringing that the script is asked about: the peak comes out low, which is the unsafe side. The choice is shown in `assumed`, but only as numbers, not as the guess that it is.
- **Fix:** decide by the symbol or the footprint when they say it (`C_Polarized`, `CP_`, `Elec`, a radial or SMD can), fall back to the value, and add a `guessed` list to the answer: "C5: taken for an electrolytic because of 100 µF".

---

## 2. Running the programs

### R1. A limit or a cancel stops the direct child only
- **Severity:** minor. *Measured.*
- **Location:** `crates/simulators/src/program.rs:98-113`.
- **What happens:** `child.kill()` goes to the process that was started. With `GHDL` set to a wrapper script that starts a child and waits, `pcbcraft ghdl run` came back after 60 s with the right message, and the child ran on with parent 1. The wrappers installed here end in `exec` and are not affected. An `mpirun`, a launcher script without `exec`, or a GHDL with the LLVM or GCC back end (which runs the test as a program of its own; *plausible*, not installed here) would leave a process at full load after every timeout. The memory check (`:134-138`) reads the RSS of the direct child too, so it does not see such a child either.
- **Fix:** on Unix start the program in its own process group (`CommandExt::process_group(0)`) and kill the group (`libc::killpg` or `kill(-pid)`); on Windows a job object, or leave it. Sum the RSS over the group, or drop the claim.

### R2. Local costs
- **Severity:** minor. *Read.*
- `crates/domain/src/circuit/transient.rs:153-165`: `voltage` and `curve` copy the whole curve for every `signal`, `at`, `crossings`, and `energy`. A script that asks 20 questions of a run with 100 000 points copies 16 MB. Return a `Cow` or a slice for `Net` and `Current`.
- `crates/simulators/src/left.rs:33-63`: after a raw run every new file up to 16 MiB is read into memory (up to 200 of them) to be listed. `elmer_answer` needs only `*.dat` with its `.names`, `openems_answer` only files that begin with `%`. A run that wrote a 14 MB `.vtu` read all of it for nothing (2.6 s in total, mostly the solver). Read by name, or lazily.
- (Second pass: no defect, the comment above the constant says that the simulator stops itself before.) `crates/application/src/validate/simulation.rs:24`: `LIMIT` is 120 s, and `Ngspice` cuts every limit to its own 60 s (`simulators/src/ngspice.rs:15`, `:68`). One of the two numbers is not true.
- `crates/domain/src/circuit/transient.rs:265-284`: `with_peaks` keeps the highest and the lowest of each stretch, so the first and the last point of a curve are kept only when they are one of those. A chart of a ringing can begin a little after 0. Keep both ends always.

Run times, for the record (*measured*, release build): a `Circuit` run 0.1 s; `ghdl_run` 0.01 to 0.06 s; `b.impedance` 0.2 to 0.4 s; `b.current` without heat 0.1 to 0.3 s for a track, 7 s for a 100 × 100 mm pour (120 000 bricks); `b.current` with heat and `b.heat` 2.4 s on a 40 mm board. The loop that waits for a program polls every 20 ms at most, which costs nothing. `b.fields` plans 16 s for the 10 mm fixture line with the constant of 25 million cell steps per second; the engine here did 164 million, so the estimate is about 6 times too long on this machine, which only makes it choose the coarse grid earlier than needed.

---

## 3. Tokens over MCP

Method: a stdio client sent `initialize`, `tools/list`, and `tools/call` to `pcbcraft mcp`, with the working directory in a copy of the fixture `small-schematic`. Sizes are bytes of the text of the reply; divide by about 4 for tokens. `main` was built in a git worktree under `/tmp` with its own target folder, which is removed again.

| What | Bytes | Note |
|---|---|---|
| `tools/list`, `main` | 47 271 | 39 tools |
| `tools/list`, branch | 55 074 | 43 tools, +7 803 (+16.5 %, about 2 000 tokens) |
| … `spice_run` | 2 178 | description 793, schema 1 328 |
| … `ghdl_run` | 2 629 | description 816, schema 1 753 |
| … `elmer_run` | 1 536 | 670 and 809 |
| … `openems_run` | 1 682 | 575 and 1 048 |
| `tools/list` with the four `--no-…` switches | 47 271 | the same as `main`; no other tool changed |
| `script api` index | 5 253 | `main`: 4 119 |
| `script_api` pages | 10 599 / 3 397 / 16 332 / 1 997 | Circuit / Transient / Board / chart |
| Skill `pcbcraft-spice` | 15 767 + 18 209 | SKILL.md + recipes.md |
| Skill `pcbcraft-ghdl` | 16 601 + 17 060 | SKILL.md + models.md |
| Skill `pcbcraft-fields` | 8 148 + 11 554 + 7 870 + 6 959 + 5 664 | SKILL, signals, power, elmer, openems |
| Ready scripts | 4 365 / 3 466 / 2 781 | hot-plug, filter-damping, inrush |

| Reply | Bytes |
|---|---|
| `spice_run`, RC with `.ac`, summary | 517 |
| … the same with `points: 200` | 8 416 |
| … ladder of 30 nodes, `.tran`, summary of all 31 signals | 6 025 |
| … the same with `points: 5000` | refused: 3 581 kB is above 256 kB |
| … a wrong line in the netlist | 291 (the warning of ngspice is there twice, under `messages` and `printed`) |
| … netlist that never ends | 83, after 16.8 s: "ngspice wrote more than 256 MiB" |
| `script_run`: `c.transient(...).signal(...)` | 98 |
| … `t.points("out")`, 200 points | 3 875 |
| … `c.gain` over 5 decades, 151 points | 7 586 |
| `ghdl_run` with `part` only (the entities and `board`) | 2 316 for one part, 2 632 for two |
| … a test that passes | 54 |
| … 1 000 failing assertions | 1 674 (20 shown, `moreFailures: 980`) |
| … 1 000 times the same warning of `numeric_std` | 32 556 |
| … 200 mistakes in the source | 7 014 (GHDL stops at its own limit) |
| … no end within 60 s | 108 |
| `elmer_run`, success / failure | 315 to 382 / 101 to 805 |
| `openems_run`, failure | 96 to 470 |
| `b.impedance`, `b.current`, `b.heat` through `script_run` | 700 to 1 200 |
| `b.fields` with `run: false` (the input for openEMS) | 4 900 on a small board |

The defaults are right: summaries first, curves on request, failures short. The skill files are read only when a skill is used; the split into a short SKILL.md and pages for the cases works (the fields skill costs 8 kB until a page is opened).

### T1. `spice_run` without `signal` answers for every signal
- **Severity:** minor. *Measured.*
- **Location:** `crates/application/src/circuit/raw.rs:20`, `:48`; the hint at `crates/cli/src/commands/output.rs:421`.
- **What happens:** the summary has about 190 bytes for each signal, and a flat netlist can have hundreds of nodes. (Second pass: the inner nodes of a subcircuit are not among them, they are only counted as `internalSignals`.) With `points` the curve of *every* signal is added: 31 signals × 5 000 points are 3.6 MB, built in full and then refused by the 256 kB limit. The hint of the refusal is the general one and speaks of the geometry tools ("take window, layer, and net").
- **Fix:** without `signal`, list at most 20 signals in full and the names of the rest; refuse `points` without `signal` when there are more than a handful of signals, before anything is built ("name the signals to draw"), as the chart already does for more than 8 lines. Give the limit a hint of the tool's own.

### T2. `ghdl_run` repeats one warning 200 times
- **Severity:** minor. *Measured.*
- **Location:** `crates/application/src/logic/run.rs:16`, `:132`.
- **What happens:** `reports` holds the first 200 notes and warnings, each with file, line, time, and text. A test that reads a bus through `to_integer` before it is driven gets "NUMERIC_STD.TO_INTEGER: metavalue detected, returning 0" at every step: 200 rows of 163 bytes, 32.5 kB, with the path of the library in each. Failures are cut at 20 with a count; reports are not counted.
- **Fix:** fold rows with the same file, line, and text into one with `count`, `firstAt`, and `lastAt`; cut at 20 distinct ones and say how many more there are.

### T3. A chart is larger than the limit for a reply
- **Severity:** minor. *Measured.*
- **Location:** `crates/render/src/chart.rs:31` (1200 px wide, RGBA).
- **What happens:** the PNG of an RC response is 187 866 bytes (250 kB as base64), that of a ringing with two lines 333 kB (444 kB). The limit of 256 kB counts text only, so these pass. A model pays for an image by its pixels, so the tokens are fine; the transport and the logs of a client carry half a megabyte for a line chart. The lines are antialiased onto four channels, which compresses badly.
- **Fix:** write the chart as an 8-bit palette PNG, or RGB without alpha, with the best compression of the encoder. A chart has a dozen colours; this should bring it below 50 kB.

---

## 4. Assumptions that are acceptable, and why

- **Capacitors of the schematic count with their written value.** Said in the gaps of every run ("capacitance as written, without what is lost under voltage"), and the ready scripts halve ceramics.
- **`start` on one part means `uic`, with every other capacitor empty.** Documented in Circuit.md.
- **MOSFET as level 1, with KP set so that RDS(on) is met at the given gate voltage, and the datasheet threshold as VTO.** Right at the point that is given (measured: 0.4905 V across 50 mΩ at 10 A and 10 V); between threshold and that point it conducts more than the real part. Fine for "is it on, how hot, how fast"; the skill sends amplifier questions to `spice_run` with a real model.
- **Diode with N from the forward voltage, clamp as a B source with 50 mΩ, load of constant power.** Each meets its given point (0.45 V at 1 A; 34.6 V at 10 A; 0.523 A at 11.48 V for 6 W).
- **Impedance from two solves of a cross-section (filled and empty), no loss, no frequency.** Right for lines up to some GHz; εr is taken at one frequency anyway. `ohms` for a route is the mean over its length, and the pieces are listed.
- **A two-layer board without a stackup is 1.6 mm of FR4 with εr 4.4, 35 µm, and solder mask of 20 µm with εr 3.5**, listed in `leftOut`. A board with more layers and no stackup is refused (measured), which is right: nothing could be guessed.
- **Copper with 5.8·10⁷ S/m at 20 °C and 0.39 %/K; 20 µm of copper in a hole.** Usual values; the plating is in `leftOut`.
- **Heat leaves through the two faces only, with 10 W/(m²·K), air at 25 °C, no radiation term of its own, no parts, no case.** Said in `leftOut` and in power.md, with values for a closed case and a fan. Easily 30 % off, and the skill says so.
- **Waves: copper without loss and without thickness, loss tangent 0.02 as a conductivity that is right at one frequency, every pad of the net open, lumped ports with resistors.** All in `leftOut`. The reference of Haanpää (`context/knowledge-sources/pcb-analysis/haanpaa-elias`) reports trouble with lumped ports in openEMS; the formulas here (a = (U + R·I)/2, b = (U − R·I)/2, signs of the probes) agree with openEMS' own `LumpedPort`.
- **Logic: every resistor to a supply is a pull, whatever its value, and a pull-up against a pull-down is `'W'`, reported as unknown.** A divider of 1 kΩ and 1 MΩ is a clear level on a real board and unknown here. The skill has it in its table of levels; the answer lists the pulls it found.
- **GHDL decides by the text of the log, because GHDL ends with 0 after a failed assertion; a test that asserts nothing, or that does not reach its end, does not pass.** Right, and tested.
- **The time limit of a field run is 120 s, of ngspice and GHDL 60 s.** Enough for what the skills describe; `elmer_run` and `openems_run` take `seconds`.

## 5. Checked and found correct

- **ngspice, each against its formula:** RC step (peak current 1.18812 A = 12 / 10.1; 90 % at 10.883 ms; 7.629 V after one time constant; energy in the resistor 0.03350 J, in the capacitor 0.03417 J, from the source −0.06768 J, which add up); LC impedance (peak 12.52 Ω at 47.86 kHz; 0.0330 Ω at 24.7° at 1 kHz); RC gain (−3.0103 dB and −45° at the corner); pulse (mean 1.5 V, RMS 2.737 V); P-MOSFET against reverse polarity (conducts forward with 11.96 V, blocks in reverse); LED at 3 V.
- **Values:** `4k7`, `1M` = 10⁶ and `1m` = 10⁻³ (in a `Circuit`; the schema of `spice_run` says that a netlist is different), `10K`, `R47`, `0R05`, `2k2Ω`, `5mohm`, `4µ7`, `100NF`, `.1u`, `10uF/25V`, `100n 0402 X7R`, `10 k`, `4.7 kΩ 5%`. Refused, rightly: `1Meg`, `3V3`, `1T`, a capacitor of `1000`.
- **The raw file reader and the energy integral** (`transient.rs:239-243`: the exact area of a product of two straight lines).
- **Elmer, current:** 50 × 1 mm track 24.63 mΩ (formula 24.57); 0.2 mm track 122.8 (123.15); at 45° 24.19 and 121.0 (−1.7 %), at 30° 123.6; two tracks through a via 11.27 mΩ, of which 1.40 for the via. Warm at 3 A: 27.42 mΩ, the factor of 0.39 %/K.
- **Elmer, heat:** 1 W on a 40 mm board: rise 32.12 K (by hand 32.03; the two faces alone give 1 / (10 · 2 · 0.04²) = 31.25); with air 25 and ambient 40: 53.33 °C (53.25).
- **Elmer, impedance:** microstrip 3 mm on 1.53 mm with εr 4.5: 48.81 Ω and εeff 3.49 (Hammerstad-Jensen 48 to 49); stripline 0.15 mm in 0.2 + 0.2 mm: 50.99 Ω (IPC 50.1); 0.35 mm on 0.21 mm: 50.59 Ω; pair 0.24 mm with a gap of 0.15: 90.38 Ω; 0.1 mm: 83.46 Ω (82.7). The grid of the cross-section scales with the geometry, so these five from 0.1 to 3 mm stand in for a refinement test; there is no option to set the grid.
- **Solver settings of Elmer:** CG with ILU0 to 10⁻⁹, and a run that does not converge is an error, not a number.
- **openEMS input, by reading:** Gaussian pulse with f0 = fc = `hertz`/2, PML of 8 cells on the sides, end criterion 10⁻⁵, the largest cell from the wavelength in the board, six times the planned steps as the limit.
- **Numbers in the skills:** 0.5 mΩ per square at 35 µm and 1.1 at 15 µm; 1 to 2 mΩ for a via; 100 A/mm² for 1 A in 0.3 mm; the table of overshoot against damping ratio and phase margin (within 1 point of exp(−πζ/√(1−ζ²)) and 100·ζ); R = 2·√(L/C) for a calm LC; 0.3 nH and 0.12 pF per mm at 50 Ω and 6 ps/mm; `M` is milli in a netlist; a step no longer than a fiftieth of the time; `SW(VT=2 VH=1)` for `VSWITCH(VON=3 VOFF=1)`; −50 dB for an end criterion of 10⁻⁵; `switchJoules` in `inrush.rhai` (V·Q plus the negative energy of the source); the code blocks of the skills run (`--test skill_scripts`).
- **`CLAUDE.md`:** `domain` has no I/O in the new modules; `application` does not name an adapter; the four new argument structs derive `Args` and `Deserialize`, and their fields are the properties of their schemas (compared from `tools/list`); `format` of `spice_run` is `OutputFormat` with its own subset; `ARCHITECTURE.md` describes the new crate, ports, and tools.
- **Scratch folders** of script and raw runs are removed, also after a run that was stopped for its 256 MiB of output.

## 6. Not verified

- ~~Everything that needs a run of openEMS.~~ Done in the second pass, section 7. The install was broken in the first pass: `libCSXCAD.so.0.8.0` was newer than `libopenEMS.so.0.37.0`, and every run with a voltage probe crashed.
- ~~Unit tests and clippy of the workspace.~~ Done in the second pass, section 8.
- **GHDL with the LLVM or GCC back end** (R1), and anything on Windows or macOS (the memory check reads `/proc`).
- **`b.heat` with a real part**, where the heat spreads from a pad: only the uniform plate has a formula. The split into "mean of the board" and "spreading" in power.md is sound.
- **`b.current` on a plane with slots**, against a reference; and how `keep_joined` treats two pieces of copper that touch in one corner (`flow.rs`, read: they count as joined).
- **Chart rendering** (ticks, log axes) beyond looking at three pictures.
- **The reference texts** in `context/knowledge-sources/pcb-analysis` are slides with few numbers in the text. They agree with the approach (pulse, PML, lumped ports, stop by remaining energy; voltage drop with sources and sinks). No number in them contradicts the code. The pictures were not opened one by one.

## 7. Second pass: openEMS

Method: boards from a generator with the format of `crates/cli/tests/fields.rs`, the binary of f113572 ("before") against the one with the fixes ("after"), and the probe files of raw runs evaluated by a program of its own at 62 MHz to 1.5 GHz. Lines of 10 mm, 0.21 mm above the plane, εr 4.4, between pads as wide as the track.

**S-parameters agree with Elmer.** The highest S11 of a line that does not fit has a closed form, Z0² = R²·(1 ± Γ)/(1 ∓ Γ), and it lies where the line is a quarter of a wave long, which gives the delay a second time. The answer has a point every 0.5 GHz, so the frequency is from a parabola through three of them:

| Track | Elmer | Highest S11 | Impedance from it | Quarter wave |
|---|---|---|---|---|
| 0.15 mm | 73.2 Ω, 60.0 ps | −8.20 dB | 75.4 Ω | 4.24 GHz: 59 ps |
| 0.8 mm | 30.7 Ω, 63.7 ps | −6.69 dB | 30.3 Ω | 4.11 GHz: 61 ps |

The line of 50 Ω has S11 of −40 dB at 0.5 GHz and −26 dB at 5 GHz, and S21 of −0.07 to −0.08 dB. The loss is flat over frequency, as a constant conductivity makes it (by hand 0.073 dB).

**Delay and impedance of the line:**

| Case | Elmer | `delayPs` before | `delayPs` after | `lineOhms` after |
|---|---|---|---|---|
| 0.15 mm | 60.0 ps, 73.2 Ω | 65.3 | 60.1 | 75.2 |
| 0.35 mm | 61.6 ps, 50.6 Ω | 60.1 | 60.1 | 50.9 |
| 0.8 mm | 63.7 ps, 30.7 Ω | 65.2 | 57.4 | 29.5 |
| 0.35 mm over a slot of 1 mm | | 71.7 | 70.1 | 61.1 |
| Two layers, 1.53 mm, 0.25 mm wide, 20 mm | 115.8 ps, 128.2 Ω | **185.9** | 126.8 | 126.9 |

What is left is probably at the ends; no run was made that shows it alone. A port is as large as its pad, so a line of 0.8 mm is about 0.6 mm shorter than from middle to middle, and on the thick board the ports stand 1.5 mm high and the field reaches past the ends of the track. The skill says so now. For the slot there is no reference, because Elmer looks at a cross-section.

**The gap of the example in the skill** (`CLK` on the fixture `fields`): 76.86 ps and 65.68 Ω with it, 56.48 ps and 48.29 Ω without. That is 5.05 nH and 1.170 pF against 2.73 nH and 1.170 pF: a coil of 2.32 nH, and no capacitance at all, which is what a gap is.

**The grid.** The program was built with 4 and 6 cells across the track in place of 2:

| Track | 2 cells | 4 cells | 6 cells | Elmer |
|---|---|---|---|---|
| 0.15 mm | 75.2 Ω, 60.1 ps | 73.4 Ω, 60.3 ps | 72.9 Ω, 60.3 ps | 73.2 Ω, 60.0 ps |
| 0.35 mm | 50.9 Ω, 60.1 ps | 49.8 Ω, 61.1 ps | 49.4 Ω, 61.2 ps | 50.6 Ω, 61.6 ps |
| 0.8 mm | 29.5 Ω, 57.4 ps | 29.3 Ω, 58.7 ps | 29.1 Ω, 59.7 ps | 30.7 Ω, 63.7 ps |

Two cells are within 3 % of six in the impedance and within 4 % in the delay, so the default is a good choice. A grid must be made anew for such a test: the edges of the copper are moved by a third of a cell on purpose, so cutting the cells of a finished input into thirds makes the line narrower and gives 58 Ω for the line of 50.

**Time:** 1 to 10 s for each of the four lines of 10 mm, about 20 s for the two-layer board. Two runs were long enough to log their speed: 164 and 176 million cells and steps in a second on this machine. The estimate counts with 25 million, so it is careful here by a factor of 6 to 7.

## 8. What was done about it

In the commit that adds this review. "Measured" is before → after with both binaries. This table takes the place of the plan of the first pass; all of its points are in it.

| ID | Done | Measured |
|---|---|---|
| W1 | Yes. `read_written` takes the first value of a field, a comma between digits is a decimal point, `1,000` and `10 000` are refused | `4,7k`: 47 000 → 4 700 Ω. `1k 2512`: 1 251.2 → 1 000 Ω |
| W2 | Yes, refused and not guessed: a capacitor or inductor without prefix or unit, a lone `f`, and `4R7`. `1F` and `1e-6` are read. Numbers in scripts stay SI | `0.1`, `104`, `100f`: 0.1, 104, 100 F → an error that names the part |
| W3 | Yes, with the formula of the second pass, a new key `lineOhms`, and new text in signals.md, SKILL.md, and Board.md | Section 7 |
| W4 | Yes: 128 steps, 64 lines for a current, and a note when the narrowest track has less than two cells. No grid lines on tracks: not needed any more | 0.2 mm neck of 23 mm behind 40, 60, 100 mm of pour: 56.2, 52.6, 52.6 → 57.2, 56.8, 57.2 mΩ; without a pour 57.0. The time is about the same |
| W5 | Yes: the mean over 5 × 5 bricks, by the heat in their copper | 142.9 A/mm² by hand: straight 163 → 144, at 45° 182 → 154 |
| W6 | Partly: a crash names its signal, and a lost resistor or source of a port is an error. The other warnings are not passed on, see there | |
| W7 | Yes: symbol and footprint decide, then the value, and then it is in `guessed` | |
| R1 | Yes on Linux, by the children in `/proc`. No process group: Ctrl+C in a terminal would not reach the solver any more, and `unsafe` is forbidden here. The memory check still sees the direct child only | |
| R2 | Curves without copies, results read by name, both ends of a curve kept. The limit of 120 s stays, see there | |
| T1 | Yes: 20 signals, the names of the rest in `moreSignals`; points of more than 8 need names. A file still gets everything | Ladder of 32 signals: 5 843 → 4 417 bytes. With 5 000 points: 3.3 MB built and refused → refused before the reply is built, with a hint to `signal`. With 200 points: 140 kB → refused too |
| T2 | Yes, for failures too: `count` and `lastAt`; 50 different reports, then `moreReports` | 1 000 equal warnings: 32 557 → 254 bytes |
| T3 | Yes: two charts had 101 and 161 colours, so a palette loses nothing; above 256 it stays RGB | 143 → 26 kB |

`tools/list` is 63 bytes longer than before the fixes, because the schema of `spice_run` says what happens above 20 signals and 8 curves.

**Tests**, on the code with the fixes:

- **openEMS:** `openems_runs_an_input_by_hand` and `openems_sees_a_slot_under_a_line`, which failed in the first pass, pass, and so do the openEMS examples of the docs. The test file was not changed. The two were not run on f113572 itself.
- **The other programs:** ngspice, GHDL, Elmer, the ready scripts, MCP, and the examples of the docs: all pass.
- **Unit tests** of the workspace: 1186 pass, 1 fails, `the_report_in_the_guide_is_the_one_of_its_example`. It failed before the fixes too: it needs the footprint libraries of KiCad, and `/usr/share/kicad/footprints` is not on this machine. Among those that pass is `every_tool_schema_matches_its_argument_struct`.
- **Clippy:** no errors, 13 warnings, none on a line of the fixes. `cargo fmt --check` is clean.
