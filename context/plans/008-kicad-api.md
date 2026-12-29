# Drawing in KiCad through its API

Status: built on 2026-12-22, merged on 2026-12-23. One part is open: bringing new parts from the schematic to the board, which needs KiCad 11. Tried on KiCad 10.0.8 and on 11.0.0-rc1, the only public version of KiCad 11 so far. One decision was carried out in another way than planned, see [Decisions](#decisions).

The request:

1. pcbcraft draws in the board editor and in the schematic editor: tracks, vias, and component placement, by the fastest and most reliable way.
2. It works from scripts and over MCP.
3. It lives in a crate of its own, apart from the code that reads and writes KiCad files.
4. The skills teach the workflow: plan and edit with pcbcraft's geometry tools, and move the result to KiCad last. That last step is also the final confirmation.
5. Schematics are readable: no texts over each other, small gaps, no crossing wires, parts grouped by function, sub-sheets preferred. Code does what can be measured, the skills explain the rest.

This replaces decision 1 of [plan 007](007-script-board-model.md#decisions), which left the KiCad API for later. The rest of 007 stays: drafts are made in scripts, and pcbcraft itself never writes a change into a board file. KiCad does.

## Verdict

| Question | Answer |
|---|---|
| Which way in | The board through KiCad's IPC API: protobuf messages over a local socket. The schematic through its files, which KiCad checks as a copy first |
| Board, KiCad 10 and 11 | Works: tracks, vias, moving, turning over, removing |
| Schematic | Works, with one interface and two adapters. See [Schematic](#schematic-one-interface-two-adapters) |
| Schematic, KiCad < 11 | The editor has to be closed, because the API of KiCad 10 is a stub there |
| Schematic, KiCad >= 11 | The editor stays open. The API says whether it is ready, and has it read the files again |
| Without a window | The schematic in both. The board needs pcbnew with the board open |
| How to send changes | One finished draft is one commit, or one save of all sheets. Never piece by piece |
| Rust client | Our own small one over a Unix socket. No C library |

## What was measured

KiCad 10.0.8 with a window on a virtual display. Test board: 112 footprints, 1884 tracks, 444 vias, 14 zones, 221 nets, a 3.3 MB file. The computer was busy and short of memory, so read the numbers as orders of magnitude. Ranges are separate runs.

| Step | Time |
|---|---|
| One small request | 0.3 ms |
| Read all nets / tracks / footprints | 1 to 5 / 9 to 31 / 29 to 88 ms |
| Read the whole open board as text | 160 to 380 ms |
| Draw 1 track as its own commit | 60 to 710 ms |
| **Draw 100 tracks in 100 commits** | **29.5 s** |
| **Draw 100 tracks in one commit** | **0.1 s** |
| Draw 50 tracks and 50 vias in one commit | 0.15 s |
| Drop an open commit | 27 ms |
| Move one footprint | 40 to 470 ms |
| Refill all zones | 3.1 s |

A geometry check in pcbcraft takes 1 to 2 ms and names what is in the way. KiCad accepts the same track without a word and needs a refill and a DRC, seconds, to say that it was wrong. This is the reason for the workflow below.

As built, on a small project (60 parts on the board, 60 kB of sheets) and on a large one (190 parts, 8700 tracks, 2 MB of sheets):

| Step | Small | Large |
|---|---|---|
| `apply` on a board, nearly all of it two runs of KiCad's DRC | 5 s with KiCad 11, 10 s with KiCad 10 | 10 s with KiCad 11 |
| One step of a schematic draft | 0.2 ms | 3 ms |
| `apply` of a schematic, nearly all of it KiCad's netlist and ERC | 0.8 s | 8 s |
| The same while KiCad 11 has it open | 2.2 s | 9.5 s |
| Taking a saved change of a schematic back | 0.02 s | 0.05 s |
| The same while KiCad 11 has it open | 0.4 s | 1.5 s |

## What KiCad does not tell you

Each of these was seen in a test, read in KiCad's source, or reported by another client. Each needs a guard in the code.

| Trap | Guard |
|---|---|
| Changing only the `position` of a footprint leaves its pads where they were and distorts the part. Same in 10 and 11 | Move every child with it. With that, a shift changed one line of the board file |
| Rewriting a footprint silently deletes what the message does not carry, such as a dimension inside it. Seen on 1 of 526 footprints of five boards | Compare the text of the board before and after the commit. When anything else than the asked edits differs, use KiCad's own undo, the only way back |
| A track of an unknown net is accepted and creates that net | Check every net name first |
| A track across a pad of another net is accepted | Only legal drafts are sent, and a DRC follows |
| A part that lands on tracks of another net gives them its own net | The same comparison of the texts finds it, and the change is undone |
| One commit that turns a part over and changes it as well cannot be undone cleanly | Turn it over in a commit that is dropped, and send the part from KiCad's answer in the real one |
| A dropped or undone turn gives the four standard texts of the part new ids | Do not compare the ids of these texts |
| Deleting one track of a length tuning pattern deletes the pattern, and drawing the track again does not bring it back | Such tracks never get into a draft |
| The messages do not say that a track belongs to a group, so it would leave the group when it is put back | Members of a group never get into a draft |
| Locked items can be changed and deleted without a question | Drafts refuse them |
| `ParseAndCreateItemsFromString` in KiCad 10 answers OK and does nothing | Do not use it |
| `RefillZones` in KiCad 10 answers at once and works later | Wait for the next answer, with a long timeout |
| `SaveDocument` answers OK when nothing was saved, and not at all while KiCad shows the error in a dialog | Compare the file with the open board after the save |
| The refill is an undo step of its own | Say that taking `apply` back by hand takes two steps |
| The text of an open board differs from the file in layout, also right after a save. A file in an older format is converted on opening, and its first save writes the items in another order | Compare the parsed boards. With an older format ask for one save first |
| Teardrops are built again by a commit that touches their pads | Leave them out of the comparison after `apply` |
| A footprint update replaces the footprint as a whole | Fields that our message definitions do not know must survive the round trip |
| A client that connects without finishing the greeting can block KiCad's API, as another client reports. Not seen on 10.0.8 in 300 cut connections | Connect only to talk, and always send the greeting |
| An item on a layer that the messages do not know crashes KiCad 10, as another client reports | Refuse such a layer before sending |
| A client that dies leaves its commit open, and the next `BeginCommit` under that name fails | A client name per process, and a drop before the first commit |
| KiCad answers "busy" while the user drags something | Retry for a few seconds, then say what to do |

KiCad 11 adds a few, seen on 11.0.0-rc1:

| Trap | Guard |
|---|---|
| Boards are written in a new way: a footprint has a `transform` in place of `at`, areas in it count from the footprint, and bold texts have thinner lines. A reader that looks for `at` finds every part at zero, without an error. pcbcraft did | One function turns the text into the way of KiCad 10, for every reader (`kicad::board_text`). A scaled footprint, which is new, is refused |
| A text that is turned against its part loses that angle when the part comes back through the API. Repaired in KiCad's source since | The comparison of the texts finds it, and the change is undone |
| A part comes back with the corners of its rectangles named from the other end, and its lines in another order | The comparison looks at neither |
| The netlist lists the pads of the footprint and no longer the pins, so a pin without a pad is missing | The check of a schematic says "not in KiCad's netlist" and not "not connected" |
| The rule language no longer takes the bare word `false` | `board setup` checks its rules with `1 == 0` |

## The workflow

```mermaid
flowchart LR
  plan[Plan: script, draft, attempts] --> check{Legal by pcbcraft's rules?}
  check -- no, 1 to 2 ms --> plan
  check -- yes --> verify[verify: DRC on a copy]
  verify -- new errors --> plan
  verify -- ok --> apply[apply: one commit in KiCad]
  apply --> confirm{Refill and DRC of the open board}
  confirm -- nothing worse --> save[KiCad saves]
  confirm -- worse, take_back --> back[Taken back] --> plan
  confirm -- worse, keep --> kept[Stays in the editor, not saved]
  kept -- a person or the agent decides --> save
  kept --> back
```

`apply` holds to this order by itself. The skill explains it, but an agent that has not read the skill gets the same result. The schematic goes the same way, with the netlist and ERC of a copy in place of the refill and DRC.

## What `apply` does on a board

1. **Find the KiCad that has this board open.** Look at `KICAD_API_SOCKET`, then at every `api*.sock` in KiCad's temporary directory, and compare the open document with the project path. One missing piece gives one clear message: KiCad is not running, the API is off (*Preferences > Plugins*), or another board is open.
2. **Compare the open board with the saved file,** both parsed. The draft was measured on the file. When they differ, stop and ask for a save in KiCad. pcbcraft does not save the user's unfinished work for them.
3. **Check the changes as a draft.** They go through `application::geometry::Draft`, wherever they came from. A change that breaks a rule is refused, and the answer has the same `violations` as in a script. `force: true` exists, as in drafts. A forced draft that joins the copper of two nets is never confirmed, because KiCad's DRC does not see it.
4. **Check names in KiCad:** nets, layers, exactly one footprint for each reference, and locked items.
5. **Send one commit:** `BeginCommit`, new items, moves, removals, `EndCommit`. KiCad answers for every item. If one is refused, drop the commit, and the board is as before. The user sees one undo step.
6. **Read back** what KiCad now has: the new copper item by item, and the text of the whole board against the text from before.
7. **Refill the zones and confirm.** The text of the open board goes into a scratch directory, and its DRC is compared with the one from before, as `verify` does. The API names the `kicad-cli` that belongs to the running KiCad, so versions cannot mix. When a connection is missing that was there before, the answer names its two ends.
8. **Save when nothing got worse.** KiCad saves, the file is compared with the open board, and the geometry tools see the new board. The file on disk was not touched before this point.

When the DRC got worse, `on_errors` decides:

| `on_errors` | What happens | For |
|---|---|---|
| `take_back` | The change is removed and the board is as before | An agent that works alone and goes back to its draft |
| `keep` | The change stays in the editor, not saved | A person who wants to see the problem in KiCad, or an error that is accepted on this board |

- **Where it is set:** the caller chooses for each `apply`. `kicad.on_errors` in `pcbcraft.yaml` sets the usual choice for one board. Without either it is `take_back`.
- **A kept change needs an end,** because step 2 refuses the next `apply` while the editor is ahead of the file. `kicad_resolve` takes `save` or `take_back`. It also works in a later call: what is needed to go back is stored under `.pcbcraft/kicad/`.
- **Taking back is the opposite change** (delete what was made, restore what was moved), not KiCad's undo, because the user may have done something since. `kicad_resolve` refuses to save when the board is not as it was at the DRC. To take back, only the items of the change have to be as `apply` left them, so edits of the user stay.

The answer: `ok`, `applied`, `confirmed`, `saved`, `takenBack`, `kept`, the items with their KiCad ids, `opens` (nets whose pads the change leaves apart), and the difference in the DRC.

`dry_run: true` stops after step 4 and changes nothing.

## Front ends

| Where | What |
|---|---|
| Script | `d.apply()`, `d.apply(#{ name: "SIG on F.Cu", on_errors: "keep" })` on a `Draft`, and the same on a `SchematicDraft` |
| MCP | `kicad_status`, `kicad_apply`, `kicad_schematic_apply`, `kicad_resolve` |
| CLI | `pcbcraft kicad status`, `pcbcraft kicad apply changes.json --on-errors keep`, `pcbcraft kicad schematic-apply changes.json`, `pcbcraft kicad resolve save` |

- `kicad_apply` takes `changes`, exactly the list that `d.items()` returns. So an agent can plan in one call, show the picture, and apply in the next call after the user agreed. `kicad_schematic_apply` takes the same list of a schematic draft.
- `kicad_status` says which KiCad runs, what is open, and whether it differs from the file. `schematic` says the same about the sheets, and `live` whether an open editor shows a change at once.
- `kicad_resolve` ends a change of the board or, with `document: "schematic"`, one of the sheets. There it also takes back the change that was saved last, which KiCad itself cannot undo.
- There are no tools such as `add_track` or `add_via`. They would invite the slow way: one commit each, and no plan.
- `kicad_schematic_apply` is a separate tool because its changes are different ones. An agent does not have to know which adapter does the work.
- Four tools are few enough for an agent's context.

## The new crate

`crates/kicad-api`, package `pcbcraft-kicad-api`. It is an adapter like the others: it depends on `application` and `domain`, and not on `crates/kicad`. It never opens a `.kicad_*` file, and `crates/kicad` never opens a socket.

| Part | Where |
|---|---|
| New kinds of change on a board, moving points of a footprint, the whole model and drawing of a schematic | `domain` |
| The use cases `live::apply` and `schematic::apply`, and their ports | `application` |
| `transport`, `session`, `messages`, `board`, `open_board`, `footprint`, `copper`, and for KiCad >= 11 `open_schematic` | `kicad-api` |
| DRC of the copy, reading the board file, scratch directories | `kicad` |
| `schematic/` reads sheets and symbol libraries, `schematic_edit/` writes sheets | `kicad` |
| `commands/kicad.rs`, `apply` on both drafts, choosing the schematic adapter | `cli` |

The board needs three ports: `BoardEditor` with `OpenBoard` (the running KiCad), `SavedBoard` (the file, the comparisons, and the DRC), and `WaitingChanges` (what `kicad_resolve` needs in a later call). The schematic has `SchematicFiles` with `SchematicTrial` (the copy that KiCad checks), `SymbolLibrary`, `SheetStore` (all files or none), and `SchematicEditor`. The order of the steps and the decisions between them are in the use cases, which see no socket and no file.

**Transport.** The framing is an 8-byte greeting, then a length and a request number before each message. The crate keeps `forbid(unsafe_code)`, and the build needs neither CMake nor a C library. KiCad 10.0.8 stayed healthy through 300 connections that were cut in the middle of a greeting or a message (phase 0). One connection at a time: KiCad handles requests one by one anyway. It works on Linux and macOS. Windows uses named pipes; until then the command says that it is not supported, and the crate still compiles there.

**Messages.** KiCad's `.proto` files of the 11.0 tag are in the crate, which their licence (GPL 3 or later) allows. One set serves both versions: of the 242 messages of KiCad 10, all but two stub messages of the schematic exist in 11. Seven fields changed: four in schematic labels, three in back-drill settings of pads.

**Moving a footprint.** Every kind of child (pads, lines, arcs, texts, zones) has to move, and unknown fields must survive. The rule is: move every point, leave sizes and offsets alone, and turn the angles. A kind that pcbcraft does not know is an error with the name of the part.

**An existing Rust client crate was considered and rejected.** It covers the board API of 10.0 but not the schematic, and it brings the C library, CMake, and an async runtime.

## Placing components

| Case | How |
|---|---|
| Move or turn a part that is on the board | `move` in a draft, then `apply` |
| Put a part on the other side | `move` with `side`. KiCad itself turns the part over, with `FlipItems` |
| Add a part from the schematic | The user runs *Update PCB from Schematic* (F8), then `move`. With KiCad 11 pcbcraft could do it, see below |
| Add a footprint that is not in the schematic | Not planned: the board would no longer match the schematic |

**Open: new parts with KiCad 11.** It has `UpdateBoardFromSchematic`, which is F8 as one request. It is not built, because it is a feature with decisions of its own and KiCad 11 is not released. What is known, from its source:

- Board and schematic have to be open in the same KiCad. The netlist comes from the open schematic, so the sheets have to be saved and read again first.
- New footprints are spread 10 mm below the outline of the board. A draft can move them from there in the next step.
- Somebody has to choose whether footprints of old parts are replaced, parts without a symbol deleted, and fields overwritten. `dry_run` answers with counts of errors, warnings, and new footprints, and with a text that is not meant for programs.
- The change is one commit, so the comparison before and after works as in `live::apply`, but the list of what was asked for has to come from the comparison of netlist and board.

On KiCad 10 the API would accept a footprint built from the library, with the nets from `kicad-cli`'s netlist and the link to its symbol. That repeats a part of KiCad's own logic. It is the first thing to add if KiCad 10 has to stay for long.

## Schematic: one interface, two adapters

Both versions get the same files, written by the same code. What differs is what an open schematic editor needs, and that is behind the port:

```rust
/// KiCad's schematic editor, as far as it matters for the files of the sheets.
pub trait SchematicEditor {
    /// Whether it has the schematic open and takes over what the files say.
    fn is_live(&self) -> bool;
    /// Why the files must not be written now.
    fn problem(&self, main: &Path, files: &[&str]) -> Option<String>;
    /// Reads the files again and shows one of the changed pages.
    fn reload(&self, changed: &[ChangedPage]) -> Result<()>;
}
```

| | KiCad < 11, or its API is off | KiCad >= 11 |
|---|---|---|
| Where | `KiCad` in `crates/kicad/src/schematic_edit/store.rs` | `LiveSchematic` in `crates/kicad-api/src/open_schematic.rs` |
| Schematic editor | **Must be closed.** Its lock file says whether it is | **May be open.** It must not have unsaved edits, an open dialog, or something being moved |
| After saving | The user opens the schematic again | `RevertDocument` has the editor read the files again in 0.2 s, and `FocusOnItems` shows a page that changed |
| When that fails | | The files are put back, and nothing has changed |
| `on_errors: keep` | The copy stays under `.pcbcraft/kicad/` and can be opened in KiCad | Same |
| Undo after saving | `kicad_resolve` with `take_back`, until the next change is saved | Same. The editor goes back with the files. Its own undo list is empty after a change |

**Which adapter** is decided in one place, `at_schematic` in `commands/kicad.rs`: the second one when a KiCad >= 11 has this schematic open over its API, otherwise the first. The files keep their format, 20260306 for KiCad 10 and 20261130 for KiCad 11, also when KiCad 11 has a project of KiCad 10 open.

**Why not through API commits.** That was the plan, and it was tried on 11.0.0-rc1 before it was dropped:

- A new sheet and what is on it do not fit into one commit. So a change with a new sheet could be half done, and that is the usual change here.
- The schematic editor has no undo over the API. After a commit there is no clean way back.
- An update that brings the definition of its symbol makes numbered copies of it, and the server hung after a second unit of the same part.
- `SaveDocument` writes all sheets and converts them to the newest format, which KiCad 10 cannot read. The files here change only where the draft says so.
- Page settings are not part of a commit, KiCad gives new sheets ids of its own, and it joins lines that lie in a row.
- Checking, saving, keeping, and taking back exist once this way, and are tested without a running KiCad.

The price: one change is not one undo step in the editor, and pcbcraft has to follow new file formats. A headless `kicad-cli api-server` is not used either. It would add 1 to 3 s and up to 3.2 GB of memory to write what a file already says. When a later KiCad can undo over the API, an adapter with live commits fits behind the same port.

### The draft, common to both

- **Steps:** `sheet`, `group`, `place`, `move`, `set`, `delete`, `connect`, `net`, `power`, `source`, `disconnect`, `no_connect`, `text`. `d.items()` is the list of them, and the same list makes the same draft again.
- **What is connected, not how it is drawn.** `d.connect("R1.1", "U1.3")` states the intent. The code chooses between a line and labels, makes supply symbols, labels, and sheet pins, and finds the places of names and values.
- **Places** are whole steps of 1.27 mm. In a new group they count from its zero, or from a pin of another part. pcbcraft finds the room for the group and for the box of a new sheet.
- **A frame with a title is a group,** also one that a person drew. It takes more parts and grows, and its neighbours make room.
- **Symbols and footprints** come through the ports `SymbolLibrary` and `FootprintLibrary` from the libraries of the project and of the user. `find_symbol` and `find_footprint` take words or an order code such as `STM32G030F6P6`. The report names parts without a footprint, and footprints that no library has or that lack a pad for a pin. KiCad says so only when the board is updated.
- **Two checks:** the nets of the drawing are compared with those of the plan after every step, which finds mistakes of pcbcraft. At the end KiCad's netlist of a copy is compared with the plan, and its ERC with the one from before.
- **Left out:** new buses, and a second use of a sheet that is used once. Lines can be deleted, and not drawn by hand.

### Readable sheets

A netlist can be right and the drawing useless. The work is divided like this: **what can be measured is done or refused by the code, what needs an understanding of the circuit is in the skill.** So a sheet without overlaps does not depend on whether the agent has read the skill.

| Rule | Code | Skill |
|---|---|---|
| Texts do not overlap | Puts name, value, and labels on a free side. A part too near to another one is not placed, and the answer says what is in the way | |
| Small gaps | Keeps the distances below | How far apart to place parts, so that everything fits in |
| Wires do not cross | Never draws a crossing, nor a line through a part | |
| Line or label | A line when it is short, has at most two bends, and crosses nothing. Otherwise the same label on both ends | Place parts that belong together near to each other, so that lines are possible |
| Supply and ground | Supply symbols, never long lines | |
| Groups by function | `group("USB")` draws a frame with a title around its parts and finds the room for it | Which parts belong together: supply, microcontroller, each interface |
| Sub-sheets preferred | `sheet("USB input")` makes the file, the box, and its pins. The paper grows when a group does not fit | One function, one sheet. When a single sheet is enough |
| Direction | | Signals from left to right, supply at the top, ground at the bottom |

- **Distances:** 0.5 mm around a text, 0.25 mm between the number of a pin and the symbol at its end, 0.75 mm between a line and a part that it does not belong to, 2.54 mm between parallel lines and between parts, 10 mm between groups, or 5 mm on a nearly full page. Lines have at most 48 steps, supply lines 12. They are constants. A setting comes only when a project needs one.
- **Only what the draft adds or moves can be refused.** Old overlaps on the sheet are counted apart and block nothing. `force: true` works here, too.
- **Size of a text.** The check has to answer in milliseconds, so pcbcraft has the letter widths of KiCad's font. A test compares them with the strokes in KiCad's SVG export of its demo projects.
- **`d.report()`** says what is drawn, what is too near, which pins are open, and what is left to do. **`d.picture()`** shows a sheet as KiCad draws it, from the copy. All pages are drawn once, because `--pages` of KiCad 10.0.8 takes the wrong one.

There is no automatic layout of a whole sheet. The agent chooses where parts go inside a group, and the code finds the place for the group and for the texts.

### Saving

1. Stop when the editor is in the way, when the sheets have a format before KiCad 10, or when an earlier change still waits.
2. Put the change into the texts of the sheets. Everything else stays byte for byte, also what pcbcraft does not understand. Read the new texts again and compare them with the draft.
3. Write them into a copy of the project, and run the netlist and the ERC there. The copy has settings of its own with only the libraries that the project uses, because the ERC reads all that the table names. With the settings of the user it alone takes 3 s on a small project. Now both take 0.8 s together.
4. Look again whether the project's files are what the draft was made on, and whether the editor is in the way. Then write each file beside the old one and rename it, new sheets before the ones that name them. When one fails, everything is put back. What is needed for that is stored first (`Waiting`, `Interrupted`, `Saved`), so a later call can finish what a crash left half done.
5. With KiCad 11, have the editor read the files again.

`dry_run: true` stops after step 3.

Two mistakes were made on purpose before this was built. KiCad exported a netlist for both, with exit code 0, so step 3 is never skipped:

| Mistake | What KiCad does | Guard |
|---|---|---|
| A derived symbol (`extends`) copied without the content of its parent | The part has no pins and is missing from its net. The ERC has one more warning | Copy the resolved symbol |
| A part on a sheet used twice, with a path for only one of the two | The same reference appears twice in the netlist. One general warning about the numbering | One path and one reference for each use of the sheet |

## Skills

The reason belongs in the text, because agents follow a rule better when they know why.

| File | What it teaches |
|---|---|
| `pcbcraft-kicad/SKILL.md`, new | Plan in pcbcraft, move to KiCad last. When to ask the user, how to read the answer, when to `keep` and when to `take_back`, and to say what is true: a draft, checked on a copy, or saved |
| `pcbcraft-schematic/SKILL.md`, new | A schematic is drawn for a person to read. List the functions first, one sheet for each. How to place, connect, and look at the pictures |
| `pcbcraft-scripting/SKILL.md` | The recipe ends with `d.apply()` |
| `pcbcraft/SKILL.md` | A short section that points to both |
| Descriptions of `kicad_apply`, `kicad_schematic_apply`, and `script_run` | The same rule in two sentences, for agents without the skills |
| `docs/user-guide/kicad.md`, `scripting-api/{Schematic,SchematicDraft}.md`, new | How to turn the API on, the workflow, `apply`, and what differs before KiCad 11. The examples are run by the tests. `script api` serves the whole guide, because an installed pcbcraft comes without its repository |

## Phases

| Phase | Result | State |
|---|---|---|
| 0. Open checks | Answers to the list below | Done |
| 1. Connection | The crate, transport, messages, `kicad status` in all front ends | Done |
| 2. Tracks and vias | `apply` with all eight steps, `on_errors` and `kicad_resolve`, `d.apply()`, `kicad_apply`, the skill | Done |
| 3. Placement | `move` in `apply`, with every child of the footprint | Done |
| 4. Rerouting | Drafts can remove tracks and vias that are on the board, and put a part on the other side | Done |
| 5. Schematic draft | `SchematicDraft`, symbol libraries, groups and sub-sheets, all rules for readable sheets, report and picture, the schematic skill | Done |
| 6. Schematic, KiCad < 11 | The files, the port, `kicad_schematic_apply`, taking back a saved change | Done |
| 7. KiCad >= 11 | The adapter for an open editor, the new formats of sheets and boards | Done |
| 7, last part | New parts on the board from the schematic | [Open](#placing-components) |

What was tried with a real KiCad:

- **The board, KiCad 10.0.8,** five demo boards: each of their 518 parts that can move was moved by four angles and turned over with three, and each of their 12 783 tracks and vias that can be removed was deleted and drawn again. The board was compared with the draft each time, and with its beginning after the undo.
- **The board, KiCad 11.0.0-rc1,** three demo boards: the same with 340 parts and 10 502 tracks and vias. The texts of the parts were first turned back to the angle of their part, because of the mistake in rc1 above.
- **The board in both formats:** 16 demo boards were saved anew by both versions. pcbcraft reads the same shapes from them as before, over 80 000.
- **The schematic, both versions:** what is connected in the demo projects, the size of their texts, and demo projects that were changed and written, each compared with `kicad-cli`. Thousands of random circuits were drawn without an overlap, a crossing, or a wrong net.
- **An open schematic in KiCad 11:** a new sheet appeared in the editor and went away again, and the files were as before, byte for byte.
- **Two agents who had only the installed skills and tools.** One got a board that was open in KiCad 10, to move two resistors by 8 mm and connect them again. It planned in a draft and applied once. The DRC found nothing, before and after. The other one drew a temperature logger from an empty project: 19 parts, 12 nets, 6 groups on 4 sheets. It took under five minutes from the first draft to the save, and KiCad's ERC found nothing. A look at the printed sheets found one flaw, a supply arrow on the number of a pin.

What the two agents stumbled over was changed: the copy for the DRC did not have the footprint libraries of the project and so found more than KiCad, that arrow, the boxes of sheets that did not face each other, sheets without a description, no way to look up a footprint, symbols that were not found by their order code, links in the guide that led nowhere outside the repository, and `kicad status` in a project without a board. A test of 12 random drawings, each changed several times, then found two mistakes in `disconnect` and in moving a part with a power flag. Both are repaired.

### Phase 0: checks

Answered on 2026-12-22 with KiCad 10.0.8 and its demo boards (5 boards, 526 footprints):

| Question | Answer |
|---|---|
| Is the open board equal to the file right after a save? | The text is not, the parsed boards are, on all five |
| Is anything lost when every footprint is rewritten without a change? | One dimension inside a footprint. Otherwise only repeated corner points of polygons |
| Does KiCad 10 send the back-drill fields for ordinary pads? | No, on 633 pads |
| Is a zone refill a separate undo step? | Yes |
| What is left after a flip and an undo? | New ids for the four standard texts of the part, nothing else |
| How long does the DRC of a copied board take? | 17 s with a refill for 112 footprints and 1884 tracks, 10 s without |
| Does KiCad survive broken connections? | Yes, 300 cut in different places, and a silent client blocks nobody |
| Which files does the schematic editor of KiCad 10 lock? | Only the main sheet, also in a project with several |
| Can KiCad 11 take a new sheet and the parts on it in one commit? | No |

These tests need a real KiCad. Run one at a time with a memory limit (`systemd-run --user --scope -p MemoryMax=4G`), and not beside other KiCad tests. On 2026-12-22 the measurements for this plan ran next to another test run, and the computer ran out of memory.

## Tests

- **Without KiCad, in CI:** a fake server in the test process that speaks the framing. It covers a refused item and the drop, a busy KiCad, a lost connection inside a commit, an unknown net, two running KiCads, a board that differs from the file, and both values of `on_errors` with a later `kicad_resolve`.
- **Moving a footprint:** the pads after the move must be where the draft put them, for turned parts, both sides, and every kind of child.
- **Readable sheets:** each rule has a draft that breaks it and one that just keeps it, and random circuits have to come out without a flaw. Random changes of a drawing have to leave what the plan says.
- **Schematic files:** untouched parts stay byte for byte, unknown content survives, a lock stops the save, sheets changed in the meantime stop it too, and a crash between two renames is repaired.
- **The guide and the skills:** their examples are run, those with `// needs: kicad-cli` in `make test-kicad`.
- **`make test-kicad`** compares with the installed `kicad-cli`. It passes with 10.0.8 and with 11.0.0-rc1, when `KICAD_CLI` names it.
- **`make test-kicad-window`** starts KiCad on an X server without a screen and runs `crates/cli/tests/open_board.rs`. `make test-kicad-window-11` runs `open_schematic.rs`, with `PCBCRAFT_EESCHEMA` for the editor of KiCad 11. Both passed with 11.0.0-rc1, the first also with 10.0.9. Until 2026-12-29 somebody had to open KiCad for them. Run both with KiCad 11.0 when it is released, on a board as it is.

## Known limits

- Scaled footprints of KiCad 11 are refused, so a board with one cannot be read.
- KiCad 11 can give the pins of a symbol other pad numbers. pcbcraft does not know these maps. Its check would call such a pin of a new part "not in KiCad's netlist" and not save by itself, and the report could call its footprint wrong.
- `${...}` in texts and names is not resolved on sheets.
- A net can get another name when a label takes the place of a line. The answer does not say so.
- A power flag at the pin of a sheet box stays behind when the box moves. The report then names the net as one without a source.
- When KiCad 10 and 11 are installed side by side, the symbol libraries come from the settings of the newest one.

## Rejected

- **The `pcbnew` Python module.** It edits the file and not the open board, so the next save in KiCad would undo the change. It also ties pcbcraft to one Python version.
- **Writing `.kicad_pcb`.** The API does everything needed on the board, and an open KiCad overwrites the file.
- **API commits and a headless server for the schematic of KiCad 11.** Planned first, and dropped after trying: see [the reasons](#schematic-one-interface-two-adapters).
- **Driving KiCad by mouse and keyboard,** or a general "run action" tool. Actions open dialogs, and nothing reports what they did.
- **Live preview of each attempt in KiCad.** `d.picture()` shows it in half a second without touching the board.
- **An autorouter,** as in plan 007, and an automatic layout of whole schematic sheets.

## Decisions

Made by the user on 2026-12-22:

1. **`apply` saves when KiCad confirms the change.** Otherwise the geometry tools would keep reading the old file. This is safe because step 2 refuses a board with unsaved work.
2. **What happens to a change that KiCad's DRC rejects is decided for each board,** by the person or the agent working on it. Both ways exist: `take_back` and `keep`.
3. **The schematic gets one interface and two adapters,** for KiCad < 11 and for KiCad >= 11. Built like this, with one difference to the plan that the user decided on: the adapter for KiCad 11 does not draw through API commits. It writes the files and has the open editor read them. See [Schematic](#schematic-one-interface-two-adapters) for the reasons and the price. The user confirmed this on 2026-12-23.
4. **Schematics have to be readable.** Texts do not overlap, gaps are kept, wires do not cross. Lines where they are simple, net labels otherwise. Parts are grouped by function, and sub-sheets are preferred. The division between code and skill is in [Readable sheets](#readable-sheets).
