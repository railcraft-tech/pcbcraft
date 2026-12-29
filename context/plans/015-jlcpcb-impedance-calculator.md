# The impedance calculator of JLCPCB

Status: planned, decided, and built on 2026-12-29. All phases are done, see [Phases](#phases) and [What came out](#what-came-out). The guide is [stackups.md](../../docs/user-guide/stackups.md).

JLCPCB has a [calculator](https://jlcpcb.com/pcb-impedance-calculator) that says how wide a track has to be on each of its stackups. The skill `stackup-impedance` sends the reader there before every order, by hand. This plan brings it into pcbcraft, as one of several [providers](#providers).

| Question | Today | After |
|---|---|---|
| Which stackups does JLCPCB make for 4 layers and 1.6 mm? | A web page | `stackup_list` |
| Put this stackup into the board | By hand in KiCad's Board Setup | `stackup_apply` |
| How wide is 90 Ω with a gap of 0.15 mm on it? | The skill's tables, then the web page | `impedance_calculate` |
| Has the routed line 90 Ω? | `b.impedance` | The same, with the right stackup in the file |

The second row also belongs to a mistake: without a stackup, `b.impedance` said to set it with `board_setup`, which only reads copper thickness and never writes a stackup. The text now names `stackup_apply`, and KiCad's Board Setup.

## What was tried first

All of it on 2026-12-29: the scripts of the page were read, its configuration was fetched once with `curl`, and the page itself ran in a headless Chromium.

### How the page works

There is no formula in the page. The server calculates.

| Step | Request | Answer |
|---|---|---|
| Thicknesses for each number of layers | `POST /api/jlcTools/impedance/getLayerThickness` | JSON |
| Stackups with each sheet: thickness, εr, material | `POST /api/jlcTools/impedance/selectPageImpedanceDefaultTemplate` | JSON, 21 entries for 4 layers and 1.6 mm |
| Names for the order, default, extra fee | `POST /api/overseas-shop-cart/v1/shoppingCart/getImpedanceTemplateSettings` | JSON, 19 entries |
| Real copper thickness, and how much narrower a track is on top | `POST /api/jlcTools/impedance/impedance-config/copper-trace-width/list` | JSON |
| Solder mask | `POST /api/jlcTools/impedance/impedance-config/coverlay/list` | JSON |
| Calculate | `POST /api/jlcTools/impedance/calc` | Only `success`. **The result comes over a WebSocket**, `wss://tools.jlc.com/jlcTools/webSocket/{uuid}`, 1 to 2 s later |

- The requests need no account, no key, and no cookie.
- One request asks about one cross-section. `W2_CoatedMicrostrip1B` with `Zo` looks for the width, `CoatedMicrostrip1B` without it gives the impedance of a width. `accessId` ties the answer to the question.
- Lengths are in mil. `paramMd5` is not checked: the page sends the MD5 of an empty text.
- **It works without a browser and without the `Origin` of the page.** The first two tries, with Node and with `curl`, hung for 8 to 12 s. Later the same day it opened in 1.3 s, with and without that header. So the adapter needs a time limit and a second try.

### The eight kinds of line

| Line | Outer layer | Inner layer |
|---|---|---|
| Single | `CoatedMicrostrip1B` | `OffsetStripline1B1A` |
| Pair | `DiffEdgeCoupledCoatedMicrostrip1B` | `DiffOffsetStripline1B1A` |
| Single, ground beside it | `CoatedCoplanarWaveguideWithLowerGnd1B` | `OffsetCoplanarWaveguide1B1A` |
| Pair, ground beside it | `DiffCoatedCoplanarWaveguideWithLowerGnd1B` | `DiffOffsetCoplanarWaveguide1B1A` |

Values the page fills in for 1 oz outside and 0.5 oz inside: copper 1.6 and 0.6 mil, top 0.5 mil narrower than the foot, mask 1.0 mil beside and 0.6 mil on the copper with εr 3.8. The user guide says 0.7 mil and 1.2 mil, so the numbers come from the server and not from the guide.

On an inner layer `H1` is the way through the core, and `H2` the way through the prepreg **plus the copper of the track**.

### Three surprises

- **The page calculates with εr 4.3 for every material.** Its own stackups say 4.4 for 7628, 4.1 for 3313, and 3.91 for 1080. All 19 requests of one click had 4.3. For 0.35 mm on 7628 that is 50.5 Ω instead of 50.0. For 1080 the difference is larger.
- **The width it finds is coarse.** With a target of 50 Ω its answers had 49.6 to 50.5 Ω, and two stackups with 0.240 and 0.244 mm to the plane got the same width. That is its setting `ZoTol: 0.5`. With 0.02 the answer for 7628 is 0.3565 mm and 49.99 Ω instead of 0.3587 mm and 49.84 Ω, just as fast.
- **Many stackups cost extra.** Of 19 for 4 layers and 1.6 mm, 8 have a `fixedFee` of 110 or 330, in a currency that the answer does not name. 7628 and 3313 have none.

### Its numbers against ours

0.35 mm wide, 0.2104 mm above the plane, copper of 0.0406 mm:

| εr | JLCPCB | `b.impedance` (Elmer) | Difference |
|---|---|---|---|
| 4.3 | 50.48 Ω | 50.87 Ω | 0.8 % |
| 4.4 | 49.99 Ω | 50.38 Ω | 0.8 % |

Our model has straight sides and a mask of 0.02 mm with εr 3.5, so part of this can be closed.

Sizes from the skill's tables, asked at JLCPCB. They become the reference values of the tests:

| Line, in mm | Height | εr | The table says | JLCPCB |
|---|---|---|---|---|
| 0.16 | 0.0994 | 4.1 | 50 | 49.52 |
| Pair 0.24 / 0.15 | 0.2104 | 4.3 | 90 | 90.79 |
| Pair 0.14 / 0.15 | 0.0994 | 4.1 | 90 | 90.39 |
| 0.28, ground at 0.15 | 0.2104 | 4.3 | 50 | 49.01 |
| Pair 0.27 / 0.15, ground at 0.15 | 1.5 | 4.3 | 90 | 91.53 |
| Inner, 0.13 | 0.11 and 0.55 | 4.3 | 50 | 51.77 |
| Inner, pair 0.12 / 0.15 | 0.11 and 0.55 | 4.3 | 90 | 92.15 |

The tables of the skill are right within 4 %.

## What it will look like

```sh
pcbcraft stackup list --provider jlcpcb --layers 4 --thickness 1.6
pcbcraft stackup apply JLC04161H-7628 --provider jlcpcb
pcbcraft impedance --provider jlcpcb --ohms 90 --pair --gap 0.15
pcbcraft impedance --provider elmer --ohms 90 --pair --gap 0.15
pcbcraft impedance --provider elmer --width 0.35 --stackup JLC04161H-7628
```

| Tool | Arguments | Answer |
|---|---|---|
| `stackup_list` | `provider`; `layers`, `thickness`, `outer_oz`, `inner_oz`, from the board when there is one | Name, sheets with thickness and εr, finished thickness, default, extra fee |
| `stackup_apply` | `provider`, `name`, `input` | What changed. Refused when the number of copper layers differs |
| `impedance_calculate` | `provider`; `ohms` or `width`; `pair`, `gap`, `ground_gap`, `layer`, `above`, `below`; `stackup`, or that of the board; `epsilon` | For each stackup: width, gap, the impedance of exactly this width, planes, εr used, `provider`, `leftOut` |

- **Lengths are mm, layers have KiCad's names.** Mil and the names of the calculator stay in the adapter.
- **Without `stackup` it takes that of the board.** Without a board it asks for the stackups that cost nothing extra, not for all 19.
- **Widths are rounded to 0.01 mm, and the rounded width is calculated again.** So the answer names the impedance of the track that will be drawn.
- A width below the limit of the fabrication profile gets a warning, from `fab::limits`.
- It ends with the call of `board_net_classes_add` that stores the result. It does not make the class itself.
- Every tool is a function in scripts as well, from the registry.

### Providers

A provider can do one of two things, or both. They are two ports, because a program that calculates knows no factory, and a factory without a calculator still has stackups.

| Provider | Stackups | Calculates |
|---|---|---|
| `jlcpcb` | Yes | Yes, on its server |
| `elmer` | No | Yes, on this computer |
| Later: another factory, another solver or formula | One of them, or both | |

- **`provider` is required.** It has no default, and no provider stands in for another. When the chosen one does not answer, that is an error, which names the others that could be asked.
- **Both are free to combine.** Elmer calculates a stackup of JLCPCB, and JLCPCB calculates the stackup of the board, whoever made it.
- **The question is the same for all**: a `Line` in mm, and a wanted impedance or a width. What only one of them has, such as `ZoTol` or the size of a mesh, stays in its adapter.
- **A provider says what it cannot do**, for example 2 oz or a layer without a plane, before anything is asked. The error names the reason.
- **A new provider is one adapter and one line in the list.** The list makes the enum of the MCP schema, the help, and the error texts, so no tool changes.

## Decisions

The user decided the first four on 2026-12-29.

- **The tools serve any calculator**, not only that of JLCPCB. Elmer is the second one from the start, so the ports are proven with two.
- **The provider is an explicit argument.** The first draft had Elmer as a silent helper when JLCPCB does not answer. That is gone.
- **`jlcpcb` calculates with εr 4.3 by default**, as its page does, so both show the same number. `epsilon: "material"` takes the value of the sheet, and `leftOut` names it.
- **pcbcraft may send the `Origin` of the page** if the WebSocket wants it. It does not want it today, so it is not sent.
- **`elmer` takes the εr of the material by default**, as `b.impedance` does. Otherwise two answers of the same solver about the same track would differ. `epsilon` takes a number as well, so 4.3 makes both providers comparable.
- **The page is not copied as a formula.** Closed formulas are off by several per cent for pairs and for ground beside the line, and we already have a solver.
- **No browser.** pcbcraft does not start Chromium to get a number.
- **Few requests.** One after the other, one connection for all questions of a call, and a cache. The configuration is kept for 7 days, a calculation for 30. `--refresh` asks again.
- **Nothing about the project leaves the computer** but the numbers of the cross-section, and only with `provider: jlcpcb`.
- **2 oz outside is allowed with a note.** The page offers it, the user guide says it is not supported.
- Flexible boards and HDI are left out.

## Where the code goes

| Part | Where |
|---|---|
| `Stackup`, `Sheet`, and the cross-section `Line` (heights, copper, mask, gaps) from a stackup, a layer, and its planes | `domain/src/stackup/` |
| `Cut` from a `Line`, without a board. Mask and sloped sides are constants of the model, the same for every board | `domain/src/field/cut.rs`, `stack.rs` |
| Use cases: choose stackups, round, calculate again, compare with the limits. They know no provider by name | `application/src/stackup/` |
| Ports `StackupCatalog` and `ImpedanceCalculator` | `application/src/ports/stackup.rs` |
| `ImpedanceCalculator` over any `FieldSolver`: secant method, about 4 to 6 runs of under a second | `application/src/field/width.rs` |
| `jlcpcb`: requests, WebSocket, mil, the eight names | `suppliers/src/jlcpcb/` |
| Writing `(stackup ...)` and `(general (thickness ...))` with the check and the way back that `board_setup` has | `kicad/src/board_setup/stackup.rs` |
| The list of providers, and who makes or refuses one. `--no-elmer` holds here too | `cli/src/commands/providers.rs` |
| Commands and MCP tools | `cli/src/commands/stackup.rs` |

- New dependency: `tungstenite` with `rustls`, only in `suppliers`. `rustls` is there already through `ureq`.
- `kicad` writes, `suppliers` asks. Neither knows the other, the use case is between them.
- `ARCHITECTURE.md` changes in the same commits: two ports, the providers, the cache, and the new way out to `tools.jlc.com`.

## Phases

| Phase | Content | Done when | State |
|---|---|---|---|
| 0. Does the way hold? | The WebSocket without a browser, a finer width | Both answered | Done |
| 1. Stackups | `StackupCatalog`, `stackup_list`, `stackup_apply`, the cache, `stackup_apply` named in `StackError::NoStackup` | KiCad 10 loads the board, and `b.impedance` runs on it without assumed thicknesses | Done |
| 2. Cross-section | `Line` from a stackup, all eight kinds, `Cut` from a `Line` | Elmer is within 2 % of all reference values above | Done, within 1.5 % |
| 3. Provider `elmer` | `ImpedanceCalculator`, `impedance_calculate` | 50, 90, and 100 Ω on 7628 and 3313 agree with the page within 3 % | Done |
| 4. Provider `jlcpcb` | The adapter with the WebSocket | The same numbers as the page in the browser, and no tool had to change for it | Done |
| 5. Docs and skills | `docs/user-guide`, `scripting-api/tools.md`, `docs/MCP.md`, the skills `stackup-impedance`, `pcbcraft-fields`, and `pcbcraft` | The steps in "From the number to the board" need no web page | Done |

## What came out

- **The sloped sides were the missing part.** With straight sides an inner pair was 2.6 % off. The mesh was not the reason, it adds 0.1 to 0.4 %. With sides that lose 0.0127 mm on top, and the mask of the page (0.0152 mm on copper, 0.0254 mm beside it, εr 3.8), all nine reference values are within 1.5 %. `b.impedance` has the same model, so **its numbers moved by about 1 %**.
- **The way to `tools.jlc.com` loses packets.** Opening takes from 1.3 s to more than 9 s, by chance and at all eight addresses. So up to three tries run side by side, started 2.5 s apart, and a question whose answer is lost is asked again after 6 s. A call takes about 5 s, now and then 20 s.
- **Two stackups of two layers have one name**, `JLC0216`, for 1 and 2 oz. Ours adds `-2OZ` to the second.
- **Some cores come without copper**, as a sheet between two others. They count as insulation, and only a gap with one single core is the side of the core.
- **Stackups that will be withdrawn are marked in the name**, in Chinese. They get a `note`.
- **`stackup_apply` refuses a board that is open in KiCad**, as every other way to a board file does. The first version only noted it.
- `gap` without `pair` is an error, because it could mean the ground beside the line. That is `ground_gap`.

## Tests

- **Unit tests** with saved answers of the server, shortened: stackups, names in Chinese, entries without sheets ("custom"), a result, an error, a result that belongs to another question.
- **The use cases with a made-up provider**, so that nothing in them depends on JLCPCB or Elmer. A provider that fails gives an error, and no other one is asked.
- **`H1` and `H2`** for each inner layer of a 6 layer stackup, against the requests of the page.
- **Writing the stackup**: a board without one, one with another, a wrong number of layers, a board that is open in KiCad, and back again after a failed check.
- **`make test-kicad`**: KiCad loads the board and exports the same stackup.
- **`make test-fields`**: the reference values above.
- **`make test-online`**, new and only by hand: one question for each kind of line. It shows when JLCPCB has changed something.

## Risks

| Risk | What helps |
|---|---|
| JLCPCB changes the interface, or does not answer | An error that names the step and the other providers, and `make test-online` |
| The numbers change without notice; the guide says they may | The answer names the date of the configuration, and `--refresh` |
| Somebody takes the number for a promise | `leftOut`: ±10 % only with ordered impedance control, and the stackup has to be named in the order |
| A wrong plane is taken as the reference | The answer names the planes. With a board, the nets of the zones on them too |
