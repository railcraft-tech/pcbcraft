# Net classes

`pcbcraft board net-classes` adds, lists, and removes the net classes in a KiCad project's `.kicad_pro`. Only the touched class changes. The rest of the file keeps KiCad's formatting.

```bash
pcbcraft board net-classes list [board.kicad_pro] [--format human|json]
pcbcraft board net-classes add Power [board.kicad_pro] --track-width 0.5mm --clearance 0.2 --pattern "VBUS*" --pattern +5V
pcbcraft board net-classes add Power --replace --clearance 0.25
pcbcraft board net-classes remove Power [--force]
```

## add

Lengths are in millimetres, written as `0.2` or `0.2mm`. The flags are `--clearance`, `--track-width`, `--via-diameter`, `--via-drill`, `--microvia-diameter`, `--microvia-drill`, `--diff-pair-width`, `--diff-pair-gap`, and `--diff-pair-via-gap`. KiCad takes any length you leave out from `Default`. `--priority` sets the order when several classes match a net, and lower numbers win. Without it, the new class goes after the last class.

If a class with that name already exists, `add` exits with code 1. Pass `--replace` to change it: only the fields you give change, and the other fields stay. An invalid length exits with code 2.

`--pattern` assigns nets to the class. Each pattern becomes one `netclass_patterns` entry. In a pattern, `*` matches any run of characters and `?` matches one character. Repeat the flag to add more patterns. A pattern the class already has is skipped, and `--replace` adds new patterns while keeping the old ones. If the project has no `netclass_patterns` list, it is created.

KiCad matches a pattern as a wildcard and as a regular expression, against the whole net name with its sheet path. That can catch far more than meant, so `add` reads the board and says what each pattern of the command catches:

```text
added pattern *GPIO* -> GPIO
*GPIO* catches 28 nets: /GPIO7; /GPIO8; /Motor, GPIO header/SHUNT; /Motor, GPIO header/VREF; unconnected-(U3-GPIO12-Pad11); and 23 more
warning: *GPIO* matches 10 nets only through the sheet path, not the net's own name: /Motor, GPIO header/SHUNT; /Motor, GPIO header/VREF; and 8 more
warning: *GPIO* matches 16 unconnected pins: unconnected-(U3-GPIO12-Pad11); and 15 more
warning: another class wins for 1 net of *GPIO*: /GPIO7 (Fast)
```

A pattern that spells out a path, such as `/Motor*/*`, means the sheet and gets no warning for it. A pattern that catches no net is a warning too. Without a board file there are no nets to look at, and these lines are left out.

## list

`list` prints one line per class, followed by the nets its patterns and assignments name. Then it names the nets of the board that belong to more than one class, and the class that wins:

```text
Fast wins over GPIO for 2 nets: /GPIO7; /GPIO8
```

The winning class sets the lengths, and the next one fills in those it leaves out. `--format json` prints `classes`, `references`, and `overlaps`: each net with more than one class, as `net`, `wins`, and `classes` in order of priority. `overlaps` is missing when the project has no board file. Unconnected pins are left out.

## Which rules hold for a net

`pcbcraft board rules --net /USB_P` works out what the list leaves to the reader:

```text
/USB_P  classes: USB, Default
  pattern /USB_* -> USB

clearance          0.15 mm  from Default
diff_pair_gap      0.15 mm  from USB
track_width        0.2 mm  from USB
via_diameter       0.6 mm  from Default

board minimums: clearance 0.1  track_width 0.15  …
```

Each length comes from the first class of the net that sets it, in order of priority, with `Default` last. A clearance below the board minimum is raised to it. Any other length below its minimum is marked, because the DRC refuses it. Between two nets the larger clearance holds.

`--format json` prints `netClasses`, `matchedBy`, `rules` (each with `mm`, `from`, and `belowMinimum` when it applies), `minimums`, and `customRules`. The last one is true when the project has rules in a `.kicad_dru` file. They win over the classes and the minimums, and then `custom` says what they mean for this net:

| Key | Meaning |
|---|---|
| `trackLayers`, `vias` | The layers on which its tracks are allowed, and whether vias are |
| `rules` | Each rule about its tracks and vias in the order of the file, so a later one wins: `rule`, `constraint`, `for` (`track`, `via`), the lengths `min`, `opt`, and `max`, `layers` when it is not all of them, and `when`, what is left of its condition, such as the other net. `ignored` marks a rule with `(severity ignore)` |
| `unread` | Rules that pcbcraft cannot follow, and `why` |

[Custom rules](geometry.md#custom-rules) lists what pcbcraft reads. The text has the same at its end, with the winning rule first.

## remove

`Default` cannot be removed. If any `netclass_patterns` or `netclass_assignments` entries still name the class, `remove` lists them and exits with code 1. Pass `--force` to remove those entries along with the class.

After a write, the file is read back to check the change. Close the project in KiCad first: KiCad overwrites `.kicad_pro` when it saves.

MCP tools: `board_rules`, `board_net_classes_list`, `board_net_classes_add`, and `board_net_classes_remove`. Their arguments use the flag names with underscores.
