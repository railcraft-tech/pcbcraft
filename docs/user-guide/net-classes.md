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

## list

`list` prints one line per class, followed by the nets its patterns and assignments name. `--format json` prints `classes` and `references`.

## remove

`Default` cannot be removed. If any `netclass_patterns` or `netclass_assignments` entries still name the class, `remove` lists them and exits with code 1. Pass `--force` to remove those entries along with the class.

After a write, the file is read back to check the change. Close the project in KiCad first: KiCad overwrites `.kicad_pro` when it saves.

MCP tools: `board_net_classes_list`, `board_net_classes_add`, and `board_net_classes_remove`. Their arguments use the flag names with underscores.
