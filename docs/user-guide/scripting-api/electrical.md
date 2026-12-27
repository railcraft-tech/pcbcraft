# Electrical values

[Scripting API](README.md)

## parse_value

`parse_value(text)` reads a component value and returns a number in SI units: ohms, farads, henries, volts, watts, amperes, seconds, hertz, or percent. The rules are the same as the electrical validators use:

- `4k7`, `4.7k`, and `4.7 kΩ` are 4700. A bare value is ohms, and `M` is mega.
- `100n`, `100nF`, and `0.1u` are 1e-7 farads. `µ` and `u` are both micro.
- `1/16W` is 0.0625, and `±1%` is 1.
- `5ms` is 0.005, and `10kHz` is 10000.
- Text that is not a value is an error.

```rhai
// A divider from R1 (top) and R2 (bottom) on a 5 V rail.
let rows = parse_csv(export_bom());
let value = |designator| parse_value(rows.find(|row| designator in row.Designator.split(",")).Comment);
let ratio = value.call("R2") / (value.call("R1") + value.call("R2"));
#{ ratio: ratio, out: 5.0 * ratio }
```
