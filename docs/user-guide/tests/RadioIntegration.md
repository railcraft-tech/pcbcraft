# RadioIntegration

[Tests](../tests.md)

The documents of a certified radio module hold for the antennas and the mounting that they describe. This test looks at what your board and your antenna change: copper in the area that the antenna wants free, an antenna far from the edge, and more radiated power than a limit allows.

The radio is a fact of the product, so it stands under [`product.radio`](../product.md) in `pcbcraft.yaml`. Write one entry for each way in which it sends, that is for each band, mode, and antenna that the product is sold with:

```yaml
product:
  radio:
    - { part: U1, name: stub antenna, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 1dB }
    - { part: U1, name: panel antenna, band: 2.4GHz, power: 17dBm, gain: 5dBi, loss: 1dB }
```

`pcbcraft tests init type RadioIntegration radio` writes the file of the test and adds it to `quick` and `pcb`. The limits belong there, each with its source:

```json
{
  "type": "RadioIntegration",
  "spec": {
    "project": "../../board.kicad_pro",
    "keepOut": { "U1": { "from": [-9, -15.75], "to": [9, -9.75] } },
    "radiated": [
      { "band": "2.4GHz", "max": "20dBm", "source": "EN 300 328 V2.2.2, 4.3.2.2.3" }
    ],
    "exposure": [
      { "band": "2.4GHz", "max": "10W/m2", "distance": "20cm", "source": "1999/519/EC, annex III, table 2" }
    ]
  }
}
```

| Key | Meaning |
|---|---|
| `keepOut` | The area of the antenna for a part whose footprint does not have it: two corners in millimetres, as the footprint is drawn in its library, from its anchor, x to the right and y down. It turns with the part, and goes with it to the back. It holds instead of what the footprint has |
| `radiated` | The most that may be radiated in a band, in dBm |
| `exposure` | A limit for people in a band, as a power density (`W/m2`) or a field (`V/m`), and the shortest `distance` between a person and the antenna |

