# CplRotation

[Tests](../tests.md)

A part that is ordered with a wrong angle is soldered with a wrong angle, and nothing else on the board says so. This test holds every part that JLCPCB places against the pads of the board.

JLCPCB takes the drawing that EasyEDA has for the LCSC number, puts it at the place of the [CPL](../exporting.md#jlcpcb-order-files), and turns it by the angle there. The test does the same with the angles and places that `pcbcraft export cpl` writes, and looks where the pins come to lie.

`pcbcraft tests init type CplRotation cpl-rotation` writes the file and adds it to the group `supplier`, because it needs the network.

```json
{
  "type": "CplRotation",
  "spec": {
    "project": "../../board.kicad_pro"
  }
}
```

Your own [corrections](../exporting.md#correctionsyaml) are read from the file that `pcbcraft.yaml` names, as in `export cpl`. `local` names another file, relative to the JSON file, as `project` is. Then give the same one to `export cpl --local`, or the test looks at other angles than those you order.

## What it says

| Line | Meaning |
| --- | --- |
| fails: *turned by 90° more* | The pins miss the pads, or lie on pads with other numbers, until the part is turned. The line has the rule for `corrections.yaml` |
| fails: *miss the pads by 1.30 mm* | The drawing of EasyEDA has its origin at another place, as many connectors do. The line has the rule |
| fails: *mirror image* | The pads fit at no turn, but they do when the footprint is mirrored. pcbcraft saved footprints from EasyEDA like that before 2026-12-22. Download it again, and check what is soldered already |
| warns: *beside the middle* | The pins lie on their pads, but more than 0.2 mm off |
| warns: *pin 1 on pad 2* | The pins lie on the pads, but the two drawings number them in another way. Compare the numbers with the datasheet. For a header and for an array of resistors this is often no mistake |
| warns: *marks one of the two pads* | Only one of the two drawings says which end is which, or each says it in a way that the other does not have. Compare the polarity with the datasheet |
| warns: *lie on no pad* | Probably another package |
| `corrections` warns: *not used* | A `corrections.yaml` lies beside the project, and neither `pcbcraft.yaml` nor `local` names it |
| warns: *no drawing* | EasyEDA has none for this number. Look at the part in the assembly preview of JLCPCB |
| fails: *HTTP 403* | EasyEDA refuses an address that asks for many parts in a short time, after about 20. The other lines are complete, and the answers are [kept](../parts.md#download-a-footprint). Run the test again after five minutes, until nothing is left |

A pin is on its pad when the middle of one lies on the other. So a pad that you drew longer, or some tenths of a millimetre off, is right, and a package with another pitch is not.

A part with two pads fits in two ways, and the numbers do not help: which end of a diode is number 1 differs from one library to the next. Here the names of the pins count, such as `K` and `A` or `+` and `-`. Where they are numbers, a footprint named as in KiCad's libraries says it: pad 1 is the cathode of a `D_…` and an `LED_…`, and the plus of a `CP_…`. A plus of two lines that cross on the silkscreen says it too. Otherwise the dot or the bar there counts, and on a diode it is at the cathode: a part is one when its reference is `D`, `LED`, `TVS`, `ZD`, or `DZ` with a number, or when EasyEDA calls it so. On other parts nobody knows which pole such a mark is at, so it is only compared with another mark. So a coil with its dot at the wrong end is found although both numbers are right.

[Spare parts](../parts.md#spare-parts) are held against the pads too: *spare part of SW1*. A rule with `lcsc` turns only the spare part, and leaves the first one as it is.

The angles are compared with a drawing, not with a part in the reel. Look at the assembly preview of JLCPCB before you pay all the same.

## Lines

One line per LCSC number. A skip is `CplRotation.C12345`, for a part whose datasheet you have compared.
