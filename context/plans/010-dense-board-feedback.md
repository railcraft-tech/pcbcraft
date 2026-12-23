# What a dense board showed

Status: done on 2026-12-23. All [phases](#phases) are in the code, and [Results](#results) says how far the router gets.

An agent finished the routing of a dense board with pcbcraft and wrote down what was wrong, missing, or slow. The board: 32 x 16 mm, 6 copper layers, 182 parts, 533 pads, vias in pads, tracks and gaps of 0.12 and 0.11 mm. One `apply` with 573 tracks, 412 vias, and 34 moved parts went through with no DRC error, and the missing connections went from 51 to 0. So the workflow of [plan 008](008-kicad-api.md) holds at this size. The routing itself was done by a router that the agent wrote in Rhai, at about 25 s for each connection.

Each point was checked against the code, and the four bugs were tried again on that board.

## Bugs

| # | Report | Found | Repair |
|---|---|---|---|
| 1 | `d.summary()` reports a clearance of 0 to a pad 1 mm away, `d.track()` does not | True. The test "is this point inside" counts how often a ray to the right crosses the outline. Lines and arcs decided with different tolerances whether a corner at the height of the ray counts. `track()` looks only 0.13 mm around the track and never asked about that pad, `summary()` looks 1 mm farther | One rule for lines and arcs that does not depend on rounding: an arc is its chord, plus the piece between chord and arc. `is_occupied`, `find_free`, and the EMC tests use the same function, so they were wrong at such places too |
| 2 | `board net-classes remove --force` never ends with two patterns | True | Find the list again after each removal. The reader of such lists gives up with an error when it does not get ahead |
| 3 | `kicad_status` reports edits that are none | True: an angle of `-90` in the file is `270` in KiCad's answer | Angles are compared modulo 360. The answer says what differs, not only where |
| 4 | A lone GND via became +3.3 V, and `verify` said ok | True, KiCad does this while it loads a board: a via that is not marked as *free* takes the net of copper it touches. The same happens to a short, so KiCad's DRC did not report shorts either | Vias are marked as free in the copy that KiCad checks. KiCad then keeps the net and reports the short by name. KiCad saves the copy, and the net of each new track and via is compared with the draft. In the editor the vias that touch nothing but pours are marked as free too, which KiCad 10.0.7 and later take over the API |

A time limit for each MCP tool was asked for as well. That is not done: a thread cannot be stopped from outside, so a limit would only hide that one still runs. The client can cancel a script already.

## Verdict on the wishes

| Wish | Verdict | Reason |
|---|---|---|
| Route one connection or net: `d.route(net)` | **Do** | The largest gain by far. This changes a decision of plans 007 and 008, see below |
| Insert with local repair, then route many nets | **Do, after it** | The same search with other nets allowed to move |
| Which pads have no way out: `b.escape("U1", 5)` | **Do** | Comes with the search, and tells which part to move before anything is routed |
| Pours after the change | **Do** | `verify` reads them from the copy that KiCad filled. `d.refill()` estimates them in milliseconds |
| Say why a net is open: only until the pour is filled? | **Do** | `opens: ["GND"]` is alarming and mostly wrong when every pad has a via in the pour |
| Take away or move what is locked | **Do, with explicit consent** | `locked: true` on that one change. It stays visible in `items()`, so also in what the user is asked about |
| Save unsaved edits: `kicad_save` | **Do, as a part of `kicad_resolve`** | A person's edits are saved only when the caller says so with `edits: true`, after `kicad_status` named them. No new tool |
| A draft from a list: `b.draft(items)` | **Do** | `kicad_apply` builds one already |
| Move many parts and check only the end: `d.move_all` | **Do** | Two parts cannot change places otherwise |
| `verify` with parts that go to the other side | **Do** | The copy gets the part turned over by pcbcraft. In the user's board KiCad still does it |
| Limit on operations, time left, words that Rhai reserves | **Do** | The time limit is enough. A script can ask how much is left |
| EMC findings as data, fewer repeated ones | **Do** | |
| Net classes: which nets a pattern catches | **Do** | A pattern that matches the path of a sheet is a common mistake |
| `width` for `b.picture()` | **Do** | `export_2d` has it |
| Same way to name the project file in CLI and MCP | **Not now** | The CLI takes files by place, as other programs do, and the MCP argument needs a name |

### Why a router after all

Plan 007 rejected "a full autorouter" because checks took 25 ms and because rip-up, length matching, and pairs would outgrow pcbcraft. The first reason is gone. The second one is respected by the limits below. What changed is the evidence: agents write the same search again in a script, a hundred times slower and without help from the model of the board.

What it is: a search that finishes a draft. Its result is a list of tracks and vias in the draft, checked by the same rules as every other change, to look at, to change, and to `apply`. What it is not: no length matching, no coupled pairs, no pushing of tracks while a person drags one, no placement.

## Design

### The search

- **A grid over the board,** 0.05 mm on dense boards and 0.1 mm on others, one map for each copper layer. A cell is closed for a net when a track of its width with its middle there would come too close to something. The rules are the ones of `check`, so there is one place where they are written.
- **A path** goes in eight directions and through vias. It costs its length, its bends, and a fixed price for each via. Its start and end are all copper of the net: pads, tracks, vias, and its own pours. So a GND pad gets the nearest place for a via into the plane.
- **The grid only proposes.** The path is straightened, and each piece is checked exactly like `d.track` and `d.via` before it is in the draft. When the exact check refuses one, the place is closed and the search goes on.
- **When there is no way,** the search runs once more with foreign copper as expensive instead of closed. What the cheapest way runs into is the answer: the objects, the place, and how much is missing.
- **One more net with repair.** A net may go through tracks of others for a price. Those are taken away and connected again, which may push more. It is a transaction: at the end all is connected that was before, or the draft is as it was. Places where that failed get more expensive for the next try, as in PathFinder (McMurchie and Ebeling, 1995).
- **Many nets** are many such transactions. Several run at once on threads from the same state, and the results are taken over in a fixed order, so a run that is not stopped by its time limit always gives the same result. Rounds in which nets share a place until nobody does, the first design here, did not come to an end on the dense board.
- **Pours.** Layers that a pour of another net mostly fills, and that have no tracks yet, are not used for tracks unless `layers` names them. Vias go through them. The pours are filled again after every few connections, what they lost is connected again, and a connection that cuts a plane without repair is taken back.

### Where the code goes

| Part | Where |
|---|---|
| The grid, the search, the straightening. They know shapes, distances, and prices, no nets by name | `domain/src/geometry/maze/` |
| Whether one pad can be left at all, also through places that are too tight for a grid to tell | `domain/src/geometry/ways.rs`, `application/src/geometry/escape.rs` |
| Which shapes close which cells, the ends of a net, rounds of negotiation, the change of the draft | `application/src/geometry/route/` |
| Pours of a draft: outline, islands, pads that are cut off | `application/src/geometry/pours.rs` |
| Outlines, priority, gap, and least width of a zone | `domain` as part of the board, read in `kicad/src/geometry/zones.rs` |
| `d.route`, `d.autoroute`, `d.refill`, `b.escape` | `cli/src/script/` |

The clock stays in `cli`. The search asks a function whether there is time left.

There are no new MCP tools. All of this belongs to a draft, and drafts live in scripts.

### Names in scripts

| Call | Does |
|---|---|
| `d.route("SIG")`, `d.route(#{ net, from, to, layers, width, vias, via_in_pad, push, keep, time })` | Connects a net, or two places of it |
| `d.autoroute(#{ nets, keep, layers, vias, via_in_pad, push, time })` | Connects many nets, and may move tracks of the draft and of the board that `keep` does not name |
| `b.escape("U1", 5)`, `b.escape("U1")` | Whether a pad can be left, or all pads of a part, and what is in the way |
| `b.nearest("GND", [x, y])` | The copper of a net that is nearest to a point |
| `d.stitch(#{ net, near })` | A via at the nearest legal place, connected to its net |
| `d.refill()` | The pours as they would be: islands, the share of the largest, pads that are cut off |
| `b.draft(items)`, `d.move_all([...])` | See above |
| `locked: true` in `move` and `unroute` | Consent to change what is locked |
| `elapsed()`, `time_left()` | Seconds since the start, and until the time limit |

## Phases

| Phase | Result | State |
|---|---|---|
| 1. The four bugs | Each with a test that fails without the repair | Done |
| 2. Drafts and scripts | `b.draft(items)`, `move_all`, `locked: true`, `kicad_resolve` for edits, `verify` with turned parts, limits and clock, `width` of a picture | Done |
| 3. Pours and ways out | `verify` and `refill` say what happens to the pours, `opens` says why, `b.escape` | Done |
| 4. One net | `d.route`, with obstacles when there is no way | Done |
| 5. Many nets | `push`, `d.autoroute` | Done |
| 6. EMC and net classes | The points in [the next section](#emc-and-net-classes) | Done |

The guide and the skills change in the same phase as the code.

## EMC and net classes

| Point | Change |
|---|---|
| Lists end with "98 more" | In a script the result has every finding, with net, place, value, and limit |
| `return-path` says only that no ground via is near | It says how far the nearest one is |
| `clock-routing`: 57 warnings on a board 16 mm wide, where nothing is 10 mm from a connector | One finding for each net with the worst place. The distance shrinks with the board |
| A solder pad with the reference `J1` counts as a connector | A connector has at least two pads with nets |
| `inductor-leakage` | Says whether the two parts are on the same side |
| `stackup`: two signal layers between two solid GND planes is an error | A warning, because both have a plane beside them |
| Patterns that match the path of a sheet | `add` says how many nets a pattern catches, and warns when it is only because of the path. `list` names nets that two classes claim, and which one wins |

## Tests

- **A pad that can be left:** thousands of random boards against a slow search that tries everything. No pad may be called closed that has a way out.
- **Bug 1:** a rounded pad read from a file, points at the height of its corners, turned by many angles. Random points against a second way to decide it. Random tracks for which `track()` and `summary()` have to agree.
- **Bug 4 and turned parts** need `kicad-cli`, so they are in `make test-kicad`.
- **The search:** small boards with one way through, no way, a way only over another layer, and a way only when another net moves. Every result has to pass the exact check, and random boards have to come out without a broken rule.
- **The board from the report** is a test bed outside of the repository. KiCad's DRC has to agree with every result. How far the router gets there is under [Results](#results).

## Found on the way

Boards routed from nothing, and a review of the new code against a running KiCad, showed more errors. Each repair has a test.

| Where | What was wrong | Repair |
|---|---|---|
| Text on copper | The box of a text had height and width exchanged and ignored its justification, so a track could go through a text | The box comes from the letters, as in schematics |
| Pads with thermal relief | A pad counted as connected to its pour when the fill was near. KiCad ties it with four bridges, and other tracks take these away | The bridges are placed as KiCad does it. `starved` names pads with too few, and the router keeps away from bridges |
| Two pads with one number | They counted as one, so a net could look finished when it was not | A pad is known by its part, number, and place in the footprint |
| Openings in the solder mask | A track through one is allowed, but two nets in it are an error in KiCad | The router goes there last |
| Clearance set on a pad or its footprint | It was ignored. KiCad takes it instead of the one of the net class, also when it is smaller | `check`, `escape`, the router, and the pours use it. A hole takes it only when it is larger |
| Slots without plating | They kept the distance of a hole. For KiCad their rim is an edge of the board | As KiCad does it |
| Custom pads | The line around their shapes was not counted as copper | It is |
| `verify` | KiCad names one error of each track, and which one changes with the copper around it, so an old error could look new | The two runs that are compared name all errors |
| Bridges that KiCad does not draw | Too narrow for the least width of the pour, closed by copper beside them, or in the place of an island that went. They counted, so a pad could look connected | A bridge needs room for a line of the least width |
| The router with `push` | It took away vias between two pours that no track goes to, and gave a moved track of 6 mil another width | Such vias stay. Sizes are kept to the nanometre |
| The router on odd boards | It failed without a closed outline and for a pushed net without a known width, found no way to an arc, and never connected two parts with the same reference | Each has a test |
| The time limit of `d.route` | 0.5 s could become 10 s, because it explained every missing connection afterwards | It keeps a tenth of the time for that, and explains only one when the time is over |
| Tracks of the board after a push | An end that nothing needs any more could stay | It is cut off |
| `d.apply()` | Removing a track and drawing the same one again was refused as "on the board already" | Removed copper does not count |
| `refill` | It stopped with an error for a pour beside the board, filled pours of equal priority in the wrong order, and counted overlapping pours of one net twice | As KiCad does it: the greater uuid first |
| `cutOff` | It named the old largest group after other pads were joined to a larger one, and missed a cut in a smaller group | Groups are compared before and after |
| Moving parts through KiCad's API | A net tie was refused although KiCad only spells its pads another way. A part with a hatched drawing, a locked zone, or a border lost it without a word when it changed sides | The comparison knows both spellings. `stuck` in `move` and `verify` names what gets lost before `apply` |
| `kicad resolve save --edits` | `edits` was empty when nothing could be compared, and had the waiting change in it | It is null with a `note`, and has only what the person did |
| `choose()` | Moves that were made one by one became one step of `undo()` | They stay as they were made |
| `b.draft(items)` | Ids that were out of order gave the next change a number already in use | The next number follows the greatest |

## Results

On the board from the report, before the agent routed it, with 51 open connections in 42 nets, on a machine with 8 threads that had other work too:

| Run | Connected | KiCad's DRC of the copy |
|---|---|---|
| `d.autoroute` for 90 s, no part moved | 14 to 15 of 42 nets. 30 connections are missing instead of 51 | No error, no net changed, 1 new warning about a track end |
| The finished board with every fourth net taken away, 60 s | 27 of 31 nets | |
| The finished board with all tracks taken away, 60 s | 82 of 123 nets, the time is too short | |

Ordinary boards are another matter. These come with KiCad, and all their tracks were taken away first, 40 s each:

| Board | Connected | KiCad's DRC of the copy |
|---|---|---|
| 33 nets, 2 layers | All, in 4 to 9 s | No error |
| 49 nets, 2 layers | All, in 2 to 6 s | No error |
| 26 nets, 2 layers | All, in 2 s | No error |
| 45 nets, 2 layers, small and dense | All, in 16 s | No error |
| 78 nets | All, in 15 s | No error |
| 110 nets | 59 to 95, the time is too short | No error |
| 209 nets, 4 layers (measured with an earlier build) | 73, the time is too short | No error |

So the router does not finish the board from the report where the parts stood. The build before the last round of fixes connected 16 to 17 nets there, also without an error in KiCad; where the two nets went was not looked into. The agent needed 34 moved parts, 13 of them on the other side, and the router moves none. What it does is connect the nets that fit, in the time that three or four connections took the agent's script, and say for the rest what is in the way and whether that could be moved.

## Rejected

- **Calling an external router** through DSN and SES files. It needs Java, does not know a draft, and cannot say what is in the way.
- **Growing the grid to the whole rule language of KiCad.** What `.kicad_dru` says stays with `verify`.
