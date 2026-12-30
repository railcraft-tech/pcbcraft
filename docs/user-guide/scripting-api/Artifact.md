# Artifact

[Scripting API](README.md)

A file a command made, held in memory. `export_bom`, `export_pos`, and `export_cpl` return CSV artifacts. `export_gerbers` returns a zip, `export_drawing` and `export_report` a PDF, and `export_evidence` JSON. A PNG comes back as an [`Image`](Image.md), which draws on top of it. An export of a BOM or a CPL that does not match the other list still returns its file, and the reason goes to the log. Nothing is written unless the call passes `output`, which writes the file exactly where the CLI would and still returns the artifact, or the script calls `.save(path)`.

An artifact can be passed to any tool argument that takes a path. It is written to a temporary file under its own name, so its extension is kept, and the tool gets that path:

```rhai
let cpl = export_cpl(#{ input: export_pos(), bom: export_bom() });
cpl.save("fab/board-cpl.csv");
```

## artifact

`artifact(name, text)` or `artifact(name, blob)` makes one from script data. Only the last part of `name` is kept, so `"../x.csv"` is `x.csv`. The media type comes from the extension: `.csv`, `.json`, `.png`, `.pdf`, and `.zip` are those types, and anything else is text.

```rhai
let rows = parse_csv(export_bom()).filter(|row| row.Footprint.contains("0402"));
emit(artifact("bom-0402.csv", to_csv(rows, ["Designator", "Comment", "Footprint", "LCSC Part #"])));
```

## Members

### .name

The file name, for example `board-bom.csv`. It is the command's default name even when `output` was given.

### .media_type

`csv`, `json`, `text`, `png`, `pdf`, or `zip`.

### .size

The size in bytes.

### .text()

The contents as a string. A binary artifact (PNG, PDF, zip) is an error.

### .bytes()

The contents as a `Blob`. A `Blob` holds at most 1 MiB, so this fails for larger files such as a Gerber zip.

### .save(path)

Writes the file relative to the project directory, creating missing directories, and returns the absolute path. The run notes `Wrote <path>`.

### .rename(name)

A copy with another name, for example before emitting two renders of the same board. A known extension (`.csv`, `.json`, `.png`, `.pdf`, `.zip`, `.txt`) also sets the media type.
