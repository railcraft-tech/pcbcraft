# SpectrumLimits

[Tests](../tests.md)

A trace that somebody measured or calculated, against a limit line: the noise on the supply behind an artificial network (LISN), the current on a cable, the field at an antenna, the power density or the unwanted emissions of a transmitter, the harmonics of the mains current. The trace is a CSV file. The test says where the margin is smallest, which converter or clock a peak fits, and what the trace does not show. It needs no other program.

```json
{
  "type": "SpectrumLimits",
  "spec": {
    "project": "../../board.kicad_pro",
    "trace": {
      "file": "traces/line-peak.csv",
      "unit": "dBµV",
      "detector": "peak",
      "bandwidth": "9kHz",
      "factors": { "limiter": "10dB", "cable": { "file": "traces/cable.csv" } }
    },
    "limits": {
      "quasi-peak": {
        "source": "47 CFR 15.107(a), equipment other than class A, read on 2026-12-30",
        "detector": "quasi-peak",
        "bandwidth": "9kHz",
        "bands": [
          { "from": "150kHz", "to": "500kHz", "limit": ["66dBµV", "56dBµV"] },
          { "from": "500kHz", "to": "5MHz", "limit": "56dBµV" },
          { "from": "5MHz", "to": "30MHz", "limit": "60dBµV" }
        ]
      }
    },
    "reserve": "6dB"
  }
}
```

