# Current, heat, and inductance

**Read this when** a net carries an ampere or more, a rail is low, a part gets warm, or a current changes within nanoseconds: at a supply pin, a clamp, a switch. Tables for widths, vias, and packages are in [thermal-current](../pcbcraft/knowledge/thermal-current.md).

**Ask or look up first:** the current of each load (mean for the drop, RMS for the heat), the tolerance of the rail, the power of each warm part, and the air around the board: open, in a closed case, with a fan.

## How much may be lost

The supply pin sees what is left after all of these: tolerance of the regulator (1 to 2 %), its load regulation, ripple and load steps, and the copper. Most chips take ±5 %.

- **Start value: 1 % of the rail for the copper, there and back together.** 3.3 V: 33 mV. 1.0 V: 10 mV, so at 2 A only 5 mΩ for both ways.
- 12 or 24 V: 2 to 3 %. There the heat counts, not the drop.
- A regulator with a sense line at the load takes the drop away, up to its limit. Without one, its feedback resistors belong at the load end of the copper.
- This is direct current. The first microseconds of a load step come from the capacitors: **allowed ripple / current step = the impedance that the supply may have.** 50 mV for a step of 1 A: 50 mΩ, from some kHz to where the capacitors on the chip take over. That is a question for [pcbcraft-spice](../pcbcraft-spice/SKILL.md). Take `milliohms` from here, and 0.3 nH for each millimetre of track over a plane at 0.2 mm.

## b.current

```rhai
// needs: elmer
let b = board();
let ask = #{ from: "U2", to: #{ "U1": 0.4, "C1": 0.01 }, heat: false };   // each sink with its amperes
let there = b.current("+3V3", ask);
#{
    drops: there.drops,                                // one for each sink
    vias: there.vias, densest: there.densest,
    leftOut: there.leftOut,
}
```

**Estimate:** resistance = 0.5 mΩ · length / width at 35 µm, 1.1 mΩ at 15 µm, 1 to 2 mΩ for each via. In the example of [SKILL.md](SKILL.md) that is 9 mm of 0.5 mm (9 mΩ), 8 mm of 0.8 mm (5 mΩ), 2 mm of 0.8 mm (1 mΩ), and two vias (2 mΩ): 17 mΩ. The solver says 16.8.

| Key | Meaning |
|---|---|
| `drops` | `millivolts` from the source to each sink. All sinks draw at the same time |
| `milliohms` | With one sink |
| `watts` | Lost in this copper |
| `vias` | How many there are, and the current of the busiest |
| `densest` | Where the current is closest together, in A/mm², as the mean over about the width of the narrowest track |
| `estimate` | `true`: these are resistors and not the field, because you asked for it or because Elmer failed. `leftOut` says what it said and which track to look at. Say so when you pass the numbers on |
| `riseK`, `hottest` | Warming above the air by this current alone, and where. The drop holds for the warm copper. Not with `heat: false` |

| Option | |
|---|---|
| `from`, `to` | A part, a pad, or an array of them. `to` as a map gives each its own current; else pass `amps`, which they share evenly |
| `ambient` | Temperature of the air, 25 °C by default |
| `air` | What each side gives to the air, 10 W/(m²·K) by default. See below |
| `heat` | `false` for the drop alone, some times faster |
| `estimate` | `true` for resistors in place of the field: at once, without Elmer, no heat. Within some per cent for tracks and vias. Through pours only a rough number, wrong by up to half. For a first look, or for many variants |

**Judge it:**

| You see | Then |
|---|---|
| `mostAmps` above 1 A for a 0.3 mm via | More vias. A row in the way of the current shares badly: the first ones carry most. Spread them across the way |
| `mostAmps` close to the whole current, `count` above 1 | They are in series, or the others are off the way |
| `densest` at a corner or beside a via | The real peak in the inner corner is higher, and has no end in this model. Do not judge by it alone: it says *where* the neck is, and `riseK` says whether it matters |
| `densest` 100 A/mm² | Usual for 1 A in 0.3 mm. Fine for a short neck, 10 to 20 K for a long track |
| `riseK` below 10 | Good |
| 10 to 20 | Fine when the air is cool |
| Above 30 | More copper. The board, the parts beside it, and the solder take this temperature too |
| Warming far below the table of widths | Normal: a plane 0.2 mm below spreads the heat, about half of the table value, and a short track cools through its ends |
| One sink has much more drop than the others | It hangs behind a neck or behind another load. Give it its own way from the source |

**The way back is another net.** Ask `b.current("GND", #{ from: "U1", to: "U2", amps: 0.4 })` too, from the load to the source. Whole planes give 1 to 5 mΩ. When it is more, something cuts them. It takes longer, because a plane is a large piece of copper.

**Kelvin connections:** ask a shunt's net from pad to pad and look at the drop between the place where the sense line begins and the pad. Everything above 1 % of the shunt is an error of the measurement.

## b.inductance

How much a pad has in series on its way to ground, for a current that changes fast. No program, and 0.1 to 0.5 s for each pad.

```rhai
// needs: planes
let b = board();
let pin = b.inductance("U1.6", "GND");                 // a supply pin, through all capacitors between the two nets
let one = b.inductance("C1.1", "GND");                 // this capacitor alone, from its pad into the plane
let all = b.inductance("U1", "GND");                   // each pad of the chip
#{
    pin: [pin.nh, pin.tracksNh, pin.viasNh, pin.partsNh, pin.through],
    capacitor: one.nh,
    pads: all.pads.map(|own| [own.from, own.nh]),
    leftOut: pin.leftOut,
}
```

