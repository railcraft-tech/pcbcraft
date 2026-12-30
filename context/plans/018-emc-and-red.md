# EMC first, then RED

Proposed on 2026-12-30. **Stage I is the current priority.** The [engineering review](../reviews/2026-12-30-006-emc/README.md) includes six [executable regression tests](../reviews/2026-12-30-006-emc/acceptance.rs), a [standards map](../reviews/2026-12-30-006-emc/README.md#from-a-laboratory-test-to-a-design-check) and a [draft evidence export](../reviews/2026-12-30-006-emc/README.md#emc-ce-marking-and-an-evidence-export). The tools below are planned. The scripts in the review still use synthetic components.

**How it is built** is in the [implementation plan of the review](../reviews/2026-12-30-006-emc/README.md#implementation-plan): which test types there are, what `product` in `pcbcraft.yaml` holds, what a test does without its program, and the [seven steps](../reviews/2026-12-30-006-emc/README.md#implementation-steps). This plan only says which analyses come first and when each is good enough. The scripts below find an answer. The test types `Simulation`, `FrequencyResponse`, and `PortImmunity` keep it.

## Stage I. EMC before ordering the board

Deliver the six analyses below in order. Start with reusable Rhai scripts and the existing ngspice adapter. A designer should be able to compare two variants using schematic references, then preserve a design limit in a regression test. A test that needs ngspice fails without it, and the geometry checks and all other tests still run.

| Order | Proposed script | Decision for the designer | First verification |
|---|---|---|---|
| 1 | `emi-filter` | Which filter reduces noise at the connector without adding a peak elsewhere? Report the worst increase and the change at selected harmonics for identical terminations. | Recover the [filter experiment](../reviews/2026-12-30-006-emc/filter.rhai) peak of about +10.2 dB near 340 kHz and check an RC pole independently. |
| 2 | `pdn` | Which capacitor arrangement keeps the voltage at a supply pin inside its budget? Sweep effective capacitance, ESR, ESL, common return inductance and load steps. | Compare the peak frequency with a known RLC network and the droop with a specified current pulse. |
| 3 | `voltage-dips` | How long can the supply disappear before crossing the specified threshold? Include recovery, hysteresis and recharge current. | Reproduce the [interruption experiment](../reviews/2026-12-30-006-emc/dropout.rhai) and check a case with no crossing. |
| 4 | `esd-immunity` | Which TVS placement and return protect the pin best? Bound path inductance from the layout and report voltage relative to local IC ground. | Reproduce the [clamp experiment](../reviews/2026-12-30-006-emc/clamp.rhai), reverse the pulse and flag missing IC or TVS data. |
| 5 | `surge` | What residual voltage, peak current and energy reach each protection stage? Select coupling, polarity, generator impedance and component ratings for the actual pulse. | Verify the generator into both open and short circuits before testing a load. Check energy against a resistive reference. |
| 6 | `eft-burst` | Can a train of coupled fast pulses disturb RESET, enable or a rail? Report pulse widths above or below the design threshold and recovery between pulses. | Check one pulse, a train, both polarities and step convergence. Compare a shortened simulation with a full short train before extrapolation. |

### What to keep for each run

Record the board and schematic revision, operating mode, port and return, load, supply, cable, stimulus, component sources, inferred values, solver version, result with units, design limits and omissions. Keep this small and local to the scripts first. A non-radio project needs no radio settings. Use the existing `Simulation` test for supported time-window extrema. Add assertions for duration, energy and frequency response where the current test cannot express them.

A Stage I analysis is ready when a documented script runs against a KiCad fixture, an independent reference and two variants, reports missing inputs explicitly, and has a repeatable regression check. Separate electrical predictions from observations of device function. Preserve the measurement setup needed to correlate a prototype. A synthetic stimulus alone makes no claim to reproduce an IEC test level.

The full EMI receiver, calibrated two-line LISN, RF injection, mixed-mode S parameters, enclosure, harness and far-field solver work stay in the [EMC follow-up list](../reviews/2026-12-30-006-emc/README.md#further-work-on-stimulus-coupling-and-measurement). Stage II can start from Stage I reports and imported measurements without waiting for those extensions.

## Stage II. RED for the finished product

First use case proposed for implementation and tests: a single-chain 2.4 GHz Wi-Fi module on a host board with an external antenna. Keep the band and technology explicit so a later Bluetooth hopping, sub-GHz, 5 GHz or multi-antenna profile can select its own methods. Record the intended EU markets and placement date. The manufacturer assesses the finished radio equipment across its possible configurations under [RED Articles 3, 10 and 17](https://eur-lex.europa.eu/eli/dir/2014/53/2026-05-30/eng).

### IIa. Check integration and calculate the power budget

1. **Configuration and evidence.** Link module model, hardware revision, firmware, regional settings, channels, modes, power tables, antenna options, cable loss and enclosure to the module supplier's integration guide, declaration and reports. Compare the host with the tested configuration. Mark changed items and missing evidence separately. A supplier report covers only the conditions it documents.
2. **PCB and antenna.** Check the manufacturer's keep-out on each copper layer, including fills and vias. Reuse [rf-line.rhai](../../dist/.skills/pcbcraft/scripts/rf-line.rhai), board impedance and available stackup data. Require explicit mechanical data for battery, shielding and case clearances. Use measured S11 in the final case or a separately validated antenna scene for detuning studies. A matched feed alone says little about radiation efficiency.
3. **EIRP by mode and antenna.** For a single chain with an explicit reference plane, add antenna gain in dBi to conducted burst power in dBm and subtract feed loss in dB. Use maximum power, maximum gain and minimum loss for a conservative bound within each valid configuration. When assembly gain already includes feed loss, count it only once. Defer arrays and beamforming to a suitable model. Keep power spectral density (PSD) separate and require spectral data with the appropriate bandwidth.

Example regression fixture for an adaptive non-hopping Wi-Fi mode within [ETSI EN 300 328 V2.2.2, clauses 4.3.2.2 and 4.3.2.3](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf). Assume 17 dBm maximum conducted mean burst power, 1 dB minimum feed loss and a 20 dBm EIRP comparison level for this example. All gains below exclude the feed.

| Antenna | EIRP bound | Power margin | Expected finding |
|---|---:|---:|---|
| 2 dBi, documented | 18 dBm | +2 dB | Within this power budget. PSD still needs a trace. |
| 5 dBi, absent from report | 21 dBm | −1 dB | Flag excess power and missing integration evidence separately. |
| Gain unknown | Unknown | Unknown | Ask for antenna data. |

For the second antenna the conducted ceiling from this budget alone is 16 dBm before additional design margin. Changing the firmware setting still requires verification of actual output, PSD and the new antenna configuration. Never reuse this comparison level across all radios.

### IIb. Reuse Stage I and track the remaining evidence

| RED requirement | What pcbcraft can calculate or check | What remains to demonstrate |
|---|---|---|
| Article 3(1)(a), safety and health | Reuse current and temperature analyses. Record simultaneous transmitters, power, separation and use near the body. Select an applicable exposure assessment method. | Safety and exposure evidence for the finished device. Keep near-body cases requiring SAR or other specialised assessment out of a simple far-field calculation. |
| Article 3(1)(b), EMC | Repeat Stage I for TX bursts, RX, idle and relevant simultaneous modes with actual accessories. Compare supply sag, resets and port stress. | Emission and immunity results for the product, including observed link performance and recovery. Preserve the test method and any exclusions. |
| Article 3(2), spectrum | Import measured traces and equipment settings. Check applicable power, PSD, occupied bandwidth, out-of-band and spurious emission criteria. Rank likely internal interferers against receiver channels. | Verify transmitter and receiver behaviour, including blocking, channel access or hopping where applicable. A clock harmonic near a channel is a lead to investigate. |
| Article 3(3), additional requirements | Record product category, connectivity, data handling, payments, applicable delegated acts, firmware and evidence references. | Review each applicable requirement and any restrictions on the cited standards. Firmware and organisational evidence require separate review. |
| Article 3(4), charging where applicable | Check category, wired charging capabilities and declared power against Annex Ia. | Verify charging behaviour and required product information for covered categories. |

### IIc. Report gaps and reassess changes

For each requirement and configuration, attach the method, edition, source, applicable restrictions, date, calculations, measured evidence, unknowns and next measurement. Distinguish an out-of-budget prediction from missing evidence or a measured exceedance. Generate a reviewable index for the technical documentation under Article 21 and Annex V. Keep the declaration and release decision with the manufacturer.

- Check the [Commission's RED list](https://single-market-economy.ec.europa.eu/single-market/goods/european-standards/harmonised-standards/radio-equipment_en) and the corresponding Official Journal acts for the assessment date. Store snapshots with effective dates. For a test of restrictions, [Decision 2025/893](https://eur-lex.europa.eu/eli/dec_impl/2025/893/oj) includes notices for EN 301 489-17 V3.3.1 concerning frequencies below 9 kHz and the use of clause 6. Treat it as a dated fixture.
- Flag the Article 17 procedure per requirement. For Articles 3(2) and 3(3), missing, unapplied or partly applied relevant harmonised standards cited in the Official Journal require Annex III or IV with a notified body. Article 17(2) separately allows internal production control for Articles 3(1) and 3(4). An unknown application status needs review.
- Use dated rules for cybersecurity. [Decision 2025/138](https://eur-lex.europa.eu/eli/dec_impl/2025/138/oj) cites EN 18031 with restrictions. [Delegated Regulation 2026/339](https://eur-lex.europa.eu/eli/reg_del/2026/339/oj) repeals [2022/30](https://eur-lex.europa.eu/eli/reg_del/2022/30/oj) from 11 December 2027. Re-evaluate the applicable [Cyber Resilience Act](https://eur-lex.europa.eu/eli/reg/2024/2847/oj) obligations separately and retain historical assessments.

**Acceptance cases.** A radio-free board still runs Stage I alone. Changing antenna gain reproduces the table and marks affected evidence for review. A TX current change reruns PDN and interruption checks for the affected modes. Missing PSD, receiver or exposure evidence remains visible. Changing the assessment date across a rule transition re-evaluates scope without altering historical results. No combination of simulated checks issues a CE or RED certificate.
