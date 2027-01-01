# pcbcraft

<p align="center">
  <img src="docs/pcbcraft.png" alt="pcbcraft" width="200">
</p>

**pcbcraft helps you design, test and order KiCad boards.** Run it from the command line, add checks to GitHub Actions or give an AI assistant access to your project through MCP.

Its the **most advanced**, **lightning fast** and **AI optimized** software to accelerate PCB work.

[User guide](docs/user-guide/README.md) · [Features](#features) · [CLI examples](#commands) · [MCP setup](docs/MCP.md) · [License](#license)

- **Ask precise layout questions.** Find room for a resistor next to R24 or measure the gap to C7. pcbcraft computes the geometry locally and returns just the relevant objects and distances.
- **Turn design decisions into tests.** Set limits for your board and rerun the checks after every layout change.
- **Simulate before you build.** Compare filter designs, trace voltage drops and check how a gap in the ground plane affects a fast signal.
- **Design beautiful schematics, then proceed with automatic components placement & routing** with incredible speed as pcbcraft calculates everything internally before commiting to KiCad which is **lightning fast**
- **Get ready to order.** Find substitutes for unavailable parts, check manufacturing rules and export assembly files with JLCPCB placement corrections.
- **Token optimized.** Run long-running work for very complex PCB boards for many hours and still you can fit in limit, magic

## EMC example

How much switching noise reaches the power cable? These [ngspice simulations](dist/.skills/pcbcraft/scripts/emi-filter.rhai) use the same 2.2 µH inductor and vary only the capacitance. The dashed line shows the response without the filter. Below it, the filter reduces noise. Above it, the filter amplifies noise.

| C1 = 100 nF | C1 = 4.7 µF |
|:---:|:---:|
| ![Filter response peaking near 340 kHz](docs/user-guide/images/emi-100nf.png) | ![Filter response falling steeply before 500 kHz](docs/user-guide/images/emi-4u7.png) |
| A **10.2 dB peak** near 340 kHz and just **1.6 dB attenuation** at 500 kHz. | The resonance flattens and attenuation reaches **40.4 dB** at 500 kHz. |

These curves model differential-mode noise in an example circuit. They exclude coupling through the PCB and cannot establish EMC compliance.

## Board views

These [KiCad demo projects](https://gitlab.com/kicad/code/kicad/-/tree/10.0.9/demos) were rendered with [`pcbcraft export 2d`](docs/user-guide/exporting.md).

<table>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="docs/user-guide/images/kicad-tiny_tapeout.png" alt="Front view of the demo board with its DIP switches and seven-segment display" width="100%"><br>
      <strong><a href="https://gitlab.com/kicad/code/kicad/-/tree/10.0.9/demos/tiny_tapeout">Tiny Tapeout</a></strong><br>
      Front view of the demo board with its DIP switches and seven-segment display.<br>
      <sub>Pat Deegan · <a href="https://gitlab.com/kicad/code/kicad/-/blob/10.0.9/demos/tiny_tapeout/LICENSE.txt">Apache 2.0</a></sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="docs/user-guide/images/kicad-openair-max-back.png" alt="Back of the board showing the connectors along the edges" width="100%"><br>
      <strong><a href="https://gitlab.com/kicad/code/kicad/-/tree/10.0.9/demos/openair-max">Open Air Max</a></strong><br>
      Back of the board showing the connectors along the edges.<br>
      <sub>AirGradient · <a href="https://gitlab.com/kicad/code/kicad/-/blob/10.0.9/demos/openair-max/LICENSE.txt">CC BY-SA 4.0</a></sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="docs/user-guide/images/kicad-royal-detail.png" alt="Close-up of radio module U1 and the adjacent header pins" width="100%"><br>
      <strong><a href="https://gitlab.com/kicad/code/kicad/-/tree/10.0.9/demos/royalblue54L_feather">RoyalBlue54L Feather</a></strong><br>
      Close-up of radio module U1 and the adjacent header pins.<br>
      <sub>Lord’s Boards · <a href="https://gitlab.com/kicad/code/kicad/-/blob/10.0.9/demos/royalblue54L_feather/LICENSE">CERN-OHL-P-2.0</a></sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="docs/user-guide/images/kicad-cm5_minima.png" alt="Front view of the Compute Module 5 carrier with four mounting holes" width="100%"><br>
      <strong><a href="https://gitlab.com/kicad/code/kicad/-/tree/10.0.9/demos/cm5_minima">CM5 Minima</a></strong><br>
      Front view of the Compute Module 5 carrier with four mounting holes.<br>
      <sub>Pierluigi Colangeli · <a href="https://gitlab.com/kicad/code/kicad/-/blob/10.0.9/demos/cm5_minima/LICENSE.txt">CERN-OHL-S-2.0</a></sub>
    </td>
  </tr>
</table>

## Geometry views

Geometry is a pcbcraft's flag feature. Internal geometry let's pcbcraft compute components placement and routing in miliseconds without bloating the AI context.
The AI can write a script to try multiple things at once, perform complex computations and get a detailed feedback.

Geometry also allows to visualize how the pcbcraft sees the board, with it AI agent can show you all the details and explain its work in a visual way easily.

<table>
  <tr>
    <td width="50%" align="center" valign="middle">
      <a href="docs/user-guide/images/rb-all.png"><img src="docs/user-guide/images/rb-all.png" alt="RoyalBlue54L Feather with all layers overlaid" width="100%"></a><br>
      <strong>All layers</strong><br>
      The full board with eight copper layers, solder mask and silkscreen.
    </td>
    <td width="50%" align="center" valign="middle">
      <a href="docs/user-guide/images/rb-mcu.png"><img src="docs/user-guide/images/rb-mcu.png" alt="Front copper around the nRF52833 debugger MCU" width="45%"></a><br>
      <strong>nRF52833 · F.Cu</strong><br>
      Front copper extending 5 mm beyond each edge of the debugger MCU (U5).
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <a href="docs/user-guide/images/rb-power-F.Cu.png"><img src="docs/user-guide/images/rb-power-F.Cu.png" alt="Six supply nets on the front layer" width="100%"></a><br>
      <strong>Power routing · F.Cu</strong><br>
      Follow the USB and debugger supply traces on the left side of the board.
    </td>
    <td width="50%" align="center" valign="top">
      <a href="docs/user-guide/images/rb-power-In2.Cu.png"><img src="docs/user-guide/images/rb-power-In2.Cu.png" alt="VDD and battery copper pours on the second inner layer" width="100%"></a><br>
      <strong>Power distribution · In2.Cu</strong><br>
      VDD covers most of the layer. The smaller pour along the top edge carries +BATT.
    </td>
  </tr>
</table>

<details>
<summary>Reproduce the views in the RoyalBlue54L Feather project directory</summary>

The 15 × 15 mm close-up is centered on the 5 × 5 mm package of U5 at (136.88, 108.13) mm.

```bash
board=118-179x92-118
nets=+BATT,VBUS,VDD,VSYS,/Debugger/nRF52_VDD,/Debugger/USB.VBUS
pcbcraft geometry dump "$board" --all --format png --width 1200 --output rb-all.png
pcbcraft geometry dump 129.38-144.38x100.63-115.63 --layer F.Cu --format png --width 800 --output rb-mcu.png
for layer in F.Cu In2.Cu; do
  pcbcraft geometry dump "$board" --layer "$layer" --net "$nets" --color net \
    --format png --width 700 --output "rb-power-$layer.png"
done
```

</details>

## Features

| Task | What you can do |
|---|---|
| [Schematics and layout](docs/user-guide/kicad.md) | Generate schematic sheets, update the PCB from the schematic and apply checked edits to an open board or a saved file. |
| [Geometry](docs/user-guide/geometry.md) and [nets](docs/user-guide/nets.md) | Locate footprints, measure clearances, inspect connections and check proposed tracks or vias against board rules. |
| [Design rules](docs/user-guide/board-setup.md) | Apply JLCPCB, PCBWay or custom rules, manage [net classes](docs/user-guide/net-classes.md) and see which rules apply to a net. |
| [Stackups and impedance](docs/user-guide/stackups.md) | Import a JLCPCB stackup and size single tracks or differential pairs with JLCPCB’s calculator or Elmer. |
| [Automated tests](docs/user-guide/tests.md) | Run ERC, DRC, [EMC checks](docs/user-guide/tests/EMCValidator.md) and local [JLCPCB manufacturing checks](docs/user-guide/tests/JLCPCBDFM.md) in CI. |
| [Circuit simulation](docs/user-guide/scripting-api/Circuit.md) | Plot hot-plug voltage, inrush current and filter response with ngspice, or run [your own netlist](docs/user-guide/spice.md). |
| [Field simulation](docs/user-guide/fields.md) | Estimate voltage drop, heating and signal integrity from board copper with Elmer and openEMS. |
| [Digital logic](docs/user-guide/ghdl.md) | Test schematic connections with GHDL to catch swapped lines, bus direction errors and address decoding mistakes. |
| [Parts and sourcing](docs/user-guide/parts.md) | Search JLCPCB by electrical parameters, check BOM availability, find alternatives and download LCSC datasheets as Markdown with figures. |
| [Panels](docs/user-guide/panels.md) | Combine identical or different boards with rails, fiducials, tabs or V-cuts and compare DRC results with the original boards. |
| [Production files](docs/user-guide/exporting.md) | Export Gerbers, BOMs and corrected placement files, or print a 1:1 drawing to check physical fit. |
| [Reports](docs/user-guide/report.md) | Combine a Markdown review and [test records](docs/user-guide/evidence.md) into one PDF for a customer or lab. |
| [Automation](docs/user-guide/scripting.md) | Write Rhai scripts or use the MCP server with [Cursor](#cursor), [Claude Code](#claude-code) or [Codex](#codex). |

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
pcbcraft project new boards/amplifier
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
