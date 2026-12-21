# Files

[Scripting API](README.md)

A path is relative to the project directory and must stay inside it: an absolute path or `..` is an error. The same holds for `.save(path)` of an [`Artifact`](Artifact.md#save) or an [`Image`](Image.md#savepath), `read_image`, and `import`. Tool arguments are not limited this way; they take the paths their MCP tool takes.

## read_text

`read_text(path)` returns a UTF-8 file as a string.

## read_blob

`read_blob(path)` returns a file as a `Blob`.

## write_text

`write_text(path, text)` writes a string, creating missing directories, and returns the absolute path. The run notes `Wrote <path>`.

```rhai
let rules = parse_json(read_text("rules.json"));
write_text("out/report.txt", `checked ${rules.len()} rules`);
```
