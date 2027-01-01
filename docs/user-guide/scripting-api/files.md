# Files

[Scripting API](README.md)

A path is relative to the project directory and must stay inside it: an absolute path or `..` is an error. The same holds for `.save(path)` of an [`Artifact`](Artifact.md#savepath) or an [`Image`](Image.md#savepath), `read_image`, and `import`. Tool arguments are not limited this way; they take the paths their MCP tool takes.

With `--output-dir` (`output_dir`), what a script writes goes into that directory: `write_text` and `.save(path)` count from there. `read_text`, `read_blob`, and `read_image` look there first, then in the project directory. So a script leaves nothing beside the board, and the next one with the same `--output-dir` finds what it wrote. Files that a script only [emits](run.md#emit) never go beside the board.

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
