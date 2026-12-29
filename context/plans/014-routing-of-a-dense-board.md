# What two dense boards showed about routing

Status: in work since 2026-12-29. See [Phases](#phases) for what is done.

Two agents wrote down where they had to leave pcbcraft:

- **L:** the second round on `longfred-v1b`, 6 layers, 214 parts, 160 nets. It drew 52 nets with a router of its own, because the user did not like how the result of `autoroute` looked.
- **D:** a sound decoder of 30 × 16 mm with 6 layers, 183 parts on both sides, and 122 nets. It wrote a router and a program that places parts.

One rule holds as before: **pcbcraft does not depend on Python.**

## Reports

Each point is checked against the code before anything is changed.

### The router

| # | Report | Found | Decision |
|---|---|---|---|
| D-1 | `autoroute` leaves 41 nets open after 219 s where a router with negotiated conflicts leaves 11 to 12 | True. On the finished board with all tracks taken away, `autoroute` leaves 15 nets open after a minute | All nets are planned together before the first one is laid: [the plan](#all-nets-together) |
| L-X1 | Nets of a bus do not run side by side | True, there was no notion of it | `bundles` and `pitch`, also for each layer: [side by side](#side-by-side) |
| L-X2 | No weights for bends, vias, layers, and places | True | `cost: #{ bend, via, layers, avoid }`. Nothing is cheaper than usual, because the search counts on the least price: to prefer a layer, the others get dearer |
| L-Y3 | Vias of ground beside pads have to be placed before the signals, or there is no room left | True for nets that are routed one after another | The plan has the ground pads in it from the start, so nothing has to be reserved |
| L-Y4 | The end of a track that comes from a grid misses the middle of the pad | Only for tracks that a script draws. The router ends in the middle, and `d.track` with the middle of the pad as the last point makes a small bend | `snap: true` in `d.track`: the last piece moves aside with its end, with the function that the router uses (`maze::through`) |
| L-Y5 | To repair one corner takes `unroute` and new tracks by hand | True | `d.fix_corners(#{ nets, angle })` for what `RoutingAngles` reports |
| L-X3 | Export for another router (Specctra DSN and SES) | Not a gap, `b.shapes` has it all | **No.** Two more formats, and what comes back is checked by nobody, only to use another router |
| D | Tracks of some nets as wide as the rules allow | True, `d.route` takes one width | **Not now.** A width for each net is what net classes are for. Wider where there is room is a step after routing, with its own questions (which current, which pours), and nobody lost a board over it |

### Questions about a board and a draft

| # | Report | Decision |
|---|---|---|
| D-2 | Which pads have no place for a via? | `b.via_places` and `d.via_places` over the whole board, and `picture(#{ via_places: true })`: [below](#places-for-vias) |
| D-4 | Try another rule without changing the project | `b.draft(#{ rules: … })`, also for `verify`: [below](#rules-to-try) |
| D-3 | Place many parts at once with a goal and limits | Tried, and it stays, for parts that have no good place yet: [`d.arrange`](#many-parts-at-once) |
| D-5 | Change equivalent pins with each other | **Not now.** Which pins are equivalent is known to the firmware, and the change goes through schematic, board, and code. It needs a decision of its own |
| D-8 | Compare two boards | The ready script `compare-boards.rhai`, because a script opens several boards already: vias and track length of each net, places for vias, and the way from supply pins to capacitors. The resistance of a supply is not in it, `b.current` calculates that |
| L-X4 | Where is a pour too narrow? KiCad names a corner of the zone | `necks` with the place in `d.refill()`, and `at` in `verify` and `apply`: [below](#narrow-pours) |
| L-X5 | A picture of several layers with a colour for each net | `picture(#{ layers, color: "net", before })`. Before and after both show the pours as they are estimated, or the two could not be compared. `--color net` for `geometry dump` too |
| L-Y2 | `stitch` puts the via into an island that the pad is not connected to | `d.stitch(#{ from: "C19.2" })`, and `joins` in the answer. On C without its GND vias 45 pads were cut off, and 1 after it. On B it was 120 and 55, and the rest have no legal place |
| — | A keepout area in a footprint stays where it was when the part moves in a draft | True. The area has the `reference` of its part now, moves and turns over with it, and `arrange` sees it. Filled zones in a footprint stay, KiCad fills them again |

### Command line, schematic, and tests

| # | Report | Decision |
|---|---|---|
| D-B1 | `--refresh` leaves the description of the library, and `parity` complains | The fields of the symbol win, empty ones too |
| D-B2 | Only `force` accepts one tight label, and it switches all checks off | `accept: ["near"]` of `schematic-apply`. Shorts and lost connections cannot be accepted |
| D-B3 | `--arg save=1` is a number, and `== "1"` is silently false | The types stay. A note in the answer names the comparison. It is no error, because `x == "1" \|\| x == 1` is a fair way to write it |
| D-B4 | Pictures of a script land in the project | `.pcbcraft/output/` when no place is given |
| D-6 | The answer of `update-pcb` is hundreds of lines | A summary, and the descriptive fields by themselves |
| D-7 | Copper of a net that is gone | `delete_copper` of `update-pcb`, never without being asked |
| D-9 | Nobody says that the rules are looser than those of the manufacturer | One line where the files for the manufacturer are made |
| L-Y1 | An unknown key in a test file | The nearest known one is named, and `tests list` finds it before a run |
| L-Y6 | `update-pcb --apply` saved a board with 14 new errors | The same rule as for `d.apply()`, and the same code: new errors take it back, unless `on_errors` is `keep` |
| L-Y10 | One bad test file stops all tests | The others run |
| L-X6 | Which pads does the solder mask cover? | `PadMask` finds it already. The guide says so where the files for the manufacturer are described |
| L-Y7 | Nearest legal place for a via | With D-2 |
| L-Y8 | `report()` has another form for each kind of draft | Not so: it is text for both, and `summary()` is the map |
| L-Y9 | Closures lose variables | Explained in the guide and in the error since 22 December |
| L-Y11 | `components sync` for one part | It fetches only what is missing. That was not in the guide, and now is |
| L-Z1 | Is a copied footprint still like the original? | `pcbcraft footprint compare`, with the comparison of `FootprintSync` |

## Design of the router

### What was considered

The user named three ways: extend the router, write a second one behind the same interface, or wrap one in another.

| Way | Verdict |
|---|---|
| Change the router we have | No. It makes one connection after the other, and each is a transaction that leaves all that was connected before connected. `d.route`, `push`, and the promise "what was whole is whole after it" rest on that. A router that allows conflicts for a while cannot promise it |
| A second router beside it that the caller chooses | No. Both would need the same closed cells, prices, sizes, custom rules, laying, and checks, and the caller would have to know which one is better today. The one with conflicts also ends with some left over, which the other one is good at |
| One wrapped in the other | In a way, yes. See below |

### All nets together

A run has these stages over the same `Scene`:

1. `Engine`, the router we had, gives every net its turn. On an easy board that is all.
2. When more than one connection of twenty is missing then, `Planner` (`route/plan.rs`) looks for the ways of **all** nets on the grid, with nothing laid. Each net takes the best way for itself, also through a place that another one has taken. Such a place gets dearer from round to round, until all but one go elsewhere. This is the idea of PathFinder (McMurchie and Ebeling, 1995), which routers for FPGAs use. No net is first, so none takes the only way of another.
3. `Engine` starts once more from the beginning and lays the plan as it lays everything: way by way, with the exact check, with the pours looked after. What the plan has no legal way for, it connects as before, by pushing.
4. The better of both results stays, by the connections that are missing, and the engine goes on with it until nothing more comes of it or the time is over.
5. At the very end tracks are straightened.

So the plan only proposes, as the grid always did, and the rules stay written in one place. `d.route` for one net has no first stage and is not touched.

Decisions on the way:

- **The old way first, and the better result stays.** At first the plan came before everything. On the board with 6 layers and 160 nets a round takes 2 to 8 seconds, while the engine alone connects all of it in 50 seconds, so the plan only cost time. And on a board that has no solution at all, the plan came out worse than the engine. In this order no board gets worse than before, and an easy one never pays for a plan.
- **Only on the first of two grids.** The finer grid is for the few connections that are left.
- **Tracks are straightened at the end, not when they are laid.** A way of the plan that is straightened at once goes where another way of the plan wants to be. Now everything is laid as the grid has it, and at the end each track loses the bends that nothing needs, but still goes through the points where others of its net meet it. This is one place for all tracks (`Copper::straightened`), also for those of the engine and of `d.route`.
- **What cuts a pour for good is looked for in parts.** One such track among 400 took the whole plan back. `Engine::in_parts` tries a quarter at a time, down to the one that does it. Straightening uses the same.
- **What both need is one thing.** The search for one net (`Finder`, `route/find.rs`) was a part of `Router`. The state of a board while it is routed, copper and what nets want, is `Site` (`route/site.rs`). What a contested place costs is a `Toll`: high from the start for the router that pushes, rising from nearly nothing for the plan.
- **One state for all threads.** Each thread of `Engine` has its own copy, because each tries a transaction. The plan only reads while it searches, so its threads share one. That saved some hundred megabytes, and with them most of the time.
- **Batches of a fixed size.** All nets of a batch start from the same state, and what they found is taken over in a fixed order. So the result does not depend on the number of threads.
- **Batches do not look at conflicts.** Two nets of one batch that are in conflict may both give way. Batches that keep them apart were written and measured on both boards, and the curves were the same, so that code is gone. Only nets of one bundle are never in the same batch.
- **Only what is in conflict goes again,** with the ways that begin or end at it. Ground had 121 connections, and one bad place made all of them anew.
- **Vias get cheaper with time.** On a dense board a cheap via (0.45 mm of track instead of 1.5) solved more conflicts than any other setting, and on an easy board it only makes holes. So the price falls only when conflicts remain after some rounds.
- **The search itself is faster for both.** It asks for the price of a cell only when the cell could still be reached more cheaply, and for that of a via only when a via at the least price would help. A queue for growing whole numbers replaced the heap.

### Side by side

The report used a price of 0.45 beside a net of the bundle and 0.75 beside any other. Here no cell may cost less than a free one, or the search is no longer sure to find the best way. So it is the other way round: a net of a bundle pays 2.2 times as much where it runs beside none of the others.

- **What "beside" is:** the first line of the grid that is not closer than `pitch` to the middle of a track of another net of the bundle (`Lanes` in `route/wishes.rs`). Without `pitch`, or with one that the rules do not allow, it is as close as the rules allow.
- **Only a plan brings nets together,** because each has to see where the others went, several times. So with `bundles` the plan comes first, and its first eight rounds look for the nets of a bundle anew, one after the other.
- **A via or a bend costs a net of a bundle more by the same factor.** Otherwise the first of them, which has nobody to run beside, would take more vias than usual.
- **A way starts in the middle of the pad.** To start beside it has to cost more than to go there, and in a bundle, or on a layer that `cost` makes dear, going there costs more than usual. The first bundles ended at the rim of the pads because of that. `Seen::usual` is now the price that both use.
- **The second price, beside nets that are not in the bundle, is left out.** A list with more nets, or a pattern, does the same.

### Places that too many nets want

When nets stay open after a plan, the answer of `autoroute` has `crowded`: the places where the last round still had conflicts, with layer and nets, the worst first. The plan knows this anyway, and it is what somebody who places parts needs. A list of open nets does not say it.

### Corners and ends

`d.fix_corners` and `snap` are in `geometry/corners.rs`, not in the router: they repair tracks that are there, and need only `check`. The bends themselves (`cut_ways`, `bend_degrees`) are domain. What `fix_corners` repairs is what the test `RoutingAngles` reports.

### Many parts at once

`d.arrange(#{ parts, wishes, weights })` is simulated annealing in two halves. `domain::geometry::arrange` moves boxes with pins and knows no nets and no rules. `application::geometry::arrange` makes the boxes from the board and has the parts moved by `move_parts` in the end.

- **The gaps come from the check of a move**, so no rule is written a second time. A part that breaks one after all goes back to where it was.
- **Parts may lie on each other for a while.** That gets dearer from move to move, and for two parts that cannot agree dearer still. Without this a few overlaps were always left.
- **A net with a pour over half of the board costs nothing**, because it is connected everywhere. `weights` can say otherwise.
- **What was asked for and not reached is in the answer**, as `wishes` and `outside`. It is no violation.
- **The same draft gives the same result**: fixed seeds, and a fixed number of runs beside each other.
- **One more thing to judge by**, such as room for vias, is one more entry in `goals`.

### Places for vias

`via_places` counts for each pad the places for a via that a track can get to, over the whole board: 0.2 to 0.6 s for the 522 pads of the decoder. With its own net classes 89 have none and 72 one, with the small vias of B 22 and 31. It takes the open cells from the router (`NetCells`), so a distance is written once, and `check` confirms each place. `b.escape` stays the exact question for one pad.

It is no goal of `arrange`. A count of the whole board takes half a second, and `arrange` tries half a million moves in that time. The way is to arrange, count, and compare.

### Rules to try

The shapes of a board carry distances that follow from the rules, so a draft with rules of its own works them out on its own copy. `verify` checks the draft by them, and the board without it by those of the project. `apply` writes copper and never a rule, so the draft has to keep the rules of the project too. The project files stay as they are, which was the point of the report.

### Narrow pours

KiCad's DRC says how narrow a pour is, and names a corner of the zone. Two ways, because there are two questions:

- **Before KiCad is asked**, `d.refill().necks` draws the copper again on a fine grid where the estimate says that it could be narrow. It misses places. With a limit of 0.2 mm it found 2 of 2 on C. On B, compared with KiCad, it missed 8 and named 6 that KiCad lets pass. On boards with random copper about a third was missed, within 0.005 mm of the limit or very thin.
- **After KiCad's DRC**, `verify` and `apply` look for the two corners that are as far apart as the message says. In 609 of 638 cases that was the place, and otherwise another one of the same width.

### One struct for the arguments

`d.route` and `d.autoroute` take the same dozen of wishes. They now share `RouteArgs` in `script/routing.rs`, and a key that only the other one has is refused with a sentence that says where it belongs. Serde's `flatten` would do it too, but then an unknown key no longer gets the list of known ones, which is what an agent needs.

## Measurements

Copies of the real boards, all tracks taken away.

- **B**, the finished decoder with net classes set to the sizes that it really uses (0.1 mm tracks, 0.3/0.2 mm vias), so there is a solution.
- **D**, the same decoder with another placement and larger sizes. Nobody knows a solution.
- **C**, `longfred-v1b`, 6 layers, 160 nets.

Nets open, and in brackets connections missing:

| Board | Time | Before | Now |
|---|---|---|---|
| C | 60 s | 30 (36) | 1 (3), done after 24 s, or 34 to 44 s on a busy computer |
| B | 60 s | 17 (25) | 7 (8), on a busy computer 11 (14), before the repairs [below](#what-kicads-drc-said-about-the-routed-boards) 15 (18) |
| B | 190 to 230 s, a busy computer | 11 (18) | 8 (9), another run 6 (8) |
| D | 60 s | 33 (48), another run 36 (50) | 30 (36), before the repairs 42 (51) |
| D | 180 to 190 s | 30 (41) | 26 (30), before the repairs 30 (32) |

How much of the last step is from the repairs is not certain: a run that the clock ends differs from the next one, and most were measured once. It is likely, because a via that is not really connected, or that leads nowhere, is in the way of others. The better result is chosen by missing connections.

In the run on B 41 connections were missing after each net had its turn, 16 after the plan, and 9 at the end. On D it was 66, 47, and 32.

Ways of B that are in conflict or missing in the plan, after so many rounds:

| Setting | 1 | 21 | 41 | 61 | 81 |
|---|---|---|---|---|---|
| Whole nets go again (nets, not ways) | 114 | 71 | | | |
| Only connections in conflict | 114 | 67 | 60 | 61 | 50 |
| The price of a conflict rises up to 30 cells, not 12 | 114 | 67 | 49 | 41 | 35 |
| Solved conflicts are not solved again | 114 | 62 | 44 | 34 | 32 |
| A via costs 0.45 mm | 113 | 71 | 30 | 18 | 22 |

The router from the report is about as good: 45 to 55 nets in conflict after 40 to 50 rounds, 11 to 12 after four minutes. It ends there, and here the engine connects what is left by pushing.

**Bundles** on C, the 22 nets of the buttons and the joystick, taken away and routed again with `pitch: 0.4`:

| | Length | Vias | Other nets moved |
|---|---|---|---|
| On the board | 94.7 mm | 4 | |
| Each for itself | 98.5 mm | 6 | 2 |
| `bundles` | 89.0 mm | 2 | 0 |

### Placement

A copy of B with 186 parts, all tracks taken away, then `autoroute` with 300 s, all of them out of time on a busy computer, and with the router before the repairs below:

| Placement | `arrange` | Length of the connections | Violations | Connections missing |
|---|---|---|---|---|
| By hand | | 943 mm (123 parts), 1032 mm (160 parts) | 10 parts | 55, 61, 63 |
| `arrange`, 123 parts | 13 s | 877 mm | 0 | 63 |
| Shaken by 3 mm, `arrange`, 123 parts | 22 s | 1113 → 882 mm | 327 → 0 | 58 |
| `arrange`, 160 parts | 13 to 18 s | 887 to 908 mm | 0 | 52, 53 |
| Shaken by 3 mm, `arrange`, 160 parts | 26 s | 1300 → 881 to 887 mm | 413 → 0 | 45, 55 |

It brings parts without a good place to one that is as good as that by hand. It does not clearly make a finished placement easier to route: three runs of the same placement differ by 8 as well. Of 33 capacitors 21 were at most 2 mm from their pin, and 32 with a wish for each. KiCad's DRC found no error of courtyards or gaps, but 5 of silkscreen at the edge of the board, which `arrange` does not look at.

On C 133 resistors and capacitors within 2 mm took 20 s, and 116 of them moved. KiCad's DRC found one error: a plated hole of a diode in the courtyard of a resistor. KiCad ignores that unless the project says otherwise, C does, and no check of ours knew it, for a single move either. Now it is the rule `hole-in-courtyard` (`yard_clash`), which `move`, `find_place`, and `arrange` share, and only where the project makes it an error.

## What KiCad's DRC said about the routed boards

Each routed copy went through `d.verify()`. Five things came up that the own checks of the draft had not seen. None of them is from the plan: the old router did the same.

| KiCad | Cause | Decision |
|---|---|---|
| `via_dangling` | A via between two tracks of one layer was kept, because both touch it | A via that joins only one layer goes away |
| `track_dangling` | The last piece of a track was 5 µm long | No crumbs at the end of a track |
| `clearance` at J14 of C | Pads of the type `connect` were read as SMD, and a custom rule for SMD pads allowed less | `PadForm::Contact`. KiCad's name for it is "Edge connector", and no rule for SMD pads fits. Everything that is about solder or the side of a pad asks `is_flat`, which is true for both |
| `unconnected_items` at U1.75 of C | A via touched the side of a pad, a track over both made the place wide enough, and later that track was pushed away | Who takes copper away looks at what was joined beside it: `joined_beside` before, `necks_of` after. In `push_away` such a piece goes too, in `settle` and `prune` the change is not made |

| `unconnected_items` at C311.2 and C313.2 of B | A via exactly at the side of a pad, 0 mm apart, counted as connected. This board has no `connection_width`, so nobody asked for necks | `is_joined` in the domain: copper is connected when it reaches into the other, not when it only touches it. `joined_copper`, the router, and the lists of a draft ask this one function |

After that KiCad misses as many connections as the router says: 14 and 8 in two runs on B, 3 on C. One `track_dangling` stays: a piece of 0.6 mm between two islands of a pour, where KiCad's fill ends a little earlier than ours. `d.verify()` shows it, and nothing is lost.

## Phases

| Phase | Content | State |
|---|---|---|
| 1. Plan of all nets | `Finder`, `Site`, `Planner`, laying a plan, straightening | Done |
| 2. Wishes | `cost`, `bundles`, `pitch`, `crowded`, `snap`, `fix_corners` | Done |
| 3. Questions about boards and drafts | the second table | Done |
| 4. Command line, schematic, tests | the third table | Done |
| 5. Placement | D-3 | Done |
| 6. Docs, skills, architecture, all tests, trials on both boards | Workspace, KiCad 10 with and without a window, KiCad 11 with a schematic, ngspice, GHDL, Elmer, openEMS | Done |

## What is left

- **Two or three connections of GND on C** are islands of a pour that the router finds no way to. It names them, and a person has to make room.
- **B is not finished by itself in a minute.** What stays open is in `open` and `crowded`. More time helps.
- **Pours are an estimate.** At their edges KiCad's fill can differ by a hair, so `d.verify()` has the last word.
- **`find_place` asks for the rule areas of a part only in its last check.** The answer is right, and slower than it could be.