| Ask | How |
|---|---|
| Is this capacitor any good? | The supply pin, `"GND"`. `through` in the answer says which capacitors carry the current, and how much each |
| Is one via enough? | The ground pin, `"GND"`. Then with a second via in a draft |
| The clamp of a line | The pad of the connector, `"GND"`, `#{ through: "D1" }`. An ESD pulse takes this way |
| A snubber | The pin of the switch, `"GND"`, `#{ through: ["R1", "C4"] }` |
| The hot loop of a converter | The input pin, `"GND"`, `#{ through: "C2", to: "U3.4" }`: from pin to pin. `EMCValidator.converter-loop` says it too |

**Judge it: U = L · ΔI / Δt.** The voltage that the supply pin loses, that the clamp adds, or that the switch rings with.

| Where | Good | Act |
|---|---|---|
| Ground pin of a chip into the plane | Below 0.7 nH | Above 1.5 nH: a via beside the pad |
| Supply pin through its capacitor | 1 to 2 nH | Above 3 nH: nearer, wider, its ground via beside its pad |
| Clamp at a connector, its ground side | Below 1 nH | Each nanohenry adds 30 V at 30 A within 1 ns |
| Hot loop of a converter | Below 2 nH | Above 4 nH: a small ceramic at the pins |

- Look at which part is large: `tracksNh` wants a shorter or wider track, `viasNh` a second via or a nearer plane, `partsNh` a smaller package, `poursNh` more copper beside the pad.
- Vias share badly when one is much nearer. A second via right beside the first takes away less than half: they feel each other. Far apart, or one on each side of the pad, they count fully.
- The own inductance of a chip's pins is not in it: add 0.5 to 1 nH for a QFN, 3 to 5 nH for a SOIC. When that is most of it, the board is not the place to improve.
- For ngspice take `nh` as the inductor between the capacitor and the chip, and give the capacitor no `esl` of its own.

## b.heat

```rhai
// needs: elmer
let b = board();
let part = #{ "U2.2": 0.6 };                           // watts, and through which pad they leave
let ask = #{ ambient: 40 };
let now = b.heat(part, ask);

let d = b.draft();
for x in [23.2, 24.0, 24.8] { for y in [3.7, 4.5, 5.3] {
    d.via(#{ net: "GND", at: [x, y], diameter: 0.6, drill: 0.3 });    // not added where there is one already
} }
let more = d.as_board().heat(part, ask);

// What no copper can change: the whole board has to give the watts to the air.
let o = b.outline;
let mean = 0.6 / (10.0 * 2.0 * (o.xMax - o.xMin) * (o.yMax - o.yMin) * 1e-6);
#{ now: now.parts[0].riseK, more: more.parts[0].riseK, mean: mean, leftOut: more.leftOut }
```

The answer: 55 K, 50 K with nine vias in place of four, and 31 K for the whole board. **Split the rise in two:**

1. **Mean of the board = watts / (air · area of both sides).** Only a larger board, moving air, less power, or a case that takes the heat changes it.
2. **The rest is spreading**, from the pad into the board. Copper and vias work on this part alone. Here 24 K were left, and five more vias took 5 K of it.

When the mean alone is too much, do not add vias. Say so.

| Key | Meaning |
|---|---|
| `parts` | For each: `celsius` and `riseK` of the hottest place under it, `meanRiseK`, and with one part `kelvinPerWatt` |
| `hottest` | The hottest place of the board |

**From the board to the chip:** the answer is a temperature *of the board*. Junction = board + watts · θJB. Take θJB or ψJB from the datasheet (junction to board, not θJA: that has a board in it already). Without a value count with 5 to 15 K/W for a package with an exposed pad, and 30 to 60 for small packages without one, and call it a guess.

| Place | Goal |
|---|---|
| Junction | Below 100 to 110 °C in the worst case |
| Board under the part | Below 90 to 100 °C. FR4 takes 130 |
| Electrolytic capacitor | Each 10 K less doubles its life |
| Crystal, reference, sensor, Li-ion cell | Away from the warm place: look at the board temperature there |
| Surface that somebody touches | Below about 60 °C |

**What to put in:**

- **Watts:** linear regulator (VIN − VOUT) · I. MOSFET I² · R · 1.5 when hot, plus the losses of switching. Converter POUT · (1/η − 1), about two thirds in the chip and one third in the coil.
- **The pad that carries the heat**, `"U2.2"`. With the part alone the watts go into all pads evenly by area, and small pads with thin tracks look hotter than they are.
- **All warm parts together** in one map. They heat each other: 0.3 W more on the example board lifted everything by 15 K.
- **`ambient` inside of the case**, 10 to 25 K above the room.
- **`air`** for each side, with radiation: 10 for a board that hangs or stands free, 5 to 7 in a small closed case, 20 to 40 with a fan. When the result decides something, calculate with two values.

**Time:** the answer is what comes after 5 to 10 minutes. A bare board warms with a time constant of about 2.5 minutes. Pulses of seconds stay near the part and are a question for [elmer.md](elmer.md).

## What these answers do not say

- What the chip does when it gets warm: its own current, its limit, its shutdown.
- Neighbouring boards, cables, screws, and a metal case that take heat away.
- The safe operating area of a MOSFET in milliseconds. That is in its datasheet.
- Whether a fuse opens before the copper melts: see [thermal-current](../pcbcraft/knowledge/thermal-current.md).
