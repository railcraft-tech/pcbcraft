# Circuit

[Scripting API](README.md)

A few parts of the schematic, with what the rest of the world does to them: a source, a cable, a load. [ngspice](https://ngspice.sourceforge.io) calculates what happens, in some 10 to 60 ms. Use it for what no formula of the [tests](../tests.md) covers: how high a voltage goes when a cable is plugged in, how large a current is while capacitors charge, whether an input filter rings.

```rhai
// needs: ngspice, schematic
let s = schematic();
let c = s.circuit(["C2", "C3"]);                    // on +3V3 and GND, with their values
let keeps = #{ "0V": 1, "5V": 0.5, "12V": 0.19, "24V": 0.08 };   // the curve of its datasheet
c.set("C2", #{ keeps: keeps, esr: "4mΩ" });
c.voltage("supply", ["plug", "GND"], #{ step: [0, 5], at: "1us" });
c.resistor("wire", ["plug", "cable"], "50mΩ");
c.inductor("cable", ["cable", "+3V3"], "0.7uH");
let t = c.transient(#{ time: "200us" });
t.signal("+3V3").max                                // 10.5: far above the 5 V
```

**A result is only as good as what the circuit knows.** Each run notes once what it leaves out, such as capacitors without ESR, and other parts on the same nets: see [`c.gaps()`](#gaps). Pass it on together with the number. A capacitor as the schematic has it is not the worst case: as written, the peak above is 8.1 V, and with half of the value 8.6 V. Only [the curve](#keeps) gives 10.5 V.

It needs the program ngspice (`apt install ngspice`, `brew install ngspice`, `pacman -S ngspice`). The variable `NGSPICE` names another one than the one that is installed. A circuit can be made and changed without it.

A `Circuit` is a value: `let other = c;` is a variant that goes its own way. Six circuits that are needed often are in the pcbcraft skill as ready scripts: `hot-plug`, `inrush`, `filter-damping`, `emi-filter`, `pdn`, and `port-events`. Three [test types](../tests.md#types) hold a circuit against limits: `Simulation` over time, `FrequencyResponse` over frequency, and `PortImmunity` when a port is disturbed.

A failing method throws the same map as a tool, a [`ToolError`](ToolError.md), with `tool` set to the member, for example `Circuit.transient`.

## circuit

`circuit()` makes an empty circuit. [`s.circuit(references)`](Schematic.md#circuitreferences-args) makes one with parts of the schematic. Both take `#{ ground: "GND_ISO" }` for the net from which all voltages are counted. That is `GND` when nobody says otherwise.

## Parts

Every part but the MOSFET has two ends: `c.resistor(name, [from, to], value)`. A name is given once. A net is one of the schematic, by its full name or the last part of it, or a new one: any other name makes one.

A value is a number in the SI unit or a text such as `"10uF"`, `"50mΩ"`, or `"100us"`. The unit may be left out: `"10u"`. In place of the value alone, a map says more.

The value of a part of the schematic is read from its field, where more may follow: `10uF 50V`, `4,7k 1%`, `1k 0603`. What can mean two things is an error and not a guess: `1,000`, and a capacitor or an inductor without its unit, such as `0.1`, `104`, or `4R7`. Write the unit into the schematic, or leave the part out and add it by hand.

A resistor, a capacitor, an inductor, and a bead can have `keeps` beside the `value`: the share of it that is left in use, above 0 and up to 1. A part of the schematic then still follows its value there, which another `value` would hide: `c.set("L1", #{ keeps: 0.7 })`.

#### A fuse and a diode of the schematic

Their value does not say what they do: that of a fuse is its rating, and that of a diode is often a part number. So they are taken from the schematic only when somebody says it, in `real` of [`s.circuit`](Schematic.md#circuitreferences-args) or under `schematic` in the file of a test:

| Part | What it needs |
|---|---|
| A fuse, `F1` | `value`, its cold resistance by the datasheet: `#{ value: "0.3Ω" }`. It stays that resistor: it neither gets warm nor opens, and a note says so |
| A diode, `D1` | The keys of [a diode](#diodename-nets-args): `#{ forward: "0.5V", at: "1A" }`. The names of its pins in the schematic, such as `A` and `K`, say which way it conducts. With `both_ways` that does not matter |

They keep the nets that the schematic gives them, and a change there is not missed.

### .resistor(name, nets, value)

`value` in ohms.

### .capacitor(name, nets, value)

| Key | Meaning |
|---|---|
| `value` | Farads |
| `keeps` | What voltage leaves of it: one share, or one for each of several voltages, see [below](#keeps) |
| `esr` | Its resistance. Ceramic 2 to 10 mΩ, polymer 10 to 50 mΩ, aluminium 0.1 to 1 Ω. Without it nothing damps |
| `esl` | Its inductance and that of its connections, about 1 nH |
| `start` | The voltage across it when the time begins |

#### keeps

A ceramic capacitor has 30 to 80 % of its value left at its working voltage, and sometimes less. `keeps: 0.5` is for a voltage that hardly changes. **Where the voltage rises far, the share at the working voltage gives too low a peak.** At a hot plug the capacitor is large in the beginning, so that the current in the cable grows, and small in the end, where this current flows into it. So give it the shares at several voltages, from 0 V to beyond the highest one that comes:

`#{ value: "22uF", keeps: #{ "0V": 1, "5V": 0.5, "12V": 0.19, "24V": 0.08 } }`

Between two points the share is on a straight line, and outside of them it stays as at the nearest one. When the voltage goes beyond the last point, a note says so, over time as well as in `impedance` and `gain`. The sign of the voltage does not matter.

The curve is in the datasheet of the exact order code, or on its page at the manufacturer, as "DC bias": it draws the change, so −81 % is a share of 0.19. The voltage rating and "X7R" do not tell it.

### .inductor(name, nets, value)

`value` in henries, `resistance` of the winding, and `start`, the current in it when the time begins. A cable is an inductor of about 0.7 uH and a resistor of 0.05 to 0.1 Ω for each metre. The inductance does not fall with the current as that of a real one does.

### .bead(name, nets, value)

A ferrite bead. `value` is its impedance at 100 MHz in ohms, as datasheets rate it, and `resistance` that of its winding: `c.bead("FB1", ["VBUS", "VIN"], #{ value: "600R", resistance: "0.4Ω" })`. It counts as a resistor of these ohms with an inductor and 0.6 pF beside it, and has its impedance within a tenth. In the schematic `600R`, `600R@100MHz`, and `FB600R` are read, `0R` is a link in its place, and a part number is not read: give such a bead its ohms with `real` of [`s.circuit`](Schematic.md#circuitreferences-args).

**A bead does far less than this under current.** Two that Analog Devices measured had 15 and 30 % of their inductance left at a fifth of the rated current, and a tenth at half of it, where 100 Ω were 10 Ω ([AN-1368](https://www.analog.com/media/en/technical-documentation/application-notes/AN-1368.pdf)). So give it the share that is left: `c.set("FB1", #{ keeps: 0.15 })`, or in the file of a test `"schematic": { "FB1": { "keeps": 0.15 } }`. A discharge or a surge brings more than the rated current, so look at the circuit without the bead as well: `c.without(["FB1"])`.

The inductance is estimated from the one impedance. Most beads have one to two times as much, and some a third of it. When it matters, read three values from the curve in the datasheet, and describe an inductor, a resistor, and a capacitor between the same nets: X / 2πf where the bead is a coil, the highest R, and 1 / 2πfX where it is a capacitor. With a small ceramic capacitor behind it a bead rings at some MHz, and there the calculated peak is higher than a real one.

### .diode(name, nets, args)

It conducts from the first net to the second.

| Key | Meaning |
|---|---|
| `forward`, `at` | The forward voltage, and at which current. Needed, but for a clamp with `both_ways` |
| `breakdown` | In reverse it conducts from this voltage on: a clamp or Zener diode |
| `clamp`, `clamp_at` | The voltage it has in reverse at the current `clamp_at`, from the datasheet of a clamp |
| `both_ways` | `true` for a clamp that breaks down forwards as it does in reverse, such as an SMF24CA |
| `capacitance` | Farads between its ends |

Above `clamp_at` the voltage goes on in a straight line, and nobody knows whether that is so. The tests [say when it matters](../tests/Simulation.md#what-nobody-knows). A script has to ask itself: `-t.signal("I(D1)").min` is the largest current in reverse.

`c.diode("D1", ["GND", "VIN"], #{ forward: 0.9, at: 1, breakdown: 26.7, clamp: 38.9, clamp_at: 15.4 })` is a clamp of 24 V.

### .mosfet(name, nets, args)

`nets` is a map, so that nothing gets mixed up: `#{ drain: "OUT", gate: "G", source: "VIN" }`. All values are above 0, also those that the datasheet of a P-channel gives with a minus.

| Key | Meaning |
|---|---|
| `channel` | `"n"` or `"p"` |
| `threshold` | The gate voltage from which on it conducts, V<sub>GS(th)</sub> |
| `resistance`, `at` | R<sub>DS(on)</sub>, and the gate voltage at which the datasheet gives it |
| `ciss`, `crss` | The capacitances of the gate. Without them it switches at once |
| `body` | The forward voltage of its body diode at 1 A, 0.8 V by default |

The current counts from the drain to the source, so in a P-channel that feeds a load it is below 0. `t.energy("Q1")` is the heat in it: compare it with the safe operating area for the time that it takes.

```rhai
// needs: ngspice
let c = circuit();                                  // a load switch that charges 470 uF slowly
c.voltage("battery", ["VBAT", "GND"], 12);
c.capacitor("C1", ["OUT", "GND"], #{ value: "470uF", esr: "0.1Ω" });
c.resistor("load", ["OUT", "GND"], "1k");
c.mosfet("Q1", #{ drain: "OUT", gate: "G", source: "VBAT" },
    #{ channel: "p", threshold: "1.8V", resistance: "30mΩ", at: "10V", ciss: "1.5nF", crss: "150pF" });
c.resistor("R1", ["VBAT", "G"], "100k");
c.resistor("R2", ["G", "EN"], "22k");
c.capacitor("C2", ["G", "OUT"], #{ value: "100nF", esr: "1k" });
c.voltage("switch", ["EN", "GND"], #{ step: [12, 0], at: "1ms" });
let t = c.transient(#{ time: "20ms" });
print(t.signal("I(Q1)").min);                       // -1.85 A
print(t.energy("Q1"));                              // 0.033 J, as much as C1 has in the end
t.chart(["OUT", "G", "I(Q1)"])
```

It is good for how a switch turns on, for inrush, and for protection against reverse polarity. It is not good for switching losses of a converter: the real capacitances are several times larger at a low voltage, and between off and on the current is only estimated.

### .voltage(name, nets, value)

A voltage between the nets, positive at the first one. It has no resistance of its own. It has one of these forms:

| Key | Over time |
|---|---|
| `value` | Always the same |
| `step: [from, to]` | From one value to the other at the time `at`, 0 by default, within `rise`, 10 ns by default |
| `points: [[time, value], ...]` | Straight lines between these points |
| `pulse: [low, high]` | High for `width` in every `period`, from `at` on, with edges of `rise`. `width` is half of the period by default |

### .current(name, nets, value)

A current from the first net through the source to the second, in the same forms. `["VIN", "GND"]` is a load that takes it. A load that jumps is `#{ step: ["0.1A", "1A"], at: "50us", rise: "1us" }`.

### .load(name, nets, args)

A load that takes the same `power` at each voltage, as a converter does. Below `above`, its undervoltage lockout, it is a resistor. Both are needed: `#{ power: "6W", above: "8V" }`.

### .set(name, changes)

Changes some arguments of a part. The others stay, and `()` takes one away: `c.set("C1", #{ esr: () })`. A source that gets another form over time loses the arguments of the old one.

### .remove(name)

Takes a part out.

### .without(names)

Another circuit, as if the filter made of these parts had never been put in: a coil, a bead, or a resistor in the line is a piece of wire of 1 mΩ, and a capacitor, or a resistor to the ground, is gone. Compare the two to see what the filter does: `c.without(["L1", "C1"]).gain("noise", "OUT", args)`. A source, a diode, a MOSFET, or a load cannot be left out like this.

### .disturb(nets, args)

Puts the generator of a disturbance between two nets, the port and the one where the current goes back: `let look = c.disturb(["VIN", "GND"], #{ kind: "surge", level: "500V", supply: "24V" })`. The answer says how long to look: `c.transient(#{ time: look.time, step: look.step })`. It begins at the time 0.

| `kind` | Keys |
|---|---|
| `dip` | `for`, and `to`, 0 V by default, or `open: true` for a supply that is cut off, so that nothing flows back into it. It needs `supply` |
| `esd` | `level` |
| `surge` | `level`, and `ohms`: 2 between the lines of a supply, 12 to the earth, 42 on a line of signals |
| `burst` | `level`, `pulses`, 75 by default as in a whole burst, `every`, `10us` by default, and `coupling`, the capacitance through which it comes: 33 nF into a supply and 100 pF into a signal by default |

`supply` and `supply_ohms` feed the port, and `turned: true` gives a pulse the other sign. With `time` you look for longer than the event itself takes, for example when a capacitor behind a resistor is still being charged. The waveforms are those of the standards, and no result proves that a product passes. The current out of the supply is `I(event feed)`.

## What is in it

### .parts

Every part: `name`, `kind`, `nets` as they were given with their full names, and its arguments. Values from the schematic are numbers.

### .nets

The nets that its parts are on.

### .gaps()

What the circuit leaves out, as an array of texts:

```text
capacitance as written, without what is lost under voltage: C3
no ESR: C3
no winding resistance: cable
on +3V3 but not in the circuit: U1, U2
on +3V3 but in the circuit only on other nets: D4
```

The last line is about a part that you described by hand behind something else, such as the inductance of its own pins. It is recognized by its name: `D4`, or a longer one such as `D4 leads`. Compare the nets that you gave it with those in the schematic.

### .netlist(args)

What ngspice gets for `transient` with the same arguments, for a look or for another program. Nets and parts are numbered in it.

## Asking it

### .transient(args)

Voltages and currents over `time`, as a [`Transient`](Transient.md). The sources have their first value for a long time before it begins, so everything has come to rest. When a part has a `start`, there is no time before: every other capacitor is empty then, and no current flows.

`step` is the longest step of the calculation, a thousandth of `time` by default. ngspice takes shorter ones where something happens. Choose `time` as some ten times what you expect: 10 periods of a ringing, 5 time constants.

### .impedance(net, args)

The impedance between a net and the ground, or between two nets, `c.impedance(["A", "B"], ...)`, over the frequencies `from` to `to`, with `points` in each decade, 30 by default:

```rhai
// needs: ngspice
let c = circuit();
c.voltage("supply", ["in", "GND"], 12);
c.inductor("L1", ["in", "VIN"], #{ value: "2.2uH", resistance: "30mΩ" });
c.capacitor("C1", ["VIN", "GND"], #{ value: "5uF", esr: "5mΩ" });
let z = c.impedance("VIN", #{ from: "1kHz", to: "10MHz", points: 100 });
print(`${z.max.ohm} ohm at ${z.max.hz} Hz`);          // 12.5 ohm at 48 kHz: it rings
c.capacitor("C2", ["VIN", "GND"], #{ value: "47uF", esr: "0.5Ω" });
c.impedance("VIN", #{ from: "1kHz", to: "10MHz" }).max.ohm
```

The answer has `max`, `min`, and `points`, each with `hz`, `ohm`, and `degrees`. A sharp peak lies between two points when there are few of them. [`chart`](chart.md) draws them. Sources count with their last value and have no impedance (a voltage) or an endless one (a current).

A capacitor with a share for each voltage counts as it is at the voltage that it has when everything is at rest. So the circuit needs its supply, with its voltage. Without any voltage in it the call is an error, and a note names a capacitor that has none across it, because all of its capacitance counts then. This is the same for `gain`.

### .gain(source, net, args)

How much of a voltage source arrives at a net, over the same arguments: `max`, `min`, and `points`, each with `hz`, `db`, and `degrees`. 0 dB is all of it. `g.points.find(|p| p.db < g.points[0].db - 3.0).hz` is the corner of a low-pass filter.

## When there is no answer

A run is an error, and never a number that looks right, when

- nothing is on the ground net, or no direct current can reach a net: only capacitors are on it,
- voltage sources and inductors without resistance make a loop,
- ngspice finds no voltages to begin with, or does not come to the end of the time.
