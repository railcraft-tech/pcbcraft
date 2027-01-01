# Schematic

[Scripting API](README.md)

All sheets of the schematic as they were when the script opened them. Open it once, keep it in a variable, and ask it with methods. A `Schematic` only reads. To change it, make a [`SchematicDraft`](SchematicDraft.md) with [`s.draft()`](#draft).

```rhai
// needs: schematic
let s = schematic();
let chip = s.part("U1");                           // its fields, and every pin with its net
print(`${chip.ref} is ${chip.symbol} on ${chip.sheet}`);
for pin in chip.pins {
    print(`${pin.pin} ${pin.name}: ${pin.net}`);
}
s.net("+3V3").pins                                 // ["C2.1", "C3.1", "U1.3", "U2.1"]
```

A failing method throws the same map as a tool, a [`ToolError`](ToolError.md), with `tool` set to the member, for example `Schematic.net`.

## Places and names

**Places are steps of 1.27 mm**, the grid that KiCad's pins sit on, from the upper left corner of the sheet to the right and down: `[10, 4]` is 12.7 mm to the right and 5.08 mm down. Every pin is a whole number of steps. Things that are not on the grid have decimals. Only keys that end in `Mm` are in millimetres: the room between things, and `atMm`, the place on the sheet as KiCad shows it, for whoever looks there.

**Sheets** are named by their path, as in KiCad: `/` is the main sheet, `/Power/` the sheet named Power on it, and `/Power/Input/` one below that. Where a method takes a sheet, the name alone or its file will do when only one sheet has it: `Input`, or `input.kicad_sch`.

**Pins** are `U1.7` by number or `U1.VDD` by name. A name that several pins have means all of them.

**Nets** have the names of KiCad's netlist: `GND` for a net of the whole project, and `/MCU/SENSE` for one that a label on the sheet `/MCU/` names. `s.net("SENSE")` finds it too, when only one net is called that.

## schematic

`schematic()` opens the schematic of the project directory. `schematic(path)` opens another one, from a `.kicad_pro` or `.kicad_sch` file, relative to the project directory. Copying a `Schematic` costs next to nothing.

Files that an older KiCad saved can be read as well. A draft needs the format of KiCad 10 or 11: see [What a draft can change](SchematicDraft.md#what-a-draft-can-change).

## What is on the sheets

### .path

The `.kicad_sch` file of the main sheet, as an absolute path.

### .sheets

Every sheet, one map for each place in the project that shows it, in the order of the page numbers:

| Key | Meaning |
|---|---|
| `sheet`, `file`, `title` | Its path, its file, and the title in its title block |
| `rev`, `date`, `company`, `comments` | The rest of the title block. `comments` is an array |
| `page` | The page number, a text |
| `description` | What its box says about it, empty when that is nothing |
| `size` | The paper, in steps |
| `parts` | The number of its parts |
| `groups` | The groups of parts: `group`, the name for a draft, `title`, `area`, and `parts`, their references |
| `frames` | Frames with a title that a draft cannot use as a group: `title`, `area`, and `why` |
| `notes` | Texts and drawings that belong to no frame: `id`, `kind`, that is `text`, `graphics`, or `pictures`, `text`, `area`, and `group` when it is in one. A text also has `at`, the left end of its first line, and `size` in millimetres. [`clear`](SchematicDraft.md#clearargs) takes them away, and [`set_text`](SchematicDraft.md#set_textid-args) changes a text |
| `isShared` | Another sheet of the project shows the same file. A change to one is a change to all of them |

A group is a rectangle with a title inside its upper edge. Anything drawn like that is one, also when a person drew it. It is called by the first line of its title. When two groups are called the same, the second is `Load (2)`.

An area is `#{ xMin, yMin, xMax, yMax }` in steps.

### .variants

The variants of KiCad 10, other ways to fit the same board: `[#{ name, description }]`. Empty when there is only the usual way.

### .parts

Every part, sorted by its reference, and once for each of its units: `ref`, `value`, `symbol` as `Library:Name`, `footprint`, `sheet`, `group` when it is in one, `at`, `rotation`, `mirror` when it is mirrored, `unit` when it has several, `dnp`, true for a part that is not fitted, `in_bom` and `in_pos`, whether it is in the bill of materials and in the position files (a sheet that is left out as a whole counts for its parts), and `fields`, its other fields as a map, such as `MPN`. In a project with variants, `variants` has what is different for the part in each of them, by the keys that [`set`](SchematicDraft.md#setreference-args) takes: `#{ "Lite": #{ dnp: true, value: "22k" } }`. All else is as usual there. A variant can also leave out a whole sheet, or put one back. That is said at the box of the sheet and is not in this list; the exports and the tests take notice of it. Supply symbols and flags are not in the list.

### .nets

Every net with a name or a connection: `net`, `pins`, how many pins of parts are on it, and `sheets`, where it is.

### .part(reference)

One part, as in `.parts`, with `pins`. A part with several units has `units` as well, with the place of each.

### .pins(reference)

The pins of a part as rows:

| Key | Meaning |
|---|---|
| `pin`, `name` | The number and the name. Both work after the reference: `U1.7`, `U1.VDD` |
| `at` | Where a line connects to it, in steps |
| `way` | The side it points to, away from the part: `left`, `right`, `up`, or `down` |
| `kind` | What KiCad's ERC takes it for: `input`, `output`, `bidirectional`, `tri_state`, `passive`, `free`, `unspecified`, `power_in`, `power_out`, `open_collector`, `open_emitter`, or `no_connect` |
| `net` | The net it is on, or `()` for an open pin |

### .net(name)

One net: `net`, its full name, `pins`, the pins of parts on it, `sheets`, and `isGlobal`, true for a net of the whole project, such as a supply.

## Symbols and footprints

### .symbol(id)

A symbol of the libraries, before it is placed: `symbol`, `description`, `value`, `footprint`, `datasheet`, `area`, what it covers, and `pins` as above, without nets. Places are counted from the point that `at` of [`place`](SchematicDraft.md#placereference-args) puts somewhere. A symbol with several units has `units` instead, each with `unit`, `area`, and `pins`. A pin with `pointsInside: true` has its end inside the body, so a line there goes through the symbol.

The libraries are those of KiCad's symbol library table, first the one of the project. When a library is not installed, the copy on one of the sheets will do.

### .find_symbol(words)

The symbols that have all of the words in their name, keywords, or description, at most 40, the closest first: `[#{ symbol, description }]`. An order code finds the symbol of its family: `"STM32G030F6P6"` finds `STM32G030F6Px`, and `"AP2112K-3.3TRG1"` finds `AP2112K-3.3`.

```rhai
// needs: schematic
let s = schematic();
let found = s.find_symbol("linear regulator");
for pin in s.symbol(found[0].symbol).pins {
    print(`${pin.pin} ${pin.name} at ${pin.at}, ${pin.way}`);
}
```

### .find_footprint(words)

The footprints that have all of the words in their name, at most 40, the closest first: `[#{ footprint, pads, description }]`. `pads` is how many different pad numbers it has. When no name has them all, the descriptions are searched as well.

```rhai
// needs: kicad-cli, schematic
let s = schematic();
for found in s.find_footprint("sot-23-5") { print(`${found.footprint}: ${found.pads} pads`); }
s.find_footprint("0603 resistor")[0].footprint             // "Resistor_SMD:R_0603_1608Metric"
```

It looks into the libraries of KiCad's footprint library table, first those of the project. Names go by the package: `"0603 capacitor"`, `"soic-8"`, `"jst ph 1x02 horizontal"`, `"usb c receptacle 16p"`. The [summary](SchematicDraft.md#summary) of a draft says whether the pads fit the pins of the symbol.

## Looking at it

### .problems()

What makes the sheets hard to read, and what is left over, as an array:

| `rule` | Meaning |
|---|---|
| `overlap` | Two things lie on each other: a text on a part, a line through a value |
| `near` | Two things are too close: `gapMm` apart, `requiredMm` needed |
| `cross` | Two lines of different nets cross |
| `crossroads` | Four lines of one net meet in a point, which looks like a crossing |
| `outside` | It goes over the border of the paper, or over the title block |
| `orphan` | A line, a label, or a supply symbol that no part is connected to, or the pin of a sheet box without a label on its sheet. [`sweep`](SchematicDraft.md#sweepsheet) takes them away |

Each has `what`, `other`, the second thing, `at`, `atMm`, and `sheet`. This is about reading only. Whether the circuit is right is up to KiCad's ERC: `tests_run` with an [`ERCValidator`](../tests.md) runs it.

### .picture(args)

An [`Image`](Image.md) of a sheet as KiCad draws it. It needs `kicad-cli`. Without arguments it shows everything on the main sheet.

| Key | Shows |
|---|---|
| `sheet` | This sheet |
| `group` | This group |
| `around` | This part and what is near to it: `around: "U1"` |
| `window` | This area of the sheet, a map as `area` |
| `grid` | Adds a line every so many steps, with their numbers: `grid: 10` |

Positions that its drawing methods take, such as `img.circle(at, radius)`, are steps as well.

```rhai
// needs: kicad-cli, schematic
let s = schematic();
let img = s.picture(#{ sheet: "MCU", grid: 10 });
for pin in s.pins("U2") {
    if pin.net == () { img.circle(pin.at, 1, #{ color: "orange" }); }
}
img
```

## Simulating a piece of it

### .circuit(references, args)

A [`Circuit`](Circuit.md) from resistors, capacitors, inductors, and ferrite beads, with their nets and the values that the sheets have: `s.circuit(["C1", "C2", "L1"])`. The value may be followed by more, as in `10uF 50V`. A part that is not fitted is left out. A fuse and a diode can be taken when `real` [says what they do](Circuit.md#a-fuse-and-a-diode-of-the-schematic). Of a chip, a transistor, or a connector pcbcraft does not know it, so describe that on its nets with the methods of the circuit.
| Argument | Meaning |
|---|---|
| `ground` | Another ground than `GND`, such as `"GND_ISO"` |
| `real` | What parts are in use, by reference, with the keys that they have in a [`Circuit`](Circuit.md#parts): `#{ C1: #{ keeps: 0.4, esr: "4mΩ" } }`. A bead whose value is a part number needs it: `#{ FB1: #{ value: "600R", resistance: "0.4Ω" } }` |

## Changing it

### .draft()

A [`SchematicDraft`](SchematicDraft.md): the schematic with your changes on it. Nothing goes into the files before [`apply`](SchematicDraft.md#applyargs).
