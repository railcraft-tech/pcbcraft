# Panels

Status: planned on 2026-12-29, built on 2026-12-30. No panel has been ordered yet. See [Phases](#phases) and [Results](#results).

A small board is ordered as a panel: several copies in one piece, with rails for the machine that places the parts, and with cuts at which the copies are broken apart. KiCad cannot make one. The usual tool for it, KiKit, needs Python and the module `pcbnew`, and pcbcraft depends on neither.

| Question | Today | After |
|---|---|---|
| Six copies with rails, fiducials, and mouse bites | Another program, or by hand | `pcbcraft panel make --rows 2 --columns 3` |
| Where may a tab go without breaking a capacitor? | By eye | The tabs are placed away from parts, copper, and holes |
| Is the panel still the board that was checked? | Nobody knows | KiCad's DRC of the panel against that of the board, for each copy |
| Gerbers, BOM, and CPL of the panel | By hand | The same `export` commands, on the project of the panel |
| The board has changed since the panel was made | Nobody notices | Each export says it |

## When a panel is not needed

JLCPCB makes a panel of a **rectangular** board itself ("Panel by JLCPCB": rows, columns, rails of 5 mm), with V-cuts. Then the files of the single board are enough. A panel of one's own is for boards of another shape, for mouse bites, which economic assembly asks for, and for other fabricators. The guide and the skill have to say this first.

## What the fabricators ask for

Read on 2026-12-29. A cell without a number means that the pages do not say it.

| | JLCPCB | PCBWay |
|---|---|---|
| Gap with tabs | 1.6 or 2 mm, at least 1.2 | 1.6 mm, "2mm is the default value" |
| Holes of a mouse bite | 0.6 mm, 5 to 8 of them, **0.35 to 0.4 mm from edge to edge**, at least 0.3 | 0.55 to 0.6 mm, 5 to 6 of them, "space" of at least 0.35 mm |
| Where they are | On the line of the outline, or a third of the hole in the board. None at the rail, and at both boards between two boards | Only in pictures |
| How many tabs | At least 2 facing each other up to 30 mm, one more for each 50 to 60 mm | |
| Gap with V-cuts | 0 | 0, or 2 to 3 mm |
| V-cut lines | Straight, across the whole panel, 2 mm apart, at most 25 in one direction | Straight, across the whole panel |
| Copper to a V-cut | 0.4 mm | 0.4 mm |
| Parts to a V-cut | 1 mm, tall ones 2 mm | |
| Panel with V-cuts | 70 x 70 to 475 x 475 mm, not 0.4 mm thick, 0.6 mm and more in one place | thicker than 0.6 mm in one place, 0.4 mm in another |
| V-cut in the files | Marked `V-CUT` **on the layer of the outline** | |
| Rails | It adds 5 mm itself | "our mini edge rail is 5mm" |
| Fiducials | Centre at least 3.85 mm from the edge of the board | 1 mm, mask opening 1.7 mm, 3 of them, in the middle of the rail |
| Tooling holes | The customer adds them, no size | 4, size only in a picture |
| Assembly | Economic: **mouse bites only**. Standard: both. More than 30 panels: at most 250 x 250 mm | 50 x 50 to 330 x 530 mm |
| BOM and CPL of a panel | Not said. A designator has to be the same in both, and only once in the BOM | Not said |

Sources: JLCPCB on [panels](https://jlcpcb.com/help/article/PCB-Panelization), [V-cuts](https://jlcpcb.com/blog/v-cut-panelization-standards), [mouse bites](https://jlcpcb.com/blog/mouse-bite-panelization-guide), [ordering](https://jlcpcb.com/help/article/how-do-i-order-a-panel), and [assembly](https://jlcpcb.com/help/article/PCB-Assembly-FAQs); PCBWay on [assembly](https://www.pcbway.com/pcb_prototype/Panel_Requirements_for_Assembly.html), [panels](https://www.pcbway.com/pcb_prototype/PCB_Panel_Creation.html), [methods](https://www.pcbway.com/helpcenter/panel_issues/Instructions_and_methods_for_panel_PCB___FPC_flexible_PCB.html), and [routing](https://www.pcbway.com/helpcenter/panel_issues/Route_Process_in_panel_file.html). PCBWay's pages contradict each other about the V-cut.

## What was tried first

- **A filled zone as a plain polygon is the same copper.** On two demo boards of KiCad each filled area became a `gr_poly` with its net. The DRC found the same. On the board whose Gerbers were compared, StickHub, copper, mask, and silk are the same but for one corner that a polygon names twice.
- `kicad-cli pcb export gerbers` has `--common-layers`, which can put a user layer on the plot of the outline. **It does not work together with `--board-plot-params`**, which every export here uses. So the outline is plotted a second time, from a copy in which the V-cuts are on `Edge.Cuts`.

## What it will look like

```sh
pcbcraft panel make board.kicad_pro --rows 2 --columns 3
pcbcraft panel make board.kicad_pro --rows 4 --columns 2 --cut v-cut
pcbcraft export gerbers panel/board-panel.kicad_pro
pcbcraft export bom panel/board-panel.kicad_pro
pcbcraft export cpl panel/board-panel.kicad_pro --local corrections.yaml
```

| Argument of `panel_make` | Default | |
|---|---|---|
| `rows`, `columns` | required | |
| `cut` | `tabs` | `tabs` or `v-cut` |
| `gap` | 2 mm | Between boards, and to the rails. With V-cuts always 0 |
| `rails` | `frame` with tabs, `top-bottom` with V-cuts | `frame`, `top-bottom`, `left-right`, `none` |
| `rail_width` | 5 mm | |
| `tab_width` | 5 mm | Five holes of 0.6 mm, 0.4 mm apart |
| `tab_sides` | `auto` | `auto`, `all`, `top-bottom`, `left-right` |
| `marks` | true | Fiducials and tooling holes in the rails |
| `fab` | `jlcpcb` | `jlcpcb` or `pcbway`: whose limits the answer names |
| `output` | `panel/<board>-panel.kicad_pcb` | A folder of its own, because a folder with two projects has no project to find by itself |
| `on_errors` | `refuse` | `keep` writes the panel also when the DRC finds something new |
| `dry_run` | false | Everything but writing |

The answer is JSON: the size, each copy with its name and place, each tab with the nearest part, the marks, what breaks a rule of a fabricator, what the DRC found that the board alone does not have, the files, and what is left out.

## Decisions

- **A panel is a KiCad board of its own**, with a project and custom rules, and not a set of Gerbers. So `export`, `geometry`, `export 2d`, and KiCad itself work on it, and a person can look at it.
- **It is made, never edited.** Each run writes it anew. A file that was not made by `panel make` is never overwritten.
- **Pours are frozen.** Each filled area becomes a polygon with its net. A zone would be filled again by the next export or by a key press in KiCad. Its outline usually reaches past the board, so it would run onto the tabs and into the next copy. The zones are filled once, on a copy of the board, before that. Rule areas stay what they are.
- **Nets get a prefix, parts a suffix:** `B2/GND` and `R1_B2`. The end of a net name says something (`+`, `_N`), and so does the start of a reference (`C`, `U`). Without other names KiCad would miss a connection between the copies for each net, and a CPL would have six parts called `R1`.
- **The silkscreen stays as it is.** It still says `R1`: the reference is hidden and a plain text stands in its place.
- **Net classes are written out net by net.** A pattern like `USB_*` does not fit the new names. The names in the conditions of the custom rules are rewritten as patterns, and a condition where that is not possible is named in the answer.
- **The outline keeps its lines and arcs.** It is opened where a tab is, and nothing is turned into short lines. So no library for polygons is needed.
- **Tabs lie at the same places on every copy,** so that all boards look the same after breaking. A tab stays 3 mm away from parts and 5 mm from capacitors where the board allows it, and never lies where a part reaches over the edge.
- **Courtyards are no obstacle for a tab**, only copper, holes, and bodies. A courtyard says how near the next part may be, and no part comes there.
- **A tab is refused** when it would be longer than 15 mm, runs along a wall of a notch within 1 mm, or crosses another one. On `video` one would have been 194 mm long.
- **The holes keep the distance of the fabricator to copper** also when the project allows less. Demo projects have 0 there.
- **The panel always plots its outline**, also when the plot settings of the board leave `Edge.Cuts` out, as those of `ecc83` do.
- **V-cuts need a rectangle.** Rounded corners are an error that names `--cut tabs`, because the line would leave a piece at each corner.
- **The lines of the V-cuts are on a user layer named `V-Cut`,** because KiCad's DRC and 3D view take a line on `Edge.Cuts` for the outline. `export gerbers` puts this layer onto the plot of the outline, as JLCPCB wants it. This holds for every board with a layer of that name, also one that a person drew.
- **BOM and CPL are for the whole panel,** with each designator once. No page says what JLCPCB expects, and this pair fits together in any case. The corrections in `corrections.yaml` keep their references: `R1` holds for each copy.
- **The panel knows where it comes from.** Its project has the text variables `PANEL_OF`, the path of the board, and `PANEL_BOARD_SHA256`. The exports find the schematic with the first one, and with the second one they notice that the board has changed.
- **Library checks are off in the project of the panel,** because its folder has no library tables. The DRC of the board does them.

- **The DRC is compared by ids.** Three things have none that hold: teardrops, which are found by their places, two pieces of copper that touch, which KiCad calls `clearance` or `shorting_items`, whichever it tries first, and missing connections, for which it names other ends in each run. Of those only the number for each net counts.

## Not now

- **Different boards in one panel.** Layers, stackups, net classes, and rules of several projects would have to agree. Fabricators charge extra for it as well.
- **Copies that are turned or turned over.** Turning by 180 degrees saves room with some shapes, and a panel with fronts and backs saves a stencil. The placement of a copy is kept as data of its own, so both can come later.
- **V-cuts with milled gaps**, and slots in the rail below a connector that reaches over the edge. The answer names such a connector and how far it reaches.
- **Panels in `pcbcraft.yaml`.** When the same arguments are typed again and again, they get a place like `scripts:`.

## Where the code goes

| Part | Where |
|---|---|
| Copies, rails, tabs, bites, cuts, marks: from an outline and wishes to lines and holes | `domain/src/panel/` |
| Names of nets and parts, and patterns for them | `domain/src/panel/names.rs` |
| Use case: places for the tabs, rules of the fabricators, comparison of the DRC | `application/src/panel/` |
| Port `PanelFiles`: the board with fresh fills, a trial with DRC, writing | `application/src/ports/panel_files.rs` |
| The text of the panel, its project, and its rules | `kicad/src/panel/` |
| Command and MCP tool | `cli/src/commands/panel.rs` |
| BOM and CPL of a panel | `application/src/export/panel.rs` |

## Phases

| Phase | Content | Done when | State |
|---|---|---|---|
| 0. Does the way hold? | Frozen pours, facts of the fabricators | Same DRC, same Gerbers | Done |
| 1. Geometry | Copies, rails, opened outlines, bites, V-cuts, marks | Every outline is closed again: tests with rectangles, round boards, and notches | Done |
| 2. Files | Text, project, and rules of the panel | KiCad loads it, and each copy has the copper, mask, and silk of the board | Done |
| 3. Command | Places for tabs, limits, DRC, `panel_make` | Panels of KiCad's demo boards bring no new errors | Done |
| 4. Exports | `V-Cut` on the outline, BOM, CPL, and the note about an old panel | Each part of the CPL lies on its pads in the panel | Done |
| 5. Docs and skills | `docs/user-guide/panels.md`, `MCP.md`, `tools.md`, `manufacturing.md`, `ARCHITECTURE.md` | The tests of the documentation pass | Done |
| 6. An order | A panel with tabs and one with V-cuts at JLCPCB, with assembly | The preview shows all copies, and it is known whether the CPL has to have all of them | Open |

## Results

With KiCad 10.0.9. KiCad 11 was not tried: only a unit test has its format.

| Board | Panel | New errors and warnings |
|---|---|---|
| `crosscheck`, the fixture | 2 x 2, tabs | None |
| `complex_hierarchy` | 2 x 2, tabs | None |
| `interf_u` | 2 x 1, tabs | None |
| `microwave` | 2 x 2, tabs | None |
| `multichannel` | 1 x 2, tabs | None |
| `pic_programmer` | 1 x 2, tabs | None |
| `video` | 2 x 1, tabs | None |
| `ecc83` | 2 x 2, V-cuts | None. Seven parts are closer than 1 mm to a V-cut, which the answer says |
| `pic_programmer` 2 x 1, `interf_u` 1 x 2, and `sonde xilinx`, V-cuts | | Refused: parts reach into the next copy |
| `stickhub`, `royalblue54L_feather` | tabs | Refused: castellated edges, copper, and holes leave no place for a tab |

- **Gerbers:** in the panels of the fixture and of `ecc83` everything that the board flashes and draws is there once for each copy, on every layer. Areas were compared by their box and size on the fixture, and are left out of the test.
- **BOM and CPL** of the fixture have each part of each copy once, and each position is that of the board plus the shift of the copy.
- On the way a mistake was found in what was there before: `gr_rect` with a `radius` was read as a rectangle with sharp corners, so geometry commands took the corners of such a board for board.

## Tests

- **Unit tests** in `domain`: opened outlines close again, for lines and arcs. A tab on a notch is refused. Rows, columns, and rails in each combination.
- **Unit tests** in `kicad`: the text of a small board as KiCad 10 and as KiCad 11 write it. Names, ids, silkscreen, and layers.
- **`make test-kicad`** (`crates/cli/tests/panel.rs`): a panel of the fixture and of demo boards. KiCad's DRC of it, each copy in its Gerbers against those of the board, and the BOM and the CPL.

## Risks

| Risk | What helps |
|---|---|
| Something in a board file that pcbcraft does not know stays behind or at the wrong place | An item of an unknown kind is an error and names itself |
| KiCad stops at 199 findings of a kind, so a new one can hide behind the old ones | The answer says when a kind reaches that number |
| A fabricator reads the panel differently | The guide says what to look at in the preview of the order |
| JLCPCB wants the CPL of one board only | The files of the board are still there. After the first order this plan gets the answer |
