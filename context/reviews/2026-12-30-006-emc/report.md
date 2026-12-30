# EMC engineering review

**DRAFT  /  SYNTHETIC DATA  /  PRE-COMPLIANCE**

Example DC controller · example-dc-controller · board B · firmware demo-1

## Decision

The 470 µF model falls below the design target during the interruption (E03-A). The 1000 µF variant retains about 90 mV of margin (E03-B). Verify that margin on the assembled device with the intended adapter and load before selecting the capacitor. Both simulations omit board parasitics and firmware. The profile declares no radio, so this example excludes RED.

## J1 · DC interruption

Active mode, 200 mA load, 2 ms interruption. The model starts at a 5 V rail. The minimum rail voltage relative to GND is compared with 4.5 V from example design budget B1. Margin equals minimum voltage minus target.

| ID | Effective C | Minimum | Margin | Result |
|---|---:|---:|---:|---|
| E03-A | 470 µF | 4.13822 V | −0.36178 V | Outside target |
| E03-B | 1000 µF | 4.58966 V | +0.08966 V | Within target |

IEC 61000-4-29 identifies the phenomenon. The stimulus and voltage target are illustrative. No edition or normative test level has been assigned.

## J2 · USB discharge

**E04-A · Unassessed.** The active-mode scenario lacks a discharge path, stimulus and shield bond. IEC 61000-4-2 provides context only. Identify the return and protected pins before modelling this interface.

## Evidence still needed

- Select the applicable product standard and editions for the intended market.
- Record the actual adapter and USB shield connection.
- Capture the rail, RESET and firmware recovery during a controlled interruption. No physical measurements or recovery log are available.

## Provenance

Run example-01 · pcbcraft 0.1.0 · ngspice 47 · reviewer pending

Source bundle · evidence.example.json and product.example.yaml

E03-A · hold-up.spec.json · E03-B · dropout.rhai

E04-A · planned only · no laboratory attachments

This draft supports a design review. It does not establish product conformity.
