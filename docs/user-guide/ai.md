# AI

`pcbcraft mcp` serves every command as a tool. The tool name is the command with underscores (`geometry_is_occupied`). Each call needs `cwd`, the absolute project directory. In Cursor, `.cursor/mcp.json` (or `~/.cursor/mcp.json`). In Claude Code, `.mcp.json`:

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

In Codex, `~/.codex/config.toml` (or `.codex/config.toml` of a trusted project):

```toml
[mcp_servers.pcbcraft]
command = "pcbcraft"
args = ["mcp"]
tool_timeout_sec = 600
```

Codex waits 60 seconds for a tool by default and passes only a few environment variables to the server. See [Codex in MCP](../MCP.md#codex).

Some tools need another program: `spice_run` ngspice, `ghdl_run` GHDL, `elmer_run` Elmer, and `openems_run` openEMS. The server lists them when the program is there. To turn one off, also for scripts, add its switch to `args`: `["mcp", "--no-openems"]`. The others are `--no-ngspice`, `--no-ghdl`, and `--no-elmer`. See [MCP](../MCP.md).

## Skills

`pcbcraft skills install cursor` writes the skills stored in the binary into `.cursor/skills/pcbcraft` in the current directory. There are thirteen: `pcbcraft`, `pcbcraft-scripting`, `pcbcraft-spice`, `pcbcraft-fields`, `pcbcraft-ghdl`, `pcbcraft-kicad`, `pcbcraft-schematic`, `pcb-automated-tests`, `lcsc`, `emc`, `pcbcraft-certification`, `pcbcraft-evidence`, and `review-pcb-ce`, each in its own folder inside that `pcbcraft` directory. `pcbcraft skills install claude` writes the same folders directly into `.claude/skills`, because Claude Code looks for skills only one level deep. `pcbcraft skills install codex` writes them the same way into `.agents/skills`, where Codex looks for them. `--global` writes them for every project: `~/.cursor/skills/pcbcraft`, `~/.claude/skills`, or `~/.agents/skills`.

An existing copy of a bundled file is replaced, and copies in the layout of an older version are removed. Other skill directories are left in place. For Claude and Codex, `pcbcraft/.installed-skills` in that directory lists the folders that pcbcraft wrote. If a skill of the same name is there that pcbcraft did not write, for example your own `emc`, the command writes nothing and names it. `--force` replaces its files.

The MCP tool is `skills_install`, with `target` set to `cursor`, `claude`, or `codex`. `global` and `force` are the flags.

### EMC, radio, and CE

Four skills share this subject, and each has one part of it:

| Skill | It answers |
|---|---|
| `pcbcraft-certification` | How do I prepare this board for the laboratory? What to ask about the product, what to write into `pcbcraft.yaml`, which tests to add, what their results mean, what to repair first, and what only a measurement or a paper can show |
| `emc` | What does this finding of `EMCValidator` mean, and how is it repaired? |
| `pcbcraft`, its page on EU rules | Which laws and standards are there? |
| `pcbcraft-evidence` | What exactly was checked for this revision, and with what result? Also without any CE, before an order or for a customer |

**For a complete review with a report, type `/review-pcb-ce`** in the folder of the project. The agent looks at the project, asks once for what no file says, adds the settings and the tests, runs them, and writes `reviews/ce-<date>/review.pdf`: findings with their repair, numbers, charts, what is open, and the record of the tests behind it. It does not change the schematic or the board. Say behind the command what matters most, such as `/review-pcb-ce only the USB input`. An agent never starts this by itself: without the command it answers in the conversation and makes no PDF.

### Design knowledge

The `pcbcraft` skill also teaches the agent how to design a board. `knowledge/` holds one file for each subject: design flow, stackup and impedance, routing, noise, components, converters, power input, charging, heat, USB, other interfaces, antennas, Wi-Fi and roaming, EMC, testing, EU rules, DCC, and manufacturing. A table in the skill tells the agent which one to read, so it reads one to three for a task. Ask for it by subject: "route the USB pair", "review the converter layout", "what do we need for CE?".

The skill also brings five [scripts](scripting.md) for what no test measures. The agent runs them with `script_run`, and you can run them yourself from the installed folder, for example `pcbcraft script run .claude/skills/pcbcraft/scripts/plane-gaps.rhai`:

- `plane-gaps`: tracks that cross a gap in the plane beside them, and how many millimetres the return current has to go around. A gap is only a warning when the plane on the other side of the track is whole there, and the text names that plane. `--arg net=NAME` for one net, `--arg picture=true` for a picture of the worst place.
- `cap-loops`: the way from the pins of a chip to each capacitor and back, with the vias at the capacitor and in the exposed pad. `--arg chip=U3`.
- `compare-boards`: two boards, or the board and a draft, side by side: vias and track length of each net, how many pads have a place for a via, and how far each supply pin is from its nearest capacitor. `--arg 'boards=["old/board.kicad_pcb","board.kicad_pcb"]'`.
- `rf-line`: ground beside a 50 Ω line, spacing of the ground vias on each side, and width. `--arg net=RF`.
- `decoder-pins`: a PluX22, 21MTC, Next18, or E24 connector against its pin table, and whether its numbering is mirrored. `--arg ref=J1 --arg type=21mtc`.

They read saved boards with their zones as they were last filled, and change nothing.

The files give starting values, not guarantees. The datasheet of a part and the limits of the fabricator come first. Law and standards carry the date of the last check; check them again before you sign a declaration.

## Examples

### Finding free spot for a track or part placement

Ask for a free spot for a part or a track. The model calls `board_summary` for the parts and their positions, `geometry_find_symbol` on a neighbour, then `geometry_is_occupied` on candidate points. `occupied: false` means the point is clear; otherwise `blockedBy` names what is there. `free` is the millimetres to the next blocker in each direction. Pass `layer: ["F.Cu"]` for a track. Omit `layer` when the question is whether a part body fits.

### How far apart two parts are

Ask how much room there is between two parts. `geometry_get_distance_between` takes `symbol1` and `symbol2` and reports the edge-to-edge gap, the centre-to-centre distance, and every object within `neighbours_dist` of either part, grouped by board side. Pass `format: "json"` for the numbers alone. One call answers "can another resistor go between R24 and C7" without a search over candidate points. See [Geometry](geometry.md).


### Routing a net

Ask for a route: "connect SIG from R1 to R3, keep away from the crystal". The model works out a draft in a script, where each try takes milliseconds, and shows it as a picture. Only then does it go into KiCad: `kicad_apply` draws the whole change as one undo step in the board you have open, runs KiCad's DRC, and saves. A board that is open in KiCad needs the API on and may not have unsaved edits. One that is not open is changed in its file. Say "only show me a proposal" to stop before that. See [KiCad](kicad.md).

### Routing a net again

Ask for a better way: "SIG takes a long way round U3, route it again", or "move the track of SDA aside, so that VBUS fits next to it". The model takes the old tracks away in the draft and tries new ones there. In KiCad the old tracks disappear and the new ones appear in one undo step. Locked tracks, tracks in a group, and length tuning patterns stay.

### Moving a part

Ask for a move: "put C6 closer to pin 8 of U2, and connect it again", or "put the decoupling capacitors on the back". The model tries places in a draft, which checks the pads, the courtyard, and the board edge at once and names the tracks that come loose. The part and its new tracks then go into KiCad together, in the same way as a route. Locked parts stay where they are.

### Drawing a schematic

Ask for a circuit: "add a USB-C input with ESD protection on a sheet of its own", or "put a status LED on a free pin of the microcontroller". The model lists the functions, makes a group and usually a sub-sheet for each, and says which pins are connected. pcbcraft draws it, so that no text lies on another one and no lines cross, and the model shows you a picture of every sheet that changes. `kicad_schematic_apply` then lets KiCad check a copy and saves the sheets.

Close the schematic editor of KiCad 10 for the last step, and open it again afterwards. That of KiCad 11 can stay open. Then ask the model to update the board from the schematic. It can do that while the board is not open in KiCad, and otherwise *Tools > Update PCB from Schematic* does it. Say "take that back" when you do not like it: the last saved change can be undone. See [KiCad](kicad.md#saving-a-schematic).

Ask about a schematic as well: "what is connected to EN of U4?", or "which parts of the supply sheet are not fitted?".

### Simulating

Ask what happens before you build it. The model picks the program, and says what the calculation leaves out:

- "How high does the voltage go when I plug in 24 V?" simulates a few parts of the schematic with ngspice.
- "Is the USB pair 90 Ω as it is routed?", "How much voltage is lost between J1 and U2 at 3 A?", or "Would four more vias under U5 help?" calculate the copper of the board with Elmer.
- "What does the gap in the ground plane do to CLK?" calculates the waves on the board with openEMS. This takes from half a minute to some minutes.
- "Does the card answer at the right address?" tests the connections of the chips with GHDL. The model writes from the datasheets what each chip does.

Compare variants rather than trust one number: "is it better with the vias?" has a safer answer than "how many degrees?". See [Fields on the board](fields.md), [Logic](ghdl.md), and [Netlists for ngspice](spice.md).

### Part substitute

Ask for a substitute. The model calls `parts_alternatives` with a spec. See [Parts](parts.md). After `components_sync`, `components_show` prints one catalog card already on the board, including its parameters.

Ask for a part in the JLCPCB catalog. The model calls `parts_search` with `supplier` set to `jlcpcb`, a `query`, and `attributes` such as `{"package":"0805","Resistance":"10kΩ"}`. Values use the catalog spelling.

### BOM

Ask what the board orders. `export_bom` is the JLCPCB bill. `components_show C12345` is printing information stored locally about the component without having to all the time ping the external API.

### Find a Symbol on the board

Ask where a part sits. `geometry_find_symbol` returns its anchor, rotation, side, courtyard, and a table of its pads with their nets and centres. `outlines: true` adds every shape. `board_summary` lists every part at once.

### Fix incorrect placements when placing an order to JLCPCB

Ask it to fix placement before the JLCPCB assembly order goes into the cart. The test [`CplRotation`](tests/CplRotation.md) finds most wrong angles before that, and says the rules. For what is left, give it screenshots of the 2D preview. It writes `corrections.yaml`: the visible offset goes into `x` and `y` in millimetres (position-file axes, X right, Y up), and a wrong angle goes into `rotation` as whole degrees. `pcbcraft.yaml` names that file, and `export_cpl` reads it. See [Exporting](exporting.md#correctionsyaml).

Corrected CPL files upload again to the JLCPCB, take a look and verify if they are correct.
