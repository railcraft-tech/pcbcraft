# pcbcraft performance and agent token usage review

December 31, 2026 · `c7b0c0fab67052bc12cbd52a3755e1a48080eed5` · [Time and memory](wydajnosc.md) · [Tokens and Rhai examples](tokeny.md) · [Method and reproduction](metoda.md) · [Measurement results](wyniki/)

**The first priority is to give the agent concise answers and access to the full data from the same run.** On the largest board, `board_summary` hit the MCP limit during the initial project inspection. In another run on that board, the server spent 148.8 s on EMC checks and returned only an error saying the report was too large. To retrieve it, the agent would have to change how it requests the results and run the test again.

## Priorities

The review covers 13 findings. P1 covers blocked routine tasks and high measured costs on real boards with an identified cause. P2 covers recurring costs, inconsistencies, and edge cases. P3 depends on how the client integrates with MCP. Each finding includes evidence, source locations, and a proposed regression test.

| Priority | Proposed change | Main observation |
|---|---|---|
| P1 · [T1](tokeny.md#t1) | Add a compact board view and a way to look up names | The server returned 29,157 tokens for `video` and refused the Jetson reply. A script returned the outline, layers, and counts in 80 and 121 tokens respectively |
| P1 · [T2](tokeny.md#t2) | Return a test summary and let callers save the full report from the same run | `NetNames` returned 26,221 tokens with no new findings. Checking the change took 123 tokens. The `RoutingAngles` JSON exceeded the limit |
| P1 · [W1](wydajnosc.md#w1) | Make inductance estimates optional and cap solver memory | The isolated `converter-loop` took 107.8 s with estimates and 3.7 s without them. The only JSON differences were eight nH annotations |
| P1 · [W5](wydajnosc.md#w5) | Group shapes once in scripts, then consider an index in the engine | The modified `cap-loops.rhai` ran 11.3× and 8.4× as fast for U7 and U65, with identical output |
| P1 · [W3](wydajnosc.md#w3) | Use nearby copper as the candidate set for contact tests | Warm `net_dump` for GND took 2.43 s. Doubling the number of segments in a straight track roughly quadrupled the time to find connections |
| P2 · [T3](tokeny.md#t3), [T4](tokeny.md#t4), [W6](wydajnosc.md#w6) | Make `inline` consistent, cap notes, and generate only the output format in use | The same data took 29,368 or 55,534 tokens. The stress test sent over 300 KiB of MCP notes. The full CM5 dump reached 425 MiB peak RSS before the server refused it |
| P2 · [W2](wydajnosc.md#w2) | Skip expensive subtests before analysis | With 18 checks reported as skipped, `return-path` in `tests.skipped` took 3,023 ms versus 278 ms with `enabled: false` |
| P2 · [W4](wydajnosc.md#w4), [W7](wydajnosc.md#w7) | Share the net graph and PCB parsing within a task | A query for one net reread 102.5 MiB. Different views of the same board invoke the parser and cache their results separately |
| P2 · [T5](tokeny.md#t5) | Resolve method links in `script_api` | The link to `.pad` fetched the entire `Board` page, which took 10,006 tokens |
| P3 · [T6](tokeny.md#t6) | Measure how many tool schemas the model actually sees | The catalog of 52 tools took 19,051 tokens. The cost in a conversation depends on the client |

## What an agent can do at the reviewed revision

- **Keep one MCP session open with a `release` build.** The first `video` summary took 129 ms. The median for subsequent calls in the same process was 3 ms. When the net or component name is known, query it directly.
- **Return the fields needed for the decision.** Retrieving the same fields for C1–C10 took 2,536 tokens across ten queries and 349 in one script. Factoring in the first API index lookup brought the script to 2,048 tokens. For a single component, the direct tool is simpler. [C1–C10 benchmark](tokeny.md#sesja)
- **Save large reports on the first run.** The Rhai example saves the complete JSON and returns the status, counts, and a sample of errors. Read the test status from the script's data. For geometry, narrow the area and use filters. Omit `output="inline"` when retrieving JSON over MCP at this revision. [Rhai example](tokeny.md#t2)

## Evidence and scope

I measured five local projects, including four KiCad 10.0.9 demos, and a synthetic net of fixed length. The tables cover 163 `tools/call` requests including repeats, and 21 separate Rust operations. The main reproduction script makes actual CLI and MCP calls. The Rust probe isolates individual functions, and the EMC experiment compares runs of the unmodified program with a separate instrumented copy. The review used temporary copies for the experiments. [Main script](repro.py) · [Rust probe](phases.rs) · [EMC experiment](emc.py)

The results apply to the machine and operations tested. The long EMC runs are single observations. Token counts measure text with `o200k_base`. Client-side telemetry would be needed to measure actual usage and billing. [Method, limitations, and reproduction](metoda.md)
