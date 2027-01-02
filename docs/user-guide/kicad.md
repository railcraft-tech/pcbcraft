# KiCad

pcbcraft reads the saved files of a project. The commands here bring a finished change into KiCad, which has the last word on it:

- A change of the board goes into the KiCad that has it open, over its API. When nobody has it open, it goes into the file: see [A board that is not open](#a-board-that-is-not-open).
- A change of the schematic goes into the files of its sheets, after KiCad has checked a copy. See [Saving a schematic](#saving-a-schematic).
- What changed in the schematic goes to the board with `kicad update-pcb`, when nobody has the board open. See [Update the board from the schematic](#update-the-board-from-the-schematic).

Plan changes with the [geometry commands](geometry.md) and [scripts](scripting.md). They answer in milliseconds, name what is in the way, and need no running KiCad.

## A new project

```bash
pcbcraft project new amplifier
pcbcraft project new boards/amplifier
```

This makes `amplifier.kicad_pro`, `.kicad_sch`, and `.kicad_pcb`, as *File > New Project* does it in KiCad 10: an empty schematic, an empty board with two copper layers, and KiCad's usual rules and net class. Folders on the way are made too. When one of the files is there already, nothing is written.

Then, in this order:

1. `pcbcraft stackup apply` gives the board its layers. See [Stackups](stackups.md).
2. `pcbcraft board setup jlcpcb` sets the rules of the fabricator, which depend on the number of layers. See [Board setup](board-setup.md).
3. A script [draws the schematic](scripting-api/SchematicDraft.md).
4. `pcbcraft kicad update-pcb --apply` brings its parts into the board. See [Update the board from the schematic](#update-the-board-from-the-schematic).

Give each project a folder of its own. In a folder with two, every command has to be told which one it is about.

### Turning the API on

A board that is open in KiCad needs it. A board that is not open and the schematic do not, but with it the schematic editor of KiCad 11 can stay open.

1. In KiCad open *Preferences > Plugins* and turn on *Enable KiCad API*.
2. Restart KiCad and open the board.

It works with KiCad 10 and 11 on Linux and macOS. KiCad 11 is not released yet, and was tested as 11.0.0-rc1. A board with a scaled footprint, which is new in KiCad 11, cannot be read yet. pcbcraft finds KiCad through its socket in the `kicad` directory of the temporary directory. `KICAD_API_SOCKET` names another one.

### The KiCad bridge

pcbcraft talks to an open KiCad through a small program, [`pcbcraft-kicad-bridge`](https://github.com/railcraft-tech/pcbcraft-kicad-bridge). It is free software with a licence of its own, GPL-3.0-or-later. There is nothing to set up:

- The archives of pcbcraft have it beside `pcbcraft`. Keep the two in one directory.
- When it is missing or has another version, pcbcraft downloads the right one from GitHub into `~/.local/bin/pcbcraft-kicad-bridge`, compares its checksum, and says so on stderr. This happens once, and only when KiCad is running with its API on.

| Variable | What it does |
|---|---|
| `PCBCRAFT_NO_DOWNLOAD=1` | pcbcraft downloads no bridge, and says where to get it |
| `PCBCRAFT_KICAD_BRIDGE` | The path of the bridge to use, for example one that you built |

Without a bridge a board that is open in KiCad is not changed. A board that nobody has open does not need it.

### Is the board ready

`pcbcraft kicad status` says whether changes can go into the board now. It changes nothing.

```json
{
  "ok": false,
  "board": "/home/me/radio/radio.kicad_pcb",
  "open": true,
  "savesTo": "KiCad",
  "unsaved": true,
  "differences": ["footprint C113 (Reference: at 0 1.2 0 → 0 1.4 0)"],
  "problem": "The board has edits in KiCad that are not in the file: footprint C113 (Reference: at 0 1.2 0 → 0 1.4 0). When they are finished, save the board in KiCad, or call kicad_resolve with save and edits: true when the user agrees.",
  "running": [{"version": "10.0.8", "socket": "/tmp/kicad/api.sock", "boards": ["/home/me/radio/radio.kicad_pcb"], "schematics": [], "problem": null}],
  "schematic": {"ok": true, "live": false, "file": "/home/me/radio/radio.kicad_sch", "problem": null, "waiting": null, "copy": null}
}
```

- `ok` is true when a change can be applied: the board is open and the file has everything that the editor has, or nobody has it open. Otherwise `problem` says what to do.
- `savesTo` says where the change goes: `KiCad`, or `file`. It is null when KiCad has the board open and its API does not answer.
- `unsaved` compares the open board with the file. It is null when that cannot be told: the API does not answer, or the file has the format of an older KiCad, which is converted when it is opened. Save the board once in KiCad then.
- `differences` names every item that the open board has in another way than the file, and what changed in it first: how the file has it, and how KiCad has it. An angle of -90 and one of 270 degrees are the same, and zone fills do not count.
- A project without a board has null for all of these, and only `schematic` counts.
- `running` lists every KiCad that listens, with what it has open. An entry with a `problem` was found and did not answer, usually because a dialog is open in it.
- `schematic` says the same about the sheets, on its own: they can be ready when the board is not. `live` is true when KiCad 11 has the schematic open and shows a change at once. `waiting` names a change that waits for a decision, and `copy` is where it can be looked at.

### Moving a draft into KiCad

A finished [draft](scripting-api/Draft.md) goes into the board in one step, from the script that made it or later:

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

1. Finds the KiCad that has the board open, and stops when the editor and the file differ. The draft was measured on the file. Without such a KiCad it works on [the file](#a-board-that-is-not-open).
2. Checks every change again by pcbcraft's rules, and that KiCad knows the nets. A change that breaks a rule stops here. `--force` sends it anyway, for places that KiCad allows and pcbcraft does not.
3. Makes everything in KiCad at once, as one undo step with the name you give.
4. Fills the zones, and compares KiCad's DRC with the one before.
5. Saves the board in KiCad when the DRC is no worse. Until then the file is as it was.

A new via that no track and no pad of its net touches, such as one between two ground planes, becomes a *free* via, as when you place it by hand. KiCad 10.0.7 and later then leave its net alone. An older one can give it the net of a pour around it, and then `apply` takes the change back and says so.

A draft can hold new tracks, vias, moved parts, and removed tracks together. So it can new and changed texts and lines. New copper zones go only to [a board that is not open](#a-board-that-is-not-open). With something in the draft that an open board cannot get, `apply` refuses it before anything changes. Close the board there and apply again, or do it by hand. Keepouts of a draft are never written, they are only for planning. The answer:

| Key | Meaning |
|---|---|
| `ok` | The change is confirmed by the DRC and saved |
| `applied`, `confirmed`, `saved` | How far it got |
| `takenBack`, `kept` | How it ended when it was not saved |
| `savesTo` | `KiCad`, or `file` for a board that nobody has open |
| `backup` | Only for a file: where the board from before is |
| `problem` | Why, and what to do. Null when `ok` |
| `items` | Each change with its number, `kind`, `net` or `ref`, and the `ids` of its tracks and vias, or of its part, in KiCad. Removed tracks have their `nets` and their number, `removed` |
| `violations` | The rules of pcbcraft that the draft breaks |
| `opens` | Nets that the draft leaves in more pieces than on the board, also with the pours filled again. The DRC then finds a connection missing |
| `stillOpen` | The other nets that are in several pieces. They were so before, and the DRC counts them in `unrouted` |
| `alreadyThere` | New tracks and vias that are on the board already, with the same net, layer, width, and ends. They are left out, so the change does not have them: taking it back leaves them on the board. Each has `change`, `kind`, `net`, and its place. When the draft has nothing else, `apply` ends with an error |
| `drc` | What KiCad's DRC reports more or less than before: `errors`, `appeared`, `gone`, `stayed`, `unrouted`, and `total`, as in [`verify`](scripting-api/Draft.md#verify). `stayed` names the errors that the board had before. `netChanged` lists new copper that took another net when the zones were filled |

An error (exit code 1) means that nothing was changed. The DRC takes seconds, 10 to 20 on a large board.

To take a saved change back by hand, press undo in KiCad twice: filling the zones is a step of its own.

### A board that is not open

On a server, or on a copy of a project, no KiCad has the board open. The same commands then change the file, with the same checks:

1. The change goes into the text of the board. Everything that it does not touch stays letter by letter.
2. `kicad-cli` fills the zones in a copy, and only the zones come back from there. Its DRC then compares the board with the one before.
3. The file is replaced in one step when the DRC is no worse. It is not when somebody else wrote it in the meantime.

There is no undo for a file, so the board from before stays in `.pcbcraft/kicad/`, and `backup` in the answer names it. The next change replaces it. With `on_errors: "keep"` the change waits there too, until `kicad resolve`.

A lock file `~radio.kicad_pcb.lck` beside the board means that KiCad has it open. The change is then refused as long as no API answers, because the next save in KiCad would write over it. Close the board there, or turn the API on. After a crash the lock file stays: open the board in KiCad again, or delete the file.

- The file needs the format of the installed `kicad-cli`. An older one is refused. Save the board once in KiCad, or run `kicad-cli pcb upgrade radio.kicad_pcb`.
- Teardrops come from the filled copy too, because KiCad makes them anew when it fills the zones. When the board has them turned on, new tracks and vias get theirs.
- New copper zones of a draft ([`d.zone`](scripting-api/Draft.md#zoneargs)) are added here, and filled with the others.
- Texts and lines of a draft ([`d.text`](scripting-api/Draft.md#textwords-args), `d.line`, `d.set_text`, `d.erase`) are changed here whatever version the bridge has.
- What [KiCad's API cannot move](#moving-parts) can be moved here, except for a part with a dimension or a table, and a turn of a part with a text box, a picture, or a barcode.

### Moving parts

A part moves with its pads, texts, and drawings. `side` puts it on the front or on the back, and KiCad turns it over by its own flip command. Tracks stay where they are. A connection that breaks makes the DRC worse, so remove the old tracks and draw the new ones in the same draft.

A locked part stays, unless the change says `locked: true`. The lock stays on.

Some parts cannot be moved this way, because KiCad's API loses something in their footprint, or because pcbcraft cannot turn it:

- Parts with a group, a dimension, a table, component classes, or a stackup of their own.
- Parts with a keepout whose fill settings are not KiCad's defaults, or with a locked zone. A keepout is never filled, but its settings are in the file, and KiCad's DRC warns when they differ from those in the library. When the project has other defaults for new zones, KiCad puts those into every keepout. pcbcraft does not say that before, but `apply` undoes it. Many radio modules and switches of KiCad's own library have such a keepout.
- In KiCad 10, parts with a text box whose border is not the plain one of 0.1 mm, and parts with a hatched drawing.
- Parts with a text box or a rectangle with round corners, by other angles than 90, 180, and 270 degrees, and parts with a picture by any angle or to the other side.

`move` and `summary` say so under `stuck`, `verify` is not `ok` with such a part, and `apply` ends with an error before it changes anything. Move the part by hand in KiCad, save, and make the draft on the new board. Or close the board in KiCad: then the change goes into [the file](#a-board-that-is-not-open), which loses nothing. Net ties, and parts with a copper zone in the footprint, can be moved.

The same is true for a text of such a part: `d.set_text` works in a draft, and `apply` refuses it while KiCad has the board open. KiCad hides only the fields of a part, such as its reference and its value, not its other texts.

KiCad takes a moved part, and one with another text, as a new version of the whole footprint. pcbcraft therefore compares the board before and after as well. When something got lost or something else changed, it presses undo in KiCad, and the error says what it was. A common case is a forced draft that puts a pad on a track of another net: KiCad changes the net of the track without a word. KiCad 11.0.0-rc1 has two of its own: it forgets the angle of a text that is turned against its part, which is repaired in later versions, and it puts zones and text boxes in a footprint in the wrong place.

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

`--on-errors` decides, for each `apply` and each `update-pcb --apply`:

- `take_back`, the default, removes the change again. The board in KiCad is as before, and the file was never touched.
- `keep` leaves the change in the editor without saving it, for someone who wants to look at the problem in KiCad.

`pcbcraft.yaml` sets the usual choice for a project:

```yaml
kicad:
  on_errors: keep
```

A draft that connects copper of two nets is never saved by itself, also when `--force` sent it and the DRC says nothing: KiCad gives a track the net of the pad it touches, so its DRC does not always see it.

### A change that was kept

`pcbcraft kicad status` names a change that waits, and `apply` and `update-pcb --apply` refuse the next one until it is ended:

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
2. Stops when the sheets would be hard to read: something overlaps, crosses, or has no room. `--accept near` takes what is too near to something else and keeps all other rules, for a sheet that is as dense already; the names are those of `rule` in `violations`, and `problem` says which ones to write. `--force` turns all of them off.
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

In KiCad 10, open the schematic again to see the change. New parts and nets come to the board with [`kicad update-pcb`](#update-the-board-from-the-schematic), or with *Tools > Update PCB from Schematic* when KiCad has the board open.

When KiCad finds an error, `--on-errors` decides, with the same setting in `pcbcraft.yaml` as for the board. `take_back` drops the change, and the project never had it. `keep` leaves it in a copy of the project in `.pcbcraft/kicad/`, and `copy` names the folder. Open the copy in KiCad to look at the problem, close it again, and end the change:

- `pcbcraft kicad resolve save --document schematic` saves it into the project with its errors.
- `pcbcraft kicad resolve take_back --document schematic` drops it.

### Update the board from the schematic

`pcbcraft kicad update-pcb` does what *Tools > Update PCB from Schematic* does in KiCad, in the file of a board that nobody has open. Without `--apply` it only says what would change, also for an open board.

```sh
pcbcraft kicad update-pcb                        # what would change
pcbcraft kicad update-pcb --apply                # change the board
pcbcraft kicad update-pcb --refresh J6 --apply   # J6 gets the present footprint of its library
pcbcraft kicad update-pcb --footprint H3=MountingHole:MountingHole_3.2mm_M3 --apply   # H3 has no symbol
```

In a script and over MCP it is `kicad_update_pcb`, with the same options: `kicad_update_pcb(#{ refresh: ["J6"], apply: true })`.

| Option | Meaning |
|---|---|
| `--apply` | Write the board |
| `--refresh REF,REF` | Take the footprint of these parts from the library anew, for example after it was corrected there |
| `--reset-pads` | Take the pads of these parts as the library has them, without [what was set on them](#what-was-set-on-the-pads) on the board |
| `--title` | Take over the [title block](#the-title-block) of the main sheet |
| `--footprint REF=LIBRARY:NAME` | Another footprint for a part that is only on the board, such as a hole without a symbol. Can be given more than once. A part with a symbol gets its footprint in the schematic |
| `--by-reference` | A part whose symbol is gone belongs to the new symbol with the same reference. For a part that was deleted in the schematic and drawn again |
| `--delete-extra` | Delete the parts that the schematic does not have. Locked ones stay, and those that are marked as not in the schematic. When the board has a part of the schematic more than once, all of them stay, and a note names it |
| `--on-errors` | `take_back` or `keep`: [what happens](#when-the-drc-gets-worse) when the DRC finds new errors |
| `--delete-copper` | Delete the tracks, vias, and zones of nets that no pad has any more, for example after a part was deleted. Locked ones stay, and those in a group or a tuning pattern |

A part of the board belongs to the symbol that KiCad noted in it, so a new reference is a change and not a new part. What follows the schematic: reference, value, fields, footprint, the sheet, the marks *do not populate*, *exclude from BOM* and *exclude from position files*, and the net of every pad. A sheet that was last saved before KiCad 10 cannot say *exclude from position files*, so that mark stays as the board has it.

The variants of KiCad 10 come along too: their list, and what each changes about a part. A variant that only the board has stays as it is, and `notes` names it. When a variant only got another name in the schematic, delete the old one in KiCad. A variant that names another footprint for a part is in `notes` too: the board has [one footprint for all variants](exporting.md#variants).

The fields of the symbol win over those of the footprint, also when they are empty: that is how KiCad's parity check compares them. A field that only the footprint has stays.

- New parts stand in rows below the board, sheet by sheet. Place them with a [draft](scripting-api/Draft.md) afterwards.
- The fields of a new footprint look as on the board already: when more than half of the parts with the same footprint hide their reference, or have it at another place or in another size, a new part has it so too. Each of these is asked by itself. Otherwise it is as in the library.
- A part with another footprint keeps its place, side, angle, and lock. A reference or value that was hidden stays hidden. Both keep their place and look too when the footprint is only taken anew, or when another one is drawn the same. With any other footprint a text that somebody moved or changed on the board stays as it is when the new part is as large as the old one, within 0.5 mm at each side. Otherwise it goes where the new footprint has it, and `notes` names it. Lines and texts that somebody added to the footprint on the board go with the old one. `notes` counts them by layer, as far as the library of the old footprint is there.
- A part that is only on the board keeps its reference, fields, marks, and the nets of its pads by their numbers too. A value that was the name of the old footprint becomes that of the new one. When several parts have the same reference, such as `REF**`, the answer names their ids, and `--footprint` takes an id in place of the reference. A new pad has no net, and `notes` says so: only a symbol can give it one.
- Tracks, vias, and zones of a net that only got a new name go along. When its pads went to several nets, `notes` says that the copper has to be cut.
- Footprints come from the libraries that KiCad knows for the project. When a library is not installed, a part of the board with the same footprint is the source, and `from` says `board`.

#### The title block

KiCad's own update leaves the title block of the board alone, so its revision easily stays the old one. The Gerber job file and the drawings of the board have it from there. `titleBlock` in the answer lists the rows that the main sheet has in another way, with `what`, `from`, and `to`, and a note says so. `--title` takes them over. A row that is empty in the sheet stays as the board has it.

#### What was set on the pads

On the board a pad can have settings of its own: how it joins a zone, a clearance, the margins of its mask and paste, teardrops, and its length in the package. The footprint can have some of them for all of its pads. No drawing shows them, so `padSettings` lists them for every part that gets a footprint:

- A footprint that is taken anew leaves them on the pads with the same number, where the library says nothing about them. What the library says counts, and the list names it in `library`.
- Another footprint does not take them over. The list names what somebody had set, so that you can set it again where the board still needs it.
- `--reset-pads` takes them away. Use it after a footprint was corrected by taking such a setting out of it. Nothing else tells you that the board still has it.

| Key | Meaning |
|---|---|
| `ref`, `pads` | The part, and the numbers of its pads. `pads` is `null` for a setting of the footprint |
| `setting`, `value` | The name as in KiCad's file, such as `zone_connect`, `clearance`, or `thermal_gap`, and what was set. `zone_connect` is `solid`, `thermal`, `thermal_through` (only through pads have bridges), or `none` |
| `library` | What the library says instead, or `null` |
| `kept` | The new pads have it |

With `--apply` KiCad checks a copy of the project first, the board against the schematic too, and fills the zones. The board is written when its DRC finds no new errors, and the one from before is in `backup`. Missing connections do not count, because new parts have no tracks yet.

New errors end an update [like a draft](#when-the-drc-gets-worse): `take_back` leaves the board as it was, and `keep` lets the update wait until `kicad resolve`. Some errors can only be mended on the updated board, for example when a new footprint has a pad on an old track. Then update with `--on-errors keep`, save it with `kicad resolve save`, take away what `leftOnPads` names, and draw the tracks anew with a draft.

The answer:

| Key | Meaning |
|---|---|
| `ok` | Nothing is in the way, and an update with `--apply` was saved |
| `upToDate` | The board follows the schematic already |
| `summary` | How many changes there are of each kind: parts `added`, `deleted`, and `extra` (not in the schematic, and they stay), parts with another or a new footprint (`footprints`), `values`, `pads` that go to another net, `nets` whose copper goes along, `fields`, and `variants`, parts for which a variant changes something else |
| `add` | New parts: `ref`, `value`, `footprint`, `sheet`, `from` (`library` or `board`), and `at` |
| `change` | Parts whose value, footprint, reference, marks, or nets change: `ref`, `newFootprint`, and `changes`, each with `what`, `from`, and `to` |
| `fields` | Changes of the other fields, such as `Description` and `LCSC`, which the copper does not depend on: `field`, `from` (`null` when the part does not have it), `to`, and `refs`, all parts that get this change |
| `variants` | Variants that the list of the board gets |
| `titleBlock` | Rows of the [title block](#the-title-block) that are not as in the main sheet |
| `extra` | Parts that the schematic does not have: `ref`, `value`, `footprint`, `locked`, and `deleted` |
| `nets` | Nets whose copper gets a new name: `from`, `to`, and `copper`, the number of tracks, vias, and zones |
| `oldNets` | Nets with copper that no pad has any more: `net`, `copper`, and `deleted` |
| `leftOnPads` | Tracks and vias that are still on a pad which got another net or footprint: `pad` (`R79.1`), its `net`, the `nets` of that copper, `tracks`, `vias`, `lengthMm`, and `ids`, up to the next pad or branch. [`d.unroute`](scripting-api/Draft.md#unroutewhat) takes the `ids`, or the `pad`. After `--apply` it is what KiCad left so: a track that meets no pad of its old net gets that of the pad |
| `padSettings` | [What was set on the pads](#what-was-set-on-the-pads) of parts that get a footprint, and whether they keep it |
| `notes` | What somebody has to look at, such as a pin that has no pad or a symbol that names no footprint |
| `problems` | Why nothing was changed. Empty when `ok` |
| `saved`, `takenBack`, `kept` | How an update with `--apply` ended. At most one is true |
| `backup` | Where the board from before is, when the new one was saved |
| `parity`, `drc` | With `--apply`: where KiCad still sees a difference to the schematic, and what is new in the DRC. `stayed` in `drc` names the errors that the board had before, such as a track that is too near since its pad got another net |

The format of the board has to be that of the installed `kicad-cli`, as for [every change of the file](#a-board-that-is-not-open).

### Undo

KiCad cannot undo what was written into the files of the sheets, so pcbcraft can. After a change is saved, `pcbcraft kicad resolve take_back --document schematic` puts the sheets back as they were, until the next change is saved. An open KiCad 11 goes back with them. It refuses when somebody saved one of these sheets since, because it would take back that work as well.

### Files that appear beside the project

- `.pcbcraft/kicad/` holds what is needed to take the last change back, the copy of a change that was kept, and the board from before a change of its file. It does not belong in version control, and the `.gitignore` in `.pcbcraft/` leaves it out.
- `.kicad_prl` keeps the view settings of one person. `kicad-cli` writes it too when it reads a board.
- `.kicad_pro` can change with a board, because KiCad writes it whenever it saves one.
