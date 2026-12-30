# A report as PDF

[User guide](README.md)

`pcbcraft export report` sets Markdown files as one PDF on A4, for a customer or a laboratory. Write a review yourself, or let an agent write it, and put the [record of the tests](evidence.md) behind it:

```text
$ pcbcraft export report review.md board-evidence.md
Pages: 9
Wrote /home/me/power-meter/review.pdf
```

It needs no browser and no other program, and it loads nothing from the network.

- The files stand in the PDF in the order in which you name them. Each begins a new page.
- The first heading of the first file is the title. It stands in large letters on the first page and in the header of the others. `--title "Power meter, revision C"` gives another one.
- Without `-o report.pdf` the PDF has the name of the first file and lies beside it.
- A report of three pages or more with at least four headings gets a table of contents. Every report with headings has bookmarks.
- The same files give the same PDF, byte for byte. So it has no date of its own: write the date into the text.

## What a file can contain

| In Markdown | In the PDF |
| --- | --- |
| `#` to `######` | Headings. None of them stands alone at the end of a page |
| `**bold**`, `*italic*`, `` `code` ``, `~~struck~~` | The same |
| Lists with `-` or `1.`, in each other, and `- [x]` | Bullets, numbers, and boxes |
| `> text` | A call-out with a bar at its side. `> [!WARNING]` puts the word Warning above it; `NOTE`, `TIP`, `IMPORTANT`, and `CAUTION` do the same. The words are English. For another language begin the quote with a bold word |
| Three backticks | A block of code. Long lines go on in the next one |
| `---` | A line |
| A table | The columns get their width from what is in them, and `--:` moves one to the right. The head comes again on each page. With many columns the letters are smaller |
| `<br>` | A new line, also in a cell |
| `![caption](charts/vin.png)` | A picture with its caption below, also in a cell of a table |
| `[text](https://…)`, or the address alone | A link that can be clicked. A link to a file or to a heading is only text |

Other HTML stays in the text as you wrote it, and a note names the lines. A comment `<!-- … -->` is left out.

## Pictures

A picture is a PNG, and its path is relative to the Markdown file. For a space in the name write `%20`. White or transparent margins around it are cut off, because a long board in a square picture would be small. It is as large as on a screen, or as wide as the text when it is larger than that.

A picture that is missing, is no PNG, or lies on the web is an error. The message names the file and the line, and no PDF is written:

```text
review.md:14: the picture charts/vin.png: there is no such file
No report was written.
```

Two pictures beside each other are a table:

```markdown
| Front | Back |
| --- | --- |
| ![](front.png) | ![](back.png) |
```

[`export 2d`](exporting.md#2d-view) draws the board, and [`chart`](scripting-api/chart.md) in a script draws curves.

## Letters

The font has Latin, Greek, and Cyrillic letters and the signs of electronics and mathematics, such as Ω, µ, ±, ≤, →, ✓, and ⚠. It has no coloured emoji: ✅ and ❌ become ✔ and ✘. For every other letter that it does not have, � stands in the PDF, and a note says which ones they are:

```text
� stands for what the font does not have: 🔴 (U+1F534, 2 times)
```

Write a word instead, such as "high".

The text of the PDF can be searched and copied.
