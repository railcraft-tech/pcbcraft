# ToolError

[Scripting API](README.md)

A tool that ends with a non-zero exit code throws this map instead of returning. Uncaught, it ends the run with exit code 1 and its message. `try` / `catch` catches it. A failing method of a [`Board`](Board.md), a [`Schematic`](Schematic.md), or a draft throws the same map, with code 1.

| Key | Meaning |
|---|---|
| `tool` | the tool name, for example `tests_run`, or the method, for example `Board.check` |
| `code` | the exit code: 1 is a failure, 2 is a schema or setup error |
| `message` | what the tool wrote to stderr, or its report when stderr is empty, starting with the tool name |
| `output` | the report the tool printed, such as the text of a failed test run, or `""` |

```rhai
try {
    geometry_find_symbol(#{ reference: "U99" });
} catch (err) {
    if err.code == 1 { print(err.message) } else { throw err }
}
```

Failed tests are not an error: [`tests_run`](tools.md#tests_run) returns its findings with `ok` set to `false`. Only `format: "human"` makes a failed run throw.
