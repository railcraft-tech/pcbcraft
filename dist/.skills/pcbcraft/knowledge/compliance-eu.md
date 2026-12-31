# Compliance in the EU

**Checked 2026-12-22. Law and lists of standards change: check every date and edition again before a declaration is signed.** This is preparation for engineers, not legal advice. The manufacturer is responsible, also a one-person company and also when someone else tests.

**Read this when** a device is sold or given away in the EU, or when it is asked what a certificate of a module covers. Technique: [emc-design](emc-design.md), [testing](testing.md).

**Ask first:** radio? supply voltage? Internet, directly or through another device? Who uses it (children, consumers, professionals)? Battery? Finished device, kit, or board for other manufacturers? Who is named as the manufacturer?

## Which rules

| Property | Rule |
|---|---|
| **Any radio** built in (Wi-Fi, Bluetooth, NFC, receiver too) | **RED 2014/53/EU for the entire device**: safety, EMC, radio, and partly cybersecurity. EMC and low-voltage directives then do not apply in addition |
| No radio, electronics | **EMC 2014/30/EU** |
| No radio, 50 to 1000 V AC or 75 to 1500 V DC | plus **low voltage 2014/35/EU** |
| All electrical devices | **RoHS 2011/65/EU**, WEEE 2012/19/EU, REACH |
| Consumers | General product safety, Regulation (EU) 2023/988 |
| Software, with a data connection to a network *or another device*, USB included | **Cyber Resilience Act**, Regulation (EU) 2024/2847, see below |
| Battery | Regulation (EU) 2023/1542 |
| Device that collects data and can pass it on | Data Act, Regulation (EU) 2023/2854: the user gets access to the data; duties for the design of products sold after 2026-09-12. Very small and small firms are largely exempt, check the conditions. Personal data: GDPR |
| Packaging | Regulation (EU) 2025/40, applied since 2026-08-12: registration and own papers for the packaging |
| Toy for children under 14 | Toy directive, much stricter; replaced by Regulation (EU) 2025/2509 from 2030-08-01. Model railways for collectors above 14 have to be labelled and sold as such |
| Rechargeable *by cable* and one of: telephone, tablet, camera, headphones, headset, earbuds, handheld console, portable speaker, e-reader, keyboard, mouse, navigation device, laptop | USB-C as charging socket; USB power delivery above 5 V, 3 A, or 15 W |

A board sold only for installation by other *manufacturers* is a component. A board or kit for hobby users is normally a product.

## The way

1. **Decide the rules**, as above, in writing.
2. **Risk analysis:** intended use and foreseeable misuse, each configuration.
3. **Choose standards.** Only those *cited in the Official Journal* for that directive give the presumption that the law is met. Note the edition.
4. **Design and test.** Own tests are allowed for much; an accredited laboratory is evidence that others accept.
5. **Technical file**: keep it for 10 years after the last unit.
6. **EU declaration of conformity**, signed.
7. **CE mark**, then sale. Changes to hardware, firmware, or standards: assess again.

**Without a notified body** the manufacturer may declare: EMC, low voltage, and under RED safety and EMC always; radio spectrum (Article 3.2) and cybersecurity (Article 3.3) only when cited standards are applied **in full**. Otherwise a notified body is needed.

### Three examples

| | Sensor with certified Wi-Fi module, plastic case, USB adapter | Controller without radio, 12 V, USB for setup | Decoder for model railways, no radio |
|---|---|---|---|
| Rules | RED (3.1, 3.2, 3.3), RoHS, WEEE, CRA, general product safety | EMC, RoHS, WEEE, CRA, general product safety | EMC, RoHS, WEEE, general product safety; CRA when it has a data connection to another device |
| Radio tests | By the module, plus a short check | – | – |
| EMC | EN 301 489-1/-17 and EN 55032/55035, radio on | EN 55032/55035 or EN 61000-6-1/-6-3 | EN 55014-1/-2, or EN 61000-6-1/-6-3 |
| Safety | EN 62368-1 as evidence | EN 62368-1 as evidence | Risk analysis: heat, short circuit on the track, age of the users |
| Hardest part | Password rule, updates | Cables | Emission with the track as antenna |
| Notified body | No, when all cited standards are applied in full | No | No |

## Standards, usual choice

