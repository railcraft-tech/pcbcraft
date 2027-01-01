---
name: pcbcraft-kicad
description: >
  Change a KiCad board, open in KiCad or not: route tracks, add vias, move parts,
  replace old tracks, and put a finished draft on the board, with pcbcraft's
  kicad_status, kicad_apply, and kicad_resolve or d.apply() in a script. Use
  whenever the user asks to route, reroute, draw, place, move, or change
  something on the board in KiCad or pcbnew, and before any other way of
  editing a board. It sets the order: plan and check with pcbcraft's geometry
  tools first, move the finished change into KiCad last. For a schematic see
  pcbcraft-schematic.
---

# Changing a board in KiCad

**Plan in pcbcraft, move to KiCad last.**

1. Ask the board and try variants in a script with a draft: `board()`, `b.draft()`. A check takes 1 to 2 ms and says what is in the way and by how much. The pcbcraft-scripting skill has the recipe. Nets that only have to be connected are found by `d.route(net)` and `d.autoroute()`. You draw the ones that matter: supplies, pairs, clocks, antennas.
2. Look at `d.summary()` and `d.picture()`, and improve the draft until it is finished. Then run `d.verify()` once: KiCad checks a copy.
3. Run `d.apply()` once. KiCad gets the whole change in one step, fills the zones, runs its DRC, and saves the board when nothing got worse. This is the final confirmation. When no KiCad has the board open, the change goes into the file with the same checks.

Never use KiCad to find out whether something fits. It draws a track across a foreign pad without complaint. The answer comes 10 to 30 seconds later from a DRC, without a hint where to go instead. In the same time a draft tries thousands of places. One `apply` for a finished change, not one per track.

## Before the first apply

`kicad_status` says whether the board is ready, and `savesTo` where a change goes: `KiCad` when it is open there, `file` when nobody has it open. When it is not ready, `problem` says what is missing, and usually only the user can do it: turn on the API or close the board, save it, close a dialog. Ask them. `differences` names each edit that is not saved, so you can say what it is. When the user wants you to save it, call `kicad_resolve` with `save` and `edits: true`. Its `edits` say what was saved, and null there means that nobody knows, see `note`. Do not work around it, and do not delete a lock file unless the user says that KiCad is not running. Never edit the `.kicad_pcb` file yourself.

Everything before `apply` works without KiCad running. No window is needed for `apply` either, so do not ask the user to open KiCad. With `savesTo: "file"` there is no undo in KiCad: `backup` in the answer names the board from before, and only the last one is kept.

## Apply

```rhai
let done = d.apply(#{ name: "SIG from R1 to R2" });
```

- `name` is the undo step the user sees in KiCad. Say what the change is for.
- To show a proposal first, emit `d.items()` and the picture, and wait. When the user agrees, pass exactly that list to `kicad_apply` as `changes`.
- Asked for a proposal: show the picture and stop. Asked to change the board: apply.

Read the answer:

| Answer | What is true | What to do |
|---|---|---|
| `ok: true` | On the board, confirmed by KiCad's DRC, saved | Say so. Later questions see the new board |
| `takenBack: true` | The DRC got worse, and the board is as before | Read `drc.appeared` and `drc.netChanged`, which names new copper that touches another net. Go back to the draft, not to KiCad |
| `kept: true` | In the editor, or waiting beside the file. Not saved | Say what `problem` and `drc` say, and end it with `kicad_resolve` |
| `applied: false` with `violations` | The draft breaks a rule, and KiCad was not asked | Change the draft |
| An error | Nothing was changed | Do what the message says |

## Moving parts and routing again

One draft holds the whole change: the old tracks taken away, the parts moved, the new tracks. In KiCad it is one undo step, so the board is never half done.

```rhai
d.unroute(#{ part: "R1" });                             // its tracks would stay where they are
d.move("R1", #{ at: [20, 27], rotation: 90 });
d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[20, 27.825], [23.175, 24], [23.175, 20]] });
emit(d.summary().opens);                                // [], or the nets that are not connected again yet
```

