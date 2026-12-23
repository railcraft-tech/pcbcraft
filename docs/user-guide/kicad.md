# KiCad

pcbcraft reads the saved files of a project. The commands here bring a finished change into KiCad, which has the last word on it:

- A change of the board goes into the KiCad that has it open, over its API.
- A change of the schematic goes into the files of its sheets, after KiCad has checked a copy. See [Saving a schematic](#saving-a-schematic).

Plan changes with the [geometry commands](geometry.md) and [scripts](scripting.md). They answer in milliseconds, name what is in the way, and need no running KiCad.

### Turning the API on

The board needs it. The schematic does not, but with it the schematic editor of KiCad 11 can stay open.

1. In KiCad open *Preferences > Plugins* and turn on *Enable KiCad API*.
2. Restart KiCad and open the board.

It works with KiCad 10 and 11 on Linux and macOS. KiCad 11 is not released yet, and was tested as 11.0.0-rc1. A board with a scaled footprint, which is new in KiCad 11, cannot be read yet. pcbcraft finds KiCad through its socket in the `kicad` directory of the temporary directory. `KICAD_API_SOCKET` names another one.

### Is the board ready

`pcbcraft kicad status` says whether changes can go into the board in KiCad now. It changes nothing.

```json
{
  "ok": false,
  "board": "/home/me/radio/radio.kicad_pcb",
  "open": true,
  "unsaved": true,
  "differences": ["footprint C113 (Reference: at 0 1.2 0 → 0 1.4 0)"],
  "problem": "The board has edits in KiCad that are not in the file: footprint C113 (Reference: at 0 1.2 0 → 0 1.4 0). When they are finished, save the board in KiCad, or call kicad_resolve with save and edits: true when the user agrees.",
  "running": [{"version": "10.0.8", "socket": "/tmp/kicad/api.sock", "boards": ["/home/me/radio/radio.kicad_pcb"], "schematics": [], "problem": null}],
  "schematic": {"ok": true, "live": false, "file": "/home/me/radio/radio.kicad_sch", "problem": null, "waiting": null, "copy": null}
}
```

- `ok` is true when the board is open and the file has everything that the editor has. Otherwise `problem` says what to do.
- `unsaved` compares the open board with the file. It is null when that cannot be told: the board is not open, or the file has the format of an older KiCad, which is converted when it is opened. Save the board once in KiCad then.
- `differences` names every item that the open board has in another way than the file, and what changed in it first: how the file has it, and how KiCad has it. An angle of -90 and one of 270 degrees are the same, and zone fills do not count.
- A project without a board has null for all of these, and only `schematic` counts.
- `running` lists every KiCad that listens, with what it has open. An entry with a `problem` was found and did not answer, usually because a dialog is open in it.
- `schematic` says the same about the sheets, on its own: they can be ready when the board is not. `live` is true when KiCad 11 has the schematic open and shows a change at once. `waiting` names a change that waits for a decision, and `copy` is where it can be looked at.

### Moving a draft into KiCad

A finished [draft](scripting-api/Draft.md) goes into the open board in one step, from the script that made it or later:

| Where | How |
|---|---|
| Script | `d.apply()`, or `d.apply(#{ name: "SIG on F.Cu", on_errors: "keep" })` |
| MCP | `kicad_apply` with `changes`, the list that `d.items()` returned |
| Command line | `pcbcraft kicad apply changes.json`, with the same list in a file. `-` reads standard input |

```sh
pcbcraft script run route.rhai > changes.json     # ends with d.items()
pcbcraft kicad apply changes.json --dry-run       # changes nothing
pcbcraft kicad apply changes.json --name "SIG on F.Cu"
```

What it does, in this order:

1. Finds the KiCad that has the board open, and stops when the editor and the file differ. The draft was measured on the file.
2. Checks every change again by pcbcraft's rules, and that KiCad knows the nets. A change that breaks a rule stops here. `--force` sends it anyway, for places that the custom rules of the project allow.
3. Makes everything in KiCad at once, as one undo step with the name you give.
4. Fills the zones, and compares KiCad's DRC with the one before.
5. Saves the board in KiCad when the DRC is no worse. Until then the file is as it was.

A new via that no track and no pad of its net touches, such as one between two ground planes, becomes a *free* via, as when you place it by hand. KiCad 10.0.7 and later then leave its net alone. An older one can give it the net of a pour around it, and then `apply` takes the change back and says so.

A draft can hold new tracks, vias, moved parts, and removed tracks together. The answer:

| Key | Meaning |
|---|---|
| `ok` | The change is confirmed by the DRC and saved |
| `applied`, `confirmed`, `saved` | How far it got |
| `takenBack`, `kept` | How it ended when it was not saved |
| `problem` | Why, and what to do. Null when `ok` |
| `items` | Each change with its number, `kind`, `net` or `ref`, and the `ids` of its tracks and vias, or of its part, in KiCad. Removed tracks have their `nets` and their number, `removed` |
| `violations` | The rules of pcbcraft that the draft breaks |
| `opens` | Nets that the draft leaves in more pieces than on the board, also with the pours filled again. The DRC then finds a connection missing |
| `drc` | What KiCad's DRC reports more or less than before: `errors`, `appeared`, `gone`, `unrouted`, and `total`, as in [`verify`](scripting-api/Draft.md#verify). `netChanged` lists new copper that took another net when the zones were filled |

An error (exit code 1) means that nothing was changed. The DRC takes seconds, 10 to 20 on a large board.

To take a saved change back by hand, press undo in KiCad twice: filling the zones is a step of its own.

### Moving parts

A part moves with its pads, texts, and drawings. `side` puts it on the front or on the back, and KiCad turns it over by its own flip command. Tracks stay where they are. A connection that breaks makes the DRC worse, so remove the old tracks and draw the new ones in the same draft.

A locked part stays, unless the change says `locked: true`. The lock stays on.

Some parts cannot be moved this way, because KiCad's API loses something in their footprint, or because pcbcraft cannot turn it:

- Parts with a group, a dimension, a table, component classes, or a stackup of their own.
- Parts with a keepout whose fill settings are not KiCad's defaults, or with a locked zone. A keepout is never filled, but its settings are in the file, and KiCad's DRC warns when they differ from those in the library. Many radio modules and switches of KiCad's own library have such a keepout.
- In KiCad 10, parts with a text box whose border is not the plain one of 0.1 mm, and parts with a hatched drawing.
- Parts with a text box or a rectangle with round corners, by other angles than 90, 180, and 270 degrees, and parts with a picture by any angle or to the other side.

`move` and `summary` say so under `stuck`, `verify` is not `ok` with such a part, and `apply` ends with an error before it changes anything. Move the part by hand in KiCad, save, and make the draft on the new board. Net ties, and parts with a copper zone in the footprint, can be moved.

KiCad takes a moved part as a new version of the whole footprint. pcbcraft therefore compares the board before and after as well. When something got lost or something else changed, it presses undo in KiCad, and the error says what it was. A common case is a forced draft that puts a pad on a track of another net: KiCad changes the net of the track without a word. KiCad 11.0.0-rc1 has two of its own: it forgets the angle of a text that is turned against its part, which is repaired in later versions, and it puts zones and text boxes in a footprint in the wrong place.

### Removing old tracks

A draft can remove tracks and vias of the board, by net, by a point on the track, by pad, by part, or by their ids: see [`unroute`](scripting-api/Draft.md#unroutewhat). In KiCad they go in the same undo step as the new ones, and `take_back` puts them back with the ids they had.

Three kinds stay, and the draft says so under `stays` before anything happens:

- Locked tracks and vias, unless the change says `locked: true`.
- Tracks of a length tuning pattern. KiCad deletes the whole pattern with any of them.
- Tracks and vias in a group. KiCad's API does not carry the group, so they could not be put back into it.

The last two have to be changed by hand in KiCad. Unlocking does not help there.

### What is locked

Somebody locked it on purpose, so `force` does not go over a lock. `locked: true` on a move or an unroute does, for this change alone, and `items` in the answer says so again. It is meant for a user who agreed. To take the locks off instead, select the tracks or parts in KiCad, right-click, choose Locking > Unlock, and save the board.

### When the DRC gets worse

`--on-errors` decides, for each `apply`:

- `take_back`, the default, removes the change again. The board in KiCad is as before, and the file was never touched.
- `keep` leaves the change in the editor without saving it, for someone who wants to look at the problem in KiCad.

`pcbcraft.yaml` sets the usual choice for a project:

```yaml
kicad:
  on_errors: keep
```

A draft that connects copper of two nets is never saved by itself, also when `--force` sent it and the DRC says nothing: KiCad gives a track the net of the pad it touches, so its DRC does not always see it.

### A change that was kept

`pcbcraft kicad status` names a change that waits, and `apply` refuses the next one until it is ended:

- `pcbcraft kicad resolve save` saves the board with it. It refuses when something else was edited in KiCad since, because it would save those edits as well. Save in KiCad then, or add `--edits`.
- `pcbcraft kicad resolve take_back` removes the change, and leaves other edits alone.

`pcbcraft kicad resolve save --edits` saves the board as it is in KiCad, with everything a person edited there. It works without a waiting change too, so an agent can save the board when the user asks for it. `kicad status` lists those edits under `differences`, and the answer lists them under `edits`, without what the waiting change did. `edits` is null when the file had the format of an older KiCad, because the two cannot be compared then, and `note` says so.

Saving or undoing the change in KiCad itself ends it as well. What is needed to take it back is in `.pcbcraft/kicad/` beside the board, so this also works in a later session.

### Saving a schematic

A finished [draft of the schematic](scripting-api/SchematicDraft.md) goes into the files of the sheets. No KiCad has to run for this, but `kicad-cli` has to be installed. What an open schematic editor needs depends on its version:

- **KiCad 10: close it first**, and open it again afterwards. Nobody can tell it that the files are new, and its next save would write over the change.
- **KiCad 11: it can stay open** when [its API is on](#turning-the-api-on) and everything in it is saved. It reads the sheets again and shows the change at once. Its own undo list is empty after that, see [Undo](#undo).

The board editor can stay open in both.

| Where | How |
|---|---|
| Script | `d.apply()`, or `d.apply(#{ name: "USB input", on_errors: "keep" })` |
| MCP | `kicad_schematic_apply` with `changes`, the list that `d.items()` returned |
| Command line | `pcbcraft kicad schematic-apply changes.json`, with the same list in a file. `-` reads standard input |

What it does, in this order:

1. Stops when something in KiCad is in the way: an open editor of KiCad 10, or one of KiCad 11 with unsaved edits, with a dialog open, or while something is being drawn or moved. It also stops when an earlier change still waits.
2. Stops when the sheets would be hard to read: something overlaps, crosses, or has no room. `--force` goes on.
3. Writes the sheets into a copy of the project, and lets KiCad read it. The netlist has to connect every pin as the draft says, and the ERC may not find an error that was not there before.
4. Saves the sheets of the project, all of them or none. An open KiCad 11 reads them again. If it does not, the files are put back as well.

What the draft does not mention stays in the files as it was. `--dry-run` stops after step 3.

Sheets of KiCad 10 and 11 keep their format. An older format cannot be changed: open the schematic in KiCad and save it once, which updates all of its sheets. For the format of KiCad 11 the `kicad-cli` of KiCad 11 is needed. When that of KiCad 10 is found first, name the other one in `KICAD_CLI`.

The answer:

| Key | Meaning |
|---|---|
| `ok` | The change is confirmed by KiCad and saved |
| `confirmed`, `saved` | How far it got |
| `takenBack`, `kept` | How it ended when it was not saved |
| `problem` | Why, and what to do. Null when `ok` |
| `sheets` | The sheets that change: `sheet`, `file`, and `isNew` |
| `violations`, `noRoom` | What makes the sheets hard to read, as in [`summary`](scripting-api/SchematicDraft.md#summary) |
| `check` | What KiCad says, as in [`verify`](scripting-api/SchematicDraft.md#verify) |
| `copy` | Where a change that was kept can be looked at |
| `note` | What is left to do in KiCad |

An error (exit code 1) means that nothing was changed. The check takes a second on a small project, and 8 seconds on one with 2 MB of sheets.

In KiCad 10, open the schematic again to see the change. *Tools > Update PCB from Schematic* in the board editor brings new parts and nets to the board.

When KiCad finds an error, `--on-errors` decides, with the same setting in `pcbcraft.yaml` as for the board. `take_back` drops the change, and the project never had it. `keep` leaves it in a copy of the project in `.pcbcraft/kicad/`, and `copy` names the folder. Open the copy in KiCad to look at the problem, close it again, and end the change:

- `pcbcraft kicad resolve save --document schematic` saves it into the project with its errors.
- `pcbcraft kicad resolve take_back --document schematic` drops it.

### Undo

KiCad cannot undo what was written into the files of the sheets, so pcbcraft can. After a change is saved, `pcbcraft kicad resolve take_back --document schematic` puts the sheets back as they were, until the next change is saved. An open KiCad 11 goes back with them. It refuses when somebody saved one of these sheets since, because it would take back that work as well.

### Files that appear beside the project

- `.pcbcraft/kicad/` holds what is needed to take the last change back, and the copy of a change that was kept. It does not belong in version control.
- `.kicad_prl` keeps the view settings of one person. `kicad-cli` writes it too when it reads a board.
- `.kicad_pro` can change with a board, because KiCad writes it whenever it saves one.
