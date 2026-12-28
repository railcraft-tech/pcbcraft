# chart

[Scripting API](README.md)

`chart(lines)` draws lines over each other and returns an [`Image`](Image.md). Use it to compare variants of a circuit, or to see an impedance over frequency. For the signals of one simulation, [`t.chart(...)`](Transient.md#chartsignals) is shorter.

A line is a map with a `name` and `points`, an array of `[x, y]`:

```rhai
// needs: ngspice
fn impedance(damping) {
    let c = circuit();
    c.voltage("supply", ["in", "GND"], 12);
    c.inductor("L1", ["in", "VIN"], #{ value: "2.2uH", resistance: "30mΩ" });
    c.capacitor("C1", ["VIN", "GND"], #{ value: "5uF", esr: "5mΩ" });
    if damping { c.capacitor("C2", ["VIN", "GND"], #{ value: "47uF", esr: "0.5Ω" }); }
    let z = c.impedance("VIN", #{ from: "1kHz", to: "10MHz", points: 100 });
    z.points.map(|p| [p.hz, p.ohm])
}
let lines = [
    #{ name: "C1 alone", points: impedance(false) },
    #{ name: "with C2", points: impedance(true) },
];
chart(lines, #{ x: "Frequency, Hz", y: "Impedance, ohm", log: "xy" })
```

`chart(lines, args)` takes a map with any of these:

| Key | Meaning |
|---|---|
| `x`, `y` | The names of the axes, with the unit after a comma: `"Time, s"`. Points are in the unit without a prefix, and the axis finds one: 0.00005 with `s` is shown as 50 µs |
| `log` | The axes that go in decades: `"x"`, `"y"`, or `"xy"` |
| `levels` | Limits to draw as dashed lines, by name: `#{ "allowed": 0.5 }` |
| `title` | A text above it |

All lines of a chart are counted in the same unit. For volts and amperes make two charts, or let `t.chart` put them under each other. More than 8 lines cannot be told apart and are refused.

The highest and the lowest point of a line have a label when the line does not begin or end there.
