# Nets

`pcbcraft net GND dump` prints the track widths on that net and the pin-to-pin joins. A join is a run of tracks, arcs, and vias between two pins with no other pin on that run. `R1.2 ---- R2.1` and `R2.1 ---- C1.2` do not also list `R1.2 ---- C1.2`. A copper pour is not a join.

The pin list is cached in `.pcbcraft/net.sqlite` and rebuilt when the schematic or the board changes. The joins are read from the board each time. The same net name can come out as more than one component. `--project board.kicad_pro` picks the project.
