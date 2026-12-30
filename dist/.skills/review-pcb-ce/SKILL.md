---
name: review-pcb-ce
description: >
  Review a KiCad board for EMC and radio approval (CE, EMC directive, RED)
  from the first question to a PDF report with findings, measurements, and
  charts. Started only by the user, with /review-pcb-ce.
disable-model-invocation: true
argument-hint: "[project folder or .kicad_pro] [what matters most]"
---

# A review for CE, with a report

The user started this review and wants a PDF at the end. What the user typed behind the command: $ARGUMENTS

When nothing stands there, take the project in the current folder. When there are several, ask which one.

**Read [pcbcraft-certification](../pcbcraft-certification/SKILL.md) first.** It is the knowledge of this review, and its rules hold here. Its other pages are named below at the step that needs them: read each there, and not all at the beginning. This page has only the order of the work and what the report needs.

## What you may change

- A folder of its own for this review, `reviews/ce-<date>/` in the project. All that you write goes there, so that an older review stays.
- `pcbcraft.yaml` and new files in `tests/pcbcraft`, after the user has seen in step 2 what goes into them.
- In a file of a test that is there already only `bare` and `ignore`, for a false alarm. The files have no comments, so each one stands with its reason under "Warnings that are none" in the report.
- **Nothing else.** Do not repair the schematic or the board during the review: the report is about the state that the user has. Offer the repairs at the end. Make no commit.

## 1. Look

`board_summary`, the schematic, `pcbcraft.yaml`, `tests_list`, the papers of the project, and older reviews. `board_summary` of a large board is long: in a script, take from it what you need. Which programs are missing? Without ngspice there are no simulations and few charts, so say that at once and not in the report only. Is the board saved, with its zones filled? Do the title blocks of schematic and board have the same revision and date? When not, say it to the user, and write both into the report.

## 2. Ask once

Read [settings](../pcbcraft-certification/settings.md), and the first tables of [tests](../pcbcraft-certification/tests.md). Then one message with:

- the facts of the product that you found, each with its file, and those that nobody wrote down, as questions with a proposal;
- which rules and standards the review shall look at;
- what you want to add to `pcbcraft.yaml` and which tests, with a line for each: which question it answers, and where its limit comes from;
- what cannot be looked at here.

When no answer can come, because nobody is there to ask, go on with what is known. Put every assumption into the report, and leave out the tests whose limits only the user can know.

## 3. Test

1. Write the settings and the tests, by [tests](../pcbcraft-certification/tests.md). All of this review go into the group `certification`, together with `emc`, ERC, and DRC. `tests_list` has to take them all.
2. Run them. Repair mistakes in the files of the tests, and nothing on the board.
3. Look closer where it matters: `plane-gaps` always, with a picture of the worst place. `cap-loops` for each converter, `port-events` for variants of a clamp, `emi-filter` and `filter-damping` for an input filter, `pdn` for a supply that feeds a radio or a fast chip.
4. Calculate the worst case for each result that is close to its limit.
5. Judge each finding by [results](../pcbcraft-certification/results.md): A, B, C, or a false alarm with its reason. Look at the place on the board before you call something a false alarm.

## 4. Make the record and the pictures

```bash
pcbcraft export evidence --group certification -o reviews/ce-<date>/evidence
```

It writes `evidence.md`, `evidence.json`, and the folder `evidence-charts` with a chart of each curve that a test judged. It runs the tests of the group once more. Without `--group` it runs all of the project, also `PartAvailability` and `CplRotation`: they send part numbers to a supplier, and have nothing to do with this review. The record names the files that were left out, and the report says why.
 **Every number of the report comes from this record or from a script that you ran on the same files.** When the board changed since then, make it again.

Pictures go into `pictures/` in the same folder, as PNG:

- the board from both sides, `export_2d`;
- for each finding A the place, large enough to see the pads, with a mark: `export_2d` with `symbol`, or a script that marks it. `around_space: "7mm"` shows more around the part, and `highlight: ["/VBUS"]` its nets;
- the worst gap from `plane-gaps`.

Look at each picture before you use it. One that shows nothing is left out. White margins need no work: the PDF cuts them off.

## 5. Write the report

`review.md` in the same folder, in the language of the user, by the plan in [report.md](report.md), with [laboratory](../pcbcraft-certification/laboratory.md) for sections 4, 8, and 9. Short sentences, and one table instead of three paragraphs. The record stays as it is, in English.

- Keep three kinds of numbers apart: **measured on the file of the board** (distances, areas), **calculated** (with the values and models that you say), and **measured with an instrument** (a trace of the user). Never call the first two a measurement of the product.
- Take the charts from `evidence-charts`, and show each below the sentence that it proves. Under it: what was assumed, and what is not in it.
- Each limit has its source, each value of a datasheet its part and page.
- What was not looked at stands in the report too.

Then check it once with other eyes: go through every number and compare it with the record, through every reference and look whether it exists, and through the rules in [pcbcraft-certification](../pcbcraft-certification/SKILL.md#rules).

## 6. Make the PDF

```bash
pcbcraft export report reviews/ce-<date>/review.md reviews/ce-<date>/evidence.md -o reviews/ce-<date>/review.pdf
```

The record is the appendix. When it says that a picture is missing, repair the link. Look at the pages if you can: a table that is too wide, or a chart that nobody can read, goes back to step 5.

## 7. Tell the user

In the conversation, in ten lines at most:

1. Where the PDF is.
2. Whether the board can be ordered as it is, from the point of view of this review, and what decides that.
3. The findings A, each with its repair in a few words.
4. What nobody knows yet: tests without a result, questions without an answer, measurements.
5. An offer: which repairs you can do now, and that the review can be made again afterwards. Then the report says what changed.
