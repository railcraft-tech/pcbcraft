# Manufacturing

**Read this when** footprints are chosen, and before a board is ordered.

**Ask or look up first:** fabricator, number of boards, assembly on one or both sides, who solders the through-hole parts, and whether the boards are delivered in a panel.

## What costs money

From the cheapest change to the most expensive:

| Costs little | Costs noticeably | Costs a lot |
|---|---|---|
| Outline up to 100 × 100 mm, green mask, 1.6 mm, 35 µm | More than 100 mm, four layers instead of two, ENIG, other colours, thickness below 0.8 mm | Drill below 0.2 mm, filled and plated-over vias, blind or buried vias, 70 µm and more, impedance control with test |
| Parts on one side, basic parts | Many different part numbers (loading fee each), parts on both sides | BGA below 0.5 mm pitch, X-ray, manual soldering |

**Default: all assembled parts on one side.** Through-hole connectors can be soldered by hand or by selective soldering. Fewer part *numbers* save more than fewer parts: one resistor of 10 kΩ instead of 9.1, 10, and 12 kΩ.

## Limits

Start from these values. Go to the fabricator's floors only where a part forces it.

| Quantity | Comfortable | Floor JLCPCB / PCBWay, 35 µm |
|---|---|---|
| Track and gap | 0.15 mm | 0.10 mm; JLCPCB 0.09 mm from 3 layers |
| Via drill / pad | 0.3 / 0.6 mm | 0.15 mm drill, warned below 0.2 mm; pad 0.1 mm (JLCPCB) or 0.3 mm (PCBWay) larger |
| Annular ring of a through-hole part | 0.3 mm | 0.18 mm on 2 layers, 0.15 mm on more / 0.21 mm |
| Copper to a routed edge | 0.5 mm | 0.20 mm |
| Copper to a V-cut | 0.6 mm | 0.40 mm / ask |
| Hole to hole, plated | 0.5 mm | 0.45 / 0.35 mm |
| Solder mask web | 0.13 mm | 0.10 mm green, 0.13 mm black or white / 0.076 mm green, 0.102 mm others |
| Silkscreen line / height | 0.15 / 1.0 mm | 0.15 / 1.0 and 0.15 / 0.8 mm |

Limits change. `board_setup` writes the ones that pcbcraft knows. The fabricator's page decides.

## Footprints

- **Must: compare each new footprint with the drawing in the datasheet**: pitch, size, pin 1, top or bottom view. Also one that was downloaded.
- Assembled parts: "nominal" density. Hand soldering: "hand solder" variants with longer pads.
- 0402 for machine assembly, 0603 and larger by hand. 0201 only with a reason.
- Through hole: hole = pin diameter + 0.2 to 0.3 mm. For square pins the diagonal counts.
- Courtyards must not overlap. Between parts 0.3 mm is a floor; 0.5 to 1 mm allows repair. Tall parts not directly beside low ones that need a soldering iron.
- Silkscreen does not touch pads. Reference beside the part, readable from one or two directions.

## Tombstones and shifted parts

A small part stands up when one end melts first or is pulled harder.

- Same pad size and similar copper at both ends of 0402 and 0603: spokes on the ground side, same track width.
- No vias in pads. A via beside the pad is covered by solder mask.
- Parts of a type in the same direction, small ones not in the shadow of tall ones.

## Mask and paste

- Tented vias, covered by mask on both sides, as the default. Open ones only as test points. Vias under a QFN pad: open or filled, small drill.
- Between pads of fine-pitch chips there must be a mask web. When it is below the limit the fabricator removes it, and solder bridges appear.
- Paste on exposed pads in windows, 50 to 70 % of the area.
- Stencil 0.12 mm for most boards, 0.1 mm for 0.4 mm pitch and 0201.

## Surface

| Finish | For |
|---|---|
| Lead-free HASL | Cheap, robust, long storage. Uneven: not for pitch below 0.5 mm, BGA, or contacts |
| ENIG (gold) | Fine pitch, BGA, contacts that are touched rarely, RF |
| Hard gold | Edge connectors |
| OSP | Cheap and flat, but short storage and few reflows |

Leaded HASL is not RoHS: do not use it in a product.

## Panel, edges, holes

- **Width of the machine rails:** 5 mm on two opposite sides without parts, or a panel frame.
- Fiducials: 1 mm copper dot, 2 mm mask opening, three on the panel or board, not symmetrical, at least 3 to 5 mm from the edge. Many assembly services add their own to panels. Two more beside chips with a pitch below 0.5 mm.
- V-cut: straight lines through the whole panel, board at least 0.8 to 1 mm. Tabs with small holes ("mouse bites") for other shapes; they leave a rough edge.
- **Parts away from the cut:** 3 mm, ceramic capacitors 5 mm and parallel to it. Separating bends the board.
- Connectors that hang over the edge collide with the neighbour or the rail.
- Mounting holes: M3 = 3.2 mm, M2.5 = 2.7 mm, M2 = 2.2 mm. Keep copper and parts free below head and washer: 7 mm for M3. Plated and connected to ground only when that is intended: [emc-design](emc-design.md).
- Inner corners are round: cutter 1.6 to 2 mm, radius 0.8 to 1 mm.

## Test and use

- **Test points on every supply, ground, reset, programming, and serial line.** 1 to 1.5 mm round, 2.54 mm pitch when possible, all on one side. Loops for ground clips on the first boards.
- Programming connector or pads that can be reached *in the case*.
- On the silkscreen: name and revision of the board, date, polarity of supply and battery, pin 1, function of LEDs and buttons, voltage at each connector. A field for the serial number.
- 0 Ω links in supply lines for current measurement.

## Order

- **BOM** with manufacturer number and supplier number for each line; "do not populate" consistent in schematic, BOM, and position file.
- **Position file:** rotation of parts differs between KiCad and the assembly service. Check polarised parts in the preview of the service: diodes, tantalum capacitors, ICs, LEDs. **Pin 1 in the preview is the last chance.**
- **Gerber** files looked at in a viewer that is not KiCad: mask openings, drill positions, outline closed, slots there, text not mirrored.
- Notes: layers and their order, thickness, copper, mask colour, finish, impedance lines with target value, no order number on the visible side.
- **First few boards**, measured and tested, before the quantity. Never the first revision in thousands.

## Hand soldering

0603 and larger, exposed pads avoided or with a big via that takes the iron from the back, spokes on ground pads, connector pins not over a solid area.

## Moisture, storage, repair

Moisture-sensitive parts (modules, QFN, LEDs) have a time limit after the bag is opened. Radio modules usually allow **one** reflow: place them on the side that is soldered last. Leave 2 to 3 mm around them for repair.

## Check it with pcbcraft

- `board_setup`, then `DRCValidator`. `JLCPCBDFM` with `annular-ring`, `mask-bridge`, `copper-to-edge`, `body-to-edge`, `body-spacing`, `silk-width`, and others.
- `Attributes` (holes and fiducials not in the BOM), `Enumeration`, `PartAvailability`.
- `export_bom`, `export_cpl`, `export_gerbers`, `export_drawing`. `export_2d` for a look at both sides.
- Not measured: footprint against the datasheet, tombstoning, reach of a test probe, orientation in the preview of the service.

## Usual mistakes

- Footprint of a connector drawn from the mating side.
- Parts on the back only because there was space left on the back.
- The same resistor value in 0402 and 0603.
- V-cut beside a row of 1206 capacitors.
- Rotation corrected in the finished file by hand, so that the next export has the error again.
