# Data

[Scripting API](README.md)

JSON is Rhai's own: `parse_json(text)` and `map.to_json()`. See [language.md](language.md#json).

## parse_csv

`parse_csv(text)` or `parse_csv(artifact)` returns the rows of a CSV as an array of maps. The keys are the header row, and every value is a string. Use [`parse_value`](electrical.md) or `parse_float` for numbers.

## to_csv

`to_csv(rows)` writes an array of maps as CSV text. The columns are every key of the rows, sorted by name. `to_csv(rows, columns)` takes the column order from an array of names. A missing key is an empty cell.

```rhai
let rows = parse_csv(export_bom());
let missing = rows.filter(|row| row["LCSC Part #"] == "");
emit(artifact("missing.csv", to_csv(missing, ["Designator", "Comment", "Footprint"])));
```
