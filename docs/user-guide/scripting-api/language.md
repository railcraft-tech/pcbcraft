# rhai — the language

[Scripting API](README.md)

Scripts are [Rhai](https://rhai.rs/book/). The engine starts empty (`Engine::new_raw`) and gets these packages of Rhai's library, documented in the Rhai Book:

| Package | Gives |
|---|---|
| `CorePackage` | the language core, arithmetic, basic strings, iterators and ranges, function pointers and closures, `parse_json`, `type_of` |
| `LogicPackage` | comparison and logic operators for every number type |
| `BasicMathPackage` | `sqrt`, `sin`, `abs`, `round`, `parse_int`, `parse_float`, and the rest of the math functions |
| `BasicArrayPackage` | array methods: `map`, `filter`, `reduce`, `sort`, `len`, `push`, and the rest |
| `BasicBlobPackage` | `Blob`, a byte array |
| `BasicMapPackage` | map methods: `keys`, `values`, `contains`, and the rest |
| `MoreStringPackage` | string methods: `split`, `trim`, `contains`, `replace`, `sub_string`, and the rest |

`BasicTimePackage` is off, so a script cannot read the time of day. [`elapsed()`](run.md#elapsed) and [`time_left()`](run.md#time_left) say how long the run has taken and what is left of its limit. `BitFieldPackage` is off too.

## Functions that use the object they run on

A function given to `map` or `filter` cannot use the variable that the call starts from. `b.parts.map(|p| b.part(p.ref))` is an error, because `b` is in use until the whole line is done. Take the list first:

```rhai
let b = board();
let parts = b.parts;
let places = parts.map(|p| b.part(p.ref).at);
```

A `for` loop has no such limit: `for p in b.parts { print(b.part(p.ref).at); }`.

A function that you write with `fn` gets copies of its arguments. To change a value, such as a draft or a map, call the function on it and say `this`: [an example](Draft.md#copies).

## Functions made in a loop

A function sees the variables around it, and all functions made in a loop share the loop variable. When they are called after the loop, each sees its last value. Copy it first:

```rhai
let ways = #{};
for y in [18, 19, 20] {
    let own = y;
    ways[`y=${y}`] = || own;
}
let first = ways["y=18"].call();      // 18; with y itself it would be 20
```

A function that is called at once, as in `d.attempt(...)`, does not have this problem.

## Reserved words

A key that is a reserved word cannot follow a dot, and has to be quoted in a map. In the answers of the tools this is `package`:

```rhai
let hit = #{ part: "C25804", "package": "0603" };
let size = hit["package"];            // hit.package is an error
```

None of them can be the name of a variable or a function either. The same goes for a key of `ARGS`: read `--arg go=true` with `ARGS["go"]`. These are all of them:

`as`, `async`, `await`, `break`, `call`, `case`, `catch`, `const`, `continue`, `curry`, `debug`, `default`, `do`, `else`, `eval`, `export`, `false`, `fn`, `for`, `go`, `goto`, `if`, `import`, `in`, `is`, `is_def_fn`, `is_def_var`, `is_shared`, `let`, `loop`, `match`, `module`, `new`, `nil`, `null`, `package`, `print`, `private`, `protected`, `public`, `return`, `shared`, `spawn`, `static`, `super`, `switch`, `sync`, `this`, `thread`, `throw`, `true`, `try`, `until`, `use`, `var`, `void`, `while`, `with`, `yield`.

## JSON

`parse_json(text)` turns JSON into a map or an array. [`to_json`](data.md#to_json) turns an array or a map back into JSON.

## What is turned off

- `eval` is disabled.
- A script has no filesystem, process, or network access except through the tools and [`files.md`](files.md), whose paths stay inside the project directory.
- `import "lib"` reads `lib.rhai` next to the script file, or from the project directory for inline source. An absolute path or `..` is refused.

## Limits

| Limit | Value |
|---|---|
| Time | 300 s, or `timeout` (`--timeout` on the CLI) |
| Call depth | 64 |
| Expression depth | 64 |
| String size | 64 MiB |
| Array, map, and `Blob` size | 1,048,576 items, so a `Blob` holds at most 1 MiB. Keep larger files as an [`Artifact`](Artifact.md) |
| Files and output made by the run | 512 MiB: artifacts, tool results, emitted values, and collected `print` output |

The time limit is checked on every script operation, and `timeout` is from 1 second to one day. There is no limit on the number of operations. A tool call that is already running, such as `kicad-cli`, finishes first. The script runs on a thread of its own with a large stack, so deep recursion within the limits cannot crash the MCP server.

## Errors

A compile error ends the run with exit code 2. A runtime error, an uncaught `throw`, a failed tool, or the time limit ends it with exit code 1. The message gives the line, the column, and the source line. `try { ... } catch (err) { ... }` catches runtime errors, including a [`ToolError`](ToolError.md).

```rhai
let n = parse_int("12");
let total = [1, 2, 3].reduce(|sum, x| sum + x, 0);
let data = parse_json(`{"a": [1, 2]}`);
print(data.to_json());
```
