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
| Copper to a V-cut | 0.6 mm | 0.40 mm |
| Hole to hole, plated | 0.5 mm | 0.45 / 0.35 mm |
| Solder mask web | 0.13 mm | 0.10 mm green, 0.13 mm black or white / 0.076 mm green, 0.102 mm others |
| Silkscreen line / height | 0.15 / 1.0 mm | 0.15 / 1.0 and 0.15 / 0.8 mm |

Limits change. `board_setup` writes the ones that pcbcraft knows. The fabricator's page decides.

**Finding from the check → smallest repair:**

| Finding | Repair |
|---|---|
| Mask web too narrow between pads | Mask margin of the footprint to 0; then accept one opening for the row if the pitch forces it |
| Annular ring too small | Larger pad or smaller drill. At a via not below 0.13 mm in a product, at the hole of a part the limits above |
| Silkscreen on a pad | Move the reference, clip the outline |
| Copper too close to the edge | Pull the pour back in its settings, not by hand |
| Holes too close | Move the via. A tooth of 0.2 mm breaks |
| Courtyards overlap | Check with the real height and the nozzle: 0.3 mm between bodies is the floor |
| Acid trap, sliver | Remove the narrow tongue: minimum width of the zone 0.2 to 0.25 mm |

## Footprints

- **Must: compare each new footprint with the drawing in the datasheet**: pitch, size, pin 1, top or bottom view. Also one that was downloaded.
- Assembled parts: "nominal" density. Hand soldering: "hand solder" variants with longer pads.
- 0402 for machine assembly, 0603 and larger by hand. 0201 only with a reason.
- Through hole: hole = pin diameter + 0.2 to 0.3 mm. For square pins the diagonal counts.
- Courtyards must not overlap. Between parts 0.3 mm is a floor; 0.5 to 1 mm allows repair. Tall parts not directly beside low ones that need a soldering iron.
- Silkscreen does not touch pads. Reference beside the part, readable from one or two directions.

- **Checking a footprint takes two minutes and saves a board:** pitch × (number − 1) between the outer pads, row distance, pad width against the pin (+0.05 to 0.1 mm each side), pad 1 against the drawing, exposed pad size, position of the pegs. Then print 1:1 and lay the part on it.
- Pin 1 has a mark that is visible *after* the part is on the board.
- Polarity: the cathode mark of diodes and the plus of capacitors, in the same style everywhere.
- Connectors: hole for each peg, the front edge of the body at the board edge as the maker draws it, room for the plug and the fingers.
- Pads of a QFN 0.2 to 0.3 mm longer than the pin towards the outside: solder is visible there and can be repaired.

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

**Vias in and near pads:**

| Case | Do |
|---|---|
| Via beside a pad | 0.1 mm mask between, at least |
| Vias in the exposed pad, cheap | 0.2 to 0.3 mm drill, 1 to 1.2 mm pitch, paste windows between them. Some solder on the back is normal: no part there |
| Via in a small pad | Only filled and plated over. `stackup_apply` with `vias: "filled-capped"` writes it into the board, and the order has to ask for it. For BGA below 0.65 mm pitch, and for a hot loop that needs it |
| Castellated edge | 0.6 mm half holes, 1.27 mm pitch, order it as such |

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
- **Is a panel needed?** JLCPCB makes one of a rectangular board itself, with V-cuts and rails, from the files of the one board. Make one with `panel_make` for another outline, for tabs, or for a fabricator that does not do it.
- **Different boards in one panel:** they must have the same layers, thickness, stackup, and finish. JLCPCB takes up to ten designs and charges extra for more than one, so ask the price of separate orders as well. A mistake on one of them means that all are made again.
- V-cut: straight lines through the whole panel, board at least 0.8 to 1 mm. Tabs with small holes ("mouse bites") for other shapes; they leave a rough edge. A tab with holes is at least 5 mm wide at JLCPCB. JLCPCB's economic assembly takes tabs only, its standard assembly both.
- **Parts away from the cut:** 3 mm, ceramic capacitors 5 mm and parallel to it. Separating bends the board.
- Connectors that hang over the edge collide with the neighbour or the rail.
- Mounting holes: M3 = 3.2 mm, M2.5 = 2.7 mm, M2 = 2.2 mm. Keep copper and parts free below head and washer: 7 mm for M3. Solder mask does not insulate there, a tightened screw rubs through it. Plated and connected to ground only when that is intended: [emc-design](emc-design.md).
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

**Before the upload, ten minutes:**

1. Zones filled, DRC and ERC clean, or each finding with a reason.
2. Schematic and board in step: no changes left in either.
3. Files made from the *saved* state, all from the same minute, with the revision in the name.
4. Gerber viewer: count the layers, look at both masks, hold drill and pads together.
5. BOM: every line with a number and stock for the quantity plus 5 to 10 % for small parts. No line with "?".
6. Position file: number of parts equals the BOM, sides right.
7. Notes: which parts may be replaced, and which *not*.
8. Tag the state in version control. What was ordered can be found again.

**Bring back what the first series taught**: rotated parts into the corrections file, not into the finished list; parts that fell over, joints that were touched up, tests that failed. One line for each in the next revision.

## Hand soldering

0603 and larger, exposed pads avoided or with a big via that takes the iron from the back, spokes on ground pads, connector pins not over a solid area.

## Moisture, storage, repair

Moisture-sensitive parts (modules, QFN, LEDs) have a time limit after the bag is opened. Radio modules usually allow **one** reflow: place them on the side that is soldered last. Leave 2 to 3 mm around them for repair.

## Check it with pcbcraft

- `board_setup`, then `DRCValidator`. `JLCPCBDFM` with `annular-ring`, `mask-bridge`, `copper-to-edge`, `body-to-edge`, `body-spacing`, `silk-width`, and others. `assembly-size` says when a small board with parts on both sides needs a panel or rails. A part whose own footprint breaks a limit goes into `checks: #{ "smd-pad-spacing": #{ allow: ["U4"] } }`, not the whole check into `tests.skipped`.
- `PadMask`: a soldered pad without an opening in the solder mask, an SMD pad without paste. KiCad's DRC and the fabricator say nothing about them.
- `MetalClearance`: tracks, vias, and pours of another net under a nut or the head of a screw. The field Metal-Diameter of the hole says how wide the metal is; without it nothing is checked.
- `Attributes` (holes and fiducials not in the BOM), `Enumeration`, `PartAvailability`.
- `panel_make`: tabs away from parts and copper, and the DRC of the panel against that of the board. A side with parts that must not bend can be left without tabs, and a tab can be put where you want it. Half of the boards can be turned, so that the side with the connector is at the frame on all of them. The exports take the project of the panel.
- `export_bom`, `export_cpl`, `export_gerbers`, `export_drawing`. `export_2d` for a look at both sides.
- `footprint_compare`: a footprint that was copied and changed, against its original.
- Not measured: footprint against the datasheet, tombstoning, reach of a test probe, orientation in the preview of the service.

## Usual mistakes

- Footprint of a connector drawn from the mating side.
- Parts on the back only because there was space left on the back.
- The same resistor value in 0402 and 0603.
- V-cut beside a row of 1206 capacitors.
- Rotation corrected in the finished file by hand, so that the next export has the error again.
