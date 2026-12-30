# The plan of the report

Take the sections in this order. Leave out one that has nothing to say, but never sections 1, 2, 5, and 8. Write the headings in the language of the user. What stands in `<…>` is to be filled in.

```markdown
# <Product>: review for EMC and radio

| | |
| --- | --- |
| Board, revision | <file>, <revision and date of the title block> |
| Schematic, revision | <the same of the schematic, and whether the two belong together> |
| Date | <date> |
| Made by | <agent and version>, with pcbcraft <version> |
| Judged by a person | <name, or "not yet"> |

## 1. In short

<Can it be ordered as it is, seen from this review? One sentence, and the reason.>

| | Number |
| --- | --: |
| A: repair before ordering | <n> |
| B: reserve a place now | <n> |
| C: remember for the measurement | <n> |
| Without a result | <n> |

1. <The most important finding with its number, limit, and repair>
2. <…, five at most>

## 2. What this review is

> <It looked at the files of the design and calculated. It measured nothing on a product.
> It is no test report and does not say that the product meets a law or a standard.
> The manufacturer decides that.>

## 3. The product

| Fact | Value | From |
| --- | --- | --- |
| <supply> | <5 V, USB-C, cable up to 2 m> | <manual.md> |
| <highest frequency inside> | <480 MHz> | <datasheet of U1, page 12> |
| <what must go on during a disturbance> | not known | |

<Rules and standards that were chosen, with editions, and by whom.>

## 4. How the board is prepared for each test

| Test of the laboratory | Board | Why | Open |
| --- | --- | --- | --- |
| Radiated emission | <prepared / repair / not known> | <A1, B2> | <cables, case> |
| Conducted emission | | | |
| Discharge | | | |
| Bursts, surge | | | |
| Radio fields, radio on cables | | | |
| Dips | | | |
| Radio, exposure | | | |

## 5. Findings

| | What | Where | Value | Limit | Repair |
| --- | --- | --- | --: | --: | --- |
| A1 | | | | | |
| B1 | | | | | |
| C1 | | | | | |

### A1. <The finding as a sentence>

![<What the picture shows>](pictures/a1.png)

<What happens, and why it matters for which test. The number, the limit, and the source of the limit.>

- **Repair:** <what, with values and place>
- **Shown by:** <which test is green afterwards>

### Warnings that are none

| Warning | Where | Why not |
| --- | --- | --- |
| | | <a reason that somebody can check> |

## 6. Numbers

### Measured on the file of the board

| What | Value | Goal | Source of the goal |
| --- | --: | --: | --- |
| <way from the clamp D1 to the ground plane> | <0.9 nH> | | |
| <longest loop of a converter> | <3.1 mm> | <6 mm> | <check converter-loop> |

### Calculated

<For each question: the question, the circuit with the values that were assumed, the chart, the answer.>

![<4 kV at J1.1: the voltage behind the clamp>](evidence-charts/<file>.png)

<What is not in it.>

### Measured with an instrument

<Traces with date, setup, detector, and margin. Or: "None yet.">

## 7. What to do

| | What | Who | Before |
| --- | --- | --- | --- |
| A1 | | | ordering |

## 8. What nobody knows yet

- **Tests without a result:** <which, and which program is missing>
- **Questions without an answer:** <those of step 2, each with what was assumed instead, or which test is missing because of it>
- **Only a laboratory shows:** <…>
- **Papers that are not there:** <…>

## 9. For the laboratory

<Configurations, criteria, questions: from the page about the laboratory.>

## 10. Values and assumptions

| Value | Used for | From |
| --- | --- | --- |
| <D1: 38.9 V at 10.3 A> | <usb-supply> | <datasheet, page 3> |
| <C1 has 40 % left at 24 V> | <usb-supply> | assumed |
```

**"Without a result"** counts the lines of tests that could not say anything: a missing program, a trace that does not decide, a file that could not run. A question that nobody answered, a paper that is missing, and a test that was left out are not in this number. They stand in section 8.

The name of a chart stands in `evidence.md`. A path with a space or a letter such as Ω goes between `<` and `>`: `![4 kV](<evidence-charts/PortImmunity esd.png>)`.

**A good finding** says what, where, how much, and what to do:

> A1. The clamp D3 of the probe line has 11 mm of track to its ground via. At 4 kV that adds about 120 V to what the clamp lets through, and the input of U2 stands 5.8 V. Move the via to pad 2 of D3, and add R at 330 Ω between D3 and U2. Shown by `PortImmunity.esd` in `probe-line`.

**A bad one:** "ESD protection should be improved."
