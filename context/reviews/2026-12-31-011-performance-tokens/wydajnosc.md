# Where pcbcraft spends time and memory

[Findings](README.md) · [Agent token costs](tokeny.md) · [Method and limitations](metoda.md)

The benchmarks use a `release` build. “Jetson” refers to the KiCad demo `jetson-agx-thor-baseboard`, whose PCB file is 84,806,775 B. Tables with repeated runs report medians. MCP timings are end to end. Rust function timings come from a separate process.

<a id="w1"></a>
## W1 · P1 · The inductance estimate dominates converter-loop runtime

[Unmodified server](wyniki/emc-mcp.tsv#L1-L3) · [Diagnostic experiment](emc.py#L97-L132) · [Comparison](wyniki/comparison.tsv) · [Window trace](wyniki/windows.tsv)

On Jetson, `tests_single_run` with `EMCValidator` and `format="json"` took **148.83 s** with only `pair-impedance` disabled from the default configuration. Peak resident memory was 4.90 GiB. The 290 KiB report exceeded the reply limit. The agent got a 139-token error message after the run. Faster computation would still leave the report delivery problem. [Report delivery](tokeny.md#t2)

On the second MCP call in the same session, I also disabled `converter-loop`. The server refused the 289 KiB report after 6.70 s. Both the work requested and the cache state differed.

To measure the cost of the estimate itself, I ran only `converter-loop` in two fresh CLI processes. I built a copy with instrumentation and a switch for one call. I ran each variant once. [Instrumentation and switch](emc.py#L20-L49)

| Instrumented variant | Wall time | User CPU time | Peak RSS | Exit code |
|---|---:|---:|---:|---:|
| `copper.nh` skipped | 3.741 s | 3.143 s | 1.40 GiB | 0 |
| `copper.nh` enabled | 107.758 s | 172.072 s | 4.96 GiB | 0 |

After removing **only the eight nH annotations** from the second JSON, the complete structures matched. The check computes the inductance for its description, then evaluates the loop length and the presence of a nearby small capacitor. The estimate provides diagnostic information. [Evaluation code](../../../crates/application/src/validate/emc/converter_loop.rs#L378-L401) · [Inductance estimate](../../../crates/application/src/validate/emc/converter_loop.rs#L472-L486)

**Source of the cost.** The current-path search rebuilds the network as the window expands. It can continue after finding a path to satisfy the convergence, distance, and board coverage criteria. It found a path at all six steps for U75. [Path search](../../../crates/application/src/field/inductance.rs#L397-L452)

| Window margin [mm] | Conductor pieces P | Loops L | Step time [s] |
|---:|---:|---:|---:|
| 6 | 1,283 | 596 | 1.935 |
| 12 | 1,550 | 683 | 2.196 |
| 24 | 3,225 | 1,546 | 4.276 |
| 48 | 7,293 | 3,501 | 10.657 |
| 96 | 15,764 | 7,178 | 38.960 |
| 192 | 16,731 | 7,529 | 45.333 |

The inductance matrix uses `8 × P²` bytes, or 2.09 GiB for the last window. Flux vectors and the loop table add more memory, including `8 × P × L` bytes for the vectors, or 0.94 GiB in this window. The code copies the table before the Cholesky decomposition, which is cubic in L. Independent converters run concurrently, so their timings can overlap. [Inductance matrix](../../../crates/domain/src/field/inductance/circuit.rs#L56-L71) · [Flux vectors and loop table](../../../crates/domain/src/field/inductance/circuit.rs#L124-L157) · [Table copy](../../../crates/domain/src/field/inductance/circuit.rs#L163-L180) · [Cholesky decomposition](../../../crates/domain/src/field/inductance/circuit.rs#L214-L229) · [Converter scheduling](../../../crates/application/src/validate/emc/converter_loop.rs#L58-L75)

**Proposal.** Make the nH diagnostic opt-in alongside the rule check. State when the estimate was skipped and how to request it. In the full mode, estimate matrix size before allocating, limit concurrency based on available memory, and check for cancellation between expansions. At this revision, MCP can acknowledge cancellation while code outside the interpreter continues to run. The first path is only a starting point for checking convergence of the nH estimate. [MCP cancellation](../../../crates/cli/src/commands/mcp.rs#L82-L98)

**Verification.** Compare both paths for a passing check, a warning, a missing capacitor, and an unrouted loop. In full mode, compare nH values and cases requiring window expansion. In the fast mode, expect zero solver calls and matching verdicts, thresholds, units, and baseline behavior. Pay particular attention to warnings containing nH because the baseline identifies findings by their text. Switching views could mark a known issue as new. Test memory-budget exhaustion and cancellation separately. [Baseline matching](../../../crates/application/src/validate/baseline.rs#L17-L21)

<a id="w2"></a>
## W2 · P2 · A subtest reported as skipped can still run the full analysis

[Configuration and assertions](emc.py#L56-L75) · [Measurements](wyniki/emc-mcp.tsv#L4-L6)

In a fresh process, I set `tests.skipped: [EMCValidator.return-path]`. After warming the server, I compared two configurations. Both returned 18 skipped checks, empty `findings`, and 627 tokens.

| Checks enabled by the EMC spec | Median of three calls |
|---|---:|
| All set to `enabled: false` | 278 ms |
| Only `return-path` enabled, with the project configuration marking it skipped | 3,023 ms |

The scheduler calls `validator.run` before matching skip entries against job labels. EMC checks `enabled`, runs checks including `return-path`, and returns completed rows as jobs. By then it has already examined the vias and may have copied the board to look for repairs. Jobs deferred through `Answer::Later` can avoid the work inside `job.run`. The behavior depends on the validator. [Scheduler](../../../crates/application/src/validate/scheduler.rs#L234-L269) · [EMC check selection](../../../crates/application/src/validate/emc/mod.rs#L260-L287) · [Return-path registration](../../../crates/application/src/validate/emc/mod.rs#L130-L134) · [EMC jobs](../../../crates/application/src/validate/emc/mod.rs#L377-L395) · [Via checks](../../../crates/application/src/validate/emc/return_path.rs#L59-L102) · [Board copy for repairs](../../../crates/application/src/validate/emc/return_path.rs#L256-L266)

**Proposal and test.** Match statically known labels earlier or defer the expensive work to the job function. Preserve spec validation, skip counts, reporting of unmatched names, order, and baseline behavior. In a call-count test, expect zero calls to `return_path::run` with the skip in place and one after removing it. Also test a configuration error and a deferred subtest.

<a id="w3"></a>
## W3 · P1 · Finding connections scales quadratically even on a straight track

[Function timings](wyniki/phases.tsv#L2-L6) · [Track generator](phases.rs#L26-L60) · [Two real nets](wyniki/phases.tsv#L17-L21) · [MCP results](wyniki/runs.tsv#L54-L57)

`net_dump` recomputes copper connections on each call. The size of the net changes the response time by more than an order of magnitude on Jetson, even with a warm cache. [`net_dump`](../../../crates/cli/src/commands/net.rs#L18-L36) · [Copper connection lookup](../../../crates/application/src/net/dump.rs#L22-L28)

| Net | Pins | Segments and arcs | Vias | Connections returned | `direct_connections` | `net_dump` via MCP |
|---|---:|---:|---:|---:|---:|---:|
| `/CSI/CAM0.CSI2_CLK+` | 2 | 111 | 2 | 1 | 0.758 ms | 144.5 ms |
| GND | 1,229 | 1,125 | 1,405 | 261 | 2,675.9 ms | 2,425.2 ms |

The function and MCP timings come from separate series. The raw samples show the variation on GND. I also used a synthetic `SIG` net to measure scaling. It is always 100 mm long, with one layer, two pads represented by their centers, zero vias, and one returned connection. I varied only the segment count.

| Segments | 500 | 1,000 | 2,000 | 4,000 | 8,000 |
|---|---:|---:|---:|---:|---:|
| Median [ms] | 3.233 | 12.330 | 48.942 | 192.770 | 768.393 |

Doubling the segment count takes 3.8 to 4.0 times as long. Graph construction scans vias for each node and all nodes and pads for each straight segment. Attaching pads also visits every node. The segments × nodes term alone accounts for the scaling seen on `SIG`. [Graph construction](../../../crates/domain/src/net/direct.rs#L149-L232) · [Pad attachment](../../../crates/domain/src/net/direct.rs#L18-L42)

**Proposal and test.** Use a spatial index to find candidates on each layer of a net. Account for copper reach and the `JOIN_MM` tolerance, then keep the exact geometry test and the ordering of points along the track. Compare complete sets of connection pairs against the current algorithm. Include a T-junction, an arc, contact with a via annulus, a repeated pad number, a track crossing a pad outline away from the center, and a third pad that splits a direct connection. Repeat the `SIG` series and measure index memory.

<a id="w4"></a>
## W4 · P2 · A netlist cache hit still reads over 100 MiB

[Server results](wyniki/runs.tsv#L54-L59) · [Function timing](wyniki/phases.tsv#L17)

The first `net_dump` for a small Jetson net took 3.46 s. Later calls took about 145 ms, while the connection algorithm took under 1 ms. The main reply was 168 B, and the server's `rchar` showed 107,504,139 B read, or 102.5 MiB. `NetNames` in JSON recorded nearly the same number of bytes read. In a separate test, `load_graph` took 152 ms with the cache file in place. `rchar` includes reads served from memory.

Before loading the cache, the program reads and parses the sheet hierarchy and hashes the files, including the entire PCB. `NetCache::load` decodes the record and rebuilds the nets. The adapter for tests calls the same function. [Cache lookup](../../../crates/kicad/src/net/load.rs#L27-L51) · [Sheet traversal and file hashing](../../../crates/kicad/src/net/load.rs#L112-L136) · [Net cache](../../../crates/kicad/src/net/cache.rs#L43-L57) · [Test adapter](../../../crates/kicad/src/fabrication.rs#L277-L282)

**Proposal and test.** Start by sharing an immutable graph within one test run. In an MCP session, cache the dependency list and check it for changes before reuse. Keep the base graph separate from `use_direct_links`, which changes the selected net. Test two unchanged queries, an edit to a nested sheet, adding and removing a sheet, and changes to the project, board, variant, and cache version. Check results and read counts, and verify that modified connections stay local to the query.

<a id="w5"></a>
## W5 · P1 · Scripts repeatedly scan the entire geometry

[Script variants](repro.py#L29-L43) · [Script modification and comparison](repro.py#L253-L269) · [Timings and sizes](wyniki/runs.tsv#L67-L73) · [Assertions](wyniki/checks.txt#L5-L7)

`Board.shapes` validates names and visits every shape on each call. A net filter also builds a vector of names from the shapes during validation. With N single-net queries and S shapes, the work is proportional to N × S. The bundled `cap-loops.rhai` script follows the same pattern by fetching pads separately for each capacitor. [`Board.shapes`](../../../crates/cli/src/script/board.rs#L522-L543) · [Shape selection](../../../crates/application/src/geometry/shapes.rs#L30-L83) · [Net validation](../../../crates/application/src/geometry/dump.rs#L97-L110) · [Bundled example](../../../dist/.skills/pcbcraft/scripts/cap-loops.rhai#L59-L71)

| Task on Jetson | Separate filters | Grouped once | Speedup | Reply tokens in both versions |
|---|---:|---:|---:|---:|
| Track counts by net | 5,103 ms | 118 ms | 43.1× | 18,165 |
| `cap-loops` for U7 | 1,925 ms | 171 ms | 11.3× | 319 |
| `cap-loops` for U65 | 2,027 ms | 240 ms | 8.4× | 856 |

The first run also includes nets with no tracks. The resulting map covers 1,387 nets and 22,151 shapes of type `track`. For the other two runs, I changed how the script copy gathered pads on the outer layers. The primary reply was byte-for-byte identical for each pair. The speedup kept the token count unchanged. Agents can further reduce the reply by selecting the nets they need.

**Proposal and test.** Update the bundled example first and document grouping in the scripting guide. Then test a lazily built index of shape IDs by net, component reference, and source. Preserve board order, repeated pad numbers, the distinction between an unknown name and an empty result, and filters combined with a window. Compare timings and memory across a series of queries and compare with the cost of a single filter on a small board. Building the entire index can cost more than a scan for one component.

<a id="w6"></a>
## W6 · P2 · A refused geometry dump uses hundreds of MiB before the limit check

[MCP calls](wyniki/runs.tsv#L25-L31) · [Rust phase timings](wyniki/phases.tsv#L22-L25) · [Benchmark code](phases.rs#L105-L122)

On CM5 Minima, the server refused the full `geometry_dump` at 10,384 KiB. After the small-window queries, the first full request took 494 ms and the subsequent median was 291 ms. Peak process RSS increased from 35,472 to 435,388 KiB. RSS after serving the request was 355,108 KiB. The PCB file is 3,382,011 B. This is a measurement of process memory, which can include memory kept by the allocator.

| Separate operation on loaded geometry | Median over 5 runs | Text length excluding final LF |
|---|---:|---:|
| `dump_json` and dropping the value tree | 192.7 ms | — |
| Pretty-printing and dropping the text | 70.9 ms | 35,746,024 B |
| Compact serialization and dropping the text | 29.5 ms | 10,633,822 B |

`dump_json` creates a value tree of layer geometry, including descriptions of outlines. `Product::json` prepares both text forms up front. `Outcome::serialized` also builds both texts and the tree to retain the struct's field order. Rhai uses only the value from `Product::Data`. MCP chooses the text it needs and checks its length at the end. [`dump_json`](../../../crates/application/src/geometry/dump.rs#L113-L134) · [Layer geometry](../../../crates/application/src/geometry/dump.rs#L172-L186) · [Outline descriptions](../../../crates/application/src/geometry/dump.rs#L203-L268) · [`Product::json`](../../../crates/cli/src/commands/output.rs#L493-L512) · [`Outcome::serialized`](../../../crates/cli/src/commands/output.rs#L317-L330) · [Rhai conversion](../../../crates/cli/src/script/convert.rs#L20-L28) · [MCP delivery](../../../crates/cli/src/commands/output.rs#L399-L427)

**Proposal and test.** Generate only the format the recipient uses. For large MCP dumps, serialize items into a bounded buffer and stop when it runs out of space. Return a limit error with a supported alternative and keep the JSON payload intact whenever one is returned. Stream file output. Delaying formatting still leaves the cost of building the value tree. In fresh processes, compare peak memory and timings for a small window, a full dump, a file target, and a script that reads one field. Verify field order, numeric precision, file completeness, and explicit `inline` behavior. [Inline output](tokeny.md#t3)

<a id="w7"></a>
## W7 · P2 · Loading different views for the first time parses the same PCB repeatedly

[Server comparison](wyniki/runs.tsv#L2-L41) · [File sizes and CLI timings](wyniki/boards.tsv) · [Function timings](wyniki/phases.tsv#L7-L16)

Keeping an MCP session open is worthwhile. The in-process cache yields a clear speedup for repeated calls on unchanged files. The table shows `board_summary` times in ms. The first two timing columns are single calls. The last is the median of five repeats in the first process.

| Project | New process without cache | New process with `.bin` | Same process |
|---|---:|---:|---:|
| two-resistors | 1.26 | 1.01 | 0.16 |
| StickHub | 25.19 | 6.05 | 0.73 |
| CM5 Minima | 71.74 | 13.91 | 1.13 |
| video | 129.18 | 24.60 | 3.00 |
| Jetson, time to refusal | 1,998.52 | 207.05 | 14.80 |

The first Jetson read reached 1,406,524 KiB peak RSS and recorded 169,666,421 B of process reads. A new server with the cache file already present peaked at 408,952 KiB. On a cache miss, `load_cached` reads the bytes to compute a hash, then reads the text to parse it. In a separate measurement, `load_cached` alone took 143 ms with a cache file and 0.058 ms on an in-memory repeat. [Geometry cache](../../../crates/kicad/src/geometry/cache.rs#L41-L86) · [File hashing](../../../crates/kicad/src/geometry/cache.rs#L214-L219)

The `BoardSource` adapter uses separate caches. After first loading geometry from `.bin`, the first calls in that same process took 1,433 ms for `load`, 580 ms for `facts`, 935 ms for `footprints`, and 617 ms for `tracks`. Repeats took about 0.003 ms apiece. Geometry, facts, footprints, and tracks each call `board_sexp` independently. The EMC validator loads the first three views. [`BoardSource`](../../../crates/kicad/src/fabrication.rs#L210-L241) · [Geometry](../../../crates/kicad/src/geometry/mod.rs#L45-L48) · [Board facts](../../../crates/kicad/src/geometry/facts.rs#L11-L13) · [Footprints](../../../crates/kicad/src/geometry/footprints.rs#L19-L21) · [Tracks](../../../crates/kicad/src/geometry/mod.rs#L115-L120) · [EMC validator](../../../crates/application/src/validate/emc/mod.rs#L341-L350)

**Proposal and test.** Hash and parse the same read buffer when rebuilding the cache. For tasks that use multiple views, parse the file once, build the needed representations, and release the parse tree. Keep lazy loading for requests needing a single view. Geometry with clearance rules applied and raw `BoardSource::load` have different semantics. Verify both after changes to `.kicad_pcb`, `.kicad_pro`, and `.kicad_dru`. Test with cache writes disabled and measure peak memory. Also measure the first call after a project edit, a common case in agent workflows.