| Subject | Standard | State |
|---|---|---|
| Radio 2.4 GHz | EN 300 328 V2.2.2 | Cited |
| Radio 5 GHz | EN 301 893 V2.2.1 | Cited; V2.1.1 until 2028-05-15 |
| Radio 6 GHz | EN 303 687 V1.1.1 | Cited with restrictions |
| EMC of radio devices | EN 301 489-1 with -17 V3.3.1 | Part 17 cited with restrictions, part 1 not itself |
| EMC, multimedia and IT | EN 55032:2015+A11:2020, EN 55035:2017+A11:2020 | Cited under EMC |
| EMC, household devices, motors | EN 55014-1:2017+A11:2020, EN 55014-2:1997+A1+A2 | Cited under EMC |
| EMC, general, residential | EN 61000-6-1:2007, EN 61000-6-3:2007+A1:2011 | Cited under EMC |
| Safety | EN 62368-1 | 2014 edition cited under low voltage, none under RED |
| Exposure to fields | EN 62311, EN 62479 | Not cited under RED; still the usual evidence |
| Exposure, held in the hand or worn on the body, 30 MHz to 6 GHz | EN 50566:2017+A1:2023+A2:2025 | Cited; without A2 until 2028-03-07 |
| Exposure, used at the ear, 300 MHz to 6 GHz | EN 50360:2017+A1:2023 | Cited |
| Cybersecurity | EN 18031-1, -2, -3:2024 | Cited with restrictions |
| RoHS documents | EN IEC 63000:2018 | Cited |

A standard that is not cited may be used for EMC and safety: explain in the file why it is suitable. That alone does not require a notified body there.

2.4 GHz in short: at most 100 mW (20 dBm) radiated power of all transmit chains together, *including antenna gain* and beamforming, 10 dBm per MHz for Wi-Fi. A better antenna therefore requires less power from the transmitter.

## What a certified module covers

| Covered | Not covered |
|---|---|
| Radio tests (Article 3.2), **when** it is installed as in its instructions, with an antenna of the approved type and at most that gain, same power settings | EMC of the entire device |
| | Safety, exposure at the real distance to the body |
| | **Cybersecurity of the product** |
| | The declaration, the file, the CE mark: these are yours |

- Ask for the declaration and the *test reports* of the module and put them in the file.
- Usual remaining tests: EMC of the complete device with active radio, spurious emission in a short check, exposure as a calculation, safety.
- **"The module is CE" does not make the device CE.** FCC approval has no meaning in the EU.
- Other antenna, cable, or a changed matching network: radio tests again.

**Exposure, the usual calculation:** power density = radiated power / (4π · r²). 100 mW at 20 cm is 0.2 W/m², and the reference value for the public above 2 GHz is 10 W/m². Two pages with the assumption "installed at least 20 cm from people" are enough for a fixed device. For a device held in the hand or worn on the body that does not hold: EN 50566 is the standard for it, and EN 50360 for one that is used at the ear. Both ask what the body takes in and not for the field, so they need a laboratory or a report that covers this use. Two transmitters that send at the same time share the limit.

## Cybersecurity

**Under RED since 2025-08-01** for radio devices that reach the internet themselves *or through another device*, for radio toys, childcare devices, and wearables with personal data, and for devices that transfer money.

- EN 18031-1 for network protection, -2 for personal data, -3 for payments.
- **The trap: if the user can skip setting a password, the standard gives no presumption**, and a notified body becomes necessary. Therefore the firmware *forces* an own password at first start, or each device has an individual one, before functions are available.
- Two more restrictions: part -2 gives no presumption for toys and childcare devices without control by parents, part -3 none for its criteria on updates.
- Usual content: signed updates over a secure connection, no common default password, encrypted transfer, protected storage of keys, closed debug interfaces, limit for login attempts, deletion of user data, documented assessment for each requirement.
- For hardware: controller with secure boot, encrypted flash, and room for two firmware versions; programming interface that can be locked.

**Cyber Resilience Act:** since **2026-09-11** manufacturers have to report actively exploited vulnerabilities and severe incidents (24 hours, 72 hours, final report), also for devices already sold. From **2027-12-11** everything: security by design, component list of the software, updates for the expected life, normally at least five years, CE mark for it. "Important" products (smart locks, cameras, alarm systems, routers, health wearables, some connected toys) then need a notified body, unless suitable harmonised standards are applied. The cybersecurity part of RED ends at that date. Plan devices that will be sold after it accordingly now. Micro and small firms are not fined for missing the 24-hour deadline; the duty itself remains.

## RoHS and REACH

