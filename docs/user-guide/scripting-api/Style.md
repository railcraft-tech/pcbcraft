# Style

[Scripting API](README.md)

How a mark is drawn: a map passed last to an [`Image`](Image.md) drawing method, or the style keys of a [`Mark`](Mark.md). Every key is optional. Any other key is an error that lists these.

| Key | Default | Meaning |
|---|---|---|
| `color` | `"red"` | Stroke, arrow head, and the fill of labels and markers. A [`Color`](Color.md). |
| `width` | `"3px"` | Stroke width, a [`Length`](Length.md). |
| `fill` | none | Fill of closed shapes (`circle`, `rect`, `polygon`, `outline`): a colour, or `true` for `color`. Labels and markers use it instead of `color`. |
| `opacity` | `1` | From 0 to 1, multiplied into every colour of the mark. |
| `dash` | solid | `[dash, gap]`, two lengths. |
| `text_size` | `"16px"` | Text height of labels and markers, a length. |

```rhai
let route = #{ color: "cyan", width: "4px", dash: ["10px", "6px"] };
img.polyline([[10, 10], [20, 10], [20, 25]], route);
```
