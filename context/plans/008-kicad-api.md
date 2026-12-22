# Drawing in KiCad through its API

Status: started on 2026-12-22, on the branch `kicad-api`. Phase 0 is answered, phase 1 is in work. All open points were decided on 2026-12-22, see [Decisions](#decisions).

The request:

1. pcbcraft draws in the board editor and in the schematic editor: tracks, vias, and component placement, by the fastest and most reliable way.
2. It works from scripts and over MCP.
3. It lives in a crate of its own, apart from the code that reads and writes KiCad files.
4. The skills teach the workflow: plan and edit with pcbcraft's geometry tools, and move the result to KiCad last. That last step is also the final confirmation.
5. Schematics are readable: no texts over each other, small gaps, no crossing wires, parts grouped by function, sub-sheets preferred. Code does what can be measured, the skills explain the rest.

This replaces decision 1 of [plan 007](007-script-board-model.md#decisions), which left the KiCad API for later. The rest of 007 stays: drafts are made in scripts, and pcbcraft itself never writes a board file. KiCad does.

## Verdict

| Question | Answer |
|---|---|
| Which way in | KiCad's IPC API: protobuf messages over a local socket. One exception: the schematic before KiCad 11 |
| Board, KiCad 10 and 11 | **Do.** Everything asked for works, measured on 10.0.8 |
| Schematic | **Do, with one interface and two adapters.** See [Schematic](#schematic-one-interface-two-adapters) |
| Schematic, KiCad < 11 | By writing the `.kicad_sch` files, because the API of KiCad 10 is a stub there. Tried on 10.0.8 |
| Schematic, KiCad >= 11 | Through the API. Tried on 11.0.0-rc1, tagged on 2026-12-15 |
| Without a window | The board only in KiCad 11, with `kicad-cli api-server`. KiCad 10 needs it open in pcbnew. The schematic in both |
| How to send changes | One finished draft is one commit. Never piece by piece |
| Rust client | Our own small one over a Unix socket. No C library |

## What was measured

KiCad 10.0.8 with a window on a virtual display, and the headless server of 11.0.0-rc1. Test board: 112 footprints, 1884 tracks, 444 vias, 14 zones, 221 nets, a 3.3 MB file. The computer was busy and short of memory, so read the numbers as orders of magnitude. Ranges are separate runs.

| Step, KiCad 10 | Time |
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

| Step, KiCad 11 without a window | Time |
|---|---|
| Server ready / open the board / open the schematic | 1 s / 1.7 to 3.5 s / 1.8 to 2.8 s |
| Draw 100 tracks | 47 ms |
| Place a symbol | 6 to 27 ms |
| Netlist of the schematic | 90 to 200 ms |
| DRC / ERC through the API | 1.1 to 3.3 s / 0.5 to 7.2 s |

A geometry check in pcbcraft takes 1 to 2 ms and names what is in the way. KiCad accepts the same track without a word and needs a refill and a DRC, seconds, to say that it was wrong. This is the reason for the workflow below.

On KiCad 11 two symbols, a wire, and a label gave the expected net in KiCad's own netlist, and the file was saved.

## What KiCad does not tell you

Each of these was seen in a test, read in KiCad's source, or reported by another client. Each needs a guard in the code.

| Trap | Guard |
|---|---|
| Changing only the `position` of a footprint leaves its pads where they were and distorts the part. Same in 10 and 11 | Move every child with it. With that, a shift changed one line of the board file |
| Rewriting a footprint silently deletes a dimension inside it, because KiCad 10 leaves it out of the message. Seen on 1 of 526 footprints of five boards | Compare the ids of the children in the board text with those in the message, and refuse to move a part that would lose one |
| A track of an unknown net is accepted and creates that net | Check every net name first |
| A track across a pad of another net is accepted | Only legal drafts are sent, and a DRC follows |
| `ParseAndCreateItemsFromString` in KiCad 10 answers OK and does nothing | Do not use it |
| `RefillZones` in KiCad 10 answers at once and works later | Wait for the next answer, with a long timeout |
| The refill is an undo step of its own | Say that taking `apply` back by hand takes two steps |
| The text of an open board differs from the file in layout, also right after a save. A file in an older format is converted on opening | Compare the parsed boards. With an older format ask for one save first |
| Teardrops are built again by a commit that touches their pads | Leave them out of the comparison after `apply` |
| A footprint update replaces the footprint as a whole | Fields that our message definitions do not know must survive the round trip |
| A client that connects without finishing the greeting can block KiCad's API, as another client reports. Not seen on 10.0.8 in 300 cut connections | Connect only to talk, and always send the greeting |
| An item on a layer that the messages do not know crashes KiCad 10, as another client reports | Refuse such a layer before sending |
| A client that dies leaves its commit open, and the next `BeginCommit` under that name fails | A client name per process, and a drop before the first commit |
| KiCad answers "busy" while the user drags something | Retry for a few seconds, then say what to do |
| Headless KiCad 11 says "symbol not found" until its libraries are loaded | Retry before believing it |
| KiCad 11 makes a new sheet empty, also when its file already exists, so a save would replace that file. Read in the source, not tried | A new sheet needs a file name that does not exist yet |
| KiCad 11 can move the name and value of a placed symbol and give it another number, depending on the user's settings. Read in the source, not tried | Set texts and reference again in the same commit, and compare after it |
| The headless server of KiCad 11 grew to 3.2 GB | One server at a time, stopped after use |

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

`apply` holds to this order by itself. The skill explains it, but an agent that has not read the skill gets the same result. The schematic goes the same way, with the netlist and ERC in place of the refill and DRC.

## What `apply` does on a board

1. **Find the KiCad that has this board open.** Look at `KICAD_API_SOCKET`, then at every `api*.sock` in KiCad's temporary directory, and compare the open document with the project path. One missing piece gives one clear message: KiCad is not running, the API is off (*Preferences > Plugins*), or another board is open.
2. **Compare the open board with the saved file,** both parsed. The draft was measured on the file. When they differ, stop and ask for a save in KiCad. pcbcraft does not save the user's unfinished work for them.
3. **Check the changes as a draft.** They go through `application::geometry::Draft`, wherever they came from. A change that breaks a rule is refused, and the answer has the same `violations` as in a script. `force: true` exists, as in drafts.
4. **Check names in KiCad:** nets, layers, exactly one footprint for each reference, and locked items.
5. **Send one commit:** `BeginCommit`, new items, moves, removals, `EndCommit`. KiCad answers for every item. If one is refused, drop the commit, and the board is as before. The user sees one undo step.
6. **Read back** what KiCad now has, and compare nets and positions with the draft, pads of moved parts included.
7. **Refill the zones and confirm.** KiCad writes a copy of the open board into a scratch directory, and its DRC is compared with the one from before, as `verify` does today. The API names the `kicad-cli` that belongs to the running KiCad, so versions cannot mix.
8. **Save when nothing got worse.** KiCad saves, and the geometry tools see the new board. The file on disk was not touched before this point.

When the DRC got worse, `on_errors` decides:

| `on_errors` | What happens | For |
|---|---|---|
| `take_back` | The change is removed and the board is as before | An agent that works alone and goes back to its draft |
| `keep` | The change stays in the editor, not saved | A person who wants to see the problem in KiCad, or an error that is accepted on this board |

- **Where it is set:** the caller chooses for each `apply`. `kicad.on_errors` in `pcbcraft.yaml` sets the usual choice for one board. Without either it is `take_back`.
- **A kept change needs an end,** because step 2 refuses the next `apply` while the editor is ahead of the file. `kicad_resolve` takes `save` or `take_back`. It also works in a later call: what is needed to go back is stored under `.pcbcraft/kicad/`.
- **Taking back is the opposite change** (delete what was made, restore what was moved), not KiCad's undo, because the user may have done something since. `kicad_resolve` refuses when the board is not as `apply` left it, and names what differs.

The answer: `ok`, `applied`, `confirmed`, `saved`, `takenBack`, `kept`, the items with their KiCad ids, and the difference in the DRC.

`dry_run: true` stops after step 4 and changes nothing.

## Front ends

| Where | What |
|---|---|
| Script | `d.apply()`, `d.apply(#{ name: "SIG on F.Cu", on_errors: "keep" })` on a `Draft`, and the same on a `SchematicDraft` |
| MCP | `kicad_status`, `kicad_apply`, `kicad_schematic_apply`, `kicad_resolve` |
| CLI | `pcbcraft kicad status`, `pcbcraft kicad apply changes.json --on-errors keep`, `pcbcraft kicad schematic-apply changes.json`, `pcbcraft kicad resolve save` |

- `kicad_apply` takes `changes`, exactly the list that `d.items()` returns. So an agent can plan in one call, show the picture, and apply in the next call after the user agreed.
- `kicad_status` says which KiCad runs, what is open, whether it differs from the file, what this version can do, and which schematic adapter is in use and why.
- There are no tools such as `add_track` or `add_via`. They would invite the slow way: one commit each, and no plan.
- `kicad_schematic_apply` is a separate tool because its changes are different ones. An agent does not have to know which adapter does the work.
- Four tools are few enough for an agent's context.

## The new crate

`crates/kicad-api`, package `pcbcraft-kicad-api`. It is an adapter like the others: it depends on `application` and `domain`, and not on `crates/kicad`. It never opens a `.kicad_*` file, and `crates/kicad` never opens a socket. The schematic adapter for KiCad < 11 writes files, so it belongs to `crates/kicad`, in a module of its own.

| Part | Where |
|---|---|
| New kinds of change, moving points of a footprint | `domain` |
| `ports/board_editor.rs` and the use case `live::apply` (steps 2 to 8) | `application` |
| `SchematicDraft`, `ports/schematic_editor.rs`, `ports/symbol_library.rs`, and the use case `live::apply_schematic` | `application` |
| `transport.rs`, `messages/`, `session.rs`, `board.rs`, and for KiCad >= 11 `schematic.rs` and `headless.rs` | `kicad-api` |
| DRC of the copy, reading the board file, scratch directories | `kicad`, as today |
| `schematic_edit/` for KiCad < 11, and reading symbol libraries for both versions | `kicad`, new |
| `commands/kicad.rs`, `apply` on both drafts, choosing the schematic adapter | `cli` |

```rust
/// A board that is open in KiCad.
pub trait BoardEditor {
    fn status(&self) -> Result<EditorStatus>;
    fn board_text(&self) -> Result<String>;
    /// One commit, all or nothing.
    fn apply(&self, batch: &Batch) -> Result<Applied>;
    fn take_back(&self, applied: &Applied) -> Result<()>;
    fn refill_zones(&self) -> Result<()>;
    fn copy_to(&self, path: &Path) -> Result<()>;
    fn save(&self) -> Result<()>;
}
```

**Transport.** The framing is an 8-byte greeting, then a length and a request number before each message. A test client did this over a plain socket at 0.3 ms per request. The crate keeps `forbid(unsafe_code)`, and the build needs neither CMake nor a C library. KiCad 10.0.8 stayed healthy through 300 connections that were cut in the middle of a greeting or a message (phase 0). One connection at a time: KiCad handles requests one by one anyway. Linux and macOS come first. Windows uses named pipes; until then the command says that it is not supported, and the crate still compiles there.

**Messages.** KiCad's `.proto` files of the 11.0 tag go into the crate, which their licence (GPL 3 or later) allows. One set serves both versions: of the 242 messages of KiCad 10, all but two stub messages of the schematic exist in 11. Seven fields changed: four in schematic labels, three in back-drill settings of pads.

**Moving a footprint** works on generic messages, not on generated structs, for two reasons. Every kind of child (pads, lines, arcs, texts, zones) has to move, and unknown fields must survive. The rule is: move every point, leave sizes and offsets alone, and turn the angles.

**An existing Rust client crate was considered and rejected.** It covers the board API of 10.0 but not the schematic, and it brings the C library, CMake, and an async runtime.

## Placing components

| Case | KiCad 10 | KiCad 11 |
|---|---|---|
| Move or turn a part that is on the board | `move` in a draft, then `apply` | Same |
| Put a part on the other side | `FlipItems`, once drafts can do it (phase 4) | Same |
| Add a part from the schematic | The user runs *Update PCB from Schematic* (F8), then `move`. See below | `UpdateBoardFromSchematic`, with a dry run first |
| Add a footprint that is not in the schematic | No | `PlaceFootprintFromLibrary`. Not planned: the board would no longer match the schematic |

New parts on KiCad 10 do not have to wait for F8. The API accepts a footprint built from the library, with the nets from `kicad-cli`'s netlist and the link to its symbol. That repeats a part of KiCad's own logic, which KiCad 11 offers as one call, so it is not planned. It is the first thing to add if KiCad 10 has to stay for long.

## Schematic: one interface, two adapters

In KiCad 10 the schematic part of the API can list the open document and little else: deleting and finding items are marked as TODO in the source, and there is no call to read items, place a symbol, or save. KiCad 11 has all of it. So there is one interface with two implementations. The draft before it, and the confirmation and `on_errors` after it, exist once.

| | KiCad < 11 | KiCad >= 11 |
|---|---|---|
| Where | `crates/kicad/src/schematic_edit/` | `crates/kicad-api/src/schematic.rs` |
| How | Writes the `.kicad_sch` files | API, in the open editor or in a headless `kicad-cli api-server` |
| Schematic editor | **Must be closed** | May be open, and shows the change at once |
| Until it is saved, the change is | In a copy of the project | In the editor |
| A new symbol | pcbcraft copies it from the library into the sheet | KiCad places it |
| Netlist and ERC | `kicad-cli` on the copy | API |
| `on_errors: keep` | The copy stays under `.pcbcraft/kicad/` and can be opened in KiCad | The change stays in the editor |
| Undo after saving | Not in KiCad. The files from before stay under `.pcbcraft/kicad/` until the next `apply` | One step in the open editor |
| New parts on the board | The user runs F8 | `UpdateBoardFromSchematic` |

```rust
/// A schematic that takes a finished draft.
pub trait SchematicEditor {
    /// Which adapter this is, what is open, and what stands in the way.
    fn status(&self) -> Result<SchematicStatus>;
    /// Make the change where KiCad can check it. The project's files stay as they are.
    fn stage(&self, batch: &SchematicBatch) -> Result<Staged>;
    /// KiCad's netlist and ERC, with the change or, for `None`, as it is now.
    fn check(&self, staged: Option<&Staged>) -> Result<SchematicCheck>;
    fn save(&self, staged: &Staged) -> Result<()>;
    fn take_back(&self, staged: &Staged) -> Result<()>;
}
```

Both ways have the same shape: stage, check, then save or take back. For files a stage is a copy, for the API it is a commit. `Staged` can be stored, so that `kicad_resolve` works in a later call. It refuses when the schematic or the staged change is not as `apply` left it.

**Which adapter** is decided in one place, the composition root:

- The version is that of the KiCad that has the project open, otherwise that of the `kicad-cli` pcbcraft uses.
- Files newer than the format of that KiCad are refused. KiCad 10 does not load them either. Its own format is 20260306.
- KiCad saves in its own format, and an older KiCad cannot read the result. When the project still has the format of KiCad 10, `apply` through KiCad 11 stops and says so. The user saves the project once in KiCad 11 if that is wanted.

### The draft, common to both

pcbcraft can read nets from a schematic and cannot place anything on a sheet today. The planning step is therefore new, too:

- **Changes:** place, move, turn, and remove a symbol; set value, footprint, and fields; wire, junction, label, power symbol, no-connect mark; a new sub-sheet with its pins; a group with a frame and a title. Left out of the first version: buses, and using one sheet several times where it was used once.
- **Symbols:** the draft needs the pins of a symbol before KiCad sees it. The port `SymbolLibrary` reads them from the project's and the user's library tables.
- **Checks before KiCad:** pins on the 1.27 mm grid, no wire over a pin of another net, no reference used twice, and the rules for [readable sheets](#readable-sheets).
- **`connect("R1.1", "U1.3")` states the intent.** The code chooses between a line and labels.
- **Confirmation:** KiCad's netlist must have exactly the connections that the draft promised and no other change, and the ERC must have no new errors. A pin left open is an error, so it gets a no-connect mark, or the caller chooses `keep`.

### Readable sheets

A netlist can be right and the drawing useless. The work is divided like this: **what can be measured is done or refused by the code, what needs an understanding of the circuit is in the skill.** So a sheet without overlaps does not depend on whether the agent has read the skill.

| Rule | Code | Skill |
|---|---|---|
| Texts do not overlap | Refuses a visible text over another text, a symbol, or a wire. Puts name and value on a free side of the symbol by itself | |
| Small gaps | Keeps the distances below | Leave more room where a group will grow |
| Wires do not cross | `connect` never draws a crossing. A `wire` that crosses another net or runs through a symbol is refused | |
| Line or label | `connect` draws a line when it needs at most two bends, stays inside the group or joins two sub-sheets on the main sheet, and crosses nothing. Otherwise it puts the same label on both ends and says so | Lines where the shape explains the circuit, such as a divider, a filter, or a crystal. A label instead of a third attempt at a line |
| Supply and ground | Power symbols, never long lines | |
| Groups by function | `group("USB", ...)` keeps its parts together, draws a frame with a title, and moves as one block to a free place. Lists parts without a group | Which parts belong together: power supply, microcontroller, each interface |
| Sub-sheets preferred | `sheet("power")` creates the file and the sheet symbol. Its pins follow from the hierarchical labels inside. Says when a group does not fit on the page | One function, one sub-sheet. When a single sheet is enough |
| Direction | | Signals from left to right, supply at the top, ground at the bottom |

- **Distances:** 0.5 mm around a text, 2.54 mm between parallel wires and between symbols with their texts, 10 mm between groups. These are first values, to be set right on example sheets in phase 5. They are constants. A setting comes only when a project needs one.
- **Exceptions:** a label may touch its own wire, and the texts inside one library symbol are the library's business.
- **Only what the draft adds or moves can be refused.** Old overlaps on the sheet are listed apart and block nothing. `force: true` works here, too.
- **Size of a text.** The check has to answer in milliseconds, so pcbcraft needs the letter widths of KiCad's font. KiCad's SVG export contains the strokes of every text, and a test compares the table with them. "GND" at 1.27 mm is 3.39 mm wide there. One export took 0.65 s, too slow for every attempt.
- **`d.report()`** counts overlaps, crossings, the smallest gap, lines and labels, and parts without a group. **`d.picture()`** shows each changed sheet: KiCad's export of the saved sheet with the draft drawn over it.

No automatic layout of a whole sheet is planned. The agent chooses where parts go inside a group, and the code finds the place for the group and for the texts.

### KiCad < 11: files

1. Refuse when the main sheet has a lock file, whichever sheet is to change. KiCad 10 locks only that one, and the next save in the editor would overwrite the change. The board editor and the project manager may stay open. A lock left by a crash is named in the message, and the user deletes it.
2. Copy the project's sheets and put the change into the copy as text at its place. Everything else stays byte for byte, also what pcbcraft does not understand.
3. Run the netlist and the ERC on the copy.
4. Save: look again at the locks, and compare the project's sheets with those that were copied. Then write each new file beside the old one and rename it. The file of a new sub-sheet comes before the sheet that points to it, and its name must be free. With several sheets a journal lets the next command finish or undo what a crash left half done.

The user sees the change when the schematic is opened again. The answer says so.

Tried on 10.0.8 with a small project whose second sheet is used twice: a resistor, a symbol derived from another one, wires, a label, and one more part on the sheet used twice. KiCad's netlist had exactly the intended connections, and the only new errors in the ERC were pins left open on purpose. After KiCad had rewritten the files itself, both were still the same. In a second test a new sub-sheet file with one part, a hierarchical label, and a sheet pin joined the right nets. The netlist took 0.7 s and the ERC 0.8 s.

Two mistakes were made on purpose. KiCad exported a netlist for both, with exit code 0:

| Mistake | What KiCad does | Guard |
|---|---|---|
| A derived symbol (`extends`) copied without the content of its parent | The part has no pins and is missing from its net. The ERC has one more warning | Copy the resolved symbol |
| A part on a sheet used twice, with a path for only one of the two | The same reference appears twice in the netlist. One general warning about the numbering | One path and one reference for each use of the sheet |

The comparison with the promised connections finds both, so step 3 is never skipped.

### KiCad >= 11: API

- One commit in the open editor, like on the board. Without an open editor a headless server is started, used, and stopped.
- On 11.0.0-rc1 two symbols, a wire, and a label gave the expected net, and KiCad saved the file.
- Sheets with pins, frames, and texts are in the message definitions of 11.0.0-rc1, but were not tried.
- The [traps](#what-kicad-does-not-tell-you) about libraries that are still loading and about the memory of the server apply here.

## Skills

The reason belongs in the text, because agents follow a rule better when they know why. The text goes into a new skill, `dist/.skills/pcbcraft-kicad/SKILL.md`, whose description triggers on routing, placing, moving, and drawing in KiCad:

> **Plan in pcbcraft, move to KiCad last.**
>
> 1. Ask the board and try variants in a script: `board()`, `b.draft()`, `d.attempt(...)`, `d.choose()`. A check takes 1 to 2 ms and says what is in the way and by how much.
> 2. Look at `d.report()` and `d.picture()`, and improve the draft until it is finished. Then run `d.verify()` once.
> 3. Run `d.apply()` once. KiCad gets the whole change in one step, refills the zones, and runs its DRC. This is the final confirmation.
>
> Never use KiCad to find out whether something fits. It draws a track across a foreign pad without complaint, and the answer comes seconds later from a DRC, without a hint where to go instead. A hundred separate changes took 30 s in KiCad, and the same hundred in one took 0.1 s.
>
> - Asked for a proposal: show the picture and wait. Asked to change the board: apply.
> - Choose `on_errors` for the board you work on. `take_back` when you go on by yourself. `keep` when the user wants to see the result in KiCad, or when the error is known and accepted on this board. If the user told you which, do that.
> - `takenBack: true` means that the board is as before. Go back to the draft, not to KiCad.
> - `kept: true` means that the change is in the editor and not saved. Say which errors it causes, and end it with `kicad_resolve`. Save an error only when the user accepted it.
> - KiCad has unsaved changes: ask the user to save. Do not work around it.
> - The schematic goes the same way: finish the draft, then apply once. Before KiCad 11 the schematic editor must be closed. Ask the user to close it, and say afterwards that the schematic can be opened again. `kicad_status` tells which case it is.
> - Say what is true: on the draft, verified on a copy, or confirmed and saved in KiCad.

| File | Change |
|---|---|
| `pcbcraft-scripting/SKILL.md` | The recipe ends with `d.apply()`. The two sentences that say no command writes a draft to the board go away |
| `pcbcraft/SKILL.md` | A short section "Changing the board or the schematic" that points to the two new skills |
| Tool descriptions of `kicad_apply`, `kicad_schematic_apply`, and `script_run` | The same rule in two sentences, for agents without the skills |
| `docs/MCP.md`, `docs/user-guide/ai.md`, a new `docs/user-guide/kicad.md`, `scripting-api/Draft.md`, a new `scripting-api/SchematicDraft.md` | How to turn the API on, the workflow, `apply`, and what differs before KiCad 11 |

The rules for drawing go into a skill of their own, `dist/.skills/pcbcraft-schematic/SKILL.md`, because they are needed for other tasks than routing:

> **A schematic is drawn for a person to read.**
>
> 1. List the functions of the circuit first: power supply, microcontroller, USB, sensors. Each one becomes a group, and usually a sub-sheet of its own. The main sheet then shows only the sub-sheets and how they are connected.
> 2. One sheet is enough for a small circuit with one function. Do not split or rearrange an existing schematic unless the user asked for it.
> 3. Keep helpers with the part they serve: decoupling capacitors at the supply pins, pull-ups at their signal, the feedback divider at its regulator.
> 4. Signals run from left to right, supply is at the top, ground at the bottom.
> 5. Use `connect` and let it choose. Draw a line yourself only where the shape explains the circuit. When a line does not fit after two attempts, use a label. Never make a detour around half the sheet.
> 6. Labels between groups, sheet pins between sheets. Global labels only for nets that are needed nearly everywhere.
> 7. Name nets by what they do (`USB_DP`), not by a pin (`U1_23`).
> 8. Look at `d.picture()` of every changed sheet before `d.apply()`. The code finds overlaps and crossings. It cannot see whether the sheet makes sense.
>
> Do not use `force` to get past an overlap. Move the part or its text.

Check the workflow with a fresh agent and a real routing task. It passes when the board gets exactly one commit, and no commit is made to try something out. For the schematic skill the task is a small circuit with three functions. It passes when each function has its sub-sheet, the report has no findings, and the agent looked at the pictures before `apply`.

## Phases

Each phase ends with something usable and updates `ARCHITECTURE.md`, `CLAUDE.md` (the new adapter crate), and the skills.

| Phase | Result | Size |
|---|---|---|
| 0. Open checks | Answers to the list below | Small |
| 1. Connection | The crate, transport, messages, `kicad status` in all front ends. Reads only | Medium |
| 2. Tracks and vias | `apply` with all eight steps, `on_errors` and `kicad_resolve`, `d.apply()`, `kicad_apply`, the new skill | Large |
| 3. Placement | `move` in `apply`, with every child of the footprint | Medium |
| 4. Rerouting | Drafts can remove tracks and vias that are on the board, and put a part on the other side | Medium |
| 5. Schematic draft | `SchematicDraft`, symbol libraries, groups and sub-sheets, all rules for readable sheets, report and picture, the schematic skill. Writes nothing yet | Large |
| 6. Schematic, KiCad < 11 | The port, the file adapter, `kicad_schematic_apply` | Medium |
| 7. Schematic, KiCad >= 11 | The headless server, the API adapter behind the same port, new parts on the board from the schematic | Medium |

Phase 4 matters more than it looks. A draft can only add copper today, so a moved part leaves its old tracks behind, and a route cannot be replaced. It needs the KiCad id of a track in `Shape`, which changes the geometry cache.

Phases 5 and 6 need no connection to KiCad and nothing from phases 3 and 4. Phase 6 shares only `on_errors` and `kicad_resolve` with phase 2, so both can be moved forward if the schematic is needed sooner. Phase 7 needs phases 1 and 6 and a released KiCad 11. The rules for readable sheets come before the first adapter on purpose, so that no sheet is ever written without them.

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

Open, for phase 7 only: can KiCad 11 take a new sheet and the parts on it in one commit? If not, `apply` needs two, and `take_back` has to undo both.

These tests need a real KiCad. Run one at a time with a memory limit (`systemd-run --user --scope -p MemoryMax=4G`), and not beside other KiCad tests. On 2026-12-22 the measurements for this plan ran next to another test run, and the computer ran out of memory.

## Tests

- **Without KiCad, in CI:** a fake server in the test process that speaks the framing. It covers a refused item and the drop, a busy KiCad, a lost connection inside a commit, an unknown net, two running KiCads, a board that differs from the file, and both values of `on_errors` with a later `kicad_resolve`.
- **Moving a footprint:** the pads after the move must be where the draft put them, for turned parts, both sides, and every kind of child.
- **Schematic, one suite for both adapters:** the same drafts must give the same netlist through either. It runs against `kicad-cli` 10 and the headless server of 11.
- **Readable sheets, without KiCad:** each rule has a draft that breaks it and one that just keeps it. `connect` falls back to labels when a line would cross. Old overlaps do not block a new part.
- **Text sizes:** the letter widths agree with the strokes in KiCad's SVG export, for 10 and for 11.
- **Schematic files, without KiCad:** untouched parts stay byte for byte, unknown content survives, a lock stops the save, sheets changed in the meantime stop it too, and a crash between two renames is repaired.
- **With KiCad 11, headless:** `make test-kicad-api` draws a draft, compares KiCad's netlist and DRC with the prediction, and takes a bad draft back. No window is needed, so this can run in CI later.
- **With KiCad 10:** by hand, with a list in the Makefile comment, because it needs a window.

## Rejected

- **The `pcbnew` Python module.** It edits the file and not the open board, so the next save in KiCad would undo the change. It also ties pcbcraft to one Python version.
- **Writing `.kicad_pcb`.** The API does everything needed on the board, and an open KiCad overwrites the file. `.kicad_sch` is written only for KiCad < 11, where no other way exists.
- **Using the file adapter for KiCad 11 as well.** One adapter less to maintain, but the editor would have to be closed for no reason, and pcbcraft would have to follow every new file format.
- **Driving KiCad by mouse and keyboard,** or a general "run action" tool. Actions open dialogs, and nothing reports what they did.
- **Live preview of each attempt in KiCad.** `d.picture()` shows it in half a second without touching the board.
- **An autorouter,** as in plan 007, and an automatic layout of whole schematic sheets.

## Decisions

Made by the user on 2026-12-22:

1. **`apply` saves when KiCad confirms the change.** Otherwise the geometry tools would keep reading the old file. This is safe because step 2 refuses a board with unsaved work.
2. **What happens to a change that KiCad's DRC rejects is decided for each board,** by the person or the agent working on it. Both ways exist: `take_back` and `keep`.
3. **The schematic gets one interface and two adapters,** for KiCad < 11 and for KiCad >= 11. See [Schematic](#schematic-one-interface-two-adapters).
4. **Schematics have to be readable.** Texts do not overlap, gaps are kept, wires do not cross. Lines where they are simple, net labels otherwise. Parts are grouped by function, and sub-sheets are preferred. The division between code and skill is in [Readable sheets](#readable-sheets).
