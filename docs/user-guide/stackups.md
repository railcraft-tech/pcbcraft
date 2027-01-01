# Stackups and track widths

Which stackups a factory makes, how to get one into the board, and how wide a track has to be on it for 50, 90, or 100 Ω. All of it before anything is routed. For tracks that are on the board already see [`b.impedance`](scripting-api/Board.md#impedancenet-args).

```sh
pcbcraft stackup list --provider jlcpcb --layers 4 --thickness 1.6
pcbcraft stackup apply JLC04161H-7628 --provider jlcpcb
pcbcraft impedance --provider jlcpcb --ohms 90 --pair --gap 0.15
pcbcraft board net-classes add USB --diff-pair-width 0.25 --diff-pair-gap 0.15 --pattern "USB_*"
```

The MCP tools, and the functions in a [script](scripting.md), are `stackup_list`, `stackup_apply`, and `impedance_calculate`. Their arguments use the flag names with underscores.

## Providers

`--provider` says who answers. It is always required, and no provider stands in for another: when the one that you named does not answer, that is an error.

| Provider | Has stackups | Calculates | Needs |
|---|---|---|---|
| `jlcpcb` | Those of [its page](https://jlcpcb.com/pcb-impedance-calculator) | On its server, with the numbers of that page | The network, no account |
| `elmer` | None | On this computer, as `b.impedance` does | The program [Elmer](fields.md#the-programs) |

Both are free to combine. Elmer calculates a stackup of JLCPCB (`--provider elmer --stackup JLC04161H-7628`), and JLCPCB calculates the stackup of your board, whoever makes it.

**What leaves the computer:** with `jlcpcb` the numbers of the cross-section, such as heights, widths, and permittivity, and the number of layers. No names, no nets, and no board. With `elmer` nothing, unless `--stackup` names a stackup that has to be fetched.

Both answer the same question within about 2 % when they take the same permittivity. They do not take the same one by default: see [Permittivity](#permittivity).

## stackup list

Lists the stackups for a number of layers and a thickness. What you leave out comes from the board, and without one it is 1.6 mm, 1 oz outside, and half an ounce inside.

| Flag | Meaning |
|---|---|
| `--layers` | Copper layers |
| `--thickness` | Of the finished board, in millimetres |
| `--outer-oz`, `--inner-oz` | Copper in ounces. 1 oz is 0.035 mm |
| `--refresh` | Ask again. Otherwise an answer is kept for 7 days |

| Key of the answer | Meaning |
|---|---|
| `asked` | The day on which the factory gave the answer |
| `name` | For `stackup apply`, and for the order |
| `default` | What you get when the order names none |
| `extraFee` | `true` when it costs more, `null` when the factory does not say |
| `thicknessMm` | Of all sheets and copper, without solder mask |
| `sheets` | From the front to the back: copper with its `layer`, and insulation with `type`, `material`, `mm`, and `epsilon` |
| `note` | Why it may not be possible to order it |

A stackup of two layers has the same name at JLCPCB for 1 and 2 oz. pcbcraft adds `-2OZ` to the second.

## stackup apply

Writes a stackup into the board file, as *Board Setup > Physical Stackup* does it in KiCad: every sheet with thickness, material, and permittivity, the copper, and the thickness of the board. Colour of the mask, silkscreen, and finish stay as they are.

- **Close the board in KiCad first.** A board that is open there is refused, because KiCad would put the old stackup back when it saves.
- The board gets the number of copper layers that the stackup has. New ones are empty inner layers behind those that are there, `In1.Cu` and `In2.Cu` on a board that had two. Fill them with [`d.zone`](scripting-api/Draft.md). Of too many the last inner ones go, but only when they are empty: otherwise the answer names the tracks, vias, zones, parts, and drawings on them, and nothing changes. `layers` and `layersBefore` in the answer say how many there are and were.
- The limits of a factory depend on the number of layers. After another number run [`board setup`](board-setup.md) again.
- `kicad-cli` reads a copy first. The board is written only when KiCad lists the same sheets.
- `backup` in the answer is the board from before.
- `--vias filled-capped` also writes that the vias are filled and plated over, which a via in a solder pad needs. `--vias open` takes it back. Without the flag it stays as it is, and `filledVias` in the answer says how that is. The board has to be in the format of KiCad 10.

**The factory does not read the stackup from the board.** Name it in the order, and ask for impedance control if a line needs it. The same goes for filled vias: no Gerber or drill file says it. `order` in the answer says how.

## impedance

Pass `--ohms` to find a width, or `--width` to learn the impedance of one.

| Flag | Meaning |
|---|---|
| `--pair --gap 0.15` | A differential pair with this distance between its tracks. `--ohms` is the impedance between them |
| `--ground-gap 0.2` | Ground on the same layer, this far away on both sides. Without it there is none near. Pass it when a pour is closer than about twice the height above the plane |
| `--layer In2.Cu` | The layer of the line, `F.Cu` by default |
| `--above`, `--below` | The planes. By default the next layers. Pass them when the next layer has no plane there |
| `--stackup NAME,NAME` | Stackups to compare, and `board` for that of the board. By default that of the board |
| `--layers`, `--thickness`, `--outer-oz`, `--inner-oz` | In place of `--stackup`: every stackup of the provider for such a board that costs no extra fee |
| `--epsilon` | See [Permittivity](#permittivity) |
| `--refresh` | Ask again. Otherwise JLCPCB's calculations are kept for 30 days |

```rhai
// needs: elmer
let line = impedance_calculate(#{ provider: "elmer", ohms: 50 }).stackups[0];
let pair = impedance_calculate(#{ provider: "elmer", ohms: 90, pair: true, gap: 0.15 }).stackups[0];
[line.widthMm, line.ohms, pair.widthMm, pair.ohms]     // 0.36 mm has 50.1 ohms, 0.25 mm has 90.2
```

| Key of the answer | Meaning |
|---|---|
| `stackup`, `from` | Its name, and whose it is: a provider or `board` |
| `widthMm`, `ohms` | The width in steps of 0.01 mm, and the impedance of exactly this width |
| `exactWidthMm` | The width before it was rounded |
| `planes` | What the line refers to: `layer`, distance `mm`, `epsilon`, and with a board the `nets` of the zones there. **Check that it is the plane you mean** |
| `epsilonEff` | What the wave sees of the insulation. The delay is 3.336 · √`epsilonEff` ps/mm |
| `netClass` | The arguments for `board_net_classes_add`. The class is not made for you |
| `warnings` | Narrower than the factory makes or the board's rules allow, or no plane there |
| `error` | Why this stackup has no answer. The others have theirs |
| `leftOut` | For the whole answer: what was assumed, and what nobody calculated |

### Permittivity

JLCPCB's page calculates with 4.3 for every material, although its own stackups say 4.4 for 7628 and 3.91 for 1080. So `jlcpcb` does the same by default, and its answers are those of the page. `elmer` takes the value of each sheet, as `b.impedance` does.

`--epsilon material` takes the value of each sheet with both, and `--epsilon 4.3` one number for all. **Pass the same to both providers when you compare them.** On 7628 the difference is 1 %, on 1080 more.

### How long it takes

Elmer needs one to two seconds for a width. JLCPCB takes about 5 s and sometimes 20 s, because the connection to its calculator loses data and pcbcraft has to ask again. An answer that is kept comes at once.

### What the numbers are worth

Elmer and JLCPCB agree within 1.5 % on all kinds of line: alone or as a pair, outside or inside, with and without ground beside it. A board from the factory has ±10 % when impedance control is ordered, and nobody promises anything without it. Bends, vias, and pads are not part of the question. After routing ask [`b.impedance`](scripting-api/Board.md#impedancenet-args), which takes the copper as it is.
