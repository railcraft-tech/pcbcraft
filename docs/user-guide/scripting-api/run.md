# The run

[Scripting API](README.md)

`pcbcraft script run FILE`, `pcbcraft script run -e SOURCE`, or `pcbcraft script run --name NAME` runs a script in the current directory; a name is one of the scripts under `scripts` in `pcbcraft.yaml`. Over MCP, `script_run` takes `file`, `source`, or `name`, and runs in `cwd`.

## ARGS

The `key=value` arguments of the run, as a map: `--arg net=VBUS` on the CLI, `arg: ["net=VBUS"]` over MCP. A value that parses as JSON keeps its type, so `--arg count=3` is a number and `--arg 'nets=["A","B"]'` is an array. Anything else is a string. A key that was not passed reads as `()`.

```rhai
let net = ARGS.net ?? "GND";
```

## cwd

`cwd()` returns the project directory the script runs in, as a string. Tools and file functions already resolve relative paths from it.

## emit

`emit(value)` adds a value to what the run returns. The script's last expression is emitted too, unless it is `()`.

- A string comes back as text.
- A map, an array, a number, or a boolean comes back as JSON.
- An `Artifact` or an `Image` comes back as a file. Over MCP, a PNG is an image content block the agent sees, and CSV or JSON is text. The CLI writes each file under its name in the current directory. With `output_dir` (`--output-dir`), the CLI writes them there instead, and MCP writes them there and still returns them. Two files with the same name become `name.png` and `name-2.png`.
- An array holding files emits each item: `emit([front, back])`.

```rhai
emit(#{ checked: 12 });
export_bom()            // the last expression: the BOM as a file
```

## print

`print(value)` writes a line. On the CLI it goes to stdout as the script runs. Over MCP it is the first text block of the result.

## debug

`debug(value)` writes the value as Rhai shows it, prefixed with the line number.

Notes from tools, such as `Wrote board-bom.csv` or the CPL report, go to stderr on the CLI and after the output over MCP, each prefixed with the tool name.
