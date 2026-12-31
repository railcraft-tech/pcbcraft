# Routing

**Read this when** tracks, vias, or pours are planned, checked, or moved. For converters also read [power-converters](power-converters.md), for USB [usb](usb.md), for antennas [rf-antenna](rf-antenna.md).

**Ask or look up first:** the rules for the net (`board_rules`), the current it carries, its fastest edge, and which layer is its reference plane.

## Order

**Default:** converter loops → ground vias of decoupling capacitors and exposed pads → crystal → RF → differential pairs → clocks → sense and analog → power → the rest. Early nets get the short way on one layer. Late nets make the detours, because a slow signal does not mind.

A bad placement cannot be routed well. When a critical net needs more than two vias or crosses a block that is not its own, move or turn parts before you go on.

**Two layers, step by step:** parts on top → all short connections on top → long ones on top as well, moved until they fit → only what is left goes down, in pieces under 10 mm, each across the direction of the ground current → pour ground on both sides → vias at both ends of every cut → look at the bottom alone: is there a wide way from every chip to the supply connector? When more than about ten pieces are down, turn parts or take four layers.

**A chip with fine pitch or a pad array:** ground and supply vias first, outside the pads, one for each pin. Then the outer rows on top, inner rows with one via each. Let tracks leave in the direction in which they go on. Every via inside the chip's outline cuts the plane a little: leave a straight channel of copper from the exposed pad to the outside.

## The return path

This is the rule behind most others: **a signal is a loop.** Above some 100 kHz the return current flows in the plane directly under the track.

- **Must: never route a fast track over a gap in its plane**, or along the edge of one. The return current goes around the gap, and emission can rise by more than 20 dB. Gaps come from split planes, long tracks in the ground layer, and rows of vias or connector pins whose clearances have merged.
- When a crossing is unavoidable: go around; or bridge the gap with ground copper; only then a 100 nF capacitor across the gap right beside the track. One capacitor helps up to about 100 MHz.
- **Must: when a fast signal changes layers, its return must change too.**

| Reference before → after | Needed next to the signal via |
|---|---|
| Same plane, both sides of it | Nothing. The best way to change layers |
| Ground → other ground | A ground via within about 1 mm, at least within 2 mm |
| Ground → power | 100 nF between that power net and ground beside the via. A ground via cannot do it |

**How bad is a gap?** What counts is the way that the return current has to go around it. A slot of 0.2 mm and 20 mm length is as bad as a wide one, and a round clearance of 1 mm around a via costs almost nothing. **Start value: under 2 mm of detour is harmless; from about 5 mm on, repair it for clocks, pairs, and converter nets; above 10 mm for every net with edges of a few nanoseconds.** The script below measures it.

- **Default: at most two vias on a clock or a pair.**
- Two-layer board: a track on the bottom cuts the ground. Keep it short, across the direction of the currents, and close the ground around it with vias. Several short cuts are better than one long one.

## Net classes to begin with

Start values in mm for 35 µm outer copper. The current decides first: [thermal-current](thermal-current.md).

| Class | Width | Clearance | Via, pad/drill |
|---|---|---|---|
| Signal | 0.2 | 0.2 | 0.6/0.3 |
| Fine pitch, near the chip | 0.12 to 0.15 | 0.12 to 0.15 | 0.45/0.2 |
| Supply below 1 A | 0.4 to 0.5 | 0.2 | 0.6/0.3, two each |
| Supply 1 to 3 A | 1 to 2, or an area | 0.2 | 0.6/0.3, one for each ampere and one more |
| Pair 90 or 100 Ω | from the table | 3 × the pair gap | 0.45/0.2 |
| Antenna line | from the table | 3 × its width | none |
| Above 60 V | by current | see below | |

**Distances for voltage** on the board, between bare conductors on the outside, usual minimum: 0.1 mm up to 30 V, 0.6 mm up to 150 V, 1.25 mm up to 300 V, 2.5 mm up to 500 V. Under solder mask: 0.05 mm up to 30 V, 0.13 mm up to 100 V, 0.4 mm up to 300 V, 0.8 mm up to 500 V. These figures are for function. Between mains and parts that can be touched the safety standard asks for far more, typically 6 to 8 mm.

## Tracks

- **Move the tracks that make the gap, not the one that crosses it**, when the gap comes from a slow signal in the ground layer.
- **Must: width for the current**, not for beauty: [thermal-current](thermal-current.md).
- **Default for signals:** 0.15 to 0.25 mm wide, 0.15 to 0.2 mm apart. Go to the fabricator's minimum only where the pitch of a chip requires it, and widen again right after.
- **Default: 45° bends.** Two 45° bends or an arc instead of a right angle. It is tidy and keeps the track width even. It is not an EMC measure below several GHz, so do not reroute a working board for it.
- **Avoid acute angles** between tracks, and tracks that leave a pad at an odd corner. Leave a two-pin part from both pads in the same way, so that it does not turn during soldering.
- **No stubs on fast nets.** Pass through the pad of a pull-up, a test point, or a clamp instead of branching to it. A stub under 5 mm does not matter at 12 Mbps and does at 480 Mbps.
- Keep fast tracks and clocks at least 3 dielectric heights and 2.3 mm, better 5 mm, from the board edge.
- Keep fast tracks out of connector rows, from under crystals, converter inductors, and antennas.

## Crosstalk