- Before `apply`, `opens` in the summary is empty. A net in it lost a connection, which makes the DRC worse, so everything would be taken back. A net in `untilFilled` is fine: its pour connects it when KiCad fills it again. `stillOpen` has the nets that were open before the draft. Before you call the board finished, it is empty too, and so is `stayed` of `verify` and of `drc` in the answer of `apply`: the errors that were there before.
- `alsoAt` in the answer of `unroute` names the pads of other parts that lost a track with it. The vias that they share with the part and a pour stay.
- A new track or via that the board has already is left out, and `alreadyThere` in the summary and in the answer of `apply` lists it. So a script can draw a whole way again when only a part of it is new.
- After a move, `d.route(net)` connects each net that `opens` names, and says what is in the way when it cannot. `d.as_board().escape("U1")` says before that whether every pad of a part can still be left.
- Tracks and vias cut the pours they go through. `cutOff` in the summary has to be empty as well, or a plane falls into islands and pads lose their supply. `d.refill()` shows the islands of each pour before and after. Move the tracks that cut it, or give the pads another way. `starved` has to be empty too: pads with too few thermal bridges left are an error in the DRC. So are new `necks` of `d.refill()`, places where a pour is too narrow. When `apply` was taken back for `connection_width`, `at` in `drc.appeared` says where.
- Locked parts and tracks stay, and so do groups and length tuning patterns. Somebody meant that. `stays` in the answer of `unroute` sums it up by net and reason. Say what is locked and ask, instead of planning around it in silence. When the user agrees, `locked: true` on that `move` or `unroute` goes over the lock, and the change says so in `items()`. Groups and patterns have to be changed in KiCad by hand, and unlocking does not help there.
- A new copper zone (`d.zone`) and changes of the silkscreen (`d.text`, `d.line`, `d.set_text`, `d.erase`) can only be written while no KiCad has the board open. Otherwise `apply` refuses the whole draft: ask the user to close the board there, or to do it by hand. A keepout of the draft (`d.keepout`) is for planning and never gets to the board.
- Two parts that change places go in one `d.move_all([...])`. Only the end has to fit.
- A via that no track and no pad of its net touches is in `freeVias` of the summary. For one between two planes that is right. One without `pours` connects nothing.
- Some parts cannot be moved through KiCad's API, for example one with a group in its footprint, and many radio modules because of their keepout. `stuck` in the answer of `move` says why, and `verify` is not `ok` with such a part. Look at it before you plan around the new place. Ask the user to move the part by hand and to save, then go on with the rest. Or ask them to close the board in KiCad: a change of the file can move nearly all of them.

## The schematic

It goes the same way: a draft in a script, pictures, and one `apply` at the end. The [pcbcraft-schematic](../pcbcraft-schematic/SKILL.md) skill has the recipe. Two things differ from the board:

- `d.apply()` of a schematic draft saves into the files. So the schematic editor of KiCad 10 has to be **closed**, while the board may be open. That of KiCad 11 may stay open. `schematic` in the answer of `kicad_status` says whether the sheets are ready, and what the user has to do when not.
- `kicad_resolve` needs `document: "schematic"`. It also takes back the change that was saved last.

A change of the circuit starts there. After it is saved, the board has to follow:

1. `kicad_update_pcb` without `apply` says what would change. `summary` counts the changes. Look at `add`, `change`, `extra`, `nets`, `oldNets`, `leftOnPads`, and `notes`; `fields` has only what is written in the parts, such as descriptions. An `extra` part that somebody placed on purpose, such as a logo or a mounting hole, stays unless you ask for `delete_extra`. Copper of a net that is gone (`oldNets`) stays unless you ask for `delete_copper`.
2. When nobody has the board open, `apply: true` writes it. The new parts wait in rows below the board. When KiCad has it open, the user does it with *Tools > Update PCB from Schematic* and saves, or closes the board so that you can.
3. Place and route the new parts with a draft.

Another footprint for a part with a symbol is a change of the schematic. A hole or logo that is only on the board gets it with `footprint: ["H3=Library:Name"]`. The rest of the update happens too, so look at `change` first.

Look at `padSettings` whenever a part gets a footprint. It names what was set on its pads by hand, such as a solid connection to a zone. After `kept: false` ask whether the board still needs it, and tell the user: pcbcraft cannot set it, KiCad's pad properties can. `reset_pads: true` beside `refresh` drops these settings on purpose, for a footprint that was corrected by taking one out.

A footprint that was corrected in its library reaches the board with `refresh: ["J6"]`. Place, side, and angle stay, but the tracks at its pads may not fit any more. Then the DRC has new errors, the update is taken back, and `drc` says where. Only new tracks on the updated board mend that. Tell the user which errors these are, and when they agree, update with `on_errors: "keep"`, end that with `kicad_resolve` and `save`, and mend the tracks at once with a draft: `d.unroute(#{ pad: "R79.1" })` for each pad in `leftOnPads`, then the new ones.

## When KiCad finds errors

`on_errors` decides, for each apply on this board and each `kicad_update_pcb` with `apply`:

- `take_back`, the default: when you go on by yourself with a better draft.
- `keep`: when the user wants to look at the result in KiCad, or when the error is known and accepted on this board.

If the user told you which, do that. A kept change blocks the next `apply` until it is ended: `kicad_resolve` with `take_back`, or with `save` when the user accepted the errors. Do not save errors on your own.

`force: true` sends a draft that breaks pcbcraft's rules. pcbcraft follows the project's `.kicad_dru`, so this is only for a place that KiCad's DRC allows and pcbcraft does not. Do not use it to get past a violation.

## What to tell the user

Say which of these is true: it is a draft, KiCad verified it on a copy, or it is confirmed and saved, in KiCad or in the file. After an apply, undo in KiCad takes two steps, because filling the zones is one of its own.
