---
name: pcbcraft-schematic
description: >
  Read, draw, or change a KiCad schematic with pcbcraft scripts: add parts,
  connect pins, name nets, make sub-sheets and titled groups, change values,
  look at pictures of a sheet, and save with d.apply() or
  kicad_schematic_apply. Use whenever the user asks to draw, design, extend,
  tidy up, or explain a schematic, to add a circuit, a symbol, a connector,
  or a supply, or to connect something in eeschema, and before any other way
  of editing a .kicad_sch file.
---

# Drawing a schematic

**A schematic is drawn for a person to read.** You decide which parts there are, what belongs together, and what is connected. pcbcraft draws it: lines where they stay short, labels elsewhere, supply symbols, frames, names and values. So say `connect`, not where a line runs.

Everything happens in scripts, with `script_run`: `schematic()` opens the project, `s.draft()` starts a change, `d.apply()` saves it. `script_api` with `object` set to `SchematicDraft` has every step and its arguments, and `Schematic` everything about reading. On the command line these are `pcbcraft script run FILE --output-dir DIR`, which writes the pictures into DIR, and `pcbcraft script api SchematicDraft`.

## Decide first

1. **List the functions**: supply, microcontroller, USB, sensor, motor driver. Each one becomes a group, and usually a sheet of its own. The main sheet then shows only boxes and how they are connected. For a small circuit with one or two functions one sheet is enough.
2. **Keep helpers with the part they serve**: decoupling capacitors at its supply pins, pull-ups at their signal, the divider at its regulator, the crystal at its chip.
3. **Know the parts**: pinout, values, and what each pin needs come from the datasheet (`parts_download_datasheet`), and the rules by subject from the table in the [pcbcraft](../pcbcraft/SKILL.md) skill. Do not make up a pinout.
4. **Leave an existing schematic in its order.** Add to the sheets and groups that are there. Do not split, rename, or rearrange what the user did not ask about.

## The script

Without a project yet, `project_new` with a `name` makes an empty one.

Look symbols and footprints up before you place a part, by words or by its order code. The symbol says how its pins are called and on which side they are:

```rhai
// needs: kicad-cli, schematic
let s = schematic();
for found in s.find_symbol("usb c receptacle 16p") { print(`${found.symbol}: ${found.description}`); }
for pin in s.symbol("Connector:USB_C_Receptacle_USB2.0_16P").pins {
    print(`${pin.pin} ${pin.name} ${pin.at} ${pin.way}`);
}
for found in s.find_footprint("usb c receptacle 16p") { print(`${found.footprint}, ${found.pads} pads`); }
#{ sheets: s.sheets, parts: s.parts.map(|p| `${p.ref} ${p.value} ${p.sheet}`) }
```

Then write the whole change in one script. Change the script and run it again until the report and the pictures are right. A draft costs nothing, and nothing is saved before `apply`:

```rhai
// needs: kicad-cli, schematic
let d = schematic().draft();
let r0402 = "Resistor_SMD:R_0402_1005Metric";

d.sheet("USB input", #{ description: "USB-C socket: 5 V and data" });   // the next steps go on this sheet
d.group("USB-C connector");                                             // and into this frame
d.place("J2", #{ symbol: "Connector:USB_C_Receptacle_USB2.0_16P", value: "USB-C", at: [0, 0],
    footprint: "Connector_USB:USB_C_Receptacle_GCT_USB4105-xx-A_16P_TopMnt_Horizontal" });
d.place("R3", #{ symbol: "Device:R", value: "5k1", pin: "1", from: "J2.CC1", by: [10, 0], rotation: 90, footprint: r0402 });
d.place("R4", #{ symbol: "Device:R", value: "5k1", pin: "1", from: "J2.CC2", by: [16, 4], rotation: 90, footprint: r0402 });
d.connect("J2.CC1", "R3.1");
d.connect("J2.CC2", "R4.1");
d.power("VBUS", "J2.VBUS");
d.power("GND", ["J2.GND", "J2.SHIELD", "R3.2", "R4.2"]);
d.source(["J2.VBUS", "J2.GND"]);                       // power comes in here
d.no_connect(["J2.SBU1", "J2.SBU2"]);
d.net("USB_DP", ["J2.D+", "U2.PA2"]);                  // U2 is on another sheet
d.net("USB_DM", ["J2.D-", "U2.PA3"]);

emit(d.report());
for change in d.summary().sheets {
    emit(d.picture(#{ sheet: change.sheet }));
}
```

