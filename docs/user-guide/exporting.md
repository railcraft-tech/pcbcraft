# Exporting

## THT fit

`pcbcraft export drawing board.kicad_pro` writes `board-drawing.pdf`: the board outline and drills at 1:1, front above back, on one A4 page. Print it and sit the THT parts on the holes as a first, preliminary check before you order any prototype.

`--side front` keeps the front (`side` is the older name). `--side back` keeps the back. `--full` adds color. `-o file.pdf` sets the path.

## Gerbers

`pcbcraft export gerbers board.kicad_pro` writes `board-gerbers.zip` with the Gerbers and the drill files, plated and non-plated holes apart.

A note says when the rules in Board Setup allow less than the fabricator makes, for example holes that touch, because DRC then passes a board that the fabricator refuses. It also says what the smallest one on the board really is. See [Rules that are too loose](board-setup.md#rules-that-are-too-loose).

Another note says when the schematic has a revision that the board does not have. The files take it from the board, and KiCad never copies it from the schematic. `pcbcraft kicad update-pcb --title --apply` does.

A layer that is named `V-Cut` in the board is plotted into the file of the outline, with the lines and texts on it, because JLCPCB looks for V-cuts there. All exports also take the project of a [panel](panels.md), and say when the board has changed since it was made.

## JLCPCB order files

```text
pcbcraft export bom board.kicad_pro
pcbcraft export pos board.kicad_pro
pcbcraft export cpl board.kicad_pro
```

`bom` is the JLCPCB bill (`Designator`, `Comment`, `Footprint`, `LCSC Part #`). A comment that contains a comma is replaced with the footprint name. The LCSC number is read from the symbol field `LCSC`, `LCSC Part #`, `LCSC Part Number`, or `LCSC Part`, the first one that is filled. 
`pos` is the raw KiCad position file, measured from the drill/place origin when the board plots its gerbers from there, so the two line up. `cpl` is the five-column file JLCPCB wants (`Designator`, `Mid X`, `Mid Y`, `Layer`, `Rotation`). It applies the [rotation database](#the-rotation-database), then `corrections.yaml`, which wins. Pass the project, or a fresh position file. A second run on an already corrected CPL mirrors the bottom again. `--dry-run` prints the moves and writes nothing. The report has the parts that a rule has turned or moved, and a count of the others: `--verbose` names all of them, and the footprints that no rule is for.

Defaults: `board-bom.csv`, `board-pos.csv`, `board-cpl.csv`.

### When the two lists do not match

JLCPCB buys from the BOM and places from the CPL. Both exports compare the two, and fail (exit code 1) when they do not match. The files are written all the same, so that you can look at them:

| Message | What to do |
|---|---|
| Placed, but without an LCSC number | Write the number into the field `LCSC`, or take the part out of the position files, such as a pad for a wire |
| Placed, but not in the BOM | Take the part out of the position files, or put it into the BOM |
| Ordered, but not placed | You would pay for a part that nobody solders. Take it out of the BOM, or put it into the position files |

*Exclude from bill of materials* and *Exclude from position files* are in the properties of a symbol and of a footprint. A part without a number that is not placed either is soldered by hand, so it is only named. Fiducials (`FID1`, `FP1`) are left out.

### Order a spare part

When a part is gone, `--use-fallback` orders the spare part that its symbol names in the field [`LCSC-Fallback`](parts.md#spare-parts):

```text
pcbcraft export bom board.kicad_pro --use-fallback SW1,SW2
pcbcraft export cpl board.kicad_pro --use-fallback SW1,SW2
```

`SW1` takes the first number of the field, and `SW1=C318884` a certain one. Parts that shared a row of the bill get rows of their own when only some of them change. A part without the field, or a number that is not in it, is an error. Give both commands the same list: the turn of a part belongs to its number, so a CPL made without the option can turn the spare part the wrong way.

### Variants

KiCad 10 knows variants of a design: one board that is fitted in several ways. `--variant` takes the name of one, for `export bom`, `pos`, `cpl`, `gerbers`, and `2d`:

```text
pcbcraft export bom board.kicad_pro --variant Lite
pcbcraft export cpl board.kicad_pro --variant Lite
```

The lists have the parts, values, and numbers of that variant, and the picture leaves out the 3D models of parts that are not fitted. The name of the variant comes into the name of the file: `board-Lite-bom.csv`. Without `--variant` you get the usual way to fit the board, also when KiCad shows another one.

The name has to be written as in KiCad, with the same capital letters. A wrong one is an error here, because `kicad-cli` would take it for the usual board and say nothing. The CPL, the Gerbers, and the picture come from the board, so the board has to know the variant too: [`kicad update-pcb`](kicad.md#update-the-board-from-the-schematic) brings it there from the schematic. A position file that you pass yourself is of one variant already, so `--variant` does not go with it.

A part has the same footprint and the same reference in every variant, because there is one board. KiCad lets you write another `Footprint` into a variant and then puts it into the BOM of that variant, though the board has the usual one. `kicad update-pcb` names such parts under `notes`. For two footprints draw two parts, and fit one of them in each variant.

A sheet can be left out as a whole, or be there in one variant only. That holds for all parts on it and on the sheets below.

A script can [make variants](scripting-api/SchematicDraft.md#variantname), and a test can [look at one](tests.md#one-variant).

### The rotation database

The footprints of KiCad's libraries often lie in another way than the drawings of EasyEDA, which JLCPCB places. A file that many projects share says by how much to turn them. pcbcraft downloads it once; `--update` downloads it again, `--db` takes another file, and `--corrections` lays more files of this form over it.

Most of its rules are for the names of footprints, such as `^DFN-`. A footprint from EasyEDA has such a name too, with the sizes of the package in it: `DFN-3L_L1.0-W0.6-P0.65-BR`. It lies right already, so these rules leave it out, and the report names the parts. A rule for an LCSC number, a file of `--corrections`, and `corrections.yaml` still hold for it.

### corrections.yaml

This file has the turns and offsets that only your project needs. Name it in `pcbcraft.yaml`, and `export cpl` and the test [`CplRotation`](tests/CplRotation.md) both read it:

```yaml
export:
  corrections: corrections.yaml
```

The path is relative to `pcbcraft.yaml`. `--local FILE` takes another file for one time. When nobody names a file and a `corrections.yaml` lies beside the project, a warning says that it is not used: a CPL without your corrections looks just as good, and is wrong.

`x` and `y` are millimetres in the position-file axes: X to the right, Y up. They shift the part center and stay in those axes when the part turns. `rotation` is whole degrees, added after the bottom side is mirrored. Positive is counter-clockwise. An omitted field is zero.

Give one of `lcsc`, `ref`, and `footprint`. An LCSC number wins over a `ref`, because the angle belongs to the drawing of that part: a [spare part](parts.md#spare-parts) for the same symbol can need another one. A `ref` is an exact designator and wins over a footprint. A footprint key matches that name, or that name followed by `-` or `_`: `SOT-23` matches `SOT-23-3`. `SOT-223` needs its own key.

```yaml
transformations:
  - lcsc: C15127
    rotation: 180
  - ref: [Q1, Q2]
    rotation: -180
  - ref: J2
    x: -1.09
  - footprint: USB
    x: 1.24
```

The test [`CplRotation`](tests/CplRotation.md) finds the parts that need a rule, and says the rule. Then look at the JLCPCB assembly preview before the board goes into the cart. Its 2D view can measure a distance that is left: put it, in millimetres, into `x` or `y`.

## A record of the tests

`pcbcraft export evidence` runs the tests and writes what came out, with the files and programs it is about, for the documentation of a product. See [A record of what was checked](evidence.md).

## A report as PDF

`pcbcraft export report review.md board-evidence.md` sets Markdown files with their pictures as one PDF. See [A report as PDF](report.md).

## 2D view

`pcbcraft export 2d board.kicad_pro --symbol J1` writes a square PNG framed on that footprint. The picture shows the side that the footprint is on. `--side front` or `--side back` shows the same place from that side, and the file name then says which one. `--around-space` defaults to `5mm`. Without `--symbol`, the picture has the whole face (default `front`, 1024 px). `--labels`, `--grid MM`, and `--highlight NET` name the parts, draw numbered millimetre lines, and pick out nets, as in [Reading a picture](geometry.md#reading-a-picture).

![J1 framed by export 2d](images/j1.png)
