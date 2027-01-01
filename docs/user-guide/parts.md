# Parts

`pcbcraft parts alternatives spec.yaml` searches LCSC or PCBWay. Every item needs `supplier`. The two suppliers use different parameter keys.

```yaml
items:
  - name: R12
    supplier: lcsc
    parameters:
      category: resistor
      package: "0805"
      resistance: { min: "9.9k", max: "10.1k" }
      tolerance: { min: "0.1%", max: "1%" }
  - name: U1
    supplier: pcbway
    parameters:
      mpn: ["STM32F103C8T6"]
      package: ["LQFP-48"]
```

LCSC requires `category`. Any other LCSC parameter is a `min`/`max` pair or a list of accepted strings. A bare number is rejected. PCBWay requires an `mpn` list. `manufacturer`, `package`, and `description` are optional lists.

An LCSC `package` matches with a prefix or a detail added: `0805` finds `R0805`, and `LQFP-48` finds `LQFP-48(7x7)`. Another lead count is another package: `SOT-23` finds `SOT-23-3` and not `SOT-23-6`. With several packages the catalog is searched once for each.

`--limit` defaults to 10. `--include-out-of-stock` keeps empty stock. `--basic` keeps the basic and preferred parts of LCSC. `--format yaml` prints the matches as YAML, with their stock. The default, `--format human`, is one line per hit: supplier, id, mpn, package, stock. `--format text` is an older name for `human` and still works.

## Search

`pcbcraft parts search --supplier jlcpcb --query resistor` searches the JLCPCB assembly catalog. Part numbers in the JSON array are LCSC codes.

`--query C45783` asks for that one part. The answer is this part, also when it is out of stock or an extended one, and never one with a similar number. A number that the catalog does not have is an error.

Product attributes are a JSON object. Pass the file as the last argument, pass `-` there to read the standard input, or repeat `-p key=value`. A list of values for one key is OR. Different keys are AND. `-p` adds to the object.

```text
pcbcraft parts search --supplier jlcpcb --query resistor params.json
pcbcraft parts search --supplier jlcpcb --query resistor - < params.json
pcbcraft parts search --supplier jlcpcb --query resistor -p package=0805 -p Resistance=10kΩ -p Tolerance=±1%
```

```json
{
  "package": "0805",
  "manufacturer": "UNI-ROYAL(Uniroyal Elec)",
  "Resistance": "10kΩ",
  "Tolerance": ["±1%", "±5%"]
}
```

Without `-` the standard input is not read, because a program that calls pcbcraft may keep it open for ever. When something waits there, the search says that it was not read.

`package` and `manufacturer` filter those catalog fields. Every other key is a product attribute. The name and the value are the catalog's own spelling, the same strings `components show` prints. `10kΩ` is not `10k` or `10000`.

`--limit` defaults to 10 and must be from 1 to 50. `--include-out-of-stock` keeps empty stock. `--basic` keeps basic and preferred parts only.

`library` in each hit is `basic`, `preferred`, or `extended`. In JLCPCB's Economic assembly an extended part has a feeder loading fee, and a basic or preferred part does not. Standard assembly has the fee for basic and extended parts alike.

`pcbcraft mcp` exposes this command as `parts_search`. There is no stdin on that tool. Pass the object as `attributes`, the file as `params`, and each `-p` value in `param`.

## Parts of the project

