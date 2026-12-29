# The run

[Scripting API](README.md)

`pcbcraft script run FILE`, `pcbcraft script run -e SOURCE`, or `pcbcraft script run --name NAME` runs a script in the current directory; a name is one of the scripts under `scripts` in `pcbcraft.yaml`. Over MCP, `script_run` takes `file`, `source`, or `name`, and runs in `cwd`.

## ARGS

The `key=value` arguments of the run, as a map: `--arg net=VBUS` on the CLI, `arg: ["net=VBUS"]` over MCP. A value that parses as JSON keeps its type, so `--arg count=3` is a number and `--arg 'nets=["A","B"]'` is an array. Anything else is a string. A key that was not passed reads as `()`.

```rhai
let net = ARGS.net ?? "GND";
```

A number is never equal to a text, and neither is a boolean: after `--arg save=1`, `ARGS.save == 1` is true and `ARGS.save == "1"` is false. A comparison with `==`, `!=`, or `contains` that fails only for this reason is noted, with its line. A `switch` is not, and a comparison in an imported file may not be. For a text that looks like a number pass `--arg 'save="1"'`, or read either way with `` `${ARGS.save}` == "1" ``.

## cwd

`cwd()` returns the project directory the script runs in, as a string. Tools and file functions already resolve relative paths from it.

## elapsed

`elapsed()` returns the seconds since the run began.

## time_left

`time_left()` returns the seconds until the [time limit](language.md#limits) ends the run. A long search can stop in time and keep what it has found:

```rhai
let best = ();
for y in range(18.0, 28.0, 0.1) {
    if time_left() < 10.0 { print(`stopped at y=${y}`); break; }
    // try this place
    best = y;
}
best
```

## emit

`emit(value)` adds a value to what the run returns. The script's last expression is emitted too, unless it is `()`.

- A string comes back as text, with its line breaks as they are. Inside a map or an array it is part of the JSON.
- A map, an array, a number, or a boolean comes back as JSON.
- An `Artifact` or an `Image` comes back as a file. Over MCP, a PNG is an image content block the agent sees, and CSV or JSON is text. The CLI writes each file under its name into `.pcbcraft/output`, a folder that Git does not see, and says where. With `output_dir` (`--output-dir`), the CLI writes them there instead, and MCP writes them there and still returns them. Two files with the same name become `name.png` and `name-2.png`.
- What a script writes with [`write_text`](files.md#write_text) or `.save(path)` goes into `output_dir` too. Without one it goes into the project directory, because the script named the file itself.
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
