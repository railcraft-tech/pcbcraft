# 021: A review of a board for CE, with a report

Asked on 2026-12-30: a skill with detailed instructions for `pcbcraft.yaml`, for the tests that matter for EMC and radio, for what to look at, and for how to read the results. With it a prompt template `/review-pcb-ce` that uses the skill and ends in a PDF with measurements and charts. Only the prompt template makes the PDF.

## Decisions

- **Two folders in `dist/.skills`.** `pcbcraft-certification` is what an agent has to know, and it is read whenever somebody asks about CE, EMC, or radio approval. `review-pcb-ce` is the prompt template: `disable-model-invocation: true` in its head means that only a person starts it, by typing `/review-pcb-ce`. Claude Code has made commands and skills one thing, and Cursor turns its commands into such skills too. So `pcbcraft skills install` brings both, and no second kind of file with its own installer is needed.
- The skill does not repeat the others. `emc` knows each check of the layout, `pcbcraft-evidence` the record, `compliance-eu` the law. The new one is the way through them: which facts to ask for, which file of a test to write for which question, what an answer means, and what is left for a laboratory.
- **The report is Markdown that the agent writes, and `pcbcraft export report` sets it as PDF.** An agent writes good Markdown, and a person can correct it. A fixed form filled from data could not say what a finding means for this board. No Python and no browser is needed.
- **The charts come out of the tests.** `Simulation`, `PortImmunity`, `FrequencyResponse`, and `SpectrumLimits` have the curve and the limit at hand when they judge. A chart that an agent draws afterwards with a script would be of another run, and maybe with another limit. `export evidence` writes them beside its page, and the page shows them.
- The record of `export evidence` is an appendix of the report, unchanged. What the agent says and what the tests said stay apart.
- **`pcbcraft-evidence` stays, and is only about the record** (asked and decided on 2026-12-30). Its first half said what a product has to show and which tests that needs, because `pcbcraft-certification` did not exist yet. That half moved there. One skill for both was turned down: a record is also made before an order or for a customer, without any CE.
- **A part is known by its symbol too.** On the real board `port-protection` took two diodes drawn as `D_TVS` for no clamps, because neither the order code nor the footprint said it. `SchematicSymbols` brings the name of the symbol, and the EMC checks read it.

## Stages

| Stage | What | Done when | State |
|---|---|---|---|
| 1. Charts | A line of these four tests carries the chart of what it judged, and `export evidence` writes them | A record of a real board shows each curve with its limit | Done 2026-12-30: seven charts for a copy of a real board, from four tests of its USB input |
| 2. Report | `pcbcraft export report a.md b.md -o report.pdf`: headings, tables, lists, pictures, links, page numbers, a table of contents | The record of a real board and a written review are one readable PDF | Done 2026-12-30: a Polish review and the record of a real board, nine pages |
| 3. Skill | `pcbcraft-certification` | Each file in it that is shown as an example runs | Done 2026-12-30: a test lets the program read each example, and those for a supply, a line, a filter, and a trace ran on a copy of a real board |
| 4. Prompt template | `review-pcb-ce` | A review of a copy of a real board, from the first question to the PDF | |

### Report

- **`lopdf` writes the file, not `printpdf` 0.7.** `printpdf` puts a random id and the time into every file, allows one bookmark for a page and none below another, has no links inside a document, and embeds fonts unpacked. `lopdf` is the crate below it and in the tree already, so nothing new comes along. `PdfRenderer` keeps `printpdf` for the drawings.
- **`pulldown-cmark` reads the Markdown** (MIT, without its default features, which would add an HTML writer and a command line). It brings one small crate, `unicase`.
- **A picture that is missing or no PNG is an error, and no PDF is written.** The report goes to somebody who cannot know that a picture belongs there, and a note scrolls by. The message names all of them at once, each with file and line. The same holds for a picture on the web.
- **Letters that the font does not have and HTML are notes.** They do not change what the report says, and `�` or the tag is visible in it. ✅ and ❌ are common in what agents write and become ✔ and ✘ without a note, because they say the same.
- **No oblique fonts.** Those of DejaVu are the upright ones, slanted by 11 degrees, so the PDF slants the upright ones. That saves a file for each face, and slanted text has every letter that upright text has.
- **The table of contents has no title,** because reports are written in several languages and pcbcraft does not know in which. It comes from three pages and four headings on. The labels of call-outs such as `[!WARNING]` are English, since the writer can use a bold word instead.
- **The first page has no header.** The title stands there in large letters.
- **White margins of a picture are cut off.** `export 2d` draws a square, so a long board would be a thin strip in a page of nothing.
- **The width of columns is tried, not calculated.** No single rule was good for both a table with checksums and one with long sentences. Eight ways are measured, and the lowest table with the fewest cut words wins.
- A report carries its three fonts whole, some 350 kB packed. Cutting them down to the letters of each report would save most of it and is not done.
- A wide picture of 2000 pixels is not made smaller. A laboratory may want to look closer.
