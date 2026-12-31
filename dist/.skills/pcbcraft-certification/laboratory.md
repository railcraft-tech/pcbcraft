# What is left for the laboratory and the papers

Levels, measuring at home, and what to pack: [testing](../pcbcraft/knowledge/testing.md). Laws, standards, and marks: [compliance-eu](../pcbcraft/knowledge/compliance-eu.md). This page turns them into a list for one product.

## Before anybody measures

A laboratory measures a finished product. It is too early while one of these is missing:

- The board of this revision, assembled, and at work.
- The case in its real material, closed, with all metal parts.
- The cables as sold, with the longest length, and the supply that is sold or named in the manual.
- Firmware with the real clocks, the watchdog, and a mode for the laboratory. A measurement at another clock says nothing about the product.

**Firmware for the laboratory:** starts by itself after a loss of power; all functions at full load; radio on a fixed channel, sending all the time, and another mode that receives; shows and counts its own faults (lost messages, resets with their reason, values out of range); no sleep unless the user wants sleep measured.

## Own measurements first

They are cheap, and they decide more than any calculation. Each trace becomes a `SpectrumLimits` test.

| What | Needs | Tells |
|---|---|---|
| Current on each cable, 30 to 230 MHz | Analyser, current probe with its factor | The best forecast for radiated emission |
| Noise at the DC input | Analyser, limiter, a LISN for DC | Whether the filter works |
| Discharge at connectors, buttons, seams, and at a metal plate beside it | A generator, rented | Resets, and where the case is open |
| Supply off for 10, 20, 100 ms | A relay or a switched supply | Dips |
| The peak at the clamp with a pulse | Oscilloscope with a short ground | Whether the simulation of the clamp was right |

Write the frequencies that you find into `product.frequencies`, and the values into the tests. Keep the measured unit as a reference.

**Measure long enough.** One sweep is at each frequency only for a moment, and misses what comes and goes: a converter at light load, a motor, a radio, a display that wakes up. Keep the highest value of many sweeps (`max hold`) until no line grows any more, for at least one whole round of what the product does, and once in each mode. Ask for this time when the user brings a trace, because the file does not say it.

## The plan

Write it as a file of the project, and let the user decide each line. The laboratory gets it with the request for an offer.

1. **The product:** what it does, for whom, sizes, supply, highest internal frequency, radio with bands and module, ports with the length of their cables.
2. **Rules and standards**, with editions, and who chose them.
3. **Configurations.** As few as possible, each with its reason. The usual ones:

   | | Set up | Why |
   |---|---|---|
   | T1 | Main function, all cables at their longest, data all the time | The normal state |
   | T2 | Highest power: charging, motor, full load | The converter at its worst |
   | T3 | Radio sending on the lowest, middle, and highest channel | RED |
   | T4 | Radio receiving, or in standby | Limits differ |
   | T5 | Connected to a computer | Only when the user does that |

4. **What counts as a fault**, for each function: goes on without a change (radio fields), may be disturbed and recovers by itself (discharge, burst, surge), may need the user (long interruption). With numbers: "back within 2 s, settings kept, no movement that nobody asked for".
5. **How a fault is seen:** a display, a log, a lamp that a camera can watch.
6. **What changes on the spot:** parts that are prepared, second unit with them.
7. **Questions to the laboratory**, below.

**Questions that save money**

- Which standards and editions would you use for this product, and why?
- Which ports do you test with which level, and which not, because of the length of the cable?
- Does the declared limit of the cable in the manual hold for you?
- Which configurations can we leave out?
- What do you accept from the reports of the radio module, and what do you repeat?
- Can we be there, change parts, and measure again on the same day? What does half a day of it cost before the full test?
- Do we get the traces as CSV, with detector and bandwidth?
- Where do you discharge, and by contact or through the air?

## What nobody can see in the files

Name each one in the answer to the user. For each the board is only half of the matter:

| Open | Shown by |
|---|---|
| Radiated and conducted emission | Measurement |
| Discharge into seams, buttons, the display | Case, and a generator |
| Radio fields, and what the inputs make of them | Measurement, with the firmware watching |
| Whether the firmware comes back | Firmware, and a test at home |
| Unwanted emissions of the radio, and blocking | Reports of the module, and a short check of the product |
| The adapter | Its declaration, and a measurement together with it |
| Exposure for what is held, worn, or used at the ear | An assessment by the standard for that, in the EU EN 50566 or EN 50360 |
| Safety, cybersecurity, RoHS, batteries | Papers. No test of pcbcraft touches them |

## Papers

These are names for `product.documents`. Take those that fit, leave the file empty while it does not exist, and `export evidence` keeps them in its list of gaps. An empty line is right on the first day.

```yaml
product:
  documents:
    choice of rules and standards: docs/rules.md
    risk analysis:
    emission, measured:
    immunity, measured:
    manual with safety instructions:
    declaration of conformity:
    RoHS statements of the suppliers:
    # with a radio module
    declaration of the radio module:
    radio test reports of the module:
    antennas that the module was tested with:
    exposure assessment:
    cybersecurity assessment:
    # with a battery
    battery, declaration and UN 38.3:
```

| Paper | Who has it | Watch out for |
|---|---|---|
| Choice of rules and standards | The user | Only editions that are cited count as presumption: [compliance-eu](../pcbcraft/knowledge/compliance-eu.md) |
| Risk analysis | The user | Also foreseeable misuse. A table of one page is enough for a small product |
| Emission, immunity | The laboratory, or an own measurement with its setup | Of this revision, with this firmware. After a change of the board somebody has to judge whether they still hold |
| Declaration and reports of the module | The maker of the module | The exact type and hardware. A certificate for the USA does not count in the EU |
| Antennas of the module | The maker of the module | Type and highest gain. Another antenna is not covered, even when the power is below the limit |
| Exposure | The user, with `RadioIntegration` as its calculation | Not for what is held or worn |
| Cybersecurity | The user, with the firmware | A radio that reaches the internet, also through another device |
| Declaration of conformity | The user signs it, at the end | Never write or sign it for them |

**After a change** of the board, the case, the firmware, or a cable: run the tests, make a new record, and ask the user to judge what has to be measured again. A new clock, a new converter, and a new antenna nearly always mean yes.
