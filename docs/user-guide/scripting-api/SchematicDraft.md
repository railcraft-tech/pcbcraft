# SchematicDraft

[Scripting API](README.md)

The schematic with your changes on it. You say what belongs on the sheets: which parts, in which group, and which pins are connected. pcbcraft draws it: lines where they are short and clear, labels elsewhere, supply symbols, frames with titles, and the places of names and values. It also finds the room for each group on the paper. Nothing goes into the files before [`d.apply()`](#applyargs), and KiCad checks the change first.

```rhai
// needs: schematic
let d = schematic().draft();

d.sheet("Status", #{ description: "Shows that the program runs" });
d.group("Status LED");                                     // a frame with this title on the new sheet
d.place("D1", #{ symbol: "Device:LED", value: "green", at: [0, 0], rotation: 90,
    footprint: "LED_SMD:LED_0603_1608Metric" });
d.place("R3", #{ symbol: "Device:R", value: "1k", pin: "2", from: "D1.A", by: [0, -4],
    footprint: "Resistor_SMD:R_0603_1608Metric" });
d.connect("D1.A", "R3.2");
d.power("GND", "D1.K");
d.net("LED", ["R3.1", "U2.PA1"]);                          // U2 is on another sheet

print(d.report());                                         // what is drawn, and what is left to do
d.summary().ok
```

The report of this script:

```text
7 steps, complete. Not checked by KiCad yet.
/  board.kicad_sch
  box of /MCU/ at [48, 18] to [68, 26]
  box of /Status/ at [80, 18] to [104, 26]
  1 line, 0 labels and supply symbols
/MCU/  mcu.kicad_sch
  Microcontroller at [16, 16] to [62, 54]: C3, U2
  0 lines, 1 label or supply symbol
/Status/  status.kicad_sch, new
  Status LED at [16, 16] to [36, 46]: D1, R3
  1 line, 2 labels and supply symbols
```

Then look at `d.picture()` of each sheet, and finish with `d.apply()`.

A failing method throws a [`ToolError`](ToolError.md) with `tool` set to the member, for example `SchematicDraft.place`. A part that would stand too near to something is not a failure: the answer says `ok: false`, and the part is not placed.

A draft is a value. `let other = d;` makes a second draft that goes its own way from there, as with [drafts of a board](Draft.md#copies). A function gets a copy too, and what it adds is lost. Call it like a method of the draft, and say `this` in it:

```rhai
// needs: schematic
fn pull_up(line) {
    let part = this.place("R?", #{ symbol: "Device:R", value: "10k", at: [0, 0],
        footprint: "Resistor_SMD:R_0603_1608Metric" });
    this.power("+3V3", `${part.ref}.1`);
    this.net(line, [`${part.ref}.2`]);
}

let d = schematic().draft();
d.sheet("Pull-ups");
for line in ["SDA", "SCL"] {
    d.group(line);
    d.pull_up(line);
}
```

## What a draft can change

- Sheets in the format of KiCad 10 or 11, which they keep. For an older one `draft()` throws an error: open the schematic in KiCad and save it once, which updates all of its sheets.
- Everything on a sheet that a draft does not mention stays as it is, also what pcbcraft does not know.
- A sheet that the project shows several times: parts and connections on it change in all places. It gets no new sheet pins, so a net that leads out of it has to be a supply or `global: true`.
- Buses stay as they are. A draft draws single nets.

## Where things go

Places are [steps of 1.27 mm](Schematic.md#places-and-names), right and down, as whole numbers.

**In a group, places are counted from its zero**, a point of your choice, and can be negative. Put the main part of the group at `[0, 0]` and the others around it. pcbcraft makes the frame as large as needed and finds the room for it, so no place on the paper has to be known. In a group that is on the sheets already, places are those of the sheet, as `s.part("U1").at` has them.

**From a pin** is usually better than a place: `pin: "1", from: "U1.OUT", by: [7, 3]` puts pin 1 of the new part 7 steps to the right of that pin and 3 below it. The part goes into the group of `U1`. Without `pin`, `by` is about the zero of the symbol. [`s.symbol(id)`](Schematic.md#symbolid) says where its pins are.

**Room.** Leave 5 to 8 steps between the pins that a line connects, so that names, values, and labels fit in. Upright parts look best 8 to 10 steps apart, and lying ones with 6 steps from one to the next below. Between what is drawn of two parts there have to be 2 steps.

**Turning** is counterclockwise. `Device:R` and `Device:C` stand upright with pin 1 at the top: 90 degrees puts it on the left, 270 on the right. The answer of `place` says where the pins are and which way they point.

**Without `sheet` or `group`** a step goes where the last `sheet` or `group` step went.

## Answers

Each step answers at once:

| Key | Meaning |
|---|---|
| `ok` | Nothing is in the way |
| `added`, `id` | Whether the step is in the draft now, and its number |
| `violations` | What a part would stand too near to: `what`, `gapMm`, `requiredMm`. It is not placed then. `force: true` places it anyway |

`place` and `move` add where the part is: `ref`, `symbol`, `sheet`, `group`, `unit`, `at`, `area`, and `pins` with `pin`, `name`, `at`, and `way`. The steps for connections add `net`, its name, `pins`, those that you gave, as numbers, and `onNet`, how many pins are on it now.

## Sheets and groups

### .sheet(name, args)

A new sheet with its box on the main one, or one that is there already. The next steps go there.

| Key | Meaning |
|---|---|
| `file` | Its file. Made from the name when left out: `power-supply.kicad_sch` for `Power supply` |
| `title` | The title in its title block. Without it, the name |
| `rev`, `date`, `company`, `comments` | The rest of the title block. `comments` is an array of at most 9 texts, `""` for an empty line. An empty text takes away what was there |
| `all_sheets` | `true` writes `rev`, `date`, `company`, and `comments` on every sheet of the project, also on those that later steps of this draft make |
| `description` | What the sheet is for, in one line of at most 60 characters. It stands below the box and moves with it |
| `parent` | The sheet that gets the box, when it is not the main one |
| `at` | The upper left corner of the box. Without it, the box stands beside the one that it shares the most nets with, so that straight lines join them. It moves the box of a sheet that is there, with its connections. A box with a pin for a bus, such as `D[0..7]`, can only be moved in KiCad |
| `size` | Width and height of the box, in steps. It gets larger when its pins need more room |
| `pins` | Where the pins of the box are, from top to bottom: `#{ left: ["VIN"], right: ["SDA", "SCL"] }`. Pins that it does not name stay on their side, below these |
| `paper` | `"A3"`, or `"A4 portrait"`. Without it, a new sheet gets the smallest of A4 to A0 with room for all groups and boxes, and a sheet that was empty before this draft gets a larger one when they do not fit. The paper of a sheet with something on it stays |

All keys can be left out. A sheet that is there keeps its file and its parent, and the other keys change it. `"/"` is the main sheet, which has no box: `d.sheet("/", #{ title: "Temperature logger" })`. It answers `sheet`, the path, `file`, and `isNew`.

```rhai
// needs: schematic
let d = schematic().draft();
d.sheet("/", #{ rev: "B", date: "2026-12-28", all_sheets: true });
d.sheet("MCU", #{ size: [30, 12] });
d.report()
```

A pin of a box goes by itself when a step takes the last label on its sheet away that it belongs to.

### .group(name, args)

A new group of parts in a frame with a title, or one that is there already. The next steps go there.

| Key | Meaning |
|---|---|
| `title` | The text on the frame. Without it, the name |
| `sheet` | The sheet it goes on. Without it, the last one |
| `at` | The upper left corner of the frame. Without it, a free place. It moves a group that is there |

Later the group is [called by its title](Schematic.md#sheets), so leave `title` out. It answers `group`, `sheet`, and `isNew`.

A group that is on the sheets takes more parts:

```rhai
// needs: schematic
let d = schematic().draft();
d.group("Microcontroller");                                // the frame that is there
d.place("C4", #{ symbol: "Device:C", value: "4.7uF", pin: "1", from: "C3.1", by: [10, 0] });
d.power("+3V3", "C4.1");
d.power("GND", "C4.2");
d.report()
```

Its frame only grows, and the groups beside and below it make room as a whole. A group that is left without parts goes away.

## Parts

### .place(reference, args)

A new part, or one more unit of a part.

| Key | Meaning |
|---|---|
| `symbol` | `"Device:R"`. See [`find_symbol`](Schematic.md#find_symbolwords) |
| `value` | Without it, that of the symbol |
| `footprint` | `"Resistor_SMD:R_0603_1608Metric"`. See [`find_footprint`](Schematic.md#find_footprintwords). Without it, that of the symbol, which many do not have |
| `fields` | Other fields as a map: `#{ "LCSC": "C25804" }` |
| `dnp` | `true` for a part that is not fitted |
| `in_bom`, `in_pos` | `false` for a part that is not in the bill of materials, or not in the position files. Without them, as the symbol says |
| `at`, or `pin`, `from`, and `by` | [Where it goes](#where-things-go) |
| `rotation` | 0, 90, 180, or 270 degrees, counterclockwise as in KiCad |
| `mirror` | `"x"` turns it upside down, `"y"` swaps left and right. The rotation comes first |
| `unit` | Which unit of a symbol that has several. Without it, the first. The next ones need no `symbol` |
| `sheet`, `group` | Where, when it is not the last one |
| `force` | Place it even when it is too near to something |

`"R?"` takes the next number, and the answer has it as `ref`. Look at `ok`: a part that is too near to another one is not placed. Pins may not lie on each other or on a line, because KiCad would connect them. That is an error, also with `force`.

### .move(reference, args)

Another place, rotation, or mirror for a part: `at`, `pin`, `from`, `by`, `rotation`, `mirror`, `sheet`, `group`, `unit`, and `force`, as in `place`. What is left out stays as it is. Its lines are drawn anew, and the symbols at its pins go along. With `at` alone the part stays in its group, or goes into the group whose frame is there.

### .set(reference, args)

Other `value`, `footprint`, `fields`, `dnp`, `in_bom`, or `in_pos`, for all units of the part.

`symbol` gives the part another symbol: `d.set("U1", #{ symbol: "Regulator_Linear:AP2112K-3.3", value: "AP2112K-3.3" })`. The part keeps its id, and so its footprint on the board, its place, the fields that somebody wrote, `dnp`, `in_bom`, and `in_pos`, and the nets of its pins. Do not delete a part and place it again for this.

| Key | Meaning |
|---|---|
| `symbol` | The new symbol, `"Library:Name"`. Its library has to be installed |
| `pins_by` | How pins belong together: `"number"`, the usual way, or `"name"`. Pins that find no other this way are tried the other way |
| `force` | Also when the new symbol is too near to something |

The answer adds `symbol`, `area`, `pins`, `gonePins`, an array of `pin` and the `net` that it was on, `newPins`, the numbers of pins that the old symbol did not have, and `renamedPins`, `renumberedPins`, and `retypedPins` with `was` and `is`, the first and the last also with `pin`. A pin that has the type `no_connect` now can be on no net, so give its net away with `disconnect`. `isChanged` is `false` when nothing was new. New pins are open until something connects them. Lines at pins that are where they were stay, and the others are drawn anew.

With `variant`, the step is about one [variant](#variantname) only, and the usual way stays as it is: `d.set("R1", #{ variant: "Lite", value: "22k" })`. It then takes `value`, `fields`, `dnp`, `in_bom`, and `in_pos`. Symbol and footprint are the same in every variant, because the board is. A field has to be there already, also when it is empty: KiCad takes no notice of others. On a sheet that is shown several times, only the part with this reference is different. The answer has `differs`: all that is not as usual for the part in this variant. To undo a difference, set what is usual.

### .variant(name)

A new variant of the design, or one that is there already: another way to fit the same board. The answer has `isNew`. `set` then says what is different in it. A name that no `variant` made and the project does not have is an error in `set`, so that a slip of the pen does not become a variant.

```rhai
// needs: schematic
let d = schematic().draft();
d.variant("Lite");
d.set("C2", #{ variant: "Lite", dnp: true });
d.set("R1", #{ variant: "Lite", value: "22k" });
d.as_schematic().part("R1").variants                // #{ "Lite": #{ value: "22k" } }
```

A variant is written only where a part is different in it. So a new one in which every part is as usual cannot be saved: `unusedVariants` in the [summary](#summary) names it. Make such a one in KiCad. The [exports](../exporting.md#variants) and the [tests](../tests.md#one-variant) take the name of a variant.

### .refresh_symbol(reference, args)

Take over what is new in the library for the symbol that the part has, for example after its pins were corrected in KiCad's symbol editor. It is `set` with the same symbol: it takes `pins_by` and `force`, and has the same answer. The other parts with this symbol stay as they are.

```rhai
// needs: schematic
let s = schematic();
let d = s.draft();
for part in s.parts {
    if part.symbol != "Project:AP2112" { continue; }
    let answer = d.refresh_symbol(part.ref);
    if !answer.ok { print(`${part.ref}: ${answer.violations}`); continue; }
    if !answer.gonePins.is_empty() { print(`${part.ref} lost ${answer.gonePins}`); }
}
d.report()
```

### .delete(reference, args)

Take a part away with the lines that lead only to it. `unit` takes away one unit. `d.delete("MCU.SENSE")` takes a pin away from the box of the sheet `MCU`, with its label on that sheet. The net is then two nets, unless it is one of the whole project.

## Connections

Pins are `"U1.7"` or `"U1.VDD"`, one or an array. A name means every pin that has it, so `"U1.GND"` connects all ground pins. `"MCU.SENSE"` is the pin `SENSE` on the box of the sheet `MCU`, when no part has that name. The box of a sheet that the draft makes gets its pins from the nets, so these have no names yet.

Say what is connected, not how to draw it. A net inside a group gets lines when they stay short, bend at most twice, and cross nothing. Otherwise the same label goes to each place. Groups are connected by labels, and sheets by labels, pins on the boxes, and lines on the sheet above. `labels` in the summary says which nets got labels where a line would have been possible, and why.

### .connect(one, other)

Connect two pins, or `d.connect(["U1.IN", "C1.1", "R1.2"])` several. The net keeps the name that it has. Without one it is called by a pin, so use `net` for a net that people should recognize.

`#{ style: "label" }` after an array of pins puts a label at each of them instead of a line, and `#{ style: "line" }` draws a line also where it is long, up to 160 steps with 4 bends. Lines that are there at these pins are drawn anew. For pins on two sheets or more it holds for the whole way between them, so the boxes of these sheets get labels or lines too. Use it when the drawing is not what you want: pcbcraft usually chooses well by itself.

### .net(name, pins, args)

Put pins on the net with this name, and make the net when there is none. The pins can be on different sheets.

- A net of another sheet is joined by its full name: `d.net("/MCU/SENSE", ["U1.EN"])`. The short name alone is refused there, because it could mean a second net.
- So place all parts first, and then name a net that spans sheets once, with all of its pins.
- `global: true` makes it one net in the whole project, with global labels. Use it only for nets that are needed nearly everywhere.
- `style` is `"label"` or `"line"`, as in [`connect`](#connectone-other): `d.net("USB_DP", ["J1.D+", "D1.4"], #{ style: "label" })`.

A pin with the type `no_connect` in its symbol is connected to nothing in the part, and no step takes it. That is not the cross on the sheet, which `net` takes away by itself. When the type is wrong, correct it in KiCad's symbol editor, and then [`refresh_symbol`](#refresh_symbolreference-args).

### .power(name, pins, args)

Connect pins to a supply, such as `"GND"` or `"+3V3"`. Each place gets a supply symbol: the one of the library `power` with this name, or the usual one with this name on it. `symbol: "power:GNDA"` chooses another one. Pins at most 12 steps apart share a symbol when a line can join them. A symbol lies on its side where it has no room upright.

### .source(pins)

Say that power comes in at these pins, for example at a connector: `d.source(["J1.VBUS", "J1.GND"])`. KiCad's ERC wants a source on every supply net, and allows only one. A net gets it at the first of its pins in the list. One that has a source already, such as the output of a regulator, keeps it, and `already` in the answer names it.

### .disconnect(pins)

Take pins off their nets, with the lines, labels, and supply symbols that then belong to no part.

### .no_connect(pins)

Leave pins open on purpose, with KiCad's cross on them. A part instead of a pin means all of its pins that are not connected: `d.no_connect(["U1", "J1"])`. Do it last.

`connect`, `net`, and `power` refuse pins that are on two different named nets, because that is usually a mistake. Take one off with `disconnect`, or join the nets with `force: true`: `d.connect(["R1.1", "R2.1"], #{ force: true })`.

## Texts

### .text(text, args)

A note on a sheet or in a group: `at`, the left end of its first line at half the height, `size` in millimetres, 1.27 without it, `sheet`, and `group`. Use it for what the drawing does not say, such as `"I2C address 0x48"`. What a sheet is for goes into its `description`.

### .set_text(id, args)

Change a text that is there: `text`, the new words, `at`, and `size` in millimetres. What is left out stays as it is, also what pcbcraft does not know, such as bold or a colour. The ids are in [`s.sheets`](Schematic.md#sheets) under `notes`. `at` counts as it does there. The answer has `sheet` and `group`.

```rhai
// needs: schematic
let s = schematic();
let d = s.draft();
for sheet in s.sheets {
    for note in sheet.notes {
        if note.kind != "text" || !note.text.contains("0x48") { continue; }
        let words = note.text;
        words.replace("0x48", "0x49");
        d.set_text(note.id, #{ text: words });
    }
}
d.report()
```

## Tidying up

### .clear(args)

Take texts and drawings away that belong to no group: `d.clear("MCU")` for a sheet, or with a map:

| Key | Meaning |
|---|---|
| `sheet`, `group` | Where. In a group the frame and the title stay |
| `what` | Any of `"text"`, `"graphics"`, that is rectangles, lines, and the like, and `"pictures"`, that is images and tables. Without it, `["text", "graphics"]` |
| `ids` | Only these, by the ids that [`s.sheets`](Schematic.md#sheets) has under `notes`. Leave the other keys out |

A frame with a title and no parts in it counts as a drawing with a text. Rule areas stay. The answer has `count`. With 0 there was nothing to do, and the draft gets no step.

### .sweep(sheet)

Take away what no part is connected to: lines, labels, and supply symbols that are left over from parts that are gone, and pins of sheet boxes without a label on their sheet. `d.sweep()` does it on all sheets. [`problems`](Schematic.md#problems) lists them before as `orphan`, and `gone` in the answer after, with `what`, `at`, and `sheet`. On a sheet that somebody still works on, a label without a part can be there on purpose.

When one end of a net goes, the other can stay alone at the box of a sheet that still uses it. KiCad calls that an error (`label_dangling`), so `apply` takes the change back. Take the pin of that box away as well: `d.delete("MCU.SENSE")`.

```rhai
// needs: schematic
let d = schematic().draft();
for own in d.sweep().gone { print(`${own.what} on ${own.sheet} at ${own.at}`); }
d.clear(#{ sheet: "MCU", what: ["text"] });
d.report()
```

## Changing your mind

### .undo()

Take back the last step. Returns its number, or `()` when there is nothing left.

### .remove(id)

Take back one step by its number. A step that a later one needs stays, and the error names that one.

## Reading the draft

### .items()

The steps as an array of maps with `kind`, `id`, and everything written out. `kicad_schematic_apply` takes it, and a draft that a script emits becomes that list.

### .summary()

What the draft adds up to:

| Key | Meaning |
|---|---|
| `ok` | The next eight lists are empty |
| `refused` | Parts that were not placed or moved, or did not get another symbol, and have no other place yet: `ref`, `step`, and `near`, what they would be too near to |
| `violations` | What the draft makes hard to read, as [`problems`](Schematic.md#problems) has it, with `group` and with `at` counted from its zero. A flaw that was there before counts only when one of the two things came there or moved |
| `noRoom` | What was asked for and has no place on the paper: a group, or a line or a label at a pin, also at one on the box of a sheet. `near` names up to three things that are in the way at a pin. `U4 itself` means that the pin points into its own symbol |
| `openPins` | Pins of new parts that nothing is connected to |
| `withoutSource` | Supply nets on which KiCad finds no source |
| `wrong` | Connections that are drawn differently than asked. It should never happen, and `apply` does not save them |
| `badFootprints` | Footprints of new or changed parts that no library has, or that have no pad for a pin: `footprint`, `parts`, and `what`. KiCad says so only when it updates the board. `apply` saves them |
| `unusedVariants` | Variants in which no part and no sheet is different: new ones, and those that lost their last difference in this draft and are not in the list of the project. `apply` does not save the draft then, because KiCad would not know them |
| `sheets` | Each sheet that changes: `sheet`, `file`, `isNew`, `size`, `lines`, `signs`, the number of labels and supply symbols, the `boxes` of other sheets on it that are new or changed, with `sheet` and `area`, and the `groups` that change, with `area`, `zero`, where the zero of the group is on the sheet, `parts`, and `isNew` |
| `labels` | Nets with labels instead of a line: `net`, `sheet`, and `why`. `far`: the line would be longer than 48 steps or bend more than twice. `blocked`: something is in its way |
| `madeUpNames` | Nets that are named after a pin |
| `withoutGroup` | New parts beside the frames of their sheet |
| `missingUnits` | Units of new parts that are not placed, for example `U3B` |
| `withoutFootprint` | New parts that have no footprint |
| `pinsInside` | Pins of new symbols whose end points into the body. A line there goes through the symbol. Turn the pin in KiCad's symbol editor |
| `oldViolations` | How many things on these sheets were hard to read before. They block nothing |
| `verified` | What the last `verify` said about the circuit: `true`, `false`, or `()` when it did not run since the last change |

What helps:

| Finding | Do |
|---|---|
| `refused`, `near`, `overlap` | Another place for the part: `d.move("C3", #{ from: "U1.OUT", by: [9, 3] })` |
| No room for a line or a label at a pin | Move what `near` names, or give the net a name with `net`, so that a short label will do. On the box of a sheet, move the box: `d.sheet("MCU", #{ at: [90, 20] })` |
| No room for a group | A new sheet for it, or a larger `paper` |
| `openPins` | Connect them, or say `no_connect` |
| `withoutSource` | `source`, at the pin where the power comes in |
| `badFootprints`, `withoutFootprint` | [`find_footprint`](Schematic.md#find_footprintwords), then `d.set("D1", #{ footprint: ... })` |

### .report()

The same as text for reading. It is the first thing to look at, and usually enough.

### .picture(args)

An [`Image`](Image.md) of a sheet with the draft on it, as KiCad draws it, with red circles around the violations. It takes the keys of [`Schematic.picture`](Schematic.md#pictureargs). Without arguments it shows the sheet of the last step. In a picture of a group, or around a part in one, positions are counted from the zero of the group, as in `place`.

```rhai
// needs: kicad-cli, schematic
let d = schematic().draft();
d.group("Reset button", #{ sheet: "MCU" });
d.place("R4", #{ symbol: "Device:R", value: "10k", at: [0, 0] });
d.place("C5", #{ symbol: "Device:C", value: "100nF", pin: "1", from: "R4.2", by: [0, 4] });
d.power("+3V3", "R4.1");
d.power("GND", "C5.2");
d.net("NRST", ["U2.~{RST}", "R4.2", "C5.1"]);
for change in d.summary().sheets {
    emit(d.picture(#{ sheet: change.sheet }));
}
d.report()
```

Look at a picture of every sheet that changes. The code finds what overlaps and crosses. It cannot tell whether the sheet makes sense to a reader.

### .verify()

Let KiCad check the draft on a copy of the project, and compare it with the project as it is:

| Key | Meaning |
|---|---|
| `ok` | No new error, no wrong connection, and `isReadable` |
| `isReadable` | `violations` and `noRoom` are empty |
| `errors` | The number of new findings that are errors |
| `appeared` | New findings of the ERC: `rule`, `severity`, `message`, `sheet`, and `items` with `what`, `at`, `atMm`, and `group` |
| `gone` | Errors that the draft solves, in the same form |
| `goneWarnings` | How many warnings of each rule are gone |
| `wrong` | Pins that KiCad's netlist connects differently than the draft, or does not have. KiCad 11 leaves out a pin for which the footprint has no pad |
| `renamedNets` | Nets that have another name in KiCad than before: `was`, and `is`, an array. Names such as `Net-(R1-Pad1)`, which KiCad makes up, are left out. A label that is new or gone can change a name, also when no step asked for it. Net classes and rules by the old name do not fit any more, and `kicad update-pcb` gives the copper the new one |
| `total` | All findings, `before` and `after`, and `rules`, how many there are of each rule after it |

It needs `kicad-cli` and takes a second on a small project, and 8 seconds on one with 2 MB of sheets. `apply` does the same check, so run `verify` when the answer decides something before that.

### .as_schematic()

The schematic with the draft on it as a [`Schematic`](Schematic.md), to ask it: `d.as_schematic().net("LED").pins`. It does not follow later steps.

## Saving

### .apply(args)

Let KiCad check the draft on a copy, and save the sheets when nothing got worse. This is the last step of a change. Either all sheets are saved or none.

```rhai
// needs: kicad-cli, schematic
let d = schematic().draft();
d.set("C2", #{ value: "47uF" });
let done = d.apply(#{ name: "More capacitance at the output" });
if !done.ok { print(done.problem); }
done.saved
```

All keys can be left out:

| Key | Meaning |
|---|---|
| `name` | What the change is called, made from the steps without it |
| `on_errors` | What happens when KiCad finds new errors: `"take_back"` drops the change, `"keep"` leaves it in a copy of the project, which can be opened in KiCad. The default is `kicad.on_errors` in `pcbcraft.yaml`, otherwise `"take_back"` |
| `accept` | Rules for reading that the draft may break, by the `rule` in `violations`: `["near"]` for a label on a sheet that is as dense already. All other rules still hold, and `violations` still lists what was accepted. Something in `noRoom` cannot be accepted |
| `force` | Take a draft however hard it is to read, also with something in `noRoom` |
| `dry_run` | Let KiCad check the draft, and save nothing |

It returns `ok`, `confirmed`, `saved`, `takenBack`, `kept`, `problem`, `sheets`, `violations`, `noRoom`, `check`, which is the answer of `verify`, `copy`, and `note`. [Saving a schematic](../kicad.md#saving-a-schematic) says what each one means. The schematic editor of KiCad 10 has to be closed, because its next save would write over the change. That of KiCad 11 can stay open and shows the change at once. If something is in the way, `apply` throws an error and nothing has changed. The same page says how to end a change that was kept, and how to take a saved one back.