**pcbcraft has no limits of its own.** Copy them from the edition of the standard that your product needs, and say in `source` where they are from. The numbers above are those of the American rule for the mains port, [47 CFR 15.107(a)](https://www.law.cornell.edu/cfr/text/47/15.107), which anybody can read. The average limits there are 10 dB lower. 9 kHz is the bandwidth of CISPR from 150 kHz to 30 MHz ([table of Keysight](https://helpfiles.keysight.com/csg/D_Series_FieldFox_WebHelp/n9918-90020/ch12_EMI_361/ch12_EMI_361.htm)). The text of CISPR 32 costs money, so look up its class B there and do not take it from here.

| Key | Meaning |
|---|---|
| `trace.file` | The CSV file, relative to the file of the test. One file is one trace |
| `trace.unit` | The unit of the levels in it: `dBµV`, `dBm`, `dBµA`, `dBµV/m`, `dBµA/m`, `V`, `mV`, `µV`, `A`, `mA`, or `µA`. `u` will do for µ. Volts and amperes are RMS |
| `trace.detector` | `peak`, `quasi-peak`, `average`, or `rms` |
| `trace.bandwidth` | The resolution bandwidth. Limits of CISPR mean the width at 6 dB. Many analysers name the one at 3 dB, which is about 1.4 times as wide at 6 dB |
| `trace.frequency` | The unit of the first column: `Hz`, `kHz`, `MHz`, or `GHz`. Without it, what the file says above the numbers, and hertz when it says nothing |
| `trace.column` | The column with the level, counted from 1. Needed when there are more than two columns with numbers |
| `trace.impedance` | For `dBm`: the resistance in which the power was measured, `50Ω` by default |
| `trace.swept` | `true` when each point is the highest value on the way to the next one, see [below](#points-that-are-too-far-apart) |
| `trace.factors` | What is added to each level, by a name of your choice, see [below](#factors) |
| `trace.gives` | The unit after the factors, when a probe or an antenna made a voltage of something else |
| `limits` | One or more limits by names without spaces. Each is a line of its own |
| `limits.….source` | Where the limit is from: the standard with its edition and table, or the paper with your own target |
| `limits.….detector`, `bandwidth` | How the limit has to be measured |
| `limits.….bands` | `from`, `to`, and `limit`: one level for the whole band, or one for each end, with a straight line over the logarithm of the frequency between them. At a step the lower limit counts. Frequencies without a band have no limit |
| `reserve` | How far below the limit a level has to stay. What is closer warns |
| `from`, `to` | Looks only at this part of the limits, and says so |
| `harmonics_of` | Looks only at this frequency and its multiples: a name under [`product.frequencies`](../product.md), or a frequency such as `"50Hz"`. With how far it may be off, such as `"500kHz ±20%"`, each harmonic is looked for in its whole range, and the worst value there counts. Without it only the exact multiples count, and a note says so. The trace needs a bandwidth of no more than this frequency, or one point has several harmonics in it |
| `frequencies` | The names under `product.frequencies` that a peak may come from. Without it all of them |

A name that `product.frequencies` does not have is a mistake in the file: the run stops before any test.

## When a line passes and when it fails

A line passes only when the trace shows for the whole limit that nothing is above it. It fails when the trace shows that something is. Between the two the test has [no result](../tests.md#a-test-without-a-result), which counts as failed and never gets into a baseline.

**Another detector.** A peak detector never reads less than the others, and an average one never more than quasi-peak or RMS.

| Trace | Limit | Below the limit | Above the limit |
|---|---|---|---|
| the same as the limit | | passes | fails |
| `peak` | `quasi-peak`, `average`, `rms` | passes | no result: measure there again with the detector of the limit |
| `average` | `quasi-peak`, `rms`, `peak` | no result | fails |
| `quasi-peak` or `rms` | `average` | passes | no result |
| `quasi-peak` or `rms` | `peak` | no result | fails |
| `quasi-peak` | `rms`, or the other way round | no result | no result |

So one quick peak scan is enough when it stays below the limit for quasi-peak or average.

**Another bandwidth.** A wider one lets more through: nothing more of a steady tone, and up to 20·log₁₀ of the ratio for short pulses. The test counts with that. 10 kHz instead of 9 kHz is up to 0.9 dB too much, so a level that is 0.5 dB above the limit has no result, and one that is 1 dB above fails. 100 kHz instead of 120 kHz is up to 1.6 dB too little, so a level has to be that much below. Within a bandwidth of the end of a limit, or of a step up, it is more: a strong signal just beyond comes in through the side of the filter, where two filters differ most. There 100 kHz can be 7.4 dB below 120 kHz, and 10 kHz 5.7 dB above 9 kHz. Measured with the bandwidth of the limit, none of this matters.

### Points that are too far apart

A limit without points of the trace is no pass, and neither is one where they are farther apart than half the bandwidth: a tone between two points could be missed. The finding says from where to where.

An analyser that sweeps shows some hundred points, each many times as wide as the bandwidth. With its **positive peak** detector each point is the highest value on the way to the next one, so nothing is missed. Say `"swept": true` then. With any other detector, and with the list of an EMI receiver that goes in steps, it is not so. A sweep that is too fast for its bandwidth reads too little, and the test cannot see that: let the analyser choose the time.

**One sweep misses what comes and goes.** It is at each frequency only for a moment, and a converter at light load, a motor, or a message every second may be silent just then. Let the analyser keep the highest value of many sweeps (`max hold`) until no line grows any more, for at least one whole round of what the product does. The file does not say how long somebody measured, and the test cannot see it, so write it into the name of the file.

## Factors

What is between the product and the analyser changes the level. Each factor is added:

- A number with its unit: `"10dB"` for an attenuator or a limiter that takes away 10 dB, `"-20dB"` for an amplifier that adds 20 dB.
- A CSV file with a frequency and decibels: `{ "file": "traces/cable.csv" }`, with `frequency` and `column` as for the trace. With `"subtract": true` it is taken away. Between two points it is a straight line over the logarithm of the frequency. Where the file ends nobody knows the factor, so points outside of it do not count, and a note says so. With `swept` a point may stand for a signal anywhere on the way to its neighbours, so it gets the most that the factor has there. What is above the limit only because of that has no result.

An antenna or a current probe makes a voltage of a field or a current. Its factor and `gives` belong together:

```json
"trace": {
  "file": "traces/usb-cable.csv", "unit": "dBm", "detector": "peak", "bandwidth": "120kHz", "swept": true,
  "factors": { "probe": { "file": "traces/probe-ohms.csv", "subtract": true }, "cable": "0.5dB" },
  "gives": "dBµA"
}
```

A probe with 10 Ω has 20 dBΩ, and 60 dBµV behind it are 40 dBµA. The factor of an antenna in dB/m is added.

## How to get a trace

- **An EMI receiver or an analyser** saves the trace as CSV on a stick, or its program does. Any lines above the numbers are fine, and so are `;`, a tab, or a comma between the columns, a decimal comma, and numbers such as `4.5E+01`. Look into the file: when it names a unit that is not the one in the test, the test says so.
- **Mains or DC supply:** the product hangs on a LISN and the receiver on its output, once for each wire. Each wire is a test of its own. The limiter in front of the receiver is a factor. Do not connect an analyser without one: a LISN gives pulses when it is switched on.
- **Cables:** a current probe around the whole cable, moved along it, with the highest trace saved.
- **A transmitter:** a limit per bandwidth is a limit in dBm with this bandwidth: 10 dBm in each MHz is `"limit": "10dBm", "bandwidth": "1MHz"`. The gain of the antenna is a factor, and the attenuator too.
- **Harmonics of the mains current:** a list with one line for each harmonic, `"unit": "A"`, `"harmonics_of": "50Hz"`, and a small band around each harmonic that has a limit, such as 140 to 160 Hz. A harmonic without a point has no result.
- **A simulation:** a spectrum has amplitudes more often than RMS values. `"rms": "-3.01dB"` as a factor corrects that for a tone. Of pulses it makes no quasi-peak.

Switch the product off and save the trace once more: what is still there comes from the room. A near-field probe has no limit in any standard. Compare its trace with an earlier one of the same place, and make that the limit when you want to keep it.

## The answer

```text
✗ SpectrumLimits.quasi-peak 2.1 dB above the limit at 1.502 MHz
  the limit is from: 47 CFR 15.107(a), equipment other than class A, read on 2026-12-30
  a line that passes is about this trace, and is no proof that the product passes
  the smallest margin: 58.1 dBµV at 1.502 MHz is 2.1 dB above the limit of 56.0 dBµV
  the trace is peak with 9 kHz, and the limit for quasi-peak with 9 kHz: what is below the limit holds, and what is above has to be measured again
  58.1 dBµV at 1.502 MHz is 2.1 dB above the limit of 56.0 dBµV, which decides nothing: measure again there, quasi-peak with 9 kHz; it fits the 3rd harmonic of U3 (500 kHz)
  warning: 50.2 dBµV at 502 kHz is 5.8 dB below the limit of 56.0 dBµV, less than the reserve of 6 dB; it fits the frequency of U3 (500 kHz)
```

Points beside each other are one peak. "It fits" is no proof: write the frequency that you measured into `product.frequencies`, because a converter for 500 kHz may work at 480 kHz, and switch the source off to be sure. A name is only given for the frequency as it is written, whatever tolerance stands behind it. Where the bandwidth is too wide to tell one harmonic from the next, no source is named.

**What it does not show.** The trace is one product, on one table, in one mode, with these cables. Whether the setup was right, whether the analyser was overloaded, and how uncertain the number is, is not in the file. A reserve of 6 dB covers a part of that. No line says that a product passes a standard.

A skip is `SpectrumLimits.quasi-peak`. [`EMCValidator.harmonic-limits`](EMCValidator.md) compares a few numbers in its settings with bands in the same way, without detectors, bandwidths, or gaps.
