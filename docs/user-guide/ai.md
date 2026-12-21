# AI

`pcbcraft mcp` serves every command as a tool. The tool name is the command with underscores (`geometry_is_occupied`). Each call needs `cwd`, the absolute project directory. In Cursor, `.cursor/mcp.json` (or `~/.cursor/mcp.json`). In Claude Code, `.mcp.json`.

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

## Skills

`pcbcraft skills install cursor` writes the skills stored in the binary into `.cursor/skills/pcbcraft` in the current directory. `pcbcraft skills install claude` writes the same files into `.claude/skills/pcbcraft`. Each skill keeps its own folder inside that `pcbcraft` directory: `pcbcraft`, `pcb-automated-tests`, `lcsc`, and `emc`. `--global` writes them for every project: `~/.cursor/skills/pcbcraft` or `~/.claude/skills/pcbcraft`. Both editors read skills from the home directory. An existing copy of a bundled file is replaced. A skill that an older install left directly in `skills/` is removed. Other skill directories are left in place. The MCP tool is `skills_install`, with `target` set to `cursor` or `claude`. `global` is the `--global` flag.

## Examples

### Finding free spot for a track or part placement

Ask for a free spot for a part or a track. The model calls `board_summary` for the parts and their positions, `geometry_find_symbol` on a neighbour, then `geometry_is_occupied` on candidate points. `occupied: false` means the point is clear; otherwise `blockedBy` names what is there. `free` is the millimetres to the next blocker in each direction. Pass `layer: ["F.Cu"]` for a track. Omit `layer` when the question is whether a part body fits.

### How far apart two parts are

Ask how much room there is between two parts. `geometry_get_distance_between` takes `symbol1` and `symbol2` and reports the edge-to-edge gap, the centre-to-centre distance, and every object within `neighbours_dist` of either part, grouped by board side. Pass `format: "json"` for the numbers alone. One call answers "can another resistor go between R24 and C7" without a search over candidate points. See [Geometry](geometry.md).


### Part substitute

Ask for a substitute. The model calls `parts_alternatives` with a spec. See [Parts](parts.md). After `components_sync`, `components_show` prints one catalog card already on the board, including its parameters.

Ask for a part in the JLCPCB catalog. The model calls `parts_search` with `supplier` set to `jlcpcb`, a `query`, and `attributes` such as `{"package":"0805","Resistance":"10kΩ"}`. Values use the catalog spelling.

### BOM

Ask what the board orders. `export_bom` is the JLCPCB bill. `components_show C12345` is printing information stored locally about the component without having to all the time ping the external API.

### Find a Symbol on the board

Ask where a part sits. `geometry_find_symbol` returns its anchor, rotation, side, courtyard, and a table of its pads with their nets and centres. `outlines: true` adds every shape. `board_summary` lists every part at once.

### Fix incorrect placements when placing an order to JLCPCB

Ask it to fix placement before the JLCPCB assembly order goes into the cart. Give it screenshots of the 2D preview. It writes `corrections.yaml`: the visible offset goes into `x` and `y` in millimetres (position-file axes, X right, Y up), and a wrong angle goes into `rotation` as whole degrees. Then `export_cpl` with `local` set to that file. See [Exporting](exporting.md).

Corrected CPL files upload again to the JLCPCB, take a look and verify if they are correct.
