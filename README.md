# pcbcraft

<p align="center">
  <img src="docs/pcbcraft.png" alt="pcbcraft" width="200">
</p>

Tooling to speedup human & AI work on PCB design & PCB ordering. Use it by yourself with the CLI, or handover to AI with a MCP.

With this tool AI can burn multiple times less tokens, as some part of PCB analysis and parts search is done by `pcbcraft`.
You can ask e.g. `do I have space to put a second resistor next to R24?`, instead of AI analyzing your PCB geometry again it calls `pcbcraft geometry find-symbol R24` and `pcbcraft geometry is-occupied` and analyzing its output which is limited to nearby area with already computed values.
For the distance between two parts it is a single call: `pcbcraft geometry get-distance-between R24 C7`.

Before the order you can ask if all components are accessible on the supplier side, to find a compatible replacement for given component.
Connecting with GitHub Actions you can monitor components availability more frequently, e.g. weekly or on code push.

**Core features:**
- PCB unit tests with `pcbcraft tests run`
- Alternative parts search, matching by min-max, and list of parameters
- JLCPCB catalog search by keyword and product attributes (`pcbcraft parts search`)
- LCSC datasheet download as markdown with local figures (`pcbcraft parts download-datasheet`). The first run creates `~/.pcbcraft/venv/download-datasheet` and installs `pymupdf==2.1`.
- Fetching BOM from external APIs (e.g. JLCPCB/LCSC) for quick parameters inspection
- NETs analysis
- Finding components on the board, describing, taking pictures of single components
- Panels: `pcbcraft panel make` puts several copies of a board, or different boards, into one piece, with rails, fiducials, and tabs or V-cuts. It finds places for the tabs away from parts and copper, turns boards so that their connectors are outside, KiCad's DRC compares the panel with the board, and the exports write the files for the whole panel
- PCB geometry support, a complete PCB map rendered by `pcbcraft`, with collisions detection - `pcbcraft geometry is-occupied --x X --y Y` with showing also nearby space
- Distance between two parts with their surroundings - `pcbcraft geometry get-distance-between R1 R2` reports the edge-to-edge gap, the centre-to-centre distance, and every object within a radius of either part, grouped by board side
- Exporting to JLCPCB with correcting positions and rotations in CPL file (KiCad by default exports positions that are wrongly interpreted by JLCPCB and needs to be corrected). Partially the positions are corrected automatically, the rest you can adjust with a YAML file
- Integrated MCP
- Changing a board: a script plans tracks, vias, and moved parts and checks them in milliseconds, and `pcbcraft kicad apply` moves the finished change into the KiCad that has the board open, or into the file when none has, and KiCad's DRC confirms it. The program that talks to an open KiCad, [`pcbcraft-kicad-bridge`](https://github.com/railcraft-tech/pcbcraft-kicad-bridge), is in the release archives, and is downloaded when it is missing
- Drawing schematics: a script says which parts there are and what is connected, `pcbcraft` draws readable sheets, and `pcbcraft kicad schematic-apply` saves them after KiCad has checked a copy
- Updating the board from the schematic without a KiCad window: `pcbcraft kicad update-pcb` adds new parts, exchanges footprints, and corrects values and nets, and KiCad compares the result with the schematic
- Simulating a piece of a schematic with ngspice, from a script with charts or as a test with limits: the peak when a supply is plugged in, the inrush current, the damping of an input filter. A netlist of your own runs too
- Calculating fields on the copper of the board, from a script: the impedance of a track or a pair, the voltage drop and the heat of a current, how warm a part gets (with Elmer), and what a gap in the ground plane does to a fast signal (with openEMS). Each answer says what it leaves out
- The stackups of JLCPCB and its impedance calculator: `pcbcraft stackup apply` writes a stackup into the board, and `pcbcraft impedance` says how wide a track or a pair has to be on it, asked at JLCPCB or calculated with Elmer on your computer
- Checking with GHDL whether chips work together: `pcbcraft` writes the connections of the schematic as VHDL, and a test finds swapped lines, a wrong bus direction, or an address decoder that answers at the wrong place
- JLCPCB DFM check made locally as part of a unit test to better prepare board for the order
- `pcbcraft board setup` raises KiCad design rules to JLCPCB, PCBWay, or a custom JSON profile before fabrication
- `pcbcraft board rules --net NAME` prints the rules that hold for one net, and the class each comes from
- `pcbcraft board net-classes` adds, lists, and removes KiCad net classes
- CLI can be embedded as a GitHub Actions step for constantly checking your board for breaking changes, missing components on the supplier side
- A4 2D 1:1 printing for physical THT components placement check (`pcbcraft export drawing`)
- A review in Markdown and the record of the tests as one PDF for a customer or a laboratory (`pcbcraft export report`)

