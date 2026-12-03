# MCP

`pcbcraft mcp` speaks the Model Context Protocol on standard input and output. Each CLI command is a tool with the same arguments. The tool name is the command path with spaces replaced by underscores, for example `export_bom` and `tests_run`. `pcbcraft mcp` itself is not a tool.

Each tool requires `cwd`, an absolute project directory. Relative paths and `pcbcraft.yaml` are resolved from that directory, and the server does not change its own directory between calls. JSON keys use underscores where the flag uses a hyphen (`around_space`, `include_out_of_stock`). An omitted field means the same thing as an omitted flag.

`format` takes the same words in every tool that has it: `human` for a printed report, `json`, `yaml`, or `png`. Each tool accepts only some of them, and its schema lists which. `text` is an older name for `human` and is still accepted. A value outside the list is refused before the command runs, the same as an unknown flag value.

`board_setup` is `pcbcraft board setup PROFILE`. `profile` is `jlcpcb`, `pcbway`, `custom`, or `show`. Any other value is refused. Pass `file` when the profile is `custom`.

`board_net_classes_list`, `board_net_classes_add`, and `board_net_classes_remove` are `pcbcraft board net-classes list|add|remove`. Lengths are strings in millimetres, for example `"0.2"` or `"0.2mm"`. `pattern` is a list of net name patterns that `add` assigns to the class. `add` needs `replace: true` to change an existing class. `remove` needs `force: true` when net patterns or assignments still name the class.

`parts_search` is `pcbcraft parts search`. The CLI reads a JSON attribute object from stdin or from the `params` file. The tool takes that object as `attributes`. `param` is the list of `key=value` entries, the same as repeating `-p`.

`parts_download_model` is `pcbcraft parts download-model`. `lcsc` is the list of LCSC numbers. `library` and `project` are optional paths relative to `cwd`.

`parts_download_datasheet` is `pcbcraft parts download-datasheet`. `supplier` is `lcsc`, `part` is the LCSC number, and `output_dir` is the directory for `datasheet.md`. Relative paths are resolved from `cwd`.

`tests_single_run` is `pcbcraft tests single-run TYPE`. The CLI reads the test spec JSON from stdin. The tool takes that object as `spec`. A path in `spec.project` is relative to `cwd`. The command does not write a test file.

`tests_run` is `pcbcraft tests run`. `group` is `--group`. It runs the file names listed under `tests.groups` in `pcbcraft.yaml`, resolved from `cwd`. Omit `group` to run every file. Do not pass `group` and `name` together. `junit_xml` is `--junit-xml`, a path for a JUnit XML report. A relative path is from `cwd`. The console output stays. `supplier` is the availability check. `quick` is the other local checks, not ERC, DRC, or availability.

`geometry_get_distance_between` is `pcbcraft geometry get-distance-between`. `symbol1` and `symbol2` are footprint references. `neighbours_dist` is `--neighbours-dist`, a length such as `2mm`, and defaults to 2 mm. `format` is `human` or `json` and defaults to `human` for both the flag and the tool, so pass `format: "json"` to get the numbers rather than the printed report.

`skills_install` is `pcbcraft skills install`. `target` is `cursor` or `claude`. `cursor` writes the skills bundled in the binary into `.cursor/skills/pcbcraft` under `cwd`. `claude` writes them into `.claude/skills/pcbcraft`. `global` is `--global`. It writes `~/.cursor/skills/pcbcraft` or `~/.claude/skills/pcbcraft` instead. Omit `global` to write into the project.

## Cursor

In the project, `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "pcbcraft": {
      "command": "pcbcraft",
      "args": ["mcp"]
    }
  }
}
```

The same entry in `~/.cursor/mcp.json` enables the server for every project.

## Claude Code

In the project, `.mcp.json`:

```json
{
  "mcpServers": {
    "pcbcraft": {
      "command": "pcbcraft",
      "args": ["mcp"]
    }
  }
}
```

From a terminal:

```text
claude mcp add --transport stdio pcbcraft -- pcbcraft mcp
```
