---
name: lcsc
description: >
  Search the JLCPCB assembly catalog for LCSC parts with pcbcraft. Find a
  part by Cxxxxx number or MPN, check stock and price, read specifications,
  download a datasheet, and look up a substitute. LCSC and JLCPCB share the
  same Cxxxxx numbers. Use when the user mentions LCSC, a Cxxxxx part
  number, the JLCPCB parts library, JLCPCB assembly sourcing, an LCSC
  datasheet, or an LCSC equivalent. For exports, tests, and board setup,
  see the pcbcraft skill.
---

# LCSC

Use the `pcbcraft` binary. MCP tools from `pcbcraft mcp` are the same commands. Each one requires `cwd`, an absolute project directory.

LCSC and JLCPCB share one parts library. The identifier is `C` plus digits, for example `C14663`. Letter case does not matter. That number is what JLCPCB assembly matches. `pcbcraft export bom <project.kicad_pro>` writes the bill (`Designator`, `Comment`, `Footprint`, `LCSC Part #`). On the schematic, the number is the first non-empty property among `LCSC`, `LCSC Part #`, and `LCSC Part Number`. The field `LCSC-Fallback` beside it names the [spare parts](#spare-parts).

A catalog card has `supplier`, `part`, `mpn`, `manufacturer`, `package`, `category`, `description`, `stock`, `price`, `priceQuantity`, `library`, and `parameters`. Each parameter has `name`, `value`, and `si` (`si` is null when the value is not a quantity). `stock` is the JLCPCB assembly quantity. `price` is the USD unit price of the smallest price break from that catalog, and `priceQuantity` is that break's minimum order quantity (null when the catalog does not give one). `library` is `basic`, `preferred`, or `extended`. In JLCPCB's Economic assembly an extended part has a feeder loading fee, and a basic or preferred part does not. Standard assembly has the fee for basic and extended parts alike.

## Search

`pcbcraft parts search --supplier jlcpcb --query "C14663"` searches the JLCPCB assembly catalog. `--supplier` is `jlcpcb`. The query is a keyword, an MPN, or an LCSC number. A number alone gives that one part, in stock or not. The command prints a JSON array. One hit is still an array.

`--limit` defaults to 10 and is from 1 to 50. In-stock parts are the default. `--include-out-of-stock` keeps empty stock. `--basic` keeps basic and preferred parts only.

Product attributes are a JSON file as the last argument, `-` there for JSON on stdin, or repeated `-p key=value`. `package` and `manufacturer` filter those fields. Any other key is a catalog attribute in the catalog's own spelling, for example `Resistance=10kΩ` and `Tolerance=±1%`. `10kΩ` is the catalog string. `10k` and `10000` are different strings. A list, or a repeated key, is OR. Different keys are AND. The same spellings are the `name` and `value` fields from `components show`.

```text
pcbcraft parts search --supplier jlcpcb --query "0805 100R" --basic
pcbcraft parts search --supplier jlcpcb --query "red led" -p package=0805
pcbcraft parts search --supplier jlcpcb --query "STM32F103C8T6" --limit 5
```

**The catalog mixes typical values and limits, and does not say which one it has.** The DC resistance of one coil can be its typical one, and that of the next one its highest. The same can hold for the resistance of a MOSFET and for a saturation current. Choose candidates by the catalog, and compare them by their datasheets.

The MCP tool is `parts_search`. Pass the object as `attributes` and the `-p` entries as `param`. There is no stdin on the tool.

## Parts on the schematic

`pcbcraft components sync <project.kicad_pro>` writes the LCSC and PCBWay cards used by the schematic, including electrical parameters, to `.pcbcraft/components.sqlite3`. It uses the same catalog as the search. A card that is already there is kept, so after a changed part only the new number is fetched. `--refresh` fetches every number again. `pcbcraft components show C12345` prints one stored card as one JSON object. Its `stock` and `price` are of the day `fetchedAt`: never tell the user a stock from it, ask `parts search` for that. Look up a number that is not on the schematic with `parts search`. The MCP tools are `components_sync` and `components_show`.

Run `pcbcraft components sync` before a test that reads catalog values. `pcbcraft tests run --group supplier` checks stock for the numbers already on the schematic. See the `pcb-automated-tests` skill.

## Datasheet

`pcbcraft parts download-datasheet --supplier lcsc C55266 --output-dir=datasheets/C55266` reads the LCSC product page and writes into that directory. The directory is used as given. `--supplier` is `lcsc`. The part argument is an LCSC number (`C` plus digits). Search by MPN first, then pass the `part` field from the hit. When LCSC has no page for it, the datasheet of JLCPCB is taken.

```text
datasheets/C55266/
  datasheet.pdf
  datasheet.md
  images/
  extra/
```

`datasheet.md` starts with the LCSC number, manufacturer, source URL, SHA-256, and page count. Figures from the PDF are PNG files in `images/`, and the markdown links them as `images/…`. Product photos, RoHS files, and the EasyEDA symbol and footprint drawings go in `extra/`; one that cannot be fetched is a warning. A second run replaces `datasheet.pdf`, `datasheet.md`, `images/`, and `extra/`, and leaves every other file in the directory alone.

The first run creates `~/.pcbcraft/venv/download-datasheet` and installs `pymupdf==2.1`. Later runs reuse it. A warning says when the PDF has only pictures: read `datasheet.pdf` then, because `datasheet.md` has no more than its heading.

Call the command once per LCSC number. Set `--output-dir` to that number's directory, for example `datasheets/C55266`. The MCP tool is `parts_download_datasheet`.

## Substitutes

Which properties a substitute has to share, such as capacitance under bias, saturation current, or gate voltage: [components](../pcbcraft/knowledge/components.md). Read it before you accept one that differs in more than its number.

When the MPN is absent from the catalog, search by the electrical parameters and the package. `pcbcraft parts alternatives spec.yaml` reads a YAML file and does not open the KiCad project. An LCSC item requires `category`. `package` is a string or a list. Every other LCSC parameter is a `min`/`max` pair or a list of accepted strings. Both ends of a range are strings, for example `"10k"`. A bare number is rejected. PCBWay keys (`mpn`, `manufacturer`, `description`) are an error on an `lcsc` item. A package matches with a prefix or a detail added (`0805` and `R0805`, `LQFP-48` and `LQFP-48(7x7)`), and not with another lead count: `SOT-23` does not find `SOT-23-6`.

`--limit` defaults to 10. `--include-out-of-stock` keeps empty stock. `--basic` keeps basic and preferred parts only and applies to LCSC items. `--format yaml` prints YAML. The default, `--format human` (`text` is accepted too), is one block per item and one line per hit: supplier, id, mpn, package, and `stock`. An item with no hit prints `(none)`. The MCP tool is `parts_alternatives`. Pass the spec path as `spec`.

```yaml
items:
  - name: R12
    supplier: lcsc
    parameters:
      category: resistor
      package: "0805"
      resistance: { min: "9.9k", max: "10.1k" }
      tolerance: { min: "0.1%", max: "1%" }
      power: { min: "0.0625W", max: "0.25W" }
```

Read `package` and the parameters before treating a hit as a drop-in. The same package name can hide a different pad layout. `pcbcraft parts download-model C2040` saves the EasyEDA footprint under `.pcbcraft/EasyEDA.pretty` and the STEP model, when EasyEDA has one, under `.pcbcraft/EasyEDA.3dshapes`. A missing model still saves the footprint. The report uses one word per number: `model` when both files were written, `footprint` when only the footprint was written, and `failed` when nothing was saved. `--models-only` writes the STEP files alone. `--library` changes the parent directory. `--project board.kicad_pro` registers the library in that project's `fp-lib-table`. The MCP tool is `parts_download_model`, with `lcsc` as the list of numbers.

Compare a downloaded footprint with the package drawing in the datasheet, pin 1 first. Footprints saved by pcbcraft before 2026-12-22 are mirrored; the test `CplRotation` finds them. Download them again and check the boards that use them. EasyEDA refuses an address that asks for many parts in a short time (HTTP 403). What came is kept, so the same command goes on from there after a few minutes.

## Spare parts

**Whenever you choose a part, also choose what may replace it**, and write both into the symbol. This is the standard of pcbcraft:

| Field | Value |
|---|---|
| `LCSC` | The part that is ordered |
| `LCSC-Fallback` | LCSC numbers separated by commas, the best one first: `C2837531, C318884` |

In a schematic script: `d.set("SW1", #{ fields: #{ "LCSC": "C2040", "LCSC-Fallback": "C2837531, C318884" } })`.

A spare part has the same pads and the same pinout, and is at least as good in everything that the circuit needs: compare the datasheets, not only the names of the packages. Leave the field empty when there is none, and say so to the user. A spare part that does not fit is worse than none. Resistors and ceramic capacitors of common values need one only when the stock is small.

`pcbcraft tests run --group supplier` warns when the first part is gone and a spare part has enough, and gives the option for the export: `--use-fallback SW1,SW2`, or `SW1=C318884` for a certain one. `export bom` and `export cpl` need the same list, because the turn of a part belongs to its number. Never swap a part on your own: ask the user first.

## Scripted search

To rank substitutes by your own rules over many BOM rows, run one `script_run` that loops `parts_search` per row and scores the hits. See the pcbcraft-scripting skill, section "Your own algorithm for finding alternatives".

## Ordering

Write the chosen `Cxxxxx` number into the schematic LCSC property, and its spare parts into `LCSC-Fallback`, then run `pcbcraft export bom`. Prefer a `library` of `basic` or `preferred` when JLCPCB will assemble the board. Leave that property empty when the part is ordered from another distributor.
