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

`pcbcraft skills install cursor` writes the skills stored in the binary into `.cursor/skills/pcbcraft` in the current directory. There are five: `pcbcraft`, `pcbcraft-scripting`, `pcb-automated-tests`, `lcsc`, and `emc`, each in its own folder inside that `pcbcraft` directory. `pcbcraft skills install claude` writes the same folders directly into `.claude/skills`, because Claude Code looks for skills only one level deep. `--global` writes them for every project: `~/.cursor/skills/pcbcraft` or `~/.claude/skills`. Both editors read skills from the home directory.

An existing copy of a bundled file is replaced, and copies in the layout of an older version are removed. Other skill directories are left in place. For Claude, `.claude/skills/pcbcraft/.installed-skills` lists the folders that pcbcraft wrote. If a skill of the same name is there that pcbcraft did not write, for example your own `emc`, the command writes nothing and names it. `--force` replaces its files.

The MCP tool is `skills_install`, with `target` set to `cursor` or `claude`. `global` and `force` are the flags.

### Design knowledge

The `pcbcraft` skill also teaches the agent how to design a board. `knowledge/` holds one file for each subject: design flow, stackup and impedance, routing, noise, components, converters, power input, charging, heat, USB, other interfaces, antennas, Wi-Fi and roaming, EMC, testing, EU rules, DCC, and manufacturing. A table in the skill tells the agent which one to read, so it reads one to three for a task. Ask for it by subject: "route the USB pair", "review the converter layout", "what do we need for CE?".

The skill also brings four [scripts](scripting.md) for what no test measures. The agent runs them with `script_run`, and you can run them yourself from the installed folder, for example `pcbcraft script run .claude/skills/pcbcraft/scripts/plane-gaps.rhai`:

- `plane-gaps`: tracks that cross a gap in the plane beside them, and how many millimetres the return current has to go around. `--arg net=NAME` for one net, `--arg picture=true` for a picture of the worst place.
- `cap-loops`: the way from the pins of a chip to each capacitor and back, with the vias at the capacitor and in the exposed pad. `--arg chip=U3`.
- `rf-line`: ground beside a 50 Ω line, spacing of the ground vias on each side, and width. `--arg net=RF`.
- `decoder-pins`: a PluX22, 21MTC, Next18, or E24 connector against its pin table, and whether its numbering is mirrored. `--arg ref=J1 --arg type=21mtc`.

They read the saved board with its zones as they were last filled, and change nothing.

The files give starting values, not guarantees. The datasheet of a part and the limits of the fabricator come first. Law and standards carry the date of the last check; check them again before you sign a declaration.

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
