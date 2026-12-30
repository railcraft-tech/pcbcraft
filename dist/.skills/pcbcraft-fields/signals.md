# Lines and fast signals

**Read this when** a line needs an impedance, or when you want to know what a gap, a via, a pad, or a stub does to a signal. The choice of layers and the table of widths are in [stackup-impedance](../pcbcraft/knowledge/stackup-impedance.md), and how to route in [routing](../pcbcraft/knowledge/routing.md).

**Ask or look up first:** the rise time of the driver (10 to 90 %), the length, and what is at both ends.

## Which frequency counts

The rise time decides, not the clock. A 1 MHz clock with 1 ns edges is a fast signal.

- **Knee: 0.35 / rise time.** 1 ns: 350 MHz. 0.3 ns: 1.2 GHz. 0.1 ns: 3.5 GHz. Look up to this frequency, and to twice of it when ringing matters.
- **Data link: Nyquist = half of the symbols per second.** 480 Mbps has 240 MHz. When the rise time is unknown, take a quarter of a bit. Look up to 1.5 to 3 times Nyquist.
- **Radio: the band, and nothing else.**

| Signal | Edge | Look up to |
|---|---|---|
| I2C, UART, SPI to 10 MHz | above 5 ns | Nothing to calculate below 200 mm |
| USB 12 Mbps | 4 to 20 ns | The same |
| SPI flash, SD, 50 to 100 MHz | 1 to 2 ns | 0.5 GHz |
| Ethernet 100 and 1000 Mbps, at the pairs | 3 to 5 ns | 0.2 GHz |
| USB 480 Mbps | 0.3 to 0.5 ns | 1 GHz |
| RGMII, fast parallel buses | 0.5 to 0.8 ns | 1 GHz |
| USB 5 Gbps, PCIe 5 GT/s | below 0.1 ns | 5 GHz |
| Bluetooth, Wi-Fi 2.4 GHz | | 2.4 to 2.5 GHz |

**A spot that is short for the edge disappears.** When the way through it takes less than about a sixth of the rise time, the signal sees the average of what is before, in, and after it. At 6 ps/mm and 0.5 ns, that is everything shorter than 14 mm. So a slot under an SPI line of 2 ns costs nothing that you can measure at the receiver. It still costs emissions.

## Impedance as it is routed

```rhai
// needs: elmer
let b = board();
let pair = b.impedance(["USB_P", "USB_N"]);            // one name for a single line, two for a pair
#{
    ohms: pair.ohms, from: pair.minOhms, to: pair.maxOhms,
    worst: pair.sections.filter(|s| (s.ohms - 90.0).abs() > 9.0).map(|s| [s.at, s.ohms, s.lengthMm]),
    leftOut: pair.leftOut,
}
```

Cuts across the track, one each millimetre. Equal cuts are one section. `ohms` is the mean by length. A section says where it is, its width, the planes that it refers to, the nearest copper, and for a pair the gap.

**Judge the deviation by what it reflects:**

| Off by | Of an edge comes back | Return loss | |
|---|---|---|---|
| 5 % | 2.5 % | −32 dB | Nobody sees it |
| 10 % | 5 % | −26 dB | What factories promise for ordered impedance control |
| 20 % | 10 % | −20 dB | Fine for most digital signals, not for a long fast link |
| 1.5 times | 20 % | −14 dB | Change it when the section is long for the edge |
| 2 times | 33 % | −9.5 dB | Usually a missing plane |

**What a result usually means:**

| You see | Usual cause |
|---|---|
| All sections too low by the same | Track too wide, or ground too close beside it. Ground at less than 2 to 3 times the height takes 1 to 6 Ω |
| All too high | Track too narrow, or the stackup in the file is not the one that you order. Look at `leftOut` |
| Above 100 Ω for a single line, `planes` is empty | No plane under it, or a zone that is not filled |
| Low in one section | Other copper close by: a pad, another track, a pour with a small clearance. `at` says where |
| `planes` changes along the net | The line changes its reference. Look for a ground via or a capacitor near that place |
| Pair right, one line alone far from half of it | Normal for a pair with a small gap. Only the value of the pair counts |
| A pair has a long part "where the partner is not beside it" | Each line stands alone there. Below about 3 mm it does not matter |

The test `EMCValidator.pair-impedance` asks the same for USB, HDMI, and Ethernet pairs on every run. Name other pairs in its `pairs` when they have to keep their impedance.

### A width for your stackup

Before there is a track, ask `impedance_calculate`. It finds the width, and needs no table and no draft:

```rhai
// needs: elmer
let line = impedance_calculate(#{ provider: "elmer", ohms: 50 }).stackups[0];
let beside = impedance_calculate(#{ provider: "elmer", ohms: 50, ground_gap: 0.15 }).stackups[0];
#{ alone: line.widthMm, withGroundBeside: beside.widthMm, plane: line.planes[0], store: line.netClass }
```

It gives 0.36 mm alone and 0.27 mm with ground 0.15 mm beside it. `provider: "jlcpcb"` asks the calculator of that factory instead.

