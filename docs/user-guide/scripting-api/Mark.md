# Mark

[Scripting API](README.md)

One drawn mark as a map, for [`Image.draw`](Image.md#drawmark). It has a `kind`, the keys of that kind, and any [`Style`](Style.md) keys. Positions are [`Point`](Point.md)s. The drawing methods of [`Image`](Image.md) build the same maps, so `img.arrow(a, b, #{ color: "cyan" })` is `img.draw(#{ kind: "arrow", from: a, to: b, color: "cyan" })`. A missing key, or a key the kind does not take, is an error that names the keys it does take.

| Kind | Keys |
|---|---|
| `line` | `from`, `to` |
| `polyline` | `points` |
| `arrow` | `from`, `to`; the head is at `to` |
| `circle` | `centre`, `radius` (a [`Length`](Length.md)) |
| `rect` | `min`, `max`: two corners |
| `polygon` | `points` |
| `outline` | `outline`: an [`Outline`](Outline.md) as `geometry_dump` prints it |
| `label` | `at`: the tag's top-left corner, `text` |
| `marker` | `at`: the centre, `text` |

```rhai
let marks = [
    #{ kind: "rect", min: [10, 10], max: [30, 20], color: "orange", fill: "#ff950030" },
    #{ kind: "label", at: [10, 8], text: "Keep-out for J1", color: "orange" },
];
for mark in marks { img.draw(mark) }
```
