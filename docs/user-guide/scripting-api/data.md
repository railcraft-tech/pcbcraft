# Data

[Scripting API](README.md)

`parse_json(text)` reads JSON. It is Rhai's own, see [language.md](language.md#json).

## to_json

`to_json(value)`, or `value.to_json()`, writes an array or a map as JSON text. What is inside can be of any depth: a [`Shape`](Shape.md) becomes its map, a [`Draft`](Draft.md) the list of its changes, and `()` becomes `null`.

```rhai
let pads = board().shapes(#{ source: "pad", net: "SIG" });
write_text("pads.json", pads.to_json());
print(#{ net: "SIG", places: pads.map(|pad| pad.at) }.to_json());
```

## parse_csv

`parse_csv(text)` or `parse_csv(artifact)` returns the rows of a CSV as an array of maps. The keys are the header row, and every value is a string. Use [`parse_value`](electrical.md) or `parse_float` for numbers.

## to_csv

`to_csv(rows)` writes an array of maps as CSV text. The columns are every key of the rows, sorted by name. `to_csv(rows, columns)` takes the column order from an array of names. A missing key is an empty cell.

```rhai
let rows = parse_csv(export_bom());
let missing = rows.filter(|row| row["LCSC Part #"] == "");
emit(artifact("missing.csv", to_csv(missing, ["Designator", "Comment", "Footprint"])));
```
