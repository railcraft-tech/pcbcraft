# Color

[Scripting API](README.md)

A colour for `color` and `fill` in a [`Style`](Style.md): `"#rgb"`, `"#rrggbb"`, `"#rrggbbaa"` with alpha last, or one of these names, in any case:

| Name | Hex |
|---|---|
| `black` | #000000 |
| `white` | #ffffff |
| `red` | #ff3b30 |
| `orange` | #ff9500 |
| `yellow` | #ffd60a |
| `lime` | #32d74b |
| `green` | #00a03c |
| `cyan` | #00e5ff |
| `blue` | #0a84ff |
| `purple` | #af52de |
| `magenta` | #ff2dd2 |
| `pink` | #ff69b4 |
| `gray` | #8e8e93 |
| `grey` | #8e8e93 |

Anything else is an error. `opacity` in the style multiplies the alpha of every colour of the mark.

```rhai
img.rect([10, 10], [20, 15], #{ color: "#ff9500", fill: "#ff950040" });
```