### Sheets

- Give each new sheet a `description`. It stands below its box, so the main sheet explains itself without notes.
- `d.sheet("/", #{ title: "Temperature logger" })` writes the title of the main sheet into its title block. The other sheets have their names there.

### Placing

Places are steps of 1.27 mm, right and down, and whole numbers. In a group they count from its zero, so no place on the paper has to be known: pcbcraft finds the room for the frame.

- Put the main part of the group at `[0, 0]`, and the others from the pin they belong to: `pin: "1", from: "U1.VOUT", by: [8, 0]`.
- Signals run from left to right, supply is at the top, ground at the bottom. An input connector is on the left.
- A two-pin part such as `Device:R` or `Device:C` stands upright, with pin 1 at the top. `rotation: 90` lays it down with pin 1 on the left, `270` with pin 1 on the right. `Device:LED` and diodes lie, with the cathode on the left; `rotation: 90` puts the anode at the top.
- Leave 5 to 8 steps between the pins that a line connects, 8 to 10 between upright parts side by side, and 6 between lying ones that stand one below the other. Then all names and values are on the same side, and a supply runs along a row of capacitors as one line.
- Give every part its footprint: the one that the datasheet of the ordered part names. The report says when it has no pad for one of the pins.
- Give every part that is ordered its LCSC number, and one that can sell out its spare parts, the best one first: `fields: #{ "LCSC": "C2040", "LCSC-Fallback": "C2837531, C318884" }`. pcbcraft reads this field when a part is gone. How to choose them: the [lcsc](../lcsc/SKILL.md) skill.
- A part too near to another one is not placed: `ok` is false in the answer, and `refused` in the report lists it.

### Connecting

- Place all parts first. Then name a net that spans sheets once, with all of its pins: `d.net("USB_DP", ["J2.D+", "U2.PA2"])`. pcbcraft makes the labels, the pins on the boxes, and the lines between them.
- Name nets by what they do: `USB_DP`, `MOTOR_EN`, not `U1_23`. `connect` is for nets inside a group that need no name.
- `power` for supplies and ground. Pins at most 12 steps apart share one symbol when a line can join them, and the others get their own. `source` where power comes in, such as a connector or a battery, for the ground pin as well. A net that has a source already, such as the output of a regulator, keeps it. `global: true` only for a net that is needed nearly everywhere.
- `no_connect` last, for the pins that stay open on purpose: `d.no_connect(["U2"])` takes all that are left. Look at the list first: an open pin can also be one that you forgot.

## Look at it

The code finds what overlaps, crosses, and does not fit. It cannot see whether the sheet makes sense, so look at a picture of every sheet that changes:

- Does a reader see what each group does, and which way the signal goes?
- Is each helper next to its part? Does anything stand far away from the rest?
- Is the main sheet clear? Connected boxes stand side by side.

| In the report | Do |
|---|---|
| `refused`, `near`, `overlap` | Another place for the part, a few steps away |
| No room for a line or a label at a pin | More room at that pin, or a name for the net, so that a short label will do |
| No room for a group | A new sheet for it, or `d.sheet(name, #{ paper: "A3" })` |
| Labels instead of lines | Fine between groups. Inside a group, move the two parts nearer to each other, unless that hides the function |
| Open pins, nets without a source | Connect them, `no_connect`, or `source` |
| A footprint that does not fit its part or is in no library, parts without one | `s.find_footprint(words)`, then `d.set("U1", #{ footprint: ... })`. Later it would show up only when the board is updated |

Do not use `force` to get past an overlap. When a new label cannot have more room than its neighbours have, `d.apply(#{ accept: ["near"] })` takes that one kind of violation and keeps the other rules. Say so to the user.

## Change what is there

`s.parts`, `s.part("U1")`, `s.net("SDA")`, and `s.picture(#{ sheet: "MCU" })` show what there is. Read them before you propose a change, and to explain a schematic to the user.

