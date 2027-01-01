# How much context pcbcraft uses

[Findings](README.md) · [Time and memory](wydajnosc.md) · [Method and limitations](metoda.md) · [Raw MCP results](wyniki/runs.tsv)

Counts use `o200k_base` and include both MCP text blocks unless noted otherwise. Arguments, tool schemas, and documentation are measured separately. **Refused** means the agent receives an error and has to change the request. The count in that case covers the error message alone.

<a id="t1"></a>
## T1 · P1 · The recommended first query returns the entire board inventory

[MCP guide](../../../docs/MCP.md#L13) · [pcbcraft skill](../../../dist/.skills/pcbcraft/SKILL.md#L109) · [Tool definition](../../../crates/cli/src/commands/mod.rs#L116-L125) · [Benchmark](repro.py#L207-L250)

All three sources tell the agent to start with `board_summary`. The implementation computes details for every footprint and every net with pads. The tool accepts file selection arguments. The generic limit message suggests `window`, `net`, and `output`, which this tool cannot use. [Implementation](../../../crates/application/src/geometry/summary.rs#L15-L87) · [Arguments](../../../crates/cli/src/commands/geometry.rs#L422-L445) · [Limit message](../../../crates/cli/src/commands/output.rs#L416-L427)

| Project | Footprints / nets | MCP `board_summary` | CLI `board summary` | MCP outline, layers, and counts |
|---|---:|---:|---:|---:|
| two-resistors | 3 / 2 | 396 | 577 | 70 |
| StickHub | 94 / 47 | 8,599 | 13,485 | 71 |
| CM5 Minima | 112 / 220 | 13,331 | 20,476 | 95 |
| video | 189 / 588 | 29,157 | 44,666 | 80 |
| Jetson AGX Thor | 1,125 / 1,387 | refused at 323 KiB | 200,517 | 121 |

[CLI and counts](wyniki/boards.tsv) · [MCP results](wyniki/runs.tsv#L2-L41)

On Jetson, the agent waits 2 s and gets a 98-token error message. Reading all of `stdout` from the CLI as a workaround yields 542,736 B. Four fields are enough to size up the task. The last column shows actual output from the following Rhai script, checked against the CLI on all five projects.

```rhai
let b=board(); [b.outline,b.layers,b.parts.len,b.nets.len]
```

`script_run` took 35 tokens for its arguments versus 13 for `board_summary`. When the name is known, call `geometry_find_symbol` or `board_rules` directly. On the four larger boards, GND rules took 247–471 tokens. The script returns counts, so looking up names requires additional fields. The savings are in context usage. The Board property accessor still builds and caches the full summary on the first read, then clones the requested field. On `video`, the script took 4.93 ms and the direct MCP call took 3.00 ms with the cache warm. [Board property accessor](../../../crates/cli/src/script/board.rs#L497-L503)

**Proposal.** Add a compact board view with the outline, layers, counts, and file metadata. Generate it without constructing the full JSON arrays. Provide filtering, pagination, and a next-page indicator for name lookups. Update the guidance in all three sources together and have the limit message suggest supported arguments. Keep the existing full view available.

**Verification.** On all five inputs, compare the outline, layers, counts, `board`, `savedSecondsAgo`, and `openInKicad` against the full view. I propose a budget of 500 tokens including notes for this test. Concatenating the pages should reproduce the names in the same order without duplicates or gaps. Invalidate the continuation if the board changes between pages.

<a id="t2"></a>
## T2 · P1 · A run with no new findings costs 26,000 tokens and a larger report is refused

[Benchmark and assertions](repro.py#L287-L317) · [Timings, token counts, and refusals](wyniki/runs.tsv#L58-L66) · [Finding counts](wyniki/checks.txt#L2-L4)

| Task on Jetson | `human` | `json` | Selected fields via Rhai |
|---|---:|---:|---:|
| `NetNames`, 883 tests, 168 failures | 18,704 | 34,258 | 237 |
| `NetNames` after saving a baseline, with the project unchanged | — | 26,221 | 123 |
| `RoutingAngles`, 149 tests, 1,465 findings | 47,391 | refused at 443 KiB | 318 |

The baseline comparison removes known findings. The report still includes individual test rows. In the second row of the table, `tests` has 883 entries and `findings` is empty. All 168 issues were already known, and the set of issues stayed the same. I compared `ok`, `summary`, `baseline`, `findings`, `broken`, and `missing` with the original. Matching those fields was enough to assess the change. The two calls took 147 and 149 ms respectively. [Baseline comparison](../../../crates/application/src/validate/baseline.rs#L124-L155) · [Report construction](../../../crates/application/src/validate/report.rs#L114-L178)

For the first and third rows, the script saves the full report to a file and returns the status, counts, and up to two errors. Three `RoutingAngles` tests failed and 146 had warnings. Reviewing all findings requires reading the saved report. For `NetNames`, I verified that the entire saved JSON matched the direct reply. For `RoutingAngles`, I checked the counters and finding count against the file.

```rhai
let r = tests_single_run(#{type_name:"RoutingAngles",
    spec:#{project:"jetson-agx-thor-baseboard.kicad_pro"}});
write_text("report.json", to_json(r));
#{ok:r.ok, summary:r.summary, all:r.findings.len,
  errors:r.findings.filter(|f| f.severity=="error").extract(0,2)}
```

The example writes `report.json` to the working directory. The benchmark used a temporary directory. In a project, choose an unused path to avoid replacing an existing file. **Read `r.ok`** for the test status. The tool call can succeed when the data reports a test failure. `r.ok` was false in both cases.

At the reviewed revision, `tests_run` and `tests_single_run` have no output path for the full JSON. `junit_xml` on the former leaves the console output in place. The runner also builds the console text before selecting JSON. A refusal after a long EMC run is particularly costly because retrieving the data can require repeating the calculation. [Tool definitions](../../../crates/cli/src/commands/mod.rs#L497-L558) · [Console capture](../../../crates/cli/src/commands/tests_cmd.rs#L296-L326) · [JSON output](../../../crates/cli/src/commands/tests_cmd.rs#L360-L390) · [EMC benchmark](wydajnosc.md#w1)

**Proposal and test.** Provide a summary mode and let callers save the full JSON in the same run. Return the exit code, status, baseline counts, finding count, a sample ordered by severity, the number of omitted records, and the path. Distinguish passed, skipped, no result, and configuration error. Check that the exit code, `isError`, and fields match the full report for each case, including after a baseline change. Exercise write failures and make sure retrieving details leaves the validator's invocation count unchanged.

<a id="t3"></a>
## T3 · P2 · Explicit `output="inline"` nearly doubles the token cost of geometry JSON

[Benchmark](repro.py#L223-L230) · [Replies](wyniki/runs.tsv#L26-L29) · [MCP contract](../../../docs/MCP.md#L7-L9)

| Window on CM5 Minima | Omitted `output`, data bytes / reply tokens | `output="inline"`, data bytes / reply tokens |
|---|---:|---:|
| `83-85x53-55` | 73,404 / 29,368 | 255,433 / 55,534 |
| `83-86x53-56` | 90,617 / 36,230 | refused at 306 KiB |

The parsed objects in the first pair are equal. Selecting `inline` takes the file output path, which adds indentation. MCP selects compact text for `Product::Data` and copies the preformatted text for a file. An area of just 2 × 2 mm can fill a substantial share of the context. At this revision, omit `output` when fetching geometry JSON through MCP. Start with `net` or `layer` filters, or request the result of a specific operation. [Output target selection](../../../crates/cli/src/commands/geometry.rs#L668-L694) · [MCP delivery](../../../crates/cli/src/commands/output.rs#L44-L60) · [File attachment](../../../crates/cli/src/commands/output.rs#L122-L124)

**Proposal and test.** Use the same JSON output path for both inline MCP variants. Both should fit the limit on both windows and produce identical data blocks. Test formatted file output, the CLI, images, and Rhai file objects separately.

<a id="t4"></a>
## T4 · P2 · The text limit leaves the second reply block uncapped

[Stress test](repro.py#L202-L204) · [Measurement](wyniki/runs.tsv#L13)

`script_run` returned `42` with a newline. That is **3 B of data and 313,650 B of notes, totaling 97,902 tokens**. MCP treated the call as successful. The stress test deliberately compares 2,100 consecutive numbers with text. Its result shows the size of the edge case.

Each type warning includes the current value. The deduplication set matches exact strings, so each distinct example grows the notes buffer. The 256 KiB limit applies only to `stdout`. The server sends `stderr` as well. [Type warnings](../../../crates/cli/src/script/compare.rs#L68-L86) · [Notes buffer](../../../crates/cli/src/script/mod.rs#L286-L296) · [Text limit](../../../crates/cli/src/commands/output.rs#L399-L427) · [Server response](../../../crates/cli/src/commands/mcp.rs#L109-L116)

**Proposal and test.** Group notes as they are generated by cause and script location. Show a few example values and a count of the remainder. Reserve space for status, errors, and warnings about unsaved board edits. Check the combined UTF-8 size at the boundary, when notes alone exceed it, and when two smaller blocks exceed it together. When a tool returns JSON, the first block should stay valid JSON. A default record limit is useful even with a shared byte limit, as T3 illustrates.

<a id="t5"></a>
## T5 · P2 · A link to one method fetches the whole API page

[Requests and comparison](repro.py#L186-L201) · [Replies](wyniki/runs.tsv#L5-L12) · [Documentation sections](wyniki/tokens.tsv#L5-L20)

| `script_api` request | Reply tokens |
|---|---:|
| Index | 1,686 |
| `Board` or `Board.md#padreference-number` | 10,006 |
| `Board` with `format="json"` | 561 |
| `Draft` | 16,911 |
| `SchematicDraft` | 8,054 |
| `tools` | 19,847 |
| `geometry_check` | 421 |

The link parser discards the fragment after `#`. The generator returns the page with its signatures, or the arguments of every tool for `tools`. Both `Board` replies were identical. The `.pad(...)` documentation section alone took 43 tokens when extracted locally. The JSON form gives metadata. The full text also includes examples and explanations. [Link parser](../../../crates/cli/src/script/guide.rs#L93-L100) · [Help generator](../../../crates/cli/src/script/api.rs#L685-L730)

The scripting guide recommends reading the index once. The full `pcbcraft` and `pcbcraft-scripting` files in `dist/.skills` take 8,689 and 9,117 tokens. The `Geometry` and `Rules` sections take 743 and 1,570 respectively. Some sessions need only part of each guide. Reading an excerpt can omit important conditions. [Scripting skill](../../../dist/.skills/pcbcraft-scripting/SKILL.md#L22)

**Proposal and test.** After reading the index, query the tool by name. Support looking up a section with its overloads and a link to the full page. Add tests for `.pad`, `.pads`, an unknown anchor, a guide link, and a full page. Keep file-state rules, side effects, and result interpretation in the main instructions. Make longer examples available on demand.

<a id="t6"></a>
## T6 · P3 · Catalog cost depends on how the client loads tools

[Local experiment](repro.py#L172-L185) · [Results](wyniki/tokens.tsv#L1-L4)

The server filters definitions based on available simulators, then sends every available definition. On this installation, 52 schemas take 80,410 B and 19,051 tokens. The registry already uses `OnceLock`. The context cost depends on which schemas the client passes to the model and how it caches them. [Tool discovery](../../../crates/cli/src/commands/mcp.rs#L42-L66) · [Registry](../../../crates/cli/src/commands/mod.rs#L90-L94)

Two experiments outside the server used the received `tools` array to estimate the size of possible changes.

- Removing only the repeated `cwd` description while keeping its type and required status gives 18,167 tokens, a saving of 884. The server also provides that information at initialization. Whether the client displays it varies. [Shared `cwd` description](../../../crates/cli/src/commands/mod.rs#L1045-L1060)
- Selecting `board_summary`, `board_rules`, `geometry_find_symbol`, `geometry_check`, `geometry_find_free`, `script_api`, and `script_run` gives 2,450 tokens. This is an example of a smaller catalog for geometry work.

**Proposal and test.** First measure how many definitions the target client includes in the conversation. If it loads all of them, test on-demand discovery or an optional server profile. Keep the full catalog as the default. Before shortening descriptions, check the frequency of invalid calls, tool selection, use of absolute `cwd`, and access to the required functions.

<a id="sesja"></a>
## Token cost of an agent task

[C1–C10 benchmark](repro.py#L272-L284) · [All calls](wyniki/runs.tsv#L42-L53) · [Result verification](wyniki/checks.txt#L1)

The task on StickHub was to collect the reference, location, and ordered list of pad nets for ten specified capacitors. Both approaches used a warm server. The totals exclude the common setup call to `board_rules`.

| Approach | Arguments | Replies | Total | Call time |
|---|---:|---:|---:|---:|
| 10 × `geometry_find_symbol` | 190 | 2,346 | 2,536 | 1.119 ms |
| 1 × `script_run` | 86 | 263 | 349 | 2.709 ms |
| `script_run` including the first index lookup | 99 | 1,949 | 2,048 | — |

```rhai
let b=board(); let rows=[];
for r in ["C1","C2","C3","C4","C5","C6","C7","C8","C9","C10"] {
    let p=b.part(r);
    rows.push([r,p.at,p.pads.map(|x| x.net)]);
}
rows
```

The script returned exactly the required fields. With the API already known, it used 86% fewer tokens per task. The server took about 1.6 ms longer. The timings cover time on the server and exclude model decisions. Charging the full `pcbcraft-scripting` file and index to the script approach would add 10,816 tokens once. At the same reply sizes, the savings would cover that cost on the fifth batch. This scenario assumes the instructions are reused.

The format also matters for direct calls. For GND, `net_dump` took 7,979 tokens in the human-readable format and 41,565 in JSON, with both runs around 2.4 s. The shorter format can suffice for a quick inspection. For calculations, keep the structured data and return the result of the operation to the agent. Computing the connections is a separate cost. [GND results](wyniki/runs.tsv#L56-L57) · [Connection analysis](wydajnosc.md#w3)