- Limits in each homogeneous material: lead, mercury, hexavalent chromium, PBB, PBDE, DEHP, BBP, DBP, DIBP 0.1 %; **cadmium 0.01 %**.
- **What to do:** lead-free finish and solder ordered in writing; RoHS declaration of each supplier stored with the BOM; risk parts (cables, connectors, plastic, cheap modules, brass) with evidence or a test.
- **Exemptions with an end:** lead in copper alloys up to 4 % (6(c)), in high-melting solder (7(a)), and in glass or ceramic of parts (7(c)-I) are limited to **2027-06-30**, others of the 7 group to 2027-12-31, unless renewed. Ask suppliers of connectors, power semiconductors, and thick-film resistors for their plan.
- REACH: customers have to be told about substances of very high concern above 0.1 % in an article. The list grows about twice a year. Ask suppliers for the date of their declaration. Such articles also need an entry in the SCIP database; its removal is being negotiated.

## Batteries

Portable batteries: removable and replaceable by the user from **2027-02-18**, with exceptions for certain product groups. The list of exceptions was changed in 2026: read the current text. Glued cells are a problem from then on. UN 38.3 report of the cell, crossed-out bin on the battery. Labels for capacity and other data come in stages: check what is due.

## Papers, marks

**Technical file:** description with photos, versions of hardware and firmware; schematic, layout, BOM; block diagram with frequencies and antenna data; list of standards with editions; risk analysis; test reports, own and of modules; manual; declaration; explanation where it may be operated.

**Risk analysis, the shortest useful form:** a table with danger, situation, consequence, what was done, evidence. Lines that nearly every device needs: heat of parts and case; short circuit in cable or cell; wrong or reversed supply; failure of a transistor so that the output stays on; loss of radio; children and small parts; water; attack over the network; use with other accessories.

**Declaration:** product with type, manufacturer with address, sentence of sole responsibility, all rules together, standards with edition, notified body if used, versions of firmware that matter for radio, place, date, name, signature. With the device: complete, or a short version with the exact internet address.

**On the device:** CE (5 mm high as a rule; radio devices may have it smaller when legible), crossed-out bin with the bar below it (put on the market after 13 August 2005), type and serial or batch number, name and **postal address** and electronic contact of the manufacturer. If too small: on packaging and papers. CE on the packaging too for radio devices.

**On the packaging too:** restrictions in countries, in the prescribed form. That concerns most 5 GHz devices, because 5250 to 5350 MHz is for indoor use only, and 5150 to 5250 MHz with few exceptions.

**In the manual:** frequency bands and highest power, the same restrictions, safety instructions in the *language of the country*, highest cable length if tests were left out because of short cables.

**Registration** for waste electrical equipment in *each* country before the sale, usually also for packaging and batteries. Often forgotten, and online marketplaces ask for it.

A change to electronic declarations was signed on 2026-12-16. Its duties start later: check whether it applies to you.

## In what order for a small Wi-Fi device

1. Certified module, unchanged antenna, 5 V from an adapter with its own certificate.
2. Layout as in [rf-antenna](rf-antenna.md) and [emc-design](emc-design.md), `emc` check without failures.
3. Firmware with forced password, signed updates, locked debug interface. Assessment along EN 18031.
4. Tests at home, pre-test in the laboratory, then EMC with active radio, exposure calculated, safety assessed.
5. RoHS file, registrations, manual, declaration, mark.

Costs and time vary widely: get an offer early, and ask for a pre-test.

**Ask suppliers in one letter:** RoHS declaration with the exemptions used and their end; REACH statement with the date of the list; for modules the declaration, test reports, antenna list, and installation guide; for cells the UN 38.3 summary and the safety certificate; for adapters the declaration and the efficiency data; for all: notice before a change.

**Dates to keep in view:** 2027-02-18 replaceable batteries · 2027-06-30 and 2027-12-31 ends of RoHS exemptions · 2027-12-11 Cyber Resilience Act in full · 2028-05-15 old edition for 5 GHz ends.

## Outside the EU

United Kingdom: UKCA, with CE still accepted for many products. USA: FCC part 15, a device with a certified module needs its label "Contains FCC ID" and tests as an unintentional radiator. Each has other limits. Look them up at the time.

## Check it with pcbcraft

- The way through all of it for one board, with the settings, the tests, and the plan for the laboratory: [pcbcraft-certification](../../pcbcraft-certification/SKILL.md).
- `EMCValidator` as a risk screen. Its result is not evidence of conformity and must not be named as such in the file.
- `export_bom`, `export_drawing`, and `components_show` deliver papers for the technical file.
- `export_evidence` writes down which tests ran on which files, with values, limits, and gaps, for the design calculations in the file. It is no test report of a laboratory: [pcbcraft-evidence](../../pcbcraft-evidence/SKILL.md).
- `PartAvailability` does not say whether a part is RoHS conformant.

## Usual mistakes

- The certificate of the module as the only document.
- Declaration that names the EMC directive for a radio device.
- Standard with an old edition copied from another declaration.
- "Only a small series": there is no lower limit.
