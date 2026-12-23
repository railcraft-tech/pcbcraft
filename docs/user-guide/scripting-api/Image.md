# Image

[Scripting API](README.md)

A PNG with marks drawn on it. `export_2d` and `geometry_dump` with `format: "png"` return an Image instead of a plain [`Artifact`](Artifact.md). Their images carry a frame that maps board millimetres to pixels, so every position a drawing method takes is a [`Point`](Point.md) in board millimetres, the same coordinates `geometry_dump` prints. An image from [`read_image`](#read_image) has no frame, and its positions are pixels.

A picture of a schematic, from [`Schematic.picture`](Schematic.md#pictureargs) or [`SchematicDraft.picture`](SchematicDraft.md#pictureargs), counts in steps of 1.27 mm instead, the same places that its other methods use. Where this page says millimetres, read steps for it.

Drawing methods change the image in place and return nothing. The marks are painted when the image is emitted, saved, turned into an artifact, or passed to a tool, so they cost nothing until then. Each drawing method takes an optional [`Style`](Style.md) map last. Widths and text sizes default to pixels, so marks look the same at every zoom.

```rhai
let img = export_2d(#{ width: 1600 });
let copper = geometry_dump(#{ layer: ["F.Cu"] });
let pads = copper.layers["F.Cu"].filter(|s| s.source == "pad" && s.net == "SIG");
for (pad, i) in pads {
    img.outline(pad.occupied, #{ color: "yellow", width: "3px" });
    img.marker(centre(pad.occupied), `${i + 1}`);
    if i > 0 {
        img.arrow(centre(pads[i - 1].occupied), centre(pad.occupied), #{ color: "cyan", width: "4px" });
    }
}
img.label(img.to_mm([16, 16]), "Route SIG: follow 1 → 3", #{ text_size: "20px", color: "white" });
img
```

An emitted image larger than 2048 px on its longer side is shrunk to 2048 px before its marks are painted; `.save()` keeps the full size. `geometry_dump` draws up to 4096 px. With `output: "inline"` it draws at most 2048 px, which is several times faster and loses nothing in a picture you only emit. Over MCP, images that add up to more than 8 MiB are refused; shrink them with `.scale()`.

## read_image

`read_image(path)` reads a PNG relative to the project directory. It has no frame, so positions are pixels.

## Members

### .line(from, to, style?)

A straight line between two points. See [`Mark`](Mark.md) for every kind.

### .polyline(points, style?)

An open line through an array of points.

### .arrow(from, to, style?)

A line with a filled head at `to`, sized from the line width.

### .circle(centre, radius, style?)

A circle. `radius` is a [`Length`](Length.md): a number is millimetres, `"6px"` is pixels.

### .rect(min, max, style?)

A rectangle between two corners.

### .polygon(points, style?)

A closed shape through an array of points.

### .outline(outline, style?)

An [`Outline`](Outline.md) from `geometry_dump` or `geometry_find_symbol`, drawn exactly, arcs included. Pass a `fill` to shade it.

### .label(at, text, style?)

Text on a filled tag whose top-left corner is `at`. The tag is filled with `fill`, or `color`, and the text is black or white, whichever reads better. A tag that would cross the edge of the picture moves inside it.

### .marker(at, text, style?)

A filled circle centred on `at` with short text inside, such as a step number. A number is written as it is.

### .draw(mark)

The general form: one [`Mark`](Mark.md) map, such as `#{ kind: "arrow", from: a, to: b, color: "cyan" }`. Every method above builds the same map.

### .width

The width in pixels.

### .height

The height in pixels.

### .frame

The board frame as `#{ origin, px_per_mm, width, height, mirror_x }`, or `()` for an image without one. `origin` is the board point at the top-left corner, or the top-right corner when `mirror_x` is true. A view of the back is mirrored. A picture of a schematic has `px_per_step` instead of `px_per_mm`.

### .to_px(point)

The pixel `[x, y]` of a board point.

### .to_mm(pixel)

The board point at a pixel `[x, y]`, or the place on the sheet, in steps. `img.to_mm([16, 16])` is a spot near the top-left corner, for a legend.

### .overlay(other, opacity?)

Lays another Image, with its marks, over this one at `opacity` (from 0 to 1, default 0.5). The two are aligned by their frames, so the same board point lands on the same pixel even when the scales differ or one is a mirrored back view. This image's own marks stay on top. Images without a frame are aligned at their top-left corners.

```rhai
// needs: kicad-cli
let render = export_2d(#{ width: 1200 });
render.overlay(geometry_dump(#{ format: "png", layer: ["F.Cu"] }), 0.4);
render
```

### .scale(max_side)

Shrinks the picture so its longer side is at most `max_side` pixels (at least 16). The frame follows, and the marks are painted later at the new size, so `"3px"` lines and `"16px"` text stay that size whatever the order of the calls. An image from `read_image` keeps its original pixels as its coordinates, and gets a frame that says so.

### .save(path)

Paints the marks and writes the PNG relative to the project directory. Returns the absolute path.

### .artifact()

The painted PNG as an [`Artifact`](Artifact.md).