`band` is written as in `product.radio`. pcbcraft knows no limit by itself. The two above are examples: [EN 300 328 V2.2.2](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf) is for wideband equipment between 2400 and 2483.5 MHz, and its 20 dBm hold "for any combination of power level and intended antenna assembly". The [Recommendation 1999/519/EC](https://eur-lex.europa.eu/eli/reco/1999/519/oj) has 10 W/m² and 61 V/m for 2 to 300 GHz, as a mean over six minutes up to 10 GHz, and other values below. Which ones are right for your product and your market is for you to find out.

## The lines

```text
✗ RadioIntegration.antenna-keep-out
  U1: the area of its footprint, on F.Cu, In1.Cu, In2.Cu, B.Cu
  1 via of GND in the area of the antenna of U1, on In1.Cu, In2.Cu
✓ RadioIntegration.antenna-edge
✗ RadioIntegration.radiated-power
  added up from product.radio and not measured; power density, unwanted emissions, and which antennas the documents of the module allow are not looked at
  U1, stub antenna, at 2.4 GHz: 17 dBm + 2 dBi - 1 dB = 18 dBm, 2 dB below 20 dBm (EN 300 328 V2.2.2, 4.3.2.2.3)
  U1, panel antenna, at 2.4 GHz: 17 dBm + 5 dBi - 1 dB = 21 dBm, 1 dB above 20 dBm (EN 300 328 V2.2.2, 4.3.2.2.3)
  without `chains`, `power` has to be that of all transmit chains together, and `gain` has to include beamforming
  U1, panel antenna, at 2.4 GHz radiates 21 dBm, above 20 dBm; with this antenna the transmitter may give 16 dBm at most
✓ RadioIntegration.exposure-distance
  an estimate for free space and far from the antenna; it does not hold for what is worn or held, for a large antenna, or beside metal
  U1, stub antenna, at 2.4 GHz: 18 dBm is below 10 W/m² from 6.25 cm on, and has 1.26 % of that power at 20 cm (1999/519/EC, annex III, table 2)
  U1, panel antenna, at 2.4 GHz: 21 dBm is below 10 W/m² from 6.25 cm on, and has 2.5 % of that power at 20 cm (1999/519/EC, annex III, table 2)
  the entries of one part (U1) are taken as ways to choose from: when two of them send at the same time, add up their shares
```

- **`antenna-keep-out`** fails for each net with a track, a via, a pad, a pour, or drawn copper in the area, on any copper layer, also when the footprint names only the two outer ones. The pads of the module itself do not count. Fill the zones and save first: a zone without copper that reaches into the area warns.
- The area is a rule area in the footprint that forbids tracks or pours and is on the other side of the board too. An area only on the side of the module can be about what lies under it, so it is not taken for the antenna, unless it lies over one that is. The two sides may be drawn differently, for example around the pad where the signal comes in: then each side counts as it is drawn. When there is none, the line warns. Draw the area of the datasheet into the footprint as a rule area on all copper layers, and KiCad's DRC keeps it free from then on. `keepOut` is for a footprint that you do not want to change.
- **`antenna-edge`** warns when the area ends more than 1 mm inside the board. Makers of modules want the antenna at the edge or [beyond it](https://docs.espressif.com/projects/esp-hardware-design-guidelines/en/latest/esp32s3/pcb-layout-design.html). The line is left out when no area is known.
- **`radiated-power`** adds the gain to the power and takes off the loss. This is the equivalent isotropically radiated power, EIRP. Take the highest power that the firmware can set, with its tolerance, the highest gain in the band, and the smallest loss, because a limit holds for all of them. A gain that already includes the cable is written with `loss: 0dB`.
- **Several transmit chains** (MIMO) send at the same time, and a limit is for all of them together. With `chains: 2` the `power` is that of one chain, and the line adds 10·log₁₀(2) = 3 dB. Without `chains` it takes `power` as the sum, and says so in a note; `chains: 1` is for a radio with one output, or with two antennas of which only one sends at a time. `gain` is that of one antenna. When the chains send the same signal so that it adds up in one direction, that is another gain, at most as many decibels as the chains add: include it in `gain`. EN 300 328 V2.2.2 counts the same way in 5.4.2.2.1.2: the power of all ports together, the gain of one antenna, and the gain of beamforming.
- **`exposure-distance`** calculates where the power density, EIRP / 4πr², or its field falls below the limit, and fails when that is farther away than `distance`. It is only there when `exposure` has an entry.
- **Closer than half a wavelength it gives no result**, only a warning: 6.2 cm at 2.4 GHz, 17 cm at 868 MHz, 35 cm at 433 MHz. There energy goes back and forth between a small antenna and its field ([OET Bulletin 65](https://transition.fcc.gov/Bureaus/Engineering_Technology/Documents/bulletins/oet65/oet65.pdf) of the FCC, page 3), and the electric field can be more than twice as strong as calculated. Keep more distance, or use the standard for the case: in the EU EN 62479 for low power, EN 50566 for what is held or worn, EN 50360 for what is used at the ear.
- **What sends at the same time adds up.** Each note says how much of the limit a radio takes at its distance. That is a share of the power, so half of a field limit is 25 %. The Recommendation 1999/519/EC adds up such shares in annex IV, and together they may be 100 %. The test adds the strongest entry of each part, and warns above 100 %, because nobody has said whether the parts send at the same time. The entries of one part are antennas and modes to choose from, so they are not added to each other. When one module does send in two of them at once, such as Wi-Fi and Bluetooth, add up the shares of the notes yourself.

**What nobody has said stays open.** Without a power, a gain, or a loss there is a warning that asks for it, and no number. A band without a limit warns too. An antenna on a cable has `external: true` in `product.radio`, and then no area is looked for. A part, an area, or a band that does not exist is a mistake in the file: the run stops before any test.

The case, the battery, the display, and the screws near the antenna are not in the file of the board, and neither is how well the antenna is matched in the end. Nothing here looks at them. The estimate for people is no assessment of a device that is held or worn on the body.

## What only documents show

No test asks for these, because all that it could see is whether a file exists. Look for them before you order, and name them under [`product.documents`](../evidence.md#what-no-test-can-show), so that `export evidence` says which are still missing:

- The declaration of conformity of the module, for its exact type and hardware, and the test reports behind it.
- Which antennas the module was tested with: their type, and the highest gain. Another antenna can be below the limit for the power and still not be covered by the report.
- The power settings, channels, and region of the firmware that was tested, and what keeps a user from choosing another region.
- What the installation guide of the module asks for: the distance to people, labels, and texts for the manual.

A line that passes does not say that the product may be sold. In the EU the manufacturer assesses the finished radio equipment, in all its configurations ([Directive 2014/53/EU, articles 10 and 17](https://eur-lex.europa.eu/eli/dir/2014/53/oj)). A certified module does not take that away.