```rhai
// needs: schematic
let d = schematic().draft();
d.group("Microcontroller");                            // a frame that is there, by its title
d.place("R3", #{ symbol: "Device:R", value: "10k", pin: "2", from: "U2.~{RST}", by: [-6, -4] });
d.power("+3V3", "R3.1");
d.net("NRST", ["R3.2", "U2.~{RST}"]);                  // takes the no-connect mark away
d.set("C3", #{ value: "1uF" });
d.report()
```

The same circuit several times is a function that is called on the draft: `fn pull_up(line) { let part = this.place("R?", ...); this.net(line, [part.ref + ".2"]); }` and `d.pull_up("SDA")`. With the draft as an argument, `pull_up(d, "SDA")`, it changes a copy, and nothing is in `d`.

A rectangle with a title in it is a group, also when a person drew it. It grows, and its neighbours make room. What the draft does not mention stays as it is. `move`, `delete`, `disconnect`, and `set` change old parts in the same way.

For a new revision:

- **A variant** (KiCad 10: one board, fitted in several ways): `s.variants` lists them. `d.variant("Lite")` makes one, then `d.set("R1", #{ variant: "Lite", value: "22k" })` or `#{ variant: "Lite", dnp: true }` says what is different in it. Without `variant` a step changes the usual way, for all variants that say nothing else. Do not copy a project or draw a part twice for this.
- **Another symbol for a part**: `d.set("U1", #{ symbol: "Library:Name", value: ... })`, and `d.refresh_symbol("U1")` when its symbol was corrected in the library. Never delete the part and place it again: it would lose its id, its fields, and its footprint on the board. Read `gonePins` and `newPins` in the answer.
- **Leftovers**: `s.problems()` lists lines, labels, and supply symbols that no part is connected to as `orphan`. `d.sweep()` takes them away, and `d.clear("MCU")` takes loose texts and drawings. Say what goes before you apply it, because a label can wait for a part that comes later.
- **Texts that are not true any more**, such as an I2C address or the name of a chip: `d.set_text(id, #{ text: "..." })`, with the ids of `s.sheets` under `notes`. After a change of a part look through these texts, because nothing else finds them.
- **Title blocks**: `d.sheet("/", #{ rev: "B", date: "2026-12-28", all_sheets: true })`. Sheets that later steps of the draft make get it too.
- **Not in the BOM or the position files**: `in_bom: false` and `in_pos: false` in `place` and `set`.
- **Label or line** at some pins, when the usual choice is not good: `style: "label"` or `"line"` in `net` and `connect`. With pins on two sheets it holds for the boxes on the main sheet too.

## Save it once, at the end

`d.apply(#{ name: "USB input" })` lets KiCad check a copy, its netlist and its ERC, and then saves all sheets, or none. It is the last step of a finished change, not a way to try something out. Asked for a proposal: show the pictures and stop. Asked to change the schematic: apply.

- **The schematic editor of KiCad 10 has to be closed**, because its next save would write over the change. That of KiCad 11 may stay open when everything in it is saved. If it is in the way, `apply` changes nothing and says why. Ask the user for just that, and pass on the `note` of the answer: it says whether they see the change already or have to open the schematic again. The board editor may stay open.
- `ok: true`: saved. The board does not have the change yet. `kicad_update_pcb` says what it needs, and with `apply: true` it brings it there when nobody has the board open. Otherwise the user does it in KiCad with *Tools > Update PCB from Schematic*. Say so.
- `takenBack: true`: KiCad found an error, and the project is as before. Read `check.appeared` and `check.wrong`, and go back to the draft.
- `on_errors: "keep"`: for a user who wants to look at the problem in KiCad. The change waits in a copy, and `copy` says where. End it with `kicad_resolve`, `document: "schematic"`, and `take_back`, or `save` when the user accepted the errors.
- The user does not like what was saved: `kicad_resolve` with `take_back` and `document: "schematic"` puts the sheets back, as long as nobody saved them since.
- Sheets of a KiCad before 10 cannot be changed. Ask the user to open the schematic in their KiCad and to save it once.

Never edit a `.kicad_sch` file as text. Say what is true: it is a draft, KiCad checked it on a copy, or it is saved.
