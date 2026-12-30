# The product around the board

[User guide](README.md)

KiCad knows the board. It does not know which connector a cable from outside goes into, which one stays inside the case, and how fast something switches. The block `product` in `pcbcraft.yaml`, beside the project, says that once for all tests:

```yaml
product:
  ports:                # what a cable or a hand reaches
    J1: { cable: 1.5m }
    J2: { cable: 5m, shielded: true }
    SW1:
  frequencies:          # what switches or oscillates: a part or a net
    U3: 500kHz
    /CLK: 25MHz
  radio:                # only for a product with a radio: each way in which it sends
    - { part: U1, name: stub antenna, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 1dB }
  documents:            # what no test can show, and the file that shows it
    radiated emissions, measured: lab/emissions.pdf
    discharge at the housing:
```

Everything in it is optional, and a project without it is tested as before. It holds facts. What a test asks, and its limits, stay in the file of the test, and a setting there wins over the product.

| Key | Meaning | Who reads it |
| --- | --- | --- |
| `ports` | The parts that lead out of the product, by their reference: connectors, buttons, the terminals of a battery that the user changes. A part without details is written with nothing, or `{}`, behind it | [`EMCValidator`](tests/EMCValidator.md): `port-protection` looks at each pin of a port. `io-filtering` takes connectors that are not named for ones inside the product, and leaves their filters alone. `esd-path` counts every port as a connector |
| `ports.….cable` | The longest cable that is used with it | `port-protection` says from 3 m on that bursts matter, and from 30 m on surges. `io-filtering` fails a port with a cable and without a filter, and only warns of one that has none. `clock-routing` counts a port with a cable as a connector, whatever its footprint is called |
| `ports.….shielded` | The cable has a shield | `port-protection`: the shield of the connector has to lead to ground |
| `frequencies` | The frequency of a clock or a converter, by a net or a part | `clock-routing`, `return-path`, `crosstalk`, and `board-edge` treat such a net as a clock, whatever it is called. `clock-routing` also keeps it below a twentieth of the wavelength of its fifth harmonic, which is 57 mm for 25 MHz. In [`FrequencyResponse`](tests/FrequencyResponse.md) the key `harmonics_of` takes a name from here. [`SpectrumLimits`](tests/SpectrumLimits.md) takes one too, and names the source that a measured peak fits |
| `radio` | A list with an entry for each band, mode, and antenna. `part` is the module, or the socket of the antenna. `name` tells entries of one part apart. `power` is the highest at the output of the transmitter, `gain` that of the antenna, and `loss` what the cable and the connector between them take. `external: true` is for an antenna on a cable. Only `part` and `band` are required. Leave out what you do not know, and the test asks for it | [`RadioIntegration`](tests/RadioIntegration.md) |
| `documents` | What only a laboratory or a paper can show, by a name of your choice, and its file, relative to `pcbcraft.yaml`. Nothing behind the name means that nobody has it yet | [`export evidence`](evidence.md#what-no-test-can-show) lists the files, and names what is missing |

Lengths, frequencies, powers, and gains are texts with a unit. Millimetres are `500mm`. Powers are in dBm, 100 mW is `20dBm`.

A name that the board does not have is a mistake in the file: the tests that read the block [do not run](tests.md#a-file-that-cannot-run), and say which names come close. An unknown key stops every command that reads `pcbcraft.yaml`, as everywhere in this file.
