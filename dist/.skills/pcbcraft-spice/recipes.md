# Circuits to start from

Each block is a complete script: run it with `script_run`, look whether you get the numbers named here, and then put in your own values. Four of them do with a `Circuit`. The others need a netlist, because a `Circuit` has no line, no transistor of that kind, no op-amp, and no coupled coils.

| Question | Section |
|---|---|
| Does this line need a resistor at the driver? | [A fast line](#a-fast-line-and-its-series-resistor) |
| Does the transistor hold the relay, and what does the coil do when it opens? | [Relay](#a-transistor-that-switches-a-relay) |
| Is a transistor fast enough as a level shifter? | [Switching time](#how-fast-a-transistor-lets-go) |
| Is the op-amp fast enough for the filter? | [Filter](#an-active-filter-with-a-real-op-amp) |
| May this capacitor hang at the output of an op-amp? | [Phase margin](#a-capacitor-at-the-output-of-an-op-amp) |
| Which gate resistor stops the ringing? | [Gate](#ringing-at-a-gate) |
| How high does the switch node go because of the leakage of a transformer? | [Transformer](#a-transformer-with-leakage) |
| Does it matter that the plane has a gap here? | [A spot on the board](#a-spot-on-the-board-as-a-coil) |
| Are the capacitors of this supply enough for the load step? | [Supply](#a-supply-and-its-load-step) |

## A fast line and its series resistor

*Question: 120 mm of track, a driver with edges of 1 ns, one receiver. Which resistor?*

Take the line from the board, not from a table. [pcbcraft-fields](../pcbcraft-fields/SKILL.md) says more about it:

```rhai
// needs: elmer
let own = board().impedance("CLK");
#{ z0: own.ohms, delay_ps: own.lengthMm * own.psPerMm }
```

The driver is a voltage with a resistance. From the datasheet: R = V<sub>OL</sub> / I<sub>OL</sub>, for example 0.4 V at 8 mA is 50 Ω at worst. A strong output has 10 to 20 Ω. Its IBIS file has the exact curve.

```rhai
// needs: ngspice
let z0 = 50;
let delay = 740;                                    // ps: 120 mm of 6.15 ps each
let out = #{};
for r in ["0.01", "22", "33", "47"] {
    let own = spice_run(#{ signal: ["v(rx)"], netlist: `
        VS src 0 PULSE(0 3.3 1n 1n 1n 20n 50n)
        RO src a 15
        RS a tx ${r}
        T1 tx 0 rx 0 Z0=${z0} TD=${delay}p
        CL rx 0 5p
        .tran 20p 45n
    ` });
    let rx = own.analyses[0].signals["v(rx)"];
    out[r] = #{ max: rx.max, min: rx.min };         // 0.01: 5.2 and -1.9 V, 22: 3.8, 33: 3.4, 47: 3.3
}
out
```

**Read it:** without a resistor the receiver sees 5.2 V and −1.9 V on a 3.3 V supply. That is beyond the absolute maximum of most inputs (supply + 0.3 to 0.5 V, and −0.3 to −0.5 V). In a real chip the protection diodes conduct then: the peak is lower, and the current goes into the supply. Driver plus resistor equal to Z0 (15 + 35 Ω) is the goal. **33 Ω is enough**: 3 % overshoot is nothing.

- **How short is short?** The same netlist without a resistor, at an edge of 1 ns: 3.5 V with 10 mm of track, 3.7 V with 20 mm, 4.5 V with 50 mm. So a strong driver wants its resistor above about 20 mm for each nanosecond of edge. A weak one of 50 Ω brings the resistor along.
- Several receivers along the line: one `T` for each piece, and look at each receiver. Those in the middle see a step at half of the voltage. When that lasts longer than the input allows, a clock counts twice.
- `T` has no loss and no neighbour. A gap in the plane is not in it either.

## A transistor that switches a relay

*Question: 12 V relay, 400 Ω and 0.7 H, switched by a BC817 from a 3.3 V pin through 1 kΩ.*

```rhai
// needs: ngspice
let clamps = #{
    diode: "D1 c vcc DF",
    zener: `D1 c m DF
            DZ vcc m DZ12`,
    none: "",
};
let out = #{};
for name in clamps.keys() {
    let own = spice_run(#{ signal: ["v(c)"], netlist: `
        VCC vcc 0 12
        VIN in 0 PULSE(0 3.3 1m 100n 100n 50m 200m)
        RB  in b 1k
        Q1  c b 0 BC817
        L1  vcc r 0.7
        RL  r c 400
        CC  c 0 100p
        ${clamps[name]}
        .model BC817 NPN(IS=3e-14 BF=250 VAF=100 IKF=0.5 RB=5 RC=0.3 CJE=40p CJC=10p TF=600p)
        .model DF D(IS=3e-9 N=1.75 RS=0.6 CJO=2p)
        .model DZ12 D(IS=1e-14 BV=12 RS=2 CJO=50p)
        .options noinit
        .tran 10u 80m
        .control
        run
        meas tran on FIND v(c) AT=50m
        meas tran base FIND i(vin) AT=50m
        meas tran release TRIG AT=51m TARG i(l1) VAL=5m TD=51m FALL=1
        .endc
    ` });
    out[name] = #{ peak: own.analyses[0].signals["v(c)"].max, measured: own.printed };
}
out
```

| | Peak at the collector | Until the coil has only 5 mA left |
|---|---|---|
| Diode | 12.8 V | 2.7 ms |
| Diode and 12 V Zener | 25 V | 1.0 ms |
| Nothing | 2500 V | |

**Read it:**

- `on` is 0.08 V with 30 mA in the collector and 2.6 mA in the base. That is a **forced gain of 12**: safely saturated. Above 0.3 V, or with a forced gain above 20 to 30, take a smaller base resistor. The gain of the datasheet does not hold in saturation.
- 2500 V is not true, and still the right answer. The model has no breakdown. A real transistor breaks down at 50 to 80 V and takes the energy of the coil, ½·L·I² = 0.3 mJ, each time. **A voltage that no part can stand means: something that conducts is missing**, in the netlist or on the board.
- The diode makes the contact open more slowly. Take the Zener when the contact switches much current, and then count supply + Zener + 1 V at the transistor.

## How fast a transistor lets go

*Question: does an NPN with a pull-up carry a serial line of 1 Mbaud from 3.3 V to 5 V?*

Commands between `.control` and `.endc` change a part and run again. What `meas` finds is under `printed`:

```rhai
// needs: ngspice
let own = spice_run(#{ signal: ["v(c)"], netlist: `
    VCC vcc 0 5
    VIN in 0 PULSE(0 3.3 1u 10n 10n 5u 20u)
    RB  in b 4.7k
    Q1  c b 0 BC847
    RC  vcc c 1k
    CL  c 0 50p
    .model BC847 NPN(IS=1.8e-14 BF=290 VAF=80 RB=10 CJE=13p CJC=4p TF=400p TR=50n BR=5)
    .options noinit
    .tran 5n 12u
    .control
    foreach r 1k 4.7k 22k
      alter RB = $r
      run
      meas tran late TRIG v(in) VAL=1.65 FALL=1 TARG v(c) VAL=2.5 RISE=1
    end
    .endc
` });
own.printed                                         // late = 4.2e-07, 4.4e-07, 5.3e-07
```

**Read it:** the output rises 0.4 to 0.5 µs after the input falls, whatever the base resistor. A bit at 1 Mbaud is 1 µs long, so half of it is gone: **no**. At 115200 baud a bit is 8.7 µs: yes. The delay is the charge in a saturated transistor (`TR`) and the pull-up with its load. A MOSFET has no such charge, and a level shifter chip needs 10 ns.

`TR` stands for the storage time of the datasheet, and many models leave it out. Then the same netlist promises 0.05 to 0.25 µs. **A model answers only the questions that somebody made it for.**

## An active filter with a real op-amp

*Question: a low-pass of second order at 10 kHz should take 80 dB from the noise of a converter at 1 MHz. Is an op-amp with 1 MHz enough?*

```rhai
// needs: ngspice
let out = #{};
for gbw in ["1Meg", "10Meg"] {
    let own = spice_run(#{ signal: ["v(out)"], points: 400, netlist: `
        V1 in 0 AC 1
        R1 in a 10k
        R2 a p 10k
        C1 a out 2.25n
        C2 p 0 1.125n
        XU1 p out out opamp
        .subckt opamp plus minus out
        G1 0 x plus minus 0.1
        RP x 0 1Meg
        CP x 0 {0.1/(6.2832*${gbw})}
        E1 y 0 x 0 1
        RO y out 100
        .ends
        .ac dec 50 100 100Meg
    ` });
    let s = own.analyses[0].signals["v(out)"];
    let db_at = |hz| 20.0 * s.points.find(|p| p[0] >= hz)[1].log(10.0);
    out[gbw] = #{ corner: s.points.find(|p| p[1] < 0.707)[0], db_100k: db_at.call(1e5), db_1M: db_at.call(1e6), db_10M: db_at.call(1e7) };
}
out
```

**Read it:** both have their corner at 10 kHz and −40 dB at 100 kHz, as the formula says. At 1 MHz the formula promises −80 dB. The slow op-amp gives **−43 dB** and the fast one −60 dB, and at 10 MHz both are back at −40 to −43 dB. Above its bandwidth an op-amp holds its output no longer, and the signal walks through C1 around it, against the output resistance of 100 Ω. The cure is not a better op-amp but a plain RC in front of the filter, or a filter with inverting input (multiple feedback).

The subcircuit `opamp` is the smallest one that is worth something: open-loop gain 100 dB, one pole, an output resistance. It has **no supply, no offset, no slew rate, no noise**, and its output goes to 1000 V without a word. So also check by hand:

- slew rate: 2π · f · peak voltage. 1 V at 100 kHz needs 0.63 V/µs,
- output swing and input range at the lowest supply,
- offset times gain for direct voltages.

## A capacitor at the output of an op-amp

*Question: an op-amp of 1 MHz buffers a reference. 100 nF hang at its output. Does it oscillate?*

The gain of the loop tells. A huge coil closes the loop for direct voltage alone, and a huge capacitor feeds in the signal:

```rhai
// needs: ngspice
let out = #{};
for riso in ["0.01", "10", "47"] {
    let own = spice_run(#{ signal: ["v(out)"], points: 2000, netlist: `
        VP plus 0 1.65
        XU1 plus minus out opamp
        RISO out load ${riso}
        CL load 0 100n
        LB out minus 1G
        CB minus drive 1k
        VT drive 0 AC 1
        .subckt opamp plus minus out
        G1 0 x plus minus 0.1
        RP x 0 1Meg
        CP x 0 15.9n
        E1 y 0 x 0 1
        RO y out 100
        .ends
        .ac dec 100 100 10Meg
    ` });
    let cross = own.analyses[0].signals["v(out)"].points.find(|p| p[1] < 1.0);
    out[riso] = #{ hertz: cross[0], margin: cross[2] };     // degrees: 7, 47, 86
}
out
```

**Read it:** the phase margin is what is left of the 180° of the inverting input where the gain of the loop falls below 1. Here `degrees` is that number. 7° means a ringing that hardly ends: a step overshoots by 80 %. With 10 Ω between the output and the capacitor it is 47° and 22 %, with 47 Ω it is calm. **Goal: 60°, at least 45°**, and then half and twice of each value that is a guess.

The resistor lies outside the loop, so the voltage at the capacitor falls with the load. Many reference and regulator chips are made for a capacitor and say which ESR they want: then their datasheet decides, because this simple op-amp is not their inside.

## Ringing at a gate

*Question: 12 V driver, 30 mm of track above a plane, MOSFET with 1.5 nF. Which gate resistor?* A `Circuit` can do it:

```rhai
// needs: ngspice
let out = #{};
for r in ["0.01Ω", "2.2Ω", "4.7Ω", "10Ω"] {
    let c = circuit();
    c.voltage("driver", ["drv", "GND"], #{ step: [0, 12], at: "20ns", rise: "5ns" });
    c.resistor("inside", ["drv", "a"], "1.5Ω");         // of the driver
    c.resistor("Rg", ["a", "b"], r);
    c.inductor("loop", ["b", "G"], #{ value: "10nH", resistance: "10mΩ" });
    c.capacitor("gate", ["G", "GND"], #{ value: "1.5nF", esr: "1Ω" });
    let t = c.transient(#{ time: "300ns" });
    out[r] = #{ top: t.signal("G").max, amps: t.signal("I(Rg)").max, on_after: t.crossings("G", 10.8)[0].time - 20e-9 };
}
out                                                     // top: 14.1, 12.0, 12.0, 12.0 V
```

**Read it:** √(L/C) is 2.6 Ω. It rings while all resistors together (driver, gate resistor, gate) are below about twice that. The sum is 2.5 Ω without a gate resistor: 14.1 V. With 2.2 Ω it is calm, at a peak of 1.7 A and on after 14 ns. More resistance only makes it slower: 43 ns with 10 Ω. So 2.2 Ω for the edge, and more only when the edge is too fast for the emissions.

- The loop is track *and* way back: 0.3 nH/mm above a plane that is 0.2 mm away, 0.8 to 1 nH/mm without one. Halve the loop before you raise the resistor.
- The limit for the gate is mostly ±20 V, for logic-level parts often ±12 or ±8 V.
- The Miller capacitance is not in here. When the drain moves fast, it pushes current into the gate that is off. Then take `c.mosfet` with `ciss` and `crss`.

## A transformer with leakage

*Question: flyback converter, 24 V in, 20 µH, 4 : 1, coupling 0.98. What does the switch have to stand?*

```rhai
// needs: ngspice
let clamps = #{
    none: "",
    rcd: `DC d c DF
          RC c vin 4.7k
          CC c vin 10n`,
};
let out = #{};
for name in clamps.keys() {
    let own = spice_run(#{ signal: ["v(d)", "i(lp)"], netlist: `
        VIN  vin 0 24
        VG   g 0 PULSE(0 5 0 20n 20n 2u 5u)
        LP   vin d 20u
        LS   0 s 1.25u
        K1   LP LS 0.98
        S1   d 0 g 0 SW
        COSS d 0 100p
        D1   s out DS
        CO   out 0 100u IC=5
        RL   out 0 5
        ${clamps[name]}
        .model SW SW(VT=2.5 VH=0.5 RON=50m ROFF=1Meg)
        .model DS D(IS=1e-6 N=1.05 RS=20m CJO=200p)
        .model DF D(IS=3e-9 N=1.75 RS=0.6 CJO=2p)
        .options noinit
        .tran 5n 150u uic
    ` });
    let s = own.analyses[0].signals;
    out[name] = #{ drain: s["v(d)"].max, amps: s["i(lp)"].max };
}
out
```

**Read it:** supply plus four times the output is about 50 V, and a simple formula ends there. **260 V** come out without a clamp, because the leakage gives its energy to the 100 pF of the switch. Check it: the leakage is (1 − k²) · 20 µH = 0.8 µH, and I · √(L/C) is 2.5 A · 89 Ω = 220 V on top. With the clamp it is **86 V**, and the price is heat in the resistor of 4.7 kΩ: (86 − 24)² / 4700 = 0.8 W. That is more than the energy of the leakage alone, ½ · 0.8 µH · 2.5² · 200 kHz = 0.5 W, because some of the useful energy goes the same way.

- `K1 LP LS 0.98` couples two coils. The dot is at the first node of each. The turns go as the root of the inductances: √(20 / 1.25) = 4.
- **Measure the leakage or take it from the datasheet**: the coupling is the value that decides, and nobody knows it from a drawing. 0.98 is usual for a small wound transformer, 0.995 for an interleaved one.
- The core does not saturate here. Compare the peak current with the datasheet.
- A common-mode choke is the same: two equal coils and `K`. What it leaves for a signal between the wires is the leakage, 2 · L · (1 − k).

## A spot on the board as a coil

*Question: a clock crosses a gap in its plane. Does that matter?* A field gives the extra delay; here `b.fields` says 80 ps with the gap and 56.5 ps with `solid: true`, on 50 Ω. How to get there is in [pcbcraft-fields](../pcbcraft-fields/SKILL.md).

- A gap or a neck is a coil in series: **L = 2 · Z0 · extra delay** = 2 · 50 · 23.5 ps = 2.35 nH.
- A pad, a via, or a stub is a capacitor to ground: **C = 2 · extra delay / Z0**.
- **The share of an edge that comes back is the extra delay divided by the rise time.** That often answers the question already.

```rhai
// needs: ngspice
let nh = 2.0 * 50.0 * (80.0 - 56.5) * 1e-3;
let out = #{};
for rise in ["1ns", "300ps", "100ps"] {
    let c = circuit();
    c.voltage("driver", ["src", "GND"], #{ step: [0, 2], at: "1ns", rise: rise });
    c.resistor("line_in", ["src", "in"], 50);           // 1 V arrives
    c.inductor("gap", ["in", "out"], #{ value: nh * 1e-9, resistance: "1mΩ" });
    c.resistor("line_out", ["out", "GND"], 50);
    let t = c.transient(#{ time: "4ns", step: "1ps" });
    out[rise] = t.signal("in").max - 1.0;                // 0.023, 0.078, 0.23
}
out
```

**Read it:** 2 % of an edge of 1 ns come back, 8 % at 300 ps, and 23 % at 100 ps. For the clock of a flash memory the gap does not matter as a reflection. For a link of 5 Gbps it does.

The coil knows only what comes back. A gap also radiates and couples into other tracks that cross it, and that is the better reason to close it. The [pcbcraft-fields](../pcbcraft-fields/SKILL.md) skill shows how to see it.

## A supply and its load step

*Question: 3.3 V may move by 5 %. A chip takes 0.5 A at once. Are the capacitors enough?*

The goal is one number: **target impedance = allowed ripple / current step** = 0.165 V / 0.5 A = 0.33 Ω, from the frequency at which the regulator gives up to the one that the step contains.

```rhai
// needs: ngspice
fn supply(bulk) {
    let c = circuit();
    c.voltage("regulator", ["reg", "GND"], 3.3);
    c.inductor("loop", ["reg", "out"], #{ value: "0.3uH", resistance: "10mΩ" });
    if bulk { c.capacitor("C1", ["out", "GND"], #{ value: "47uF", esr: "80mΩ", esl: "2nH" }); }
    c.capacitor("C2", ["out", "GND"], #{ value: "5uF", esr: "4mΩ", esl: "1nH" });
    c.inductor("track", ["out", "chip"], #{ value: "3nH", resistance: "10mΩ" });
    c.capacitor("C3", ["chip", "GND"], #{ value: "80nF", esr: "15mΩ", esl: "0.7nH" });
    c
}
let out = #{};
for bulk in [false, true] {
    let c = supply(bulk);
    let low = c.impedance("chip", #{ from: "1kHz", to: "2MHz", points: 100 }).max;
    let high = c.impedance("chip", #{ from: "2MHz", to: "20MHz", points: 100 }).max;
    c.current("load", ["chip", "GND"], #{ step: ["0A", "0.5A"], at: "10us", rise: "100ns" });
    let v = c.transient(#{ time: "200us" }).signal("chip");
    out[if bulk { "with C1" } else { "without" }] = #{ low: low, high: high, min: v.min, max: v.max };
}
out
```

| | Highest below 2 MHz | Highest above | Chip sees |
|---|---|---|---|
| Ceramics alone | **4.2 Ω** at 130 kHz | 1.4 Ω at 8 MHz | 3.17 to 3.40 V |
| With 47 µF, 80 mΩ | 0.12 Ω at 49 kHz | 1.2 Ω at 9 MHz | 3.26 to 3.30 V |

**Read it:**

- Each peak is an **anti-resonance**: a coil on one side and a capacitor on the other. 130 kHz is the output of the regulator (0.3 µH) with 5 µF. More ceramics move that peak and make it no lower. The *resistance* of the electrolytic takes it away.
- One step touches a peak once, and 4.2 Ω did not mean 2 V here. A load that comes back in the rhythm of the peak, such as a radio or a motor, builds it up to nearly current step times impedance. So judge by the impedance, not by one step.
- 8 MHz is C3 against 3 nH of track. A step with a rise of 100 ns has little there. With one of 5 ns it would count: then put C3 at the pins, or take a second one.
- The regulator is a guess: a voltage behind a coil. L ≈ output resistance without control / (2π · bandwidth of the control loop). When its datasheet shows the answer to a load step, choose the coil so that you get that picture without your capacitors changed.
