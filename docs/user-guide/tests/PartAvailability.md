# PartAvailability

[Tests](../tests.md)

Stock of every LCSC and PCBWay number on the schematic. A quantity below the minimum fails. A number with no stock figure fails. A lookup error fails. A schematic with no catalog numbers fails the file. Parts that are not fitted, or are not in the bill of materials, are not asked for, because nobody orders them. A sheet that is left out as a whole counts for all its parts.

`variant` asks for the parts of [one variant](../tests.md#one-variant).

`pcbcraft tests init defaults` writes `availability-test.json` with `defaultMinimum` set to 10. Omitting that field later means 100. `part` maps one catalog number to its own minimum. A number that is not on the schematic fails its own line, with the closest numbers that are.

```json
{
  "type": "PartAvailability",
  "spec": {
    "project": "../../board.kicad_pro",
    "defaultMinimum": 10,
    "part": { "C12345": 50 }
  }
}
```

## Spare parts

A symbol can name [spare parts](../parts.md#spare-parts) in the field `LCSC-Fallback`. They are asked for only when there is too little of the first one:

- When one of them has enough, the line is a warning. It has both quantities, and the option for the export: `stock 12 is below 100; the spare part C2837531 has 5400. Export the BOM and the CPL with --use-fallback SW1,SW2`.
- When none has enough, the line fails and names them all.
- A symbol without a spare part fails, also when another symbol with the same number has one.

A mistake in the field fails the line even while the first part is there: a text that is not a number, a number that is there twice, or the number of the part itself. A spare part needs as many pieces as the first one, unless `part` has a minimum for it.

## Your own stock

`ownStock` says what you have in stock at JLCPCB, by LCSC number:

```json
{
  "type": "PartAvailability",
  "spec": {
    "project": "../../board.kicad_pro",
    "ownStock": { "C45783": 120 }
  }
}
```

It counts instead of the public stock when it is enough, and the line says so: `120 of your own stock at JLCPCB`. When it is not enough, the public stock decides: the two are not added up. pcbcraft cannot read your account, so change the number after each order.

## Lines

One line per catalog number. The same number on both suppliers is printed as `lcsc:C12345` and `pcbway:C12345`. A skip is `PartAvailability.C12345`.
