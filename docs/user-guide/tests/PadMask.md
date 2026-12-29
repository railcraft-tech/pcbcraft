# PadMask

[Tests](../tests.md)

Every pad that gets solder has an opening in the solder mask, and every SMD pad has solder paste. A pad without `*.Mask` is covered with lacquer and cannot be soldered. Neither KiCad's DRC nor the fab says a word, because such a pad is allowed.

`pcbcraft tests init type PadMask pad-mask` writes the file and adds it to `quick` and `pcb`.

```json
{
  "type": "PadMask",
  "spec": {
    "project": "../../board.kicad_pro",
    "ignore": ["AE1", "BT1.2"]
  }
}
```

`ignore` lists parts, `AE1`, and pads, `BT1.2`, that are covered on purpose. A name that is not on the board warns.

- `mask` fails for a pad without an opening on its side. A through-hole pad needs it on the side where it is soldered, across from the part, or on the side of the part when it has paste there.
- `paste` warns about an SMD pad without paste, on a part that is in the position file, so that a machine places it.

One finding names all such pads of a part: `BT1 pad 2 has no solder mask opening (Battery:Holder)`.

These are no findings:

- Holes without copper, and pads without a number.
- A pad under another one of the same number, or under a pad without a number or a drawing on the mask or paste layer. The paste of a large pad is often split like that.
- A via in the footprint, and copper on the other side, below a pad of the same number that is open.
- Contacts of a card edge (type "Edge Connector" in KiCad), test points, fiducials, castellated pads, and the parts `TP`, `FID`, and `JP` need no paste.
- Footprints that join two nets (net ties).
- Copper that is neither in the BOM nor in the position file and has no opening at all, such as an antenna. `TP`, `FID`, and `JP` are held to the rule, because a probe or solder has to touch them. When the footprint has the type SMD or through-hole and several pads, it can be a part that is soldered by hand, so it warns; put an antenna of that type in `ignore`.
