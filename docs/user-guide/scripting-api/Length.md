# Length

[Scripting API](README.md)

A distance on a picture, used by `width`, `dash`, `text_size`, and the radius of a circle.

| Written | Meaning |
|---|---|
| `0.2` | 0.2 board millimetres |
| `"0.2mm"` | 0.2 board millimetres |
| `"3px"` | 3 pixels, the same at every zoom |

Millimetres scale with the picture, so a 0.25 mm track width drawn as `0.25` covers the track exactly. Pixels suit lines and text that must stay readable. On an image without a board frame, a millimetre is a pixel. A negative length is an error.

On a picture of a [schematic](Schematic.md) `2` is two steps of 1.27 mm. Write plain numbers or pixels there.

```rhai
img.circle([20, 20], 0.8, #{ width: "2px", dash: ["6px", "4px"] });
```