`pcbcraft components sync board.kicad_pro` reads the part numbers on the schematic, [spare parts](#spare-parts) included, and writes their catalog cards, with the electrical parameters, to `.pcbcraft/components.sqlite3`. The catalog and electrical [tests](tests.md) read them there, without the network. Run it again when a part number changed. A card that is already there is kept, so after a changed part only the new number is fetched. `--refresh` fetches every number again. A number that could not be fetched is named, and the others are stored.

`pcbcraft components show C12345` prints one stored card as JSON, with the moment when it was fetched: `"fetchedAt": "2026-12-24T10:11:12Z"`. What the part can do does not change, but its stock and its price are of that day. `pcbcraft parts search C12345` asks for those of now, and `--refresh` renews the cards. The MCP tools are `components_sync` and `components_show`.

## Spare parts

A part can be gone on the day of the order. Name what may be ordered in its place in one more field of the symbol, while you choose the part and have its datasheet open:

| Field | Value |
|---|---|
| `LCSC` | The part that is ordered |
| `LCSC-Fallback` | LCSC numbers separated by commas, the best one first: `C2837531, C318884` |

This is how pcbcraft writes spare parts, and these commands read the field:

- The test [`PartAvailability`](tests/PartAvailability.md) looks for the spare parts when there is too little of the first one, and names the one that has enough.
- [`export bom` and `export cpl`](exporting.md#order-a-spare-part) order a spare part with `--use-fallback SW1`. Nothing is replaced without being asked.
- `components sync` fetches the cards of the spare parts too, and [`CatalogValue`](tests/CatalogValue.md) holds them against the value of the schematic.

A spare part has to fit the same pads with the same pins, and to be at least as good in what the circuit needs. A text that is not an LCSC number, a number that is there twice, and the number of the part itself are mistakes.

## Download a footprint

`pcbcraft parts download-model C2040` saves the EasyEDA footprint to `.pcbcraft/EasyEDA.pretty` and, when EasyEDA publishes one, the STEP model to `.pcbcraft/EasyEDA.3dshapes`. Several LCSC numbers can be given. A missing 3D model still saves the footprint. The report uses one word per number: `model` when both files were written, `footprint` when only the footprint was written, and `failed` when nothing was saved. One failure does not stop the rest. The command exits 0 when every number has a footprint.

`--models-only` writes the STEP files and no footprints, for a project that has its footprints and lost the models, or whose footprints you have changed. The files get the names that the footprints from EasyEDA look for. A number without a model is then `failed`.

The footprint has the pads, the silkscreen, the body outline on `F.Fab`, and a courtyard 0.25 mm around the pads and the body. The 3D model is placed by its own file, which KiCad reads: in the middle of the anchor of EasyEDA, with its lowest point at the height that EasyEDA gives. A part with holes keeps the height of EasyEDA's own drawing, because its pins can be longer in one of them. Without KiCad, that drawing places every model, and a note says so. **Sometimes the two are not the same drawing.** Then a note asks you to look at pin 1 in the 3D viewer, because the file can be turned in another way. Downloading a number again replaces its footprint and its model.

Footprints saved by pcbcraft before 2026-12-22 are mirrored, so most parts with more than two pads have their pins in the wrong order. Download them again, and check every board that uses one.

EasyEDA refuses an address that asks for many parts in a short time, and the report then says HTTP 403. What came before that is saved. Run the same command again after a few minutes: the answers of EasyEDA are kept for 30 days in `~/.cache/pcbcraft/easyeda`, so it goes on where it was refused. Delete that directory to ask for everything anew.

*EasyEDA has no drawing of this number* is another answer, and a final one. Another part of the same maker in the same package often fits the same pads. The first command says the maker and the package, and the second one finds the others:

```text
pcbcraft parts search --supplier jlcpcb --query C6514133
pcbcraft parts search --supplier jlcpcb --query DFN2020-3 -p manufacturer=Nexperia -p package=DFN2020-3
```

`--library` chooses the parent directory of the two library folders. `--project board.kicad_pro` registers the footprint library in that project's `fp-lib-table`. Without `--project`, the report prints the library entry to paste into the table. EasyEDA Pro footprints are not converted.

`pcbcraft mcp` exposes this command as `parts_download_model`. `lcsc` is the list of numbers. `library` and `project` are optional paths relative to `cwd`, and `models_only` is `--models-only`.

## Compare a footprint with its original

A footprint that was copied into the library of the project and changed there can have a mistake that no check sees, because board, library, and schematic agree with each other. `pcbcraft footprint compare` says what was changed, first the copy and then the footprint that it was made from:

```text
pcbcraft footprint compare own:EC11E_H20mm_Hole Rotary_Encoder:RotaryEncoder_Alps_EC11E-Switch_Vertical_H20mm
```

`pads` names each pad that is new, gone, or at another place, and those with another size, shape, or hole: `pad MP is at 1.85,11.15 instead of 7.50,-3.10`. `looks` has what does not decide whether the part fits: the corners of a pad, solder mask, paste, and drawings. The places are those of the footprint editor. `whole` says `mirrored` or `turned by 90°` when that explains all pads. With `same: true` there is no difference.

Both names are `Library:Name`, from the libraries that KiCad knows for the project. The exit code is 0 for different footprints too, because a copy is changed on purpose. The MCP tool is `footprint_compare`. The test [`FootprintSync`](tests/FootprintSync.md) compares the board with its libraries in the same way.

## Take the footprints of a board into a library

A board has a copy of every footprint. When their library is not there, or when a footprint was changed on the board, `pcbcraft footprint export` writes them into a library of the project:

```text
pcbcraft footprint export --library mine
```

Each footprint is one file in `mine.pretty` beside the project file, and `fp-lib-table` gets the library when it does not have it. `--library` can also name a library that the project has. In the file a footprint is on the front, not turned, and without what the board and the symbol gave it: nets, fields, ids, and marks such as *do not populate*. Its reference is `REF**`, and its texts are where [most parts](kicad.md#update-the-board-from-the-schematic) have them.

- When parts have the same footprint and it is drawn in another way on some of them, the library gets the one of most parts, and `notes` names the others. Keepouts are not compared.
- A footprint that the library has already stays as it is. When it is drawn in another way there, nothing is written, and the error names it.

`footprints` in the answer has each `footprint` with its `parts`, and `written`. The schematic still has the old names. A [script](scripting.md) gives it the new ones, and the board follows with [`kicad update-pcb`](kicad.md#update-the-board-from-the-schematic):

```rhai
// needs: kicad-cli, project
let made = footprint_export(#{ library: "mine" });
let s = schematic();
let known = s.parts.map(|part| part.ref);
let d = s.draft();
for one in made.footprints {
    for part in one.parts {
        if part in known { d.set(part, #{ footprint: one.footprint }); }
    }
}
emit(d.apply());
```

A part that is only on the board has no symbol to change, so the script leaves it out. `update-pcb --footprint H3=mine:Hole` gives it the new name.

## Download a datasheet

`pcbcraft parts download-datasheet --supplier lcsc C55266 --output-dir=datasheets/C55266` reads the LCSC product page and writes into that directory. It does not add a part-number subdirectory. `--supplier` accepts `lcsc`. The part number is `C` plus digits; letter case does not matter.

JLCPCB assembles parts that LCSC has no page for. The datasheet is then the one that JLCPCB keeps for the number, without the files in `extra/`, and a warning says so. When nobody has one, the answer says whether the part exists: *there is no part C1* or *no datasheet of C1*.

```text
datasheets/C55266/
  datasheet.pdf
  datasheet.md
  images/
  extra/
```

`datasheet.md` is the datasheet with a short header (LCSC number, manufacturer, source URL, SHA-256, page count). Figures from the PDF are PNG files in `images/`, and the markdown links them as `images/…`. Product photos, RoHS files, and the EasyEDA symbol and footprint drawings go in `extra/` and are not converted. The blank LCSC photo is skipped. A file of `extra/` that cannot be fetched is a warning, and the datasheet is saved without it. A second run replaces `datasheet.pdf`, `datasheet.md`, `images/`, and `extra/`, and leaves every other file in the directory alone.

The conversion runs PyMuPDF from `~/.pcbcraft/venv/download-datasheet`. The first `download-datasheet` creates that virtual environment and installs `pymupdf==2.1`. Later runs reuse it. When the PDF has only pictures and no text, a warning and `datasheet.md` say so: look at `datasheet.pdf` itself. An image inside a table cell is placed under the table; the words and numbers stay in the markdown.

`pcbcraft mcp` exposes this command as `parts_download_datasheet`. `output_dir` is relative to `cwd`.
