# Transient

[Scripting API](README.md)

Voltages and currents over time, from [`c.transient(...)`](Circuit.md#transientargs). It keeps the curves and answers questions about them, so a script does not have to go through the points.

```rhai
// needs: ngspice
let c = circuit();
c.voltage("V1", ["in", "GND"], #{ step: [0, 12] });
c.resistor("R1", ["in", "out"], "10Ω");
c.capacitor("C1", ["out", "GND"], #{ value: "470uF", esr: "0.1Ω" });
let t = c.transient(#{ time: "50ms" });
print(t.signal("I(R1)").max);                       // 1.19 A at the beginning
print(t.crossings("out", "10.8V")[0].time);         // 90 % after 10.8 ms
t.energy("R1")                                      // 0.0335 J, whatever its resistance
```

A signal is one of these:

| Signal | Meaning |
|---|---|
| `"VIN"` | The voltage of a net against the ground |
| `["VIN", "OUT"]` | The voltage of the first net against the second |
| `"I(L1)"` | The current into the first end of a part and out of the second. A voltage source that supplies has one below 0 |

Times are seconds, as a number or a text such as `"10us"`. Numbers have six digits, which is more than the values of parts deserve.

### .time

The end of the time.

### .signal(name)

A map with `max`, `maxAt`, `min`, `minAt`, `mean`, `rms`, `first`, and `last`. `t.signal(name, #{ from: "1ms", to: "2ms" })` looks at a part of the time, for example after a start. For a fuse, I²t is `rms * rms * t.time` of its current.

### .at(name, time)

The value at one time.

### .crossings(name, level)

When the signal goes through a level, as an array of `#{ time, rising }`. It is empty when it never does.

### .energy(part)

What a part takes in during the whole time, in joules. It is below 0 for what gives energy.

### .points(name)

The curve as pairs `[time, value]`, about 200 of them, or as many as `t.points(name, count)` says. The highest and the lowest value of each stretch are among them, so no peak gets lost.