## Commands

Here is an example list of commands accessible from the CLI.

```text
pcbcraft export bom <project.kicad_pro>
pcbcraft export pos <project.kicad_pro>
pcbcraft export cpl <project.kicad_pro>
pcbcraft export gerbers <project.kicad_pro> -o board.zip
pcbcraft export drawing <project.kicad_pro>
pcbcraft export report review.md board-evidence.md
pcbcraft panel make <project.kicad_pro> --rows 2 --columns 3
pcbcraft export 2d <project.kicad_pro> --symbol J1 --around-space 2mm
pcbcraft geometry find-symbol J1
pcbcraft geometry get-distance-between R1 R2 --neighbours-dist 2mm
pcbcraft geometry is-occupied
pcbcraft geometry dump
pcbcraft tests run
pcbcraft tests single-run ERCValidator
pcbcraft parts alternatives spec.yaml
pcbcraft parts search --supplier jlcpcb --query resistor -p package=0805 -p Resistance=10kΩ
pcbcraft parts download-model C2040 --project board.kicad_pro
pcbcraft parts download-datasheet --supplier lcsc C55266 --output-dir=datasheets/C55266
pcbcraft components sync <project.kicad_pro>
pcbcraft components show C12345
pcbcraft footprint compare own:EC11E Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm
pcbcraft footprint export --library mine
pcbcraft net GND dump
pcbcraft board setup jlcpcb
pcbcraft board setup pcbway
pcbcraft board setup custom profile.json
pcbcraft board setup show
pcbcraft stackup list --provider jlcpcb --layers 4
pcbcraft stackup apply JLC04161H-7628 --provider jlcpcb
pcbcraft impedance --provider jlcpcb --ohms 90 --pair --gap 0.15
pcbcraft board net-classes list
pcbcraft board net-classes add Power --track-width 0.5mm --clearance 0.2 --pattern "VBUS*"
pcbcraft board net-classes remove Power
pcbcraft script run plan.rhai
pcbcraft kicad status
pcbcraft kicad apply changes.json
pcbcraft kicad schematic-apply changes.json
pcbcraft kicad update-pcb --apply
pcbcraft kicad resolve take_back
pcbcraft skills install cursor
pcbcraft skills install claude --global
pcbcraft skills install codex
pcbcraft mcp
```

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

## Codex

In `~/.codex/config.toml`, or in `.codex/config.toml` of a project that Codex trusts:

```toml
[mcp_servers.pcbcraft]
command = "pcbcraft"
args = ["mcp"]
tool_timeout_sec = 600
```

`codex mcp add pcbcraft -- pcbcraft mcp` adds the server to the file in the home directory. Add the timeout there by hand: a long simulation needs more than Codex waits by default. [MCP](docs/MCP.md#codex) says which environment variables Codex has to pass on.

## Notice

This project has no any connections with JLCPCB, PCBWay or LCSC, it cannot be considered as affiliated or official.
The integrations are made using public API.

pcbcraft comes without any warranty, it cannot guarantee you anything. We do our best.

## License

The source code of pcbcraft is public (source-available):

- **Noncommercial use is free** under the [PolyForm Noncommercial License 1.0.0](LICENSE.md).
- **Commercial use is free for companies of up to 50 people with a revenue of up to PLN 2,000,000 a year**, except for work on scale models, model railways, their electronics (DCC command stations, decoders, and the like), and toys.
- **Other commercial use needs a license** from [railcraft.tech/products/pcbcraft](https://railcraft.tech/products/pcbcraft). Any company can try pcbcraft for 30 days first.

[COMMERCIAL.md](COMMERCIAL.md) says who needs which. Your boards and production files are yours in both cases.

The release archives also have [`pcbcraft-kicad-bridge`](https://github.com/railcraft-tech/pcbcraft-kicad-bridge), a separate program under GPL-3.0-or-later. Its licence and the place of its source code are beside it.