**With a draft** you see what the copper around the line does, for example a pour that comes close on one side only:

```rhai
// needs: elmer
let b = board();
let found = [];
for width in [0.25, 0.3, 0.35, 0.4] {
    let d = b.draft();
    d.unroute("RF");
    d.track(#{ net: "RF", layer: "F.Cu", width: width, points: [[5, 20], [15, 20]] });
    found.push(#{ width: width, ohms: d.as_board().impedance("RF").ohms });
}
found
```

On the board of this example, with 0.21 mm to the plane, it gives 60, 55, 51, and 47 Ω. Twice the width takes a good quarter off. Two more numbers come for free, per millimetre of line: **inductance = ohms · psPerMm** in picohenries (51 · 6.18 = 315 pH), and **capacitance = psPerMm / ohms** in picofarads (0.12 pF).

## What arrives: b.fields

Ask it for a single line with something in its way: a gap, a layer change, a wide pad, a stub. A straight line over a whole plane needs `b.impedance` only. It takes a net and two pads, puts a port with 50 Ω at each, sends a pulse, and says at each frequency how much comes back (`s11Db`) and how much arrives (`s21Db`).

```rhai
// needs: openems
let b = board();
let ask = #{ from: "U3", to: "U1", points: 10 };
let plan = b.fields("CLK", ask + #{ run: false });      // no program runs, this costs nothing
print(`${plan.cells} cells, about ${plan.aboutSeconds} s`);

let now = b.fields("CLK", ask);
let whole = b.fields("CLK", ask + #{ solid: true });    // the same with all gaps in the planes closed
let coil = |r| r.lineOhms * r.delayPs / 1000.0;         // nH from end to end
let escaped = |r| r.points.map(|p| #{
    GHz: p.hertz / 1e9, s11: p.s11Db, s21: p.s21Db,
    lost: 1.0 - 10.0 ** (p.s11Db / 10.0) - 10.0 ** (p.s21Db / 10.0),
});
#{ now: escaped.call(now), whole: escaped.call(whole), gapNanohenries: coil.call(now) - coil.call(whole), leftOut: now.leftOut }
```

In this example a supply track lies in the ground layer, right across the way of the clock. Closed, −0.08 dB arrive at 5 GHz. With the gap it is −3.3 dB, the reflection rises from −24 to −10 dB, and 43 % of the power goes neither back nor through. The delay grows from 56 to 77 ps and `lineOhms` from 48 to 66: the gap is a coil of 2.3 nH in the line.

| Key | Meaning |
|---|---|
| `points` | `hertz`, `s11Db`, `s21Db` |
| `worst` | The frequency at which the least arrives |
| `matchedToHertz` | Up to here less than a tenth of the power comes back |
| `delayPs`, `lengthMm` | How long the way takes, whatever its impedance is, at a low frequency. A clean outer line has about 6 ps/mm |
| `lineOhms` | The impedance of an even line that would do the same as all that is between the ends. For a clean line that is `b.impedance`, within 4 %; with a plane 1.5 mm below, the ends make the way some per cent longer |
| `planes` | The layer and net that each port stands on |
| `along`, `wholeMm` | With `along`: where the line is cut, and how long all of it is |
| `ringingLeft` | By how much S11 or S21 could still change if the run went on. Compare variants only when it is well below their difference: with 0.03 to 0.07 left, three nearly equal lines showed 23, 53, and 92 Ω |

- **Leave `hertz` at 5 GHz**, also for slower signals, and read the lower rows. A lower limit takes a longer pulse and more time, not less.
- A board that rings takes up to six times `aboutSeconds`. Give the script more `timeout`, or ask for a part of the line.
- **A long line with one place that matters:** `along: [0, 5]` takes the first 5 mm from the middle of `from`, and `along: [12, 20]` a piece in between. The time goes down with the length. Leave 2 to 3 mm of plain line on both sides of the place, because each cut has a port, and compare only answers with the same `along`. For the other end swap `from` and `to`.
- It ends by itself when what still rings changes S11 and S21 by less than `ringing`, 0.005 by default. `ringing: 0.02` ends sooner and is enough to see whether something is bad. On the command line it says on stderr how far it is. **Do not stop openEMS by hand**; when somebody did, `leftOut` says how much still rang.
- For a pair ask `b.impedance`. `b.fields` can take one of its lines alone, with the other one open. How much they give each other is a raw run: [openems.md](openems.md).

### Reading decibels

| dB | Of the voltage | Of the power | As S11 | As S21 |
|---|---|---|---|---|
| −0.1 | 99 % | 98 % | | Nothing is lost |
| −1 | 89 % | 79 % | Nearly everything comes back | Good for a small part of a link |
| −3 | 71 % | 50 % | Half of the power comes back | Too much for one spot. The end of the usable band |
| −6 | 50 % | 25 % | Bad | The signal is half |
| −10 | 32 % | 10 % | Limit for an antenna line | |
| −15 | 18 % | 3 % | **Good enough for a digital link up to Nyquist** | |
| −20 | 10 % | 1 % | Good. Goal for a 50 Ω line | |
| −40 | 1 % | 0.01 % | Below what this model can say | As crosstalk: goal for sensitive neighbours |