- **Default: gap between tracks at least 2 track widths for clocks, resets, and analog**, and at least 3 times the height above the plane (0.6 mm on a usual four-layer board). Coupling falls with the square of distance over height: about 10 % at 3 heights, 4 % at 5.
- Length counts: two tracks side by side for 5 mm do not matter, for 80 mm they do. Several short pieces count together.
- Neighbouring signal layers cross at right angles.
- **A guard track** helps only between a fast net and an input, output, or reset track, and only with a ground via at both ends and every 5 to 10 mm. Without vias it makes the coupling worse. More distance is usually simpler.
- **Must: no fast track beside a cable connector it does not belong to.** Even weak coupling to an outgoing line puts the clock on the cable.

## Differential pairs

1. Both tracks on one layer, the same gap all the way, nothing between them.
2. Widths from [stackup-impedance](stackup-impedance.md). When width or gap has to change at a connector or chip, keep that part short and equal on both sides.
3. Vias in pairs, equal in number, with two ground vias beside them.
4. **Symmetry before length.** Fix a length difference where it arises, at the bend or at the pins, with a small bump. A serpentine far away does not repair it.
5. Distance to other pairs and tracks: at least 3 times the pair gap; more to clocks and converters.
6. Matching limits. 1 ps is about 0.17 mm on an outer layer:

| Interface | Within the pair | Goal |
|---|---|---|
| USB 12 Mbps, CAN, RS-485 | Not relevant | Route side by side |
| USB 480 Mbps | 25 ps, 4 mm | below 0.5 mm |
| Ethernet 10/100 | 50 ps, 8 mm | below 1.3 mm |
| Gigabit Ethernet | | below 0.5 mm |
| PCIe, HDMI, USB 5 Gbps and up | 5 ps, 0.8 mm | below 0.15 mm |

**Match only what the interface asks for.** Lengthened tracks add coupling and take room. For a serpentine: gap at least 3 track widths, segments not longer than needed.

## Vias

- **Start value: 0.3 mm drill, 0.6 mm pad.** 0.2/0.4 mm where space is short. Smaller costs more: [manufacturing](manufacturing.md).
- One via is about 0.5 to 1 nH and carries about 1 A at 0.25 to 0.3 mm drill. Use several for power and for the ground of capacitors.
- **Default: a via beside the pad, not in it.** Solder flows into an open via and leaves the joint dry. Exceptions are the exposed pad of a chip and filled, plated-over vias, which cost more.
- Leave copper between vias. A row whose clearances touch cuts the plane: at least pad + 2 × clearance of the zone + 0.2 mm between centres. That is 1.25 mm for a 0.6 mm pad and 0.2 mm clearance.

## Ground pours

- Fill free areas on the outer layers with ground, and join them to the plane with vias every 5 to 10 mm. For a 2.4 GHz board, every 3 mm around the RF part.
- **Must: no floating copper.** Tongues and islands without a via are antennas. Add a via or remove them.
- A row of ground vias along the board edge every 5 to 10 mm.
- **Thermal relief:** spokes on hand-soldered pins and on small two-pin parts, so that both ends heat alike. Solid connection on power pads, on thermal vias, and on RF ground. Give spokes the width for the current: four of 0.5 mm carry about 5 A on 35 µm copper.
- A pour does not replace a plane. Look at it as filled: it often ends in thin necks between tracks.

## Sense and analog tracks

Current-sense and feedback lines are **Kelvin** connections: two tracks from the inner edges of the shunt pads, side by side, with no load current in them, away from inductors and switch nodes. See [grounding-noise](grounding-noise.md).

## Check it with pcbcraft

- Before: `board_rules` for the net, `board_unrouted` for the ends, `geometry_find_free` for a via.
- Each piece: `geometry_check` says whether that copper of that net may go there. For several routes, use `script_run`, which can propose tracks and vias and check them together.
- Nets that only have to be connected: `d.route(net)` and `d.autoroute()` in a script find the way, inside the clearances and with the pours kept whole. With `return_vias: 1.0` each via of a signal that changes its plane gets a ground via beside it. The router knows nothing about pairs, lengths, or gaps below a track, so draw the critical nets first and tell it to leave them alone. `d.autoroute(#{ bundles: [...] })` lets the nets of a bus run side by side, `d.fix_corners` cuts sharp corners off, `d.improve(#{ stay })` then connects what stayed open by moving small parts beside the narrow places, and `d.widen(#{ net, to })` makes the tracks of a supply wider afterwards, where there is room.
- After: `DRCValidator`, `RoutingAngles`, and `net_dump` for length, vias, and unjoined pins.
- `return-path` (via without a ground via, or without a capacitor between ground and a supply), `crosstalk`, `clock-routing`, `board-edge`, `via-stitching`, `diff-pair-skew`. Their limits are the outer bounds, the numbers here are the goal.
- **Tracks over a gap in their plane:** [plane-gaps](../scripts/plane-gaps.rhai). It walks along every track, or those of `net=NAME`, and reports how many millimetres the return current has to go around, places where the reference changes to another net, and tracks without a plane. A gap is only a warning where the plane on the other side of the track is whole, and those come last. Fill the zones and save first. On a small dense board many findings are slow signals: judge clocks, pairs, and converter nets first.
- `geometry_dump` as a picture of the plane layer with the net highlighted, to see why.
- `crosstalk` says about how many per cent of an edge get over, on every layer. `diff-pair-skew` follows the pair from pad to pad, with its vias.
- Not measured: stubs, the length of a pair against its limit, and ground beside a track that carries a part of the return current.

## Usual mistakes

- A clean bus on top, and one forgotten track across the ground layer below it.
- Ten nets matched to 0.1 mm at 1 MHz.
- Decoupling capacitors with a perfect distance and a long thin track to the only ground via.
- Pours that hide a missing connection: the net is joined through a 0.2 mm neck.
