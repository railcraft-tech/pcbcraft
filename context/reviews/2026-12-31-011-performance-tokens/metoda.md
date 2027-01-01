# Reproducing the measurements

[Findings](README.md) · [Time and memory](wydajnosc.md) · [Tokens](tokeny.md)

Revision `c7b0c0fab67052bc12cbd52a3755e1a48080eed5`, December 31, 2026. Linux x86-64 on a Ryzen 7 5700X with 8 cores, 16 threads, and 31 GiB of RAM. The working projects were on tmpfs. The recorded tool versions, sizes, and input checksums help identify which inputs or tools changed between runs. [Environment and inputs](wyniki/environment.json)

## Reproduction

The prerequisites are Linux with `/proc`, Rust with Cargo, Python with `tiktoken`, `kicad-cli`, and a KiCad demo directory. The measurements used KiCad 10.0.9. Both scripts accept `--demos DIRECTORY`. They copy project files to temporary directories and write caches, test configuration, and reports there. The board can stay closed in the editor.

The scripts reproduce the measurements from before the fixes. Check out the revision above in a separate worktree and copy this entire review directory into `context/reviews` in that worktree. Run the commands below from the root of that worktree with the Cargo dependencies from `Cargo.lock` already downloaded. The first use of `o200k_base` may download the tokenizer vocabulary.

```bash
review=context/reviews/2026-12-31-011-performance-tokens
work=$(mktemp -d)
python3 -m venv "$work/venv"
"$work/venv/bin/python" -m pip install tiktoken==0.14.0
"$work/venv/bin/python" "$review/repro.py" "$work/wyniki"
```

The main script builds the local `pcbcraft` with `cargo build --release --locked --offline --bin pcbcraft`. It compiles the Rust probe separately with `rustc -O` against the libraries from the same Cargo build. It runs CLI tests and sends actual `initialize`, `tools/list`, and `tools/call` requests over stdio. The assertions cover this revision, including expected refusals. Inspect the new output before changing an assertion after a fix. [Main script](repro.py) · [Rust probe](phases.rs)

**The longer EMC run** uses about 5 GiB of RAM per process, and building a separate copy also needs disk space for Cargo artifacts. Build the ordinary version first as shown above. Omit `--trace` to run only the MCP portion. The script expects the repository build at the default path `target/release/pcbcraft`.

```bash
"$work/venv/bin/python" "$review/emc.py" "$work/wyniki" --trace
```

The EMC script measures the unmodified program through MCP and runs a separate diagnostic experiment through the CLI. For the latter, it copies the source to a temporary directory, adds instrumentation, and builds the copy. The instrumented version can skip one call to `copper.nh` via `REVIEW_OMIT_NH`. I used a previously built local copy with the same changes and verified that the modified files matched the generator. The trace results apply to that experiment. [EMC script](emc.py)

## Reading the results

| File | Contents |
|---|---|
| [boards.tsv](wyniki/boards.tsv) | Counts of footprints and of nets with pads, the `.bin` size, and three `pcbcraft board summary` CLI runs in fresh processes with an existing cache file |
| [runs.tsv](wyniki/runs.tsv) | MCP calls with timings, memory, bytes, and tokens. Rows group repetitions of the same request |
| [tokens.tsv](wyniki/tokens.tsv) | Tool catalog, two schema experiments, complete `SKILL.md` files from `dist/.skills`, and selected sections |
| [checks.txt](wyniki/checks.txt) | Data comparisons after shortening replies and changing how scripts iterate |
| [phases.tsv](wyniki/phases.tsv) | Rust function timings with the client and transport bypassed. Rows starting with `#` describe the size of the task |
| [emc-mcp.tsv](wyniki/emc-mcp.tsv) | Separate `EMCValidator` session and comparison of `enabled` with `tests.skipped` |
| [comparison.tsv](wyniki/comparison.tsv) and [windows.tsv](wyniki/windows.tsv) | Time and memory with one branch changed in the instrumented copy. The window trace gives the size and time of the solve for each expansion |

### Time and memory

- For the board summary, `first` starts a new session without `.pcbcraft`. `repeat` uses the same process with unchanged files. `disk` starts a new server with the existing `.bin` file. The system page cache remains available, so `disk` measures decoding and the remaining work for a cache hit on tmpfs.
- `median_ms` is the median of `n` consecutive runs. `samples_ms` records all samples in execution order. `n=1` is one observation. MCP timing starts when the prepared request is written and ends when the full response line arrives. It excludes session setup, Python response parsing, tokenization, and model time. CLI timing includes process startup and exit. Rust timings include dropping the returned value. Timings from separate processes describe separate runs.
- `rchar_B` is the difference in the server's `/proc/PID/io` counter for the first run, including stdio and other process reads. It counts bytes read by the process, including reads served from memory. `RSS_KiB` and `HWM_KiB` record current and peak resident memory for the whole server after the last run in each row. The peak includes earlier requests in that session. An allocator can retain memory for reuse.
- Each EMC CLI comparison runs in a separate process. `HWM_KiB` comes from `wait4`. CPU timings include multiple threads. Per-component windows can run concurrently, so their times add up to more than the wall-clock time. [Window timings](wyniki/windows.tsv)

### Tokens

- `blocks_B` separates text-block byte counts with `+`. `text_tok` sums `len(encode_ordinary(block))` for the first run's text blocks, including file notes. `params_tok` measures compact JSON for `{name,arguments}` with `cwd="/work"` held constant. CLI counts cover all of `stdout`. Script arguments are counted as sent by the reproduction script. Report examples wrap some lines for readability. Temporary paths, save timestamps, ordering, and diagnostic text can shift the count by a few tokens. [Reproduction script](repro.py)
- `ok` means the tool call succeeded. A script can successfully return a failed test as `ok:false` in its data. `fail` means the caller received a report containing failed tests. For `limit`, the server refused the reply. `text_tok` counts the error message, and `refused_KiB` is the size of the rejected text reported by the program, rounded down.
- For `tools/list`, I reserialize the `tools` array alone as compact JSON. The list depends on which simulators are available on the machine. A client may discover tools on demand, transform descriptions, truncate results, or cache context. Counts use `o200k_base` for text available to the agent and exclude conversation overhead, images, and reasoning tokens. Measuring the actual cost of a session requires client telemetry.

### Scope

The sequential tests cover project reads, geometry, netlists, scripts, validators, and documentation. Multi-client throughput, edits in an open KiCad session, image rendering, supplier latency, and external solvers were outside the benchmark scope. `net_dump` uses the local KiCad installation to build the netlist. The EMC runs measure code execution costs. Electrical correctness and standards compliance are outside the scope of this review.