A whole link has a budget for S21: some dB for chips, connectors, and cable. One place on your board should take **no more than 1 to 2 dB at Nyquist**.

### Reading the curves

| Shape | What it is | What to do |
|---|---|---|
| S11 rises by 20 dB for ten times the frequency, S21 stays near 0 | One small spot: an inductance (gap, via, thin neck) or a capacitance (pad, test point) | Compare with the rise time, see below. Often nothing |
| S11 goes up and down in even steps, S21 stays near 0 | A piece of line with another impedance. The steps are 1 / (2 · delay of the piece) | Change its width. The top of the humps says how far it is off |
| S21 has a narrow deep hole | A stub or a branch: the hole is at 75 / (length in mm · √εeff) GHz, 5.4 GHz for 7.5 mm | Shorten or remove it. Below a third of that frequency it hardly matters |
| **S11 and S21 are both low: the balance does not add up** | Power leaves between the planes, or into the air: 1 − 10^(S11/10) − 10^(S21/10) | Ground vias beside each layer change, close the gap. This is the part that an EMC test sees |
| S21 is low already at the lowest rows, and `leftOut` speaks of the way back | The planes at both ends are not joined, or are different nets | Ground via, or a capacitor between the two planes, near the change |
| S21 wavers at some GHz with several narrow dips | The space between two planes rings, at 150 / (its length in mm · √εr) GHz | Ground vias along the edge and near the line |
| Delay longer than 6 to 7 ps/mm, and `lineOhms` above `b.impedance` | The return current takes a detour | Look for the gap with `plane-gaps` |

### What usual things cost

Measured with `b.fields` on four layers, 0.21 mm to the plane, in a 50 Ω line of 7 to 9 mm. S11 / S21 in dB:

| In the line | 1 GHz | 3 GHz | 5 GHz | Delay added |
|---|---|---|---|---|
| Nothing | −40 / −0.1 | −37 / −0.1 | −36 / −0.1 | |
| Down to the bottom and back up, no ground via beside it | −30 / −0.1 | −21 / −0.4 | −18 / **−1.7** | 33 ps |
| The same with two ground vias at 0.9 mm from each via | −25 / −0.1 | −18 / −0.2 | −17 / −0.2 | 29 ps |
| Pad 1.5 mm wide, 2.5 mm long | −18 / −0.2 | −10 / −0.6 | −6 / −1.2 | 11 ps |
| Open branch of 7.5 mm | −16 / −0.2 | −6 / −1.4 | −0.4 / −13 | 22 ps |
| Gap in the plane, 0.7 mm wide and 8.5 mm long, with a track in it | −19 / −0.4 | −11 / −2.1 | −10 / −3.3 | 23 ps |

- **Ground vias beside a layer change do not improve S11. They keep the power in the line**: without them 30 % of it was gone at 5 GHz, with them 4 %.
- A pad that is wider than the line is a capacitor. Up to 1 GHz it does not matter. For a radio make the line as wide as the pad, or cut the plane under the pad.
- A branch costs more than anything else. Route from pad to pad, and put a test point *on* the line.

### From the result to the signal

Between its ends a line has **L = lineOhms · delayPs / 1000** in nanohenries and **C = delayPs / lineOhms** in picofarads. What a spot adds, compared with a clean line, is the spot as a part for ngspice: a gap, a via, or a neck is a coil in series, a pad a capacitor to ground. The gap above has 5.05 nH and 1.17 pF, without it there are 2.73 nH and 1.17 pF, so it is a coil of 2.3 nH.

The part says what an edge sees. It delays the edge by **(L / Z0 + C · Z0) / 2**, for example 2.3 nH / 50 Ω / 2 = 23 ps, and 0.44 pF · 50 Ω / 2 = 11 ps. That is the last column of the table above. **Of the edge comes back about this delay / rise time**, as a short bump: 23 ps with an edge of 1 ns is 2 %, and nobody sees it. With 0.1 ns it is 23 %.

Whole lines go there as `T1 a 0 b 0 Z0=50.6 TD=55p`. The [pcbcraft-spice](../pcbcraft-spice/SKILL.md) skill has such netlists, with the driver and the input of the receiver, which decide what the signal really looks like.

## When it is not good enough

In this order: close the gap or move the track that makes it; keep the line on one layer; ground vias beside every layer change, one or two within 1 mm; remove stubs; fit widths at pads; only then ask for another stackup. After each change ask the same question again.

## What these answers do not say

- Losses of long lines. The insulation is counted with a loss tangent of 0.02 at one frequency, copper as without a loss. FR4 costs about 0.015 dB/mm at 5 GHz and half of it at 2.5 GHz: count it by hand above 50 mm.
- Differences inside a pair by the weave of the glass. Above some Gbps do not route long pairs exactly along the board's edges.
- Whether the bits arrive. That takes the driver, the receiver, and their limits.
- Emissions in dBµV/m.
