# openEMS by hand: openems_run

**The last resort.** `b.fields` writes its input from the board and measures two ports. `openems_run` runs an `.xml` that you wrote. Use it for what `b.fields` does not answer: a third port, crosstalk, a shield, a slot that radiates, an antenna.

**Start with the input of `b.fields`**, not with an empty file. `run: false` returns it as `xml`, with the copper, the layers, the grid, and two ports. Then add or replace what you need.

## A complete example

*How much of a signal on one line of a pair gets into the other one, when both end in 50 Ω?*

```rhai
// needs: openems
let b = board();
let xml = b.fields("USB_P", #{ from: "J1.3", to: "U1.2", hertz: "8GHz", run: false }).xml;

// A resistor of 50 ohms between USB_N and the plane below, and a voltage probe on it.
fn end(name, x, y) {
    let box = `<P1 X="${x}" Y="${y}" Z="1.275"/><P2 X="${x}" Y="${y}" Z="1.485"/>`;
    `<LumpedElement Name="r_${name}" Direction="2" Caps="1" R="50"><Primitives><Box Priority="5">${box}</Box></Primitives></LumpedElement>
     <ProbeBox Name="${name}" Number="0" Type="0" Weight="-1" NormDir="-1"><Primitives><Box Priority="0">${box}</Box></Primitives></ProbeBox>`
}
xml.replace("</Properties>", end("near", 3.0, 9.805) + end("far", 31.0, 9.805) + "</Properties>");

let hertz = [0.5e9, 1e9, 2.5e9, 5e9];
let run = openems_run(#{ xml: xml, hertz: hertz, seconds: 280 });
print(run.ended);

let out = [];
for i in 0..hertz.len() {
    let at = |name| run.probes[name].spectrum[i];
    let real = |p| p.magnitude * p.degrees.to_radians().cos();
    let imaginary = |p| p.magnitude * p.degrees.to_radians().sin();
    // What port 1 sends into the line: half of U + 50 I.
    let u = at.call("ut1");
    let c = at.call("it1");
    let sent = hypot(real.call(u) + 50.0 * real.call(c), imaginary.call(u) + 50.0 * imaginary.call(c)) / 2.0;
    let db = |name| 20.0 * (at.call(name).magnitude / sent).log(10.0);
    out.push(#{ GHz: hertz[i] / 1e9, through: db.call("ut2"), near: db.call("near"), far: db.call("far") });
}
out
```

It takes about a minute. On this pair, with a gap of 0.15 mm over 28 mm, the neighbour gets −12 dB at its near end at 1 GHz, and −11 dB at the far end at 5 GHz. For the two lines of a pair that is intended. Between two separate signals, −40 dB is a goal and −25 dB is often accepted: at 0.15 mm they would be far too close.

## What a run says

| Key | Meaning |
|---|---|
| `ended` | How it stopped. **"end-criteria … reached" is good.** "max. number of timesteps" means that the pulse was still on its way: the spectrum is wrong |
| `cells`, `stepSeconds` | Size of the grid, and the time step that its smallest cell forces |
| `probes` | For each: `samples`, `toSeconds`, `peak`, and with `hertz` the `spectrum` with `magnitude` and `degrees` |
| `messages` | Warnings. "Unused primitive" means that a shape lies outside of the grid or between its lines, so **it is not there** |

**S-parameters** come from the voltage U and the current I of a port with the resistance R: sent a = (U + R·I) / 2, returned b = (U − R·I) / 2. S11 = b1 / a1, S21 = b2 / a1. A port that only has a resistor has no sent part, so b is its voltage. One run excites one port and gives one column of S. The result in decibels is read as in [signals.md](signals.md).

## The input

| Element | Says |
|---|---|
| `FDTD` | `NumberOfTimesteps` as the limit, `endCriteria` 1e-5 for −50 dB of energy, `f_max` |
| `Excitation Type="0"` in `FDTD` | A pulse with the middle `f0` and the half width `fc`. One pulse has all frequencies from `f0 − fc` to `f0 + fc` |
| `BoundaryCond` | `PML_8` or `3`: absorbs and lets a field out. `2`: absorbs simply. `0`: a wall of metal. `1`: a magnetic wall, for symmetry |
| `RectilinearGrid` | The lines of the grid, in units of `DeltaUnit` metres. 0.001 is a millimetre |
| `Material` | `Epsilon`, and `Kappa` as the loss: 2π · f · ε0 · εr · tan δ, right at one frequency |
| `Metal` | Copper without loss. A box without thickness is a sheet |
| `LumpedElement` | `R`, `C`, or `L` in a box along `Direction` (0, 1, 2 for x, y, z). `Caps="1"` puts metal on its ends |
| `Excitation` | Where the pulse gets in: the box of the resistor of the port |
| `ProbeBox` | `Type="0"` voltage along a line, `Type="1"` current through a face |

A higher `Priority` wins where shapes overlap: insulation 1, ports 5, copper 10.

**The grid decides whether the result is right:**

- **A line of the grid on every edge that counts**, and on every sheet. What lies between two lines is moved or lost.
- Largest cell: a twentieth of the shortest wavelength in the board, 300 / (GHz · √εr · 20) mm. 5 GHz in FR4: 1.4 mm.
- Three or more cells between a track and its plane, two or more across the track.
- Neighbouring cells differ by less than 1.5 times.
- **The smallest cell sets the time for the whole run.** Half of it takes twice the steps.
- With `PML_8` the outer 8 cells absorb. Copper that carries the signal ends before them. For something that radiates leave a quarter of a wavelength of air on each side.

`b.fields` keeps to these rules around its own net. **What you add has to lie on its lines**, or bring new ones: look at `XLines`, `YLines`, and `ZLines`.

## Before you believe the answer

1. `ended` with the end criterion, no shape unused.
2. The balance: all ports together give less than 1, and close to 1 when nothing should radiate.
3. A case whose answer you know, with the same grid: a straight line without the thing that you added.
4. Compare variants. An absolute field strength for a test in a laboratory does not come out of a model without cables and case.
