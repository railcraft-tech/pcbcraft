# JLCPCBDFM

[Tests](../tests.md)

Local check of the published JLCPCB process limits. `pcbcraft tests init type JLCPCBDFM jlcpcb-dfm` writes the file. Run it with the others, or alone with `pcbcraft tests run --name jlcpcb-dfm`.

```json
{
  "type": "JLCPCBDFM",
  "spec": {
    "project": "../../board.kicad_pro",
    "maskColor": "green",
    "rails": ["bottom"],
    "allowOverhang": ["J1"],
    "checks": {
      "smd-pad-spacing": { "allow": ["U4"] }
    }
  }
}
```

`maskColor` is `green`, `red`, `yellow`, `blue`, `white`, `black`, or `purple`. Black and white raise the solder-mask bridge from 0.10 mm to 0.13 mm. `rails` names edges (`top`, `bottom`, `left`, `right`) as pcbnew shows the board, where a body closer than 2.5 mm is a warning. The same gap on another edge fails, and so does one in a notch, because the rail does not reach into it. `allowOverhang` lists references that may cross the outline; one that is not on the board is a warning. `body-spacing` compares parts on the same face only. The hole-to-copper lines compare copper of other nets only. `via-hole-spacing` covers every pair with a via in it, `pth-hole-spacing` pairs of plated pads. JLCPCB gives no value for a via beside a pad hole, so that pair gets the smaller one, 0.20 mm. A board with no closed outline fails `copper-to-edge`. `outerCopperOz` and `innerCopperOz` override the copper weight read from the board. Outer copper of 1.5 oz and above uses a 0.20 mm mask bridge and raises the track and annular minimums.

`checks` has settings for single checks, by the names at the end of this page. `allow` lists the parts that the check says nothing about, such as a chip whose footprint comes from its maker with 0.13 mm between the pads. The line then says how many findings that were: `6 allowed for U4`. A finding between two parts is left out only when both are listed, so another part that comes too close to U4 still fails. A part that is not on the board is a mistake in the file, and the run does not start. For a whole check there is `tests.skipped`.

`innerCopperOz` sets the inner-layer copper weight; without it the board stackup decides, and inner layers then use their own track and space floor (0.09 mm at 1 oz, 0.15 mm at 2 oz). `vCut: true` says the outline is V-scored, which raises copper-to-edge from 0.2 mm to 0.4 mm; KiCad does not mark V-cut edges, so this is a spec option. Plated slots must be at least 0.5 mm wide on two layers and 0.35 mm on four or more, and their length must be at least twice their width (`slot-length`). On one-layer boards the smallest drill is 0.3 mm. A plated pad hole cut by the board outline is a castellated hole (`castellated-hole`): it fails under 0.5 mm, or when a board side is under 10 mm. Such pads are left out of `copper-to-edge`. Each line lists at most 25 sites, then `N more`.

`copper-to-edge` measures to the outline and to every cut-out in the board, and on a panel to the outline of each board. A cut-out is milled, so it keeps the 0.2 mm also with `vCut`. `annular-ring` measures each plated hole on its own, on the layer where its ring is narrowest, and a slot at its ends too. Pads that share a number, such as the thermal vias in a pad, have a ring each. Another pad of that number counts only where its copper makes the ring wider. Vias are not in it: JLCPCB gives no ring for them, only that the [via diameter is 0.10 mm larger than its hole, better 0.15 mm](https://jlcpcb.com/capabilities/pcb-capabilities), and that is `via-diameter`.

A circle, a frame, or a polygon without a fill is only its line, on the silkscreen, in copper, and in a custom pad. So the hole in the middle of a ring-shaped pad is measured to the inner edge of the ring, and a circle around a test point to its line. Lines of the silkscreen that go on where the one before ends are one drawing with one finding. For a text `silk-to-pad` measures the box around it, because the board file does not say where its letters have ink, and says so: `R5 silk text (the box around it) 0.040 mm from C7.1`. The letters can be farther away than that. KiCad's DRC knows them exactly, with the rule that [`board setup jlcpcb`](../board-setup.md) writes.

`body-to-edge` measures from the drawing of a part on the fab layer, or from its courtyard when there is none, to the real outline of the board, with its round corners and notches. Texts do not count, and neither do cut-outs: the rule is about the machine that holds the board by its sides. The finding names the place on the edge and the rectangle around the part, `Q7 1.625 mm from the bottom edge at 55.75,59.23, body 55.70-57.10 x 54.60-57.60 on F.Fab`. A part that crosses the edge `reaches 0.900 mm past` it, and its `value` is negative. A part that no machine places is only a warning, with `(not in the position file)`: one that is excluded from the position files, or marked "do not populate". Somebody still solders it there. A footprint of bare copper has no body, and is left out: pads without solder paste and without a hole, such as a pad for a wire, a test point, or a jumper.

`assembly-size` warns when a board is too small for the assembly that its parts need. JLCPCB has two kinds, with [these limits](https://jlcpcb.com/capabilities/pcb-assembly-capabilities) (read on 2026-12-29):

| | Economic | Standard |
|---|---|---|
| Smallest board or panel | 10 x 10 mm | 70 x 70 mm |
| Parts | On one side | On one side or both |
| Copper layers | 2, 4, 6 | 1 to 32 |

A board with a side under 70 mm needs a panel or rails when parts are placed on both sides, or when it has another number of layers. Only parts in the position file count. The limits for thickness, colour, and single parts are not checked: they are chosen in the order.

Copper of one net has two lines, because a small gap there is no short circuit, only a thin strip of resist that can come off:

- `same-net-spacing` is the gap between tracks, pads, and pours. It fails under the track spacing minimum and warns under 0.25 mm. `sameNetSpacingMm` sets another minimum.
- `same-net-via-spacing` is the gap between the copper of two vias or plated pads. It warns under the track spacing minimum. With `sameNetViaSpacingMm` it fails under that value. How close their holes are is in `via-hole-spacing` and `pth-hole-spacing`.

Both leave out a gap whose middle is covered by other copper of that net. A skip of `JLCPCBDFM.same-net-spacing` covers both lines, as it did when they were one.

Two mistakes in a footprint are not limits of the process, so another test looks for them: a pad that is covered by solder mask, and an SMD pad without paste. Add [`PadMask`](PadMask.md) beside this one. Copper under a nut or the head of a screw is no limit of the process either: that is [`MetalClearance`](MetalClearance.md).

A value under the published minimum fails: copper spacing, annular ring, holes, slots, copper-to-edge, and two bodies that overlap. A value between that minimum and the recommendation is a warning. Silkscreen and package-to-package spacing are warnings. The board is still fabricated.

Each check is its own line. A skip is `JLCPCBDFM.annular-ring`, `JLCPCBDFM.body-to-edge`, `JLCPCBDFM.silk-width`, and the same form for the other lines: `different-net-spacing`, `same-net-spacing`, `same-net-via-spacing`, `smd-pad-to-track`, `smd-pad-spacing`, `mask-bridge`, `mask-to-trace`, `via-diameter`, `plated-hole`, `via-hole-to-copper`, `pth-to-copper`, `npth-to-copper`, `inner-via-hole-to-copper`, `inner-pth-to-copper`, `copper-to-edge`, `npth-diameter`, `npth-annular`, `plated-slot`, `npth-slot`, `slot-length`, `castellated-hole`, `via-hole-spacing`, `pth-hole-spacing`, `silk-height`, `silk-to-pad`, `smd-pad-size`, `hole-in-smd-pad`, `body-spacing`, `assembly-size`.
