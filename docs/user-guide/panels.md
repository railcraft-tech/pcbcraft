# Panels

A panel is several copies of a board in one piece, or several [different boards](#different-boards). A machine places the parts on all of them in one go, and then they are broken apart. `pcbcraft panel make` makes one from your board:

```sh
pcbcraft panel make board.kicad_pro --rows 2 --columns 2
pcbcraft export gerbers panel/board-panel.kicad_pro
pcbcraft export bom panel/board-panel.kicad_pro
pcbcraft export cpl panel/board-panel.kicad_pro
```

![Four boards in a frame, held by tabs with rows of holes](images/panel.png)

The MCP tool, and the function in a [script](scripting.md), is `panel_make`. Its arguments use the flag names with underscores.

## Do you need one?

**Not for a rectangular board at JLCPCB.** Order it as *Panel by JLCPCB* with the files of the one board: JLCPCB copies it, adds rails of 5 mm, and cuts V-cuts.

Make a panel of your own when:

- the board is not a rectangle, or has round corners,
- you want tabs. JLCPCB's economic assembly takes no V-cuts,
- the fabricator does not make panels, or you want to know beforehand where the tabs are,
- the boards of a device are to come out of one order and one run of the machine.

## Tabs or V-cuts

| | `--cut tabs` (default) | `--cut v-cut` |
|---|---|---|
| Between the boards | A milled gap of 2 mm, with bridges that have a row of small holes | Nothing. The boards touch, and a line is scored from both sides |
| Outline | Any | Only a rectangle with sharp corners |
| After breaking | Small rough spots at the tabs | A straight, slightly rough edge |
| Size at JLCPCB | | 70 to 475 mm on each side |

## Flags

| Flag | Meaning |
|---|---|
| `--rows`, `--columns` | How many boards from top to bottom, and from left to right. [Different boards](#different-boards) are there once each without them |
| `--outside` | `top`, `bottom`, `left`, or `right`: this side of the boards is at both ends of the panel, and for that some boards are [turned](#turned-boards) by 180° |
| `--cut` | `tabs` or `v-cut` |
| `--gap` | Between two boards and to the rails, in millimetres. 2 by default |
| `--rails` | Strips along the edge by which a machine holds the panel: `frame`, `top-bottom`, `left-right`, or `none`. `frame` by default, with V-cuts `top-bottom` |
| `--rail-width` | 5 mm by default |
| `--tab-width` | 5 mm by default, which is five holes. JLCPCB asks for that much, PCBWay for 2 mm |
| `--tab-sides` | Which sides of a board have tabs: `top`, `bottom`, `left`, `right`, `top-bottom`, `left-right`, or `all`, and several with commas, like `left,top-bottom`. `auto`, the default, takes two sides of a board up to 30 mm, and all four of a larger one |
| `--tab-at` | Where the tabs are, instead of a search: `left=104.5`, and several with commas |
| `--marks false` | No fiducials and no tooling holes in the rails |
| `--fab` | Whose limits the answer compares the panel with: `jlcpcb` or `pcbway` |
| `--output` | The board file of the panel. `panel/<board>-panel.kicad_pcb` beside the board by default, with the names of all boards |
| `--on-errors keep` | Write the panel even if KiCad finds new errors in it |
| `--dry-run` | Check everything and write nothing |

## Where the tabs go

pcbcraft looks for places by itself, the same ones on every copy. A tab is at least 3 mm away from parts, and 5 mm from ceramic capacitors, which crack first: breaking a tab bends the board. When a side has no such place, the tab goes where the parts are farthest, and `notes` names **all** that are too near, the ceramic capacitors before the others. Pay attention to large ones, 1206 and up, that lie across the tab. Where a tab would touch copper, a hole, or a part there is none, and `notes` says what is in the way.

A board that cannot be held is refused. The message names what is in the way at each side, first what closes most places: a pad or a via with its place on the board, a part, or a pour. Each has how much is missing at the place where that is the least, `0.05 mm too near`. Then it says which other flags hold all boards. pcbcraft has made the panel with them before it says so, so you do not have to try:

```
no tab of 5 mm fits at the left at 104.5; in the way: a via of USB_DP (100.55, 106.6) 0.05 mm too near, a via of GND (100.45, 102.35) 0.2 mm too near.
This holds all boards: --tab-sides left,right in place of --tab-at (tabs at left=105.1, right=105.1);
or --tab-width 4 (tabs at left=104.5, right=104.5, but jlcpcb asks for 5 mm)
```

With [different boards](#different-boards) the flags are for the one that does not hold: `--tab-sides relay:left,relay:right`. It tries narrower tabs in steps of 0.5 mm down to 2 mm, and every choice of sides. When nothing holds the boards, it says that too, and then something on the board has to move.

### Tabs at some sides only

When parts that must not bend are along one side, leave this side out: `--tab-sides left`. Each board has to hang on something all the same:

- A tab goes to a rail, or to the next board. Between two boards there is one only where **both** have a tab at the same place, because it is one bridge with a row of holes at each end.
- So with `--tab-sides left` the first column hangs on the left rail, and a second column would hang on nothing. Such a panel is refused, and the message names the pieces it would fall into. Make it one column, [turn the second one](#turned-boards), or let the top and the bottom hold the boards as well: `--tab-sides left,top-bottom`.
- `notes` names the boards that are held at one side only. They bend at the free side when parts are placed there.

`--tab-at` puts tabs where you want them. The number is a place on your board as KiCad shows it, in millimetres: X for a tab at the top or the bottom, Y for one at the left or the right. `tabs.onEachBoard` in the answer has the places in the same way, so you can take them over and move one:

```sh
pcbcraft panel make board.kicad_pro --rows 2 --columns 2 --tab-at left-right=104.5,top-bottom=20
```

Nothing is searched then. A tab near a part is made and named in `notes`, and one on copper, a hole, or a part is refused.

## Turned boards

Often only one side of a board can have tabs, because the connector is there, and everything else is dense. Or a connector reaches over the edge, and would lie on the next board. Both are solved by turning half of the boards by 180°, so that this side looks out of the panel at both ends:

```sh
pcbcraft panel make board.kicad_pro --rows 2 --columns 2 --outside right --tab-sides right
```

The first column is turned, and its right side hangs on the left rail. The second one hangs on the right rail.

- `--outside right` says which side of the board, as KiCad shows it, is outside. `left` and `right` turn columns, `top` and `bottom` turn rows. The side across from it is the way to have the connectors face each other.
- With more than two columns all in the one half are turned. Of an odd number the one in the middle stays.
- In the middle of the panel a board meets a turned one, so left meets left. One tab there needs two places on each board, as far from the middle of the side on both ends, and pcbcraft looks for such pairs. For `--tab-at` the two numbers are `top + bottom - Y`, or `left + right - X`.
- Parts, texts, and everything else are turned with the board, and the silkscreen too. In the CPL the parts of these copies have 180° more.
- `turn` is 180 in `copies` for such a board. To find a place of the board there, take it away from `by`: X in the panel is `by.x - x`.

## Different boards

Name several projects, and they get into one frame:

```sh
pcbcraft panel make main/main.kicad_pro relay/relay.kicad_pro --rows relay:3
```

A board is called by the name of its file. When two files have the same one, the folder is part of it: `left/board` and `right/board`.

- **`relay:3` is for one board, and `3` is for all.** This holds for `--rows`, `--columns`, `--outside`, `--tab-sides`, and `--tab-at`, and several stand with commas: `--rows 2,relay:3`. What a board has of its own replaces what is for all.
- The copies of one board stay together, and a strip of the frame is between them and the next board. pcbcraft chooses the arrangement with the smallest area. The frame is needed, because boards of different sizes do not hold each other, so there are no V-cuts and no other `--rails`.
- The copies are numbered through the whole panel, and `copies` in the answer says which is of which board. With two copies of `main` and three of `relay`, `R1_B2` is the R1 of a main board, and `R1_B4` that of a relay board. So an R1 on both of them is no problem. Rows of the BOM with the same part become one row.
- The boards must be made alike, or the panel is refused with what differs: the number of copper layers, the thickness of the board, its copper, and its insulation, and what Board Setup says once for all pads, such as the margin of the solder mask. A colour, a finish, plated edges, or impedance control that differs is a note, because you choose it in the order.
- V-cuts that you drew on the boards yourself must be on a layer with the same name everywhere, because the panel has only one for them.
- KiCad measures each board in the panel by the rules of its own project, and `drc` counts them together. The project of the panel has the rules of the **first** board, so when you run the DRC in KiCad's window, the other boards are measured by those as well.
- A [variant](exporting.md#variants) is that of the boards that have one of this name. The others are fitted the usual way, and the export says which.
- Every board has its own `corrections.yaml`, from the `pcbcraft.yaml` in its folder. `--local FILE` is for all of them, and an `R1` in it is the R1 of each board. A spare part is ordered for one board by the name in the panel: `--use-fallback SW1_B4` takes it for all relay boards.

**What it costs.** JLCPCB takes [up to ten designs](https://jlcpcb.com/help/article/instructions-for-ordering) in one panel, and [charges extra](https://jlcpcb.com/help/article/in-what-cases-will-there-be-charged-extra) when there is more than one. `fabricator.breaks` says when there are more, and `fabricator.cost` reminds you of the price. PCBWay names no number. Two small orders are often cheaper than one of this kind, so compare them. And when one of the boards has a mistake, you order all of them again.

## A panel with a name

A panel is made anew after each change of the board, with the same flags. Put them into `pcbcraft.yaml`, and give the panel a name:

```yaml
panels:
  order:
    rows: 2
    columns: 2
    outside: right
    tab_sides: right
  device:
    input: [main/main.kicad_pro, relay/relay.kicad_pro]
    rows: relay:3
    fab: pcbway
```

```sh
pcbcraft panel make order
pcbcraft panel make order --rows 3 --dry-run
```

- The keys are the names of the flags with underscores, and `input` for the projects. Without `input` it is the project in the folder. A key that does not exist is refused with the one that you meant. `--dry-run` has none, because it is about one call.
- A flag replaces what the file says. `--tab-at` replaces `tab_sides` too, and the other way round.
- The panel is `panel/order-panel.kicad_pcb`, so several panels of one board lie beside each other. `output` names another file.
- Over MCP and in a script the name goes into `input`: `panel_make(#{ input: "order" })`.
- Paths are relative to `pcbcraft.yaml`, which is read from the folder that you are in.

## The answer

| Key | Meaning |
|---|---|
| `ok` | `false` when KiCad finds an error that the board does not have. Then nothing is written, and the exit code is 1 |
| `written` | Whether the files are there |
| `sizeMm`, `copies` | The size of the panel, and how far each copy is from the board (`by`, in millimetres). A [turned](#turned-boards) one has `turn`, and with different boards each has the name of its `board` |
| `board` | The file of the board |
| `boards` | With different boards, instead of `board` and `tabs`: the `name`, the file (`board`), and the `tabs` of each |
| `tabs` | How many tabs and holes, how far the holes reach into the board, and the tabs of one board (`onEachBoard`) with the `nearest` part and all that are `tooNear` |
| `vCuts` | The number of V-cuts |
| `marks` | The number of fiducials and tooling holes |
| `fabricator.breaks` | Limits of the fabricator that the panel does not keep. The panel is written all the same |
| `fabricator.overEdge` | Parts that reach over an edge with something beside it, and how far |
| `fabricator.cost` | With different boards: that they cost extra |
| `drc` | What KiCad finds in the panel. `new` lists only what your board does not have, and in which copies |
| `notes` | Parts near a tab, sides with fewer tabs or none, boards that are held at one side only, and missing fiducials. When another panel was in the same place, a note says that what was exported from it is old |
| `leftOut` | Custom rules that could not be taken over |
| `next` | The commands for the files of the order |

## What is in the panel

The panel is a KiCad project of its own. Open it, look at it, measure in it, but do not edit it: the next `panel make` writes it anew. **After a change of the board make the panel again.** The exports say so when the panel is older than the board. The board file is only read.

- **Nets** are called `B2/GND` and **parts** `R1_B2` in the second copy. The silkscreen still says `R1`, and a text with a variable, such as `${REVISION}` or `${PROJECTNAME}`, says what it says on the board. Barcodes, and texts in a part, are at each copy too.
- **Pours are frozen**: their copper is a plain shape with the net of the pour, so KiCad does not fill them again across the gap.
- **V-cuts** are on a layer named `V-Cut`. `pcbcraft export gerbers` puts them into the file of the outline with the word `V-CUT` beside each line, as JLCPCB asks for it. An export from KiCad's own window leaves them out of that file. A line that you draw yourself on a layer with this name gets there as well, on any board.
- **BOM and CPL** list the parts of all copies. `corrections.yaml` stays as it is: [name it](exporting.md#correctionsyaml) in `pcbcraft.yaml` as for the board, and `R1` holds for every copy. When the two lists [do not match](exporting.md#when-the-two-lists-do-not-match), a part that is wrong on every copy is named once, as `R1`. The BOM comes from the schematic of the board, so the panel has none.
- The holes at the tabs reach a little into the board, so that nothing sticks out after breaking. Where copper is too near, they reach in less, or not at all.

## Before you order

1. Run your tests on the board. The panel is only compared with it. A test that needs the schematic, such as [`CplRotation`](tests/CplRotation.md), names the board when you give it the panel: a turned copy has 180° more on the board and in the CPL, so a part that lies right on the board lies right on every copy.
2. Say in the order that the files are a panel already, and enter its rows, its columns, and the size of the whole panel. *Panel By JLCPCB* is something else: there JLCPCB copies the files itself, and would copy the panel.
3. Look at the preview: all copies, the gaps, and the V-cuts.
4. With assembly look at the parts of **every** copy. JLCPCB does not write whether it wants the CPL of the whole panel or of one board. pcbcraft exports the whole panel. Files for one board come from the project of the board.

Boards are turned by 180° only, and not by 90°.
