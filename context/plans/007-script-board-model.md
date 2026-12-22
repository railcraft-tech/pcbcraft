# Script board model, drafts, and a feedback loop

Status: scope decided on 2026-12-22 (see [Decisions](#decisions)). Phases 1 to 3 were implemented on 2026-12-22 (see the results of [phase 1](#phase-1-results), [phase 2](#phase-2-results), and [phase 3](#phase-3-results)). Phase 4 is not started.

The questions:

1. Should scripts load data once and work on it with methods, instead of calling tools that start cold every time?
2. Should a script be able to add tracks, vias, and footprints to a model of the board and render the result, so an agent can show one or several suggested solutions?
3. Should an agent get feedback while it routes, every few pieces of copper?

## Verdict

| Idea | Verdict | Reason |
|---|---|---|
| Speed up the geometry itself | **Do first** | This is where the time goes. A track check takes 25 ms, and 26 of 27 ms in the direct measurement is distance to pours. |
| `Board` object with methods | **Do** | Shorter scripts, one consistent state of the board, and filters that do not turn a whole layer into maps. It is not a parsing speed-up: the parsed board is already shared. |
| `Draft`: proposed copper over the board | **Do, the main feature** | Today `geometry_check` sees only the saved board, so a second track cannot see the first. |
| Several variants, compared and shown | **Do** | Cheap once drafts exist: a copy, a table, and a picture of each. |
| Feedback every few pieces | **Do, inside the script and between calls** | The script checks each step itself. A saved draft lets the next call continue. |
| Final check of a draft by KiCad | **Do** | Tried by hand on a scratch copy, and it works. |
| Moving a footprint in a draft | **Do, after tracks and vias** | Useful for placement, and the geometry is already parsed. |
| Adding a new footprint from a library | **Later** | Needs a net for every pad and a real courtyard check. |
| Path search for one connection | **Later, only if needed** | Needs checks far faster than 1 ms. |
| Instructions for agents on writing these scripts | **Do, with every phase** | Scripts are the only way to this feature, so the skill is part of it. |
| Writing an accepted draft to the board | **Not now** | A draft guides the agent and shows the user a proposal. Editing through the KiCad API may come later. |
| MCP tools for drafts | **Reject** | Scripts are enough for detailed, iterative work. |
| Live conversation with a running script | **Reject** | One MCP call has one answer. Saved drafts give the same loop. |
| Full autorouter | **Reject** | A different product. |
| KiCad render or DRC after each step | **Reject** | 4 s and 9 s a step, and the render hides the proposal. |

## What was measured

Test board A: 6 copper layers, 217 nets, 216 footprints, 7224 shapes, 18 pours with 67,272 edges, a 3.2 MB board file. Release build unless noted. Millisecond timings are the best of three runs and vary by about 10 %; pictures, KiCad runs, and the debug column were timed once.

### Loading is already shared

| Step | Time |
|---|---|
| Parse the board text | 88 ms |
| Compute the clearance outlines | 220 ms |
| Get the same board again in one process | 0.03 ms |
| Read `.kicad_pro` and its rules, on every call | 0.4 ms |
| A whole `geometry_find_symbol` call from a script | 0.55 ms |

`Memo` keeps the parsed board for a script run and between MCP calls. An object that only avoids loading would save about 0.5 ms per call.

### Where the time goes

| Call in a script | Release | Debug (one run) |
|---|---|---|
| `geometry_check`, track | 25 ms | 105 ms |
| `geometry_check`, via | 5.8 ms | 51 ms |
| `geometry_is_occupied` | 27 ms | 92 ms |
| `board_rules` | 2.0 ms | 12 ms |
| `geometry_dump` of `F.Cu`, whole board | 434 ms | 3255 ms |
| `geometry_dump` to PNG, whole board | 4.6 s | not measured |
| the same with `output: "inline"` | 1.3 s | not measured |
| `export_2d` (KiCad) | 3.9 s | not measured |
| `board_unrouted` (KiCad DRC) | 8.8 s | not measured |

1. **The MCP server that was running is a debug build.** `~/.local/bin/pcbcraft` is a link to `target/debug/pcbcraft`. A release build is about 3 to 9 times faster on these calls, with no code change. `make install` replaces the link.
2. **Pours dominate the track check.** The same check takes 27 ms with pours and 2.4 ms without. `path_path` in `separation.rs` compares every edge with every edge.
3. **Net-class patterns are compiled on every lookup.** `net_rule` takes 0.85 ms with 14 patterns, over a third of a check without pours.
4. **A dump pays for conversion.** Of 434 ms, 270 ms builds the JSON. Most of the rest turns it into script maps. Counting the pads of one net needs neither.
5. **Some readers bypass the memo.** `net_dump` parses all tracks again (69 ms), although `BoardSource::tracks` has a memo. `board_unrouted` reads the items again (66 ms) and runs a new DRC even when no file changed.
6. **Pictures in scripts are drawn at 4096 px** and then shrunk to 2048 px when emitted.

A prototype that skips pour edges out of reach took the pour distance from 26 ms to 1 ms. On 164 random track and pour pairs, 28 of them with a gap within reach, no answer differed by more than 1 µm.

## Phase 1: faster without any new API

Every existing tool, script, and validator that uses these paths gains.

| # | Change | Where | Size |
|---|---|---|---|
| 1 | Run a release build as the MCP server. Say so in `docs/MCP.md`. Consider `opt-level = 2` for `domain`, `application`, and `kicad` in the dev profile, as `render` already has. | build | S |
| 2 | In `path_path`, skip an edge pair whose boxes are farther apart than the best gap so far. The result stays exact and callers do not change. Measure again; add a per-pour edge index only if this is not enough. | `domain/geometry/separation.rs` | S |
| 3 | Find where `is_occupied` spends its 27 ms, probably its rays against the same pours, and apply the same idea. | `application/geometry/occupied.rs` | S |
| 4 | Compile net-class patterns once per rule set. | `domain/geometry/clearance.rs` | S |
| 5 | Use the track memo in `net_dump`, and add one for `board_items`. | `cli/commands/net.rs`, `kicad` | S |
| 6 | Keep the last DRC and KiCad render in memory, keyed by the state of every file they read. DRC reads the board, `.kicad_pro`, `.kicad_dru`, and all schematic sheets. | `kicad/fabrication.rs` | M |
| 7 | Draw script pictures at 2048 px unless the script asks for more. | `cli/script/tools.rs` | S |

Target: a track check under 2 ms on test board A. `make test-kicad` already compares `geometry check` with KiCad on 165 places and guards items 2 and 4.

### Phase 1 results

Same board, calls from a script, before and after:

| Call | Release before | Release after | Debug before | Debug after |
|---|---|---|---|---|
| `geometry_check`, track | 25 ms | 2.3 ms | 105 ms | 5.2 ms |
| `geometry_check`, via | 5.8 ms | 3.1 ms | 51 ms | 6.1 ms |
| `geometry_is_occupied` | 27 ms | 10 ms | 92 ms | 19 ms |
| `board_rules` | 2.0 ms | 0.8 ms | 12 ms | 4.6 ms |
| `geometry_find_symbol` | 0.55 ms | 0.1 ms | too noisy | 1.3 ms |
| second `board_unrouted`, nothing changed | 9 s | no measurable time | | |

Two direct measurements outside scripts also changed a lot: the distance report with all objects went from 708 ms to 9 ms, and computing the clearance outlines after a board change from 212 ms to 16 ms.

Old and new code were compared on the same board at random places: 1,083 answers of `check`, `is_occupied`, `find_free`, the distance report, and a window dump. Every one was identical. `make test-kicad` passes.

What came out differently from the table above:

- **Item 1:** the debug profile now optimises `domain`, `application`, and `kicad` (`opt-level = 1`). Rebuilding after an edit takes as long as before.
- **Item 2:** no per-pour index was needed. The track check is slightly over the 2 ms target when called from a script and slightly under it when measured directly.
- **Item 6:** only the missing connections of a DRC are kept, for `board_unrouted`. Other findings depend on symbol and footprint libraries, and a render on 3D models. pcbcraft does not see those change, so a kept answer could be wrong. A DRC test and `export_2d` always run KiCad.
- **Item 7:** dropped. `Image.md` promises that `.save()` keeps the full size, and a smaller default would break that. The skill and the guide recommend `output: "inline"` instead.
- **Dumps did not get faster.** A whole layer still takes about 0.5 s, for building JSON and script maps. `Board.shapes` in phase 2 is the answer to that.

## Phase 2: the `Board` object

```rhai
let b = board();                       // the project's board, one state for the whole run
let u3 = b.part("U3");                 // at, side, rotation, courtyard, pads
let start = b.pad("U3", 24).at;
let gnd = b.shapes(#{ net: "GND", layer: "F.Cu", source: "pad" });
print(`${gnd.len()} GND pads, clearance ${b.rules("GND").clearanceMm}`);
let ok = b.check(#{ net: "GND", via: [46.0, 40.0] }).ok;
```

- `board()` holds the shared board and its rules. Methods: `part`, `parts`, `nets`, `layers`, `outline`, `shapes`, `rules`, `check`, `find_free`, `is_occupied`, `distance`, `picture`, `unrouted`, and `pad` and `pads(net)`. `draft` comes with phase 3.
- **One state.** Today each tool call looks at the file again, so a save in KiCad in the middle of a script mixes two boards. A `Board` stays as it was opened.
- **Lazy shapes.** `shapes` filters in Rust and returns light handles. A shape becomes a map only when the script reads its outline.
- **Same answers.** `b.check` calls the same use case as `geometry_check` and returns the same map. Points are `[x, y]` numbers, not the `"x,y"` text the CLI needs.
- **Expensive results are kept.** `unrouted` runs KiCad once per board state.
- The tool functions stay. They match the MCP names agents know, and they share the same caches.
- `Board` and `Shape` are on the allowlist in `api.rs`, with one documentation page each.

### Phase 2 results

Test board A, release build, calls from a script:

| Question | With tools | With `Board` |
|---|---|---|
| Count the pads of one net on one layer | 618 ms (dump and filter) | 0.23 ms (`b.shapes`) |
| Read the net and centre of every shape on a layer | not measured | 7 ms |
| One part with its pads | 0.18 ms | 0.06 ms |
| Rules of one net | 0.74 ms | 0.08 ms |

- 696 answers of `check`, `is_occupied`, `rules`, and `part` were compared with the tools on that board, and none differed. 310 tool calls gave the same output before and after the refactoring.
- **No `Part` type.** `b.part` returns the map of `geometry_find_symbol`, and `b.pad(ref, number)` finds one pad. A type of its own would have added a page and no ability.
- **`shapes` returns only what matches.** A dump always adds the board outline and the drills, which would make `len()` wrong. An unknown name is still an error.
- **A failed method throws the same map as a tool,** so one `catch` handles both.
- **`unrouted` refuses a board saved after it was opened,** because KiCad reads the file as it is now.

## Phase 3: `Draft`

A draft is the board plus proposed changes. It is a guide for the agent and a picture for the user. It never touches the KiCad files.

```rhai
let d = board().draft();
let r = d.track(#{ net: "SIG", layer: "F.Cu", points: [[46, 40], [48, 42]] });
if !r.ok {
    print(r.violations[0]);            // what is in the way, the gap, the gap needed
    d.track(#{ net: "SIG", layer: "F.Cu", points: [[46, 40], [46, 43]] });
}
d.via(#{ net: "SIG", at: [46, 43] });
print(d.summary("SIG"));               // length per layer, vias, smallest margin, pours cut, joined or not
d.picture(#{ around: "SIG" })
```

- **`track` and `via` answer at once.** They return what `geometry_check` returns and add the copper only when it is legal. `force: true` adds it anyway, drawn as a violation.
- **New copper sees new copper.** The check runs over the board and the draft together. This is the part no tool can do today.
- **Undo and copy.** `undo`, `remove(id)`, and `copy`. A copy shares the board and duplicates only the changes. Cloning the whole model costs 4.6 ms, so it must be a layer over the board, not a clone.
- **Joined or not without KiCad.** `direct_connections` in `domain/net` already traces pads, tracks, and vias. It does not count pours, so for a net joined by a pour the summary says KiCad must decide.
- **The result as data.** `d.items()` lists every track, via, and moved part with its net, layer, width, and exact coordinates. Whoever edits the board, an agent in its own tool or a person in KiCad, works from this list instead of reading positions off a picture.
- **Moving a part.** `d.move("C6", #{ at, rotation })` moves the shapes of that footprint and checks courtyards, pads, holes, and the edge. It lists the tracks that no longer reach their pads. Changing sides and new library footprints come later.

### Pictures

The geometry picture shows the board faded, the proposal in a strong colour, violations in red, and a label per variant. Tracks appended to a board copy were nearly invisible in the KiCad render: they lie under the solder mask in the same colour as the rest, and the pours around them are not refilled. The KiCad render is therefore a base for marks, not the way to show a proposal.

### `verify`

`d.verify()` writes a scratch copy of the board with the draft, runs KiCad's DRC on it and on the original, and returns only the differences. This was tried by hand: two tracks through a dense area gave 8 new findings and 0 lost ones out of 670. They included solder mask bridges, which `geometry check` does not look for. KiCad also applies `.kicad_dru`, which pcbcraft does not read.

It takes about 9 s, so it runs once per finished variant. KiCad can save the refilled copy with `--save-board`, which should give a picture with correct pours. That has not been tried.

### Phase 3 results

Test board A, release build, calls from a script:

| Call | Time |
|---|---|
| `d.track`, `d.via` | 1.2 ms, 2.3 ms |
| `d.move` | 5 ms |
| Copy a draft and change the copy | 9 ms |
| `d.summary(net)` | under 1 ms for most nets, 0.25 s for the ground net |
| `d.picture` of one part | 0.6 s |
| `d.verify()` | 12 to 16 s for the first draft, 7 s for the next |

- **Checked against KiCad.** 14 pieces that pcbcraft accepted on that board gave no clearance finding in KiCad. The new errors were custom rules in `.kicad_dru`, which only `verify` sees. `make test-kicad` compares a legal and an illegal draft with the DRC of their copies.
- **A working copy, not a layer.** The copy costs a few milliseconds once per draft, and all existing questions work on it without a change. A layer would have touched every one of them.
- **No `copy()`.** A draft is a script value, so `let other = d;` copies it. A function that changes a draft has to return it.
- **`verify` also needs pcbcraft's own rules.** A track laid across another net takes over that net when KiCad loads the board, so its DRC reports no short. The answer has `keepsRules`, and `ok` is false without it.
- **Courtyards may touch,** as in KiCad, which compares the middle of the drawn lines. `find_free` still counts the line width and stays about 0.05 mm on the safe side.
- **Tracks run at 45 degrees by default,** as the user decided afterwards. `track` bends lines at other angles and cuts right angles; `angle: 90` and `angle: "free"` are the other two modes of KiCad.
- **`joined` counts pours.** The summary says both: joined by tracks and vias alone, and with the pours as they were last filled.
- **`as_board()`** was not planned. It lets a script ask a draft anything a `Board` answers, such as a free place for the next via.
- **`verify` calls the new findings `appeared`,** because `new` is a reserved word in Rhai.
- **A trap for scripts:** `b.parts.map(|p| b.part(p.ref))` fails in Rhai, because `b` is in use. The error now says how to write it, and so does the skill.

## Phase 4: variants and the loop

Status: the first part, attempts and their report, was implemented on 2026-12-22. Saving drafts between calls is not started. With several tries in one script it is needed less often.

### Attempts

The user asked for blocks that can be rolled back, so one script can try several ways, with a good output. `d.attempt(name, |t| { ... })` is such a block:

- **The first piece that does not fit ends the block** and takes the rest back. Outside of a block a refused piece only returns `ok: false`, which a script can forget to check.
- **An error is not a failed attempt.** A misspelled net stops the script. Otherwise the report would say that nothing fits.
- **`joins`** makes an attempt fail that leaves the net in pieces, and `t.reject(reason)` one that is legal but poor.
- **`missingMm`** says how far the piece would have to move. For an overlap this includes the way out of it, because the gap is 0 for a graze and for a crossing alike.
- **The report sums up what was in the way,** which says what to move when nothing fits.
- **Cost:** an attempt with a track and a via takes 10 ms on test board A, so 200 of them take 2 s.
- **`choose` replaces `compare`.** The report is the table, `picture(#{ attempts: true })` shows all variants in one frame, and `choose` takes the best or the one the user picked.
- **Functions made in a loop share the loop variable in Rhai,** so a map of variants built in a loop would try the last one several times. In a loop `attempt` with `keep: false` runs each at once.

### Inside one script

The script is the fast loop. It adds a piece, reads the answer, and tries the next option when it fails. At 1 to 2 ms a check, a script can try hundreds of steps in a second. Going back to the agent for every step would cost a model turn each time.

### Between calls

```rhai
let d = board().draft("sig-a");        // opens the saved draft, or starts one
d.track(#{ net: "SIG", layer: "B.Cu", points: [[46, 43], [58, 43]] });
d.save();
emit(d.summary("SIG"));
d.picture(#{ around: "SIG" })
```

- `save` writes `.pcbcraft/drafts/sig-a.json`: the changes and the hash of the board they were made on. It works the same from the CLI and MCP and survives a server restart.
- When the board changed since, opening the draft checks every piece again and reports what no longer fits.
- The agent adds a few pieces, sees the numbers and the picture, and decides what to do next.

### Choosing

`compare([a, b, c])` returns one table and one picture per variant with the same frame. In a test, one 20 × 20 mm picture took 0.6 s, and four variants on the same base took 1.4 s in total.

| | Length | Vias | Smallest margin | Pours cut | KiCad |
|---|---|---|---|---|---|
| A | | | | | new findings |
| B | | | | | new findings |

The user picks a letter in the conversation. No approval interface is needed. The agent then uses `items()` of that variant as its guide.

## Instructions for agents

The `pcbcraft-scripting` skill teaches drawing, calculations, and scans today. It says nothing about cost or about working in steps. Each phase updates it together with the `script_api` pages:

- **Phase 1:** which calls are slow, with rough times. Narrow a dump with `window`, `layer`, and `net`. Call KiCad once, outside loops. Pass `output: "inline"` for pictures. Done.
- **Phase 2:** open the board once and work on the object. When to use a method and when a tool function. Done.
- **Phase 3:** a routing recipe with a complete script: read the net's rules and pads, add pieces and react to each answer, look at the picture, `verify` the finished draft. Done.
- **Phase 4:** save the draft, continue in the next call, compare variants, and show them to the user.
- **What to tell the user:** a draft is a proposal and is not on the board. Say whether KiCad has verified it.

The examples in the skill are run by the existing tests, so they cannot drift from the API. Try the recipe with a fresh agent on a real net before calling phase 4 done: the number of failed scripts and calls shows what the instructions miss.

## Phase 5: only after the first four are in use

- **Path search for one connection.** `d.route(from, to, #{ variants: 3 })` would return a few different legal paths for one pin pair. An agent is weak at choosing coordinates, so this may turn out to be what makes variants good. A grid of 0.1 mm over 20 × 20 mm has 40,000 points per layer, or 40 s at 1 ms each, so it needs a blocked-area map rather than single checks. Start it only if loops in phase 4 fail on real nets.
- **New footprints from a library.** `.kicad_mod` uses the same format as footprints on the board, so the parser can be reused.
- **Editing through the KiCad API.** A future extension with its own plan. It would work on the open board instead of rewriting the file. Keeping `items()` complete and exact is all this plan needs to do for it.

## Rejected

- **A live channel to a running script.** The run would hold its thread and its 300 s limit while the agent thinks, and a lost client would leave it hanging. Drafts on disk give the same steps and can be reopened.
- **Writing drafts into `.kicad_pcb`.** Not wanted now, and the KiCad API is the better route if it ever is.
- **MCP tools for drafts.** Every tool adds a schema to each agent's context. Small steps belong in a script.
- **A full autorouter.** Rip-up, length matching, and pair routing would outgrow the rest of pcbcraft.
- **Variables kept between runs.** Hidden state makes a script give different answers for the same input. A draft is explicit, named, and readable.
- **Cache switches for scripts.** The state of the files decides. A script should not have to know what is cached.
- **Filling pours in pcbcraft.** KiCad does it, and two implementations would disagree. A draft lists the pours it cuts.
- **Replacing the tool functions with objects.** It would break existing scripts and remove the one-to-one match with MCP.
- **Editing zones, silkscreen, and text in a draft.** It does not help with routing or placement.

## Where the code goes

| Part | Crate |
|---|---|
| `Draft` changes, the view over board and draft, moving shapes, edge skipping | `domain` |
| Checking a draft, summary, comparison, the draft file format, a port for storing drafts | `application` |
| The scratch copy, DRC difference, draft storage, memos | `kicad` |
| Colours for proposals and violations | `render` |
| `Board`, `Shape`, and `Draft` script types | `cli/script` |

`check.rs` and `free.rs` take `&BoardGeometry` today. They need to accept a board with a draft over it, which is the largest refactoring here. `ARCHITECTURE.md` changes with each phase.

Plan 006 says a script can do nothing that a series of MCP calls could not. Drafts drop that rule on purpose: they exist only in scripts. The safety limits of scripts stay as they are, and the only file a draft writes is its own, under `.pcbcraft/drafts/`.

## Risks

- **`ok` is not a DRC pass.** `geometry check` does not read `.kicad_dru` and does not check solder mask bridges. The summary must say whether the draft was verified by KiCad.
- **A larger API to learn.** Agents call `script_api` first, so the index has to stay short, and the skill has to teach the loop with one complete example.
- **Pour edges.** Skipping edges must not change results. Test it against the current code on random shapes, including arcs and shapes inside pours.

## Decisions

Made by the user on 2026-12-22:

1. **pcbcraft does not write drafts to the board.** They guide the agent and visualise the proposal for the user. Operations through the KiCad API are a possible future extension.
2. **Drafts exist only in scripts.** Not everything needs an MCP tool. Detailed iterative work is done in scripts, with instructions that teach agents to write them well.
3. **45 degrees is the default routing mode** of a draft.

Recommended order: phases 1 to 4 as written. Phase 1 stands on its own. If only one new feature is built, it should be `Draft` with tracks and vias.
