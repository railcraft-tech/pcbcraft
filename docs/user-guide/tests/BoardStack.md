# BoardStack

[Tests](../tests.md)

Two boards that are plugged together fit each other. Each of them can be right alone and the two wrong together: a connector that is mirrored, two nets that changed places, a hole that is 1 mm off, or a ground that is far from the socket on the other board. ERC and DRC see one board at a time.

`pcbcraft tests init type BoardStack stack` writes the file and adds it to `quick` and `pcb`. It belongs to one of the boards, and `boards` names the others:

```json
{
  "type": "BoardStack",
  "spec": {
    "project": "../../main.kicad_pro",
    "boards": [
      { "project": "../../../display/display.kicad_pro" }
    ]
  }
}
```

That is enough when the connectors that meet have the same name and the same pads on both boards. Their places say how the other board lies, so nobody has to measure an offset.

| Key | Meaning |
| --- | --- |
| `connectors` | the connectors that meet: `["J1", "J2"]` when both boards call them the same, or `{"J1": "J4"}`, this board first |
| `faces` | the sides that are inside: `["front", "back"]` when the front of this board faces the back of the other one |
| `nets` | nets with other names on the other board: `{"+5V": "VIN", "KEY": ["SW1", "SW_UP"]}` |
| `standoffMm` | the distance between the surfaces of the two boards. With it the parts are checked too |
| `clearanceMm` | how far a part has to be from the other board and its parts, 0 by default |
| `ignore` | parts of the other board that may touch this one. For parts of this board write `ignore` beside `project` |
| `name` | the name in the output, instead of that of the file |
| `pins` | the pins of a module that has no project, instead of `project`, see below |

`faces` is only asked for when the boards do not say it themselves. An SMD connector does, because it is on one side. A header with its pins through the board can be soldered from both sides. When it is on the front of both boards, either the fronts face each other, or its pins go through one of the boards, and other pins meet in the two cases. The test asks then and does not guess.

In a stack of three, the file belongs to the board in the middle, and `boards` has two entries.

## What it says

Every line has the name of the other board in front, so a skip is `BoardStack.display ground`:

```text
✗ BoardStack.display pins
  10 pins meet one of display
  connected only on this board: BUZZER (J1.10)
  J1 is mirrored: pin 1 meets pin 2
  GND (J1.1) meets +5V (J1.2 of display): a supply on a ground
  SDA (J1.3) meets SCL (J1.4 of display), which has SDA at J1.3
✓ BoardStack.display position
  display is moved by x -20.70, y 8.00 mm
! BoardStack.display ground
  the signals of J5 on display go over, and J1.1, the nearest pin that is ground on both boards, is 16.44 mm away. …
```

- `pins` compares the nets of the pins that lie on each other. A supply on a ground, two supplies with other voltages in their names, and a net that is at another pin of the other board fail. Two names that say nothing about each other warn, until `nets` says that they belong together. `nets` cannot allow a supply on a ground.
- A name may say more on one board than on the other: `SDA` and `I2C_SDA`, `USB_D+` and `/usb/D_P`, `+3V3` and `3V3_SYS`. `TX` on `RX` is right, and so is `TX` on `TX`, because some people name the line and some the pin.
- A net that KiCad named, such as `Net-(J1-Pin_3)`, is not judged. A note lists it, and also the pins that are connected on one board only.
- A connector with other numbers is `mirrored` or `turned`. It fails when its nets are wrong too. When they are right, somebody drew it so on purpose, and it is a note.
- `position` fails for a connector that is more than 0.25 mm beside its partner when the others are plugged in, and warns above 0.1 mm. It fails for two holes for screws that overlap but are not on each other. A mounting hole over a place where the other board has none is a note: a standoff would stand on that board.
- `ground` fails when signals go over and no pin is ground on both boards. It warns when the nearest one is more than 5.5 mm from a pin of USB, Ethernet, HDMI, or PCIe, or 13 mm from a clock. It also warns when a socket for a cable, whose signals go over, is more than 15 mm from the nearest ground pin. A discharge into the socket goes through that pin.
- `clearance` is there with `standoffMm`. It fails when a part of one board goes into the other board or its parts, or is closer than `clearanceMm`. The connectors that meet are left out, because they go into each other. It needs 3D models and `kicad-cli`, as [`Models3D`](Models3D.md) does. A note names the parts without a model that lie over the other board: look at these yourself.

When a connector takes its pins along the board (`Horizontal` in the name of the footprint), the boards are not parallel. Then holes and sockets are not compared, unless `standoffMm` says that they are.

## A module on headers

A module such as a Pico or an ESP32 board has no project of yours. Write what it has at each pad of the headers on your board, in the order of the pads:

```json
{
  "type": "BoardStack",
  "spec": {
    "project": "../../main.kicad_pro",
    "boards": [
      {
        "name": "pico",
        "pins": {
          "J1": ["GP0", "GP1", "GND", "GP2", "GP3", "GP4", "GP5", "GND"],
          "J2": { "1": "VBUS", "2": "VSYS", "3": "GND", "5": "3V3(OUT)" }
        },
        "nets": { "MOTOR+": "VSYS" }
      }
    ]
  }
}
```

An empty name or `null` is a pin with nothing on it. `{"1": "VBUS"}` names single pads, and the others are not looked at.

Take the names from the datasheet, and look at which end pad 1 is on your board. Most pictures show a module from above. That is also how you see your headers in KiCad when the module lies on the front with its parts up.

The names say what a pin can do, not what is on it, so a signal on `GP4` is right. Supplies and grounds have to fit: a signal on `GND` or a supply on a ground is a mistake. A supply or a ground on a pin for a signal can be on purpose, such as an enable at 3.3 V, and is a note. When grounds and signals changed places in both directions, the list or the connector is turned, and it fails. Nothing is known about how the module looks, so there are no lines about places, and `standoffMm` does nothing.
