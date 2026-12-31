# The product in pcbcraft.yaml

`pcbcraft.yaml` lies beside the project. The block `product` tells the tests what KiCad does not know. It holds facts about the product. Limits stand in the files of the tests. The guide: `script_api` with `object` set to `product`.

## Three products

A sensor with USB-C, a socket for a probe, and a button, without a radio:

```yaml
product:
  ports:
    J1: { cable: 2m, shielded: true }     # USB-C, the longest cable that the manual allows
    J2: { cable: 5m }                     # the probe
    SW1:                                  # a button that a finger touches
  frequencies:
    U3: 1.5MHz ±15%                       # buck converter, datasheet, at full load
    /MCU/XTAL: 12MHz
  documents:
    emission, measured:
    immunity, measured:
    risk analysis: docs/risk.md
tests:
  groups:
    quick: [emc]
    certification: [emc, usb-supply, probe-line, usb-filter]
```

The same with a certified Wi-Fi module and two antennas to choose from:

```yaml
product:
  ports:
    J1: { cable: 2m }
    J5: {}                                # the antenna socket is touched too
  frequencies:
    U2: 600kHz ±20%
  radio:
    - { part: U1, name: rod, band: 2.4GHz, power: 18dBm, gain: 2dBi, loss: 0.5dB, external: true }
    - { part: U1, name: panel, band: 2.4GHz, power: 18dBm, gain: 5dBi, loss: 1dB, external: true }
  documents:
    declaration of the radio module: docs/module-doc.pdf
    radio test reports of the module: docs/module-en300328.pdf
    antennas that the module was tested with: docs/module-antennas.pdf
    cybersecurity assessment:
```

A controller for a cabinet, 24 V, with long lines:

```yaml
product:
  ports:
    J1: { cable: 30m }                    # 24 V supply
    J2: { cable: 100m, shielded: true }   # RS-485
    J3: { cable: 30m }                    # inputs
  frequencies:
    U4: 400kHz ±10%
```

## Each key

**`ports`**: the reference of every part that a cable or a hand reaches when the product is closed and in use. Go through the list of all `J`, `SW`, `BT`, and card slots with the user, and look at the board from outside.

- A header that is only used in the factory is no port. A programming connector behind a flap that the user opens is one.
- `cable` is the longest cable that the product is sold with or that the manual allows. When nobody knows, ask: a limit of 3 m in the manual can take away whole tests, and that is a decision of the user.
- `shielded: true` only when every cable that may be used has a shield. The test then looks whether the shell of the connector leads to ground.
- Leaving a port out has a price: `io-filtering` then takes the connector for one inside the case.
- So has leaving out `cable`: nothing is said of bursts then, and a missing filter is only a warning. A battery or a button needs none.
- **Two boards on top of each other** are two projects, and each knows only its own parts. A connector of the other board reaches this one through the header between them: name that header as the port here, with the cable of the connector outside. When the clamps sit on the other board, leave `cable` out and name the pins in `bare` of `port-protection`, and the report says where the clamps are. `BoardStack` looks whether the two fit.

**`frequencies`**: what switches, by the part or by its net. A converter by the reference of its chip, a clock by the net or by the crystal.

- The frequency in use, not the one of the title of the datasheet. A converter with a resistor for its frequency has the one of this resistor. After a measurement write the measured one.
- **A converter needs its tolerance:** `U3: 500kHz ±20%`, from the lines "switching frequency" with minimum and maximum in its datasheet. Without it `harmonics_of` looks only at exact multiples, and a filter with its resonance at 480 kHz passes. A clock from a crystal needs none.
- Many converters go into a mode with pulses at light load, and are then somewhere between some kilohertz and the nominal frequency. Test the filter there too: `FrequencyResponse` without `harmonics_of` covers all frequencies.
- Do not enter an I²C bus with 400 kHz. The key makes a clock of a net, with its rules about length and edges.

**`radio`**: one entry for each combination of module, band, mode, and antenna that is sold.

- `power` is the highest that the firmware can set, with the tolerance of the module. Wi-Fi and Bluetooth of one module have different ones: two entries.
- **`chains`** is how many outputs send at the same time (MIMO, "2T2R"). `power` is then that of one of them, and the test adds the rest: 3 dB for two. Look whether the datasheet means one output or all. Write `chains: 1` when there is one output, or when only one antenna sends at a time. Without the key `power` has to be the sum.
- `gain` is the highest in the band, from the datasheet of the antenna. `loss` is the smallest of cable and connectors. Beamforming is one more gain, up to 3 dB with two chains: add it to `gain` when the module does it, and ask its maker when nobody knows.
- Leave out what you do not know. The test asks for it, and that is better than a number that nobody checked.

**`documents`**: what no test can show. A name without a file is an open point, and `export evidence` lists it. Enter them at the beginning, not when they are there. The usual ones stand in [laboratory.md](laboratory.md#papers).

**`tests.groups`**: put the tests of this question into a group of their own, such as `certification`, so that `quick` stays quick: `tests init type PortImmunity usb-supply --group certification` (`group` over MCP). Add `emc`, ERC, and DRC to it, and no test that asks a supplier. `export evidence` runs all files, and with `--group certification` those of the group. The record then names what was left out.

**`tests.skipped`**: only with the reason as a comment above the line, and only when the user decided it. A skipped line stands in the record.

## Check it

`tests_list` reads the file and names an unknown key. A part or a net that does not exist comes out in the first run: `emc: product.ports in pcbcraft.yaml: no part 'J99'; did you mean 'J19'?` The test then has not run at all, so repair the name first. `port-protection` with "no pin was looked at, because product.ports in pcbcraft.yaml does not say what a cable or a hand reaches" means that the block is empty or was not found: look whether `pcbcraft.yaml` lies in the folder that you gave as `cwd`.
