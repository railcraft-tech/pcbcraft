use std::collections::BTreeSet;
use std::path::PathBuf;

use pcbcraft_application::ports::{SchematicTrial, SymbolLibrary};
use pcbcraft_domain::schematic::{
    GlobalSign, LabelShape, Marks, Moving, NewSymbol, Place, Plan, Spot, Turn, GRID,
};
use pcbcraft_domain::validate::Severity;

use super::sheet::{KICAD_10, KICAD_11};
use super::trial::Copy;
use super::*;
use crate::schematic::read;
use crate::schematic::tests::{nets_of, Pins};
use crate::scratch::ScratchDir;
use crate::{KiCad, KiCadCli};

/// Whether the tests run with KiCad 11.
fn is_kicad_11() -> bool {
    KiCadCli::from_env().version().unwrap().0 >= 11
}

/// Writes a sheet as this KiCad does.
fn write_again(sheet: &Path) {
    let args = ["sch", "upgrade", "--force"].map(str::to_string);
    let args = [args.to_vec(), vec![sheet.display().to_string()]].concat();
    KiCadCli::from_env().run(&args).unwrap();
}

/// A project with one sheet and nothing on it.
fn empty_project() -> (ScratchDir, PathBuf) {
    let folder = ScratchDir::new("new-schematic");
    std::fs::write(folder.join("demo.kicad_pro"), "{}").unwrap();
    let sheet = Sheet {
        id: "11111111-1111-4111-8111-111111111111".to_string(),
        paper: Spot::from_mm(297.0, 210.0),
        ..Sheet::default()
    };
    let format = if is_kicad_11() { KICAD_11 } else { KICAD_10 };
    let text = SheetText::empty(&sheet, format).unwrap().text;
    let end = text.rfind(')').unwrap();
    let page = "\t(sheet_instances\n\t\t(path \"/\"\n\t\t\t(page \"1\")\n\t\t)\n\t)\n";
    let main = folder.join("demo.kicad_sch");
    std::fs::write(&main, format!("{}{page}{}", &text[..end], &text[end..])).unwrap();
    (folder, main)
}

/// Ids like those of KiCad, the same ones in every run.
fn ids() -> impl FnMut() -> String {
    let mut count = 0;
    move || {
        count += 1;
        format!("{count:08x}-0000-4000-8000-{count:012x}")
    }
}

struct Bench {
    kicad: KiCad,
    folder: PathBuf,
    plan: Plan,
}

impl Bench {
    fn new(main: &Path) -> Self {
        Self {
            kicad: KiCad::from_env(),
            folder: main.parent().unwrap().to_path_buf(),
            plan: Plan::new(read(main).unwrap()),
        }
    }

    /// `at` is in steps of 1.27 mm.
    fn part(&mut self, id: &str, reference: &str, value: &str, at: (i64, i64, f64), place: Place) {
        let lib = self.kicad.symbol(&self.folder, id).unwrap();
        let mut fields = Vec::new();
        if !value.is_empty() {
            fields.push(("Value".to_string(), value.to_string()));
        }
        let new = NewSymbol {
            lib: Arc::new(lib),
            reference: reference.to_string(),
            at: Spot::new(at.0 * GRID, at.1 * GRID),
            turn: Turn::new(at.2, None),
            unit: 1,
            fields,
            marks: Marks::default(),
        };
        let placed = self.plan.place(new, place, false).unwrap();
        placed.unwrap_or_else(|crowd| panic!("{reference}: {crowd:?}"));
    }

    fn supply(&self, id: &str) -> GlobalSign {
        let lib = Arc::new(self.kicad.symbol(&self.folder, id).unwrap());
        let symbol = Symbol::new(String::new(), lib, Spot::default(), Turn::default(), 1);
        GlobalSign::supply(&symbol).unwrap()
    }

    fn net(&mut self, name: &str, sign: Option<GlobalSign>, pins: &[&str]) {
        let ends = self.ends(pins);
        self.plan.name(&ends, name, sign, false).unwrap();
    }

    fn connect(&mut self, pins: &[&str]) {
        let ends = self.ends(pins);
        self.plan.connect(&ends, false).unwrap();
    }

    fn ends(&self, pins: &[&str]) -> Vec<pcbcraft_domain::schematic::End> {
        let ends = pins.iter().flat_map(|pin| self.plan.ends(pin).unwrap());
        ends.collect()
    }

    fn source(&mut self, pins: &[&str]) {
        let lib = Arc::new(self.kicad.symbol(&self.folder, "power:PWR_FLAG").unwrap());
        let flag = Symbol::new(String::new(), lib, Spot::default(), Turn::default(), 1);
        let ends = self.ends(pins);
        self.plan.add_sources(&ends, flag);
    }
}

/// Writes a change to a copy, and compares it with what KiCad makes of it.
fn check(main: &Path, old: &Schematic, new: &Schematic) -> Copy {
    let sheets = write(main, old, new).unwrap();
    let copy = Copy::of(main, new, sheets, &KiCadCli::from_env()).unwrap();
    same(new, &read(&copy.main).unwrap()).unwrap();

    let own: BTreeSet<_> = nets_of(new).into_values().collect();
    let kicad = copy.nets().unwrap().into_iter();
    let kicad: Pins = kicad
        .map(|net| {
            let pins = net.pins.into_iter();
            (
                net.name,
                pins.map(|(part, pin)| format!("{part}.{pin}")).collect(),
            )
        })
        .collect();
    let kicad: BTreeSet<_> = kicad.into_values().collect();
    let apart: Vec<_> = own.symmetric_difference(&kicad).take(5).collect();
    assert!(apart.is_empty(), "{apart:?}");

    // KiCad would write the very same text.
    let is_11 = is_kicad_11();
    for sheet in copy.sheets() {
        let (file, Some(text)) = (&sheet.file, &sheet.after) else {
            continue;
        };
        let path = copy.main.parent().unwrap().join(file);
        write_again(&path);
        let again = std::fs::read_to_string(&path).unwrap();
        let without = |text: &str| {
            let mut is_symbols = false;
            let own = text.lines().filter(|line| {
                // KiCad 11 has its own order for the pins of library symbols, and
                // gives them empty units.
                is_symbols = is_11 && (is_symbols && *line != "\t)" || *line == "\t(lib_symbols");
                !is_symbols && !line.starts_with("\t(generator") && *line != "\t(embedded_fonts no)"
            });
            own.map(str::to_string).collect::<Vec<_>>()
        };
        let (own, again) = (without(text), without(&again));
        let first = own.iter().zip(&again).position(|(own, again)| own != again);
        if let Some(line) = first {
            let near = line.saturating_sub(12)..(line + 6);
            let show = |lines: &[String]| lines[near.start..near.end.min(lines.len())].join("\n");
            panic!(
                "{file} line {line}:\n{}\n--- KiCad:\n{}",
                show(&own),
                show(&again)
            );
        }
        assert_eq!(own.len(), again.len(), "{file}");
    }
    copy
}

#[test]
#[ignore = "runs the installed kicad-cli, about 3 s of CPU"]
fn the_installed_kicad_reads_a_new_circuit_as_it_was_planned() {
    let (_folder, main) = empty_project();
    let mut bench = Bench::new(&main);
    let old = bench.plan.original().clone();
    let plan = &mut bench.plan;
    let power = plan
        .add_sheet(0, "Power", "power.kicad_sch", "Power supply", None)
        .unwrap();
    let logic = plan
        .add_sheet(0, "Logic", "logic.kicad_sch", "", None)
        .unwrap();
    let supply = plan.add_group(power, "ldo", "3.3 V supply", None).unwrap();
    let input = plan
        .add_group(power, "input", "Input \"5 V\"", None)
        .unwrap();
    let mcu = plan
        .add_group(logic, "mcu", "Microcontroller", None)
        .unwrap();
    let (supply, input, mcu) = (Place::Group(supply), Place::Group(input), Place::Group(mcu));

    bench.part(
        "Regulator_Linear:AMS1117-3.3",
        "U1",
        "",
        (0, 0, 0.0),
        supply,
    );
    bench.part("Device:C", "C1", "10u", (-14, 6, 0.0), supply);
    bench.part("Device:C", "C2", "22u", (14, 6, 0.0), supply);
    bench.part(
        "Connector_Generic:Conn_01x02",
        "J1",
        "5 V",
        (0, 0, 180.0),
        input,
    );
    bench.part("MCU_ST_STM32G0:STM32G030F6Px", "U2", "", (0, 0, 0.0), mcu);
    bench.part("Device:C", "C3", "100n", (24, -10, 0.0), mcu);
    bench.part("Device:R", "R1", "10k", (30, 10, 90.0), mcu);
    bench.part("Device:LED", "D1", "", (44, 10, 180.0), mcu);

    let gnd = bench.supply("power:GND");
    let positive = bench.supply("power:+3V3");
    let pins = ["U1.GND", "C1.2", "C2.2", "J1.2", "U2.VSS", "C3.2", "D1.K"];
    bench.net("GND", Some(gnd), &pins);
    bench.net("+3V3", Some(positive), &["U1.VO", "C2.1", "U2.VDD", "C3.1"]);
    bench.net("VIN", None, &["J1.1", "U1.VI", "C1.1"]);
    bench.connect(&["R1.2", "D1.A"]);
    bench.connect(&["U2.PA5", "R1.1"]);
    bench.net(
        "ENABLE",
        Some(GlobalSign::Label(LabelShape::Input)),
        &["U2.PA4"],
    );
    bench.source(&["J1.1", "J1.2"]);
    let mut open = Vec::new();
    for found in bench.plan.part("U2").unwrap() {
        for pin in &found.symbol.lib.pins {
            let end = bench.plan.ends(&format!("U2.{}", pin.number)).unwrap();
            let net = bench.plan.net_of(&end[0]).unwrap();
            if bench.plan.net_ends(net).count() == 1 && !pin.name.contains("PA4") {
                open.extend(end);
            }
        }
    }
    bench.plan.leave_open(&open).unwrap();

    let drawing = bench.plan.draw();
    assert_eq!(drawing.mistakes, []);
    let missed: Vec<_> = drawing
        .nets
        .iter()
        .filter(|net| !net.missed.is_empty())
        .collect();
    assert!(missed.is_empty(), "{missed:?}");
    let (new, _) = drawing.schematic.with_ids(&old, ids());
    let copy = check(&main, &old, &new);
    let findings = copy.erc().unwrap();
    // ENABLE leads nowhere yet.
    let findings: Vec<_> = findings
        .iter()
        .map(|own| (own.violation.kind.as_str(), own.violation.severity))
        .collect();
    assert_eq!(findings, [("isolated_pin_label", Severity::Warning)]);
    // Each page has a drawing of its own.
    let titles = ["Power", "3.3 V supply", "Microcontroller"];
    for (page, title) in ["/", "/Power/", "/Logic/"].into_iter().zip(titles) {
        let svg = copy.svg(page).unwrap();
        let has = |title: &str| svg.contains(&format!("<desc>{title}</desc>"));
        let only = titles.iter().all(|other| has(other) == (*other == title));
        assert!(only, "{page}");
    }
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count.max(1) as u64) as usize
    }
}

/// Changes a project in many small ways. What is not possible is left out.
fn shuffle(bench: &mut Bench, dice: &mut Dice) -> Vec<String> {
    let mut done = Vec::new();
    let pages = bench.plan.schematic().pages.len();
    let below = bench
        .plan
        .add_sheet(0, "Extra", "extra.kicad_sch", "More", None)
        .unwrap();
    let mut places = Vec::new();
    for (index, page) in [below, dice.below(pages), dice.below(pages)]
        .into_iter()
        .enumerate()
    {
        let name = format!("group {index}");
        if let Ok(group) = bench.plan.add_group(page, &name, &name, None) {
            places.push(Place::Group(group));
        }
    }
    let references = |plan: &Plan| {
        let parts = plan.symbols().filter(|found| found.symbol.is_part());
        let names = parts.map(|found| {
            let page = &plan.schematic().pages[found.page];
            found.symbol.reference(&page.path).to_string()
        });
        names.collect::<Vec<_>>()
    };
    for (index, place) in places.iter().enumerate() {
        for step in 0..3 {
            let id = ["Device:R", "Device:C", "Device:LED"][dice.below(3)];
            let turn = [0.0, 90.0, 180.0, 270.0][dice.below(4)];
            let name = format!("{}?", ["R", "C", "D"][step]);
            bench.part(id, &name, "", (step as i64 * 14, 0, turn), *place);
            done.push(format!("{id} in group {index}"));
        }
    }
    for _ in 0..12 {
        let names = references(&bench.plan);
        let part = names[dice.below(names.len())].clone();
        let other = names[dice.below(names.len())].clone();
        let pin = |plan: &Plan, name: &str, dice: &mut Dice| {
            let found = plan.part(name).ok()?;
            let pins = &found.first()?.symbol.lib.pins;
            let number = pins.get(dice.below(pins.len()))?.number.clone();
            plan.ends(&format!("{name}.{number}")).ok()
        };
        let result = match dice.below(7) {
            0 => bench.plan.remove_part(&part, None).map(|()| "removed"),
            1 => {
                let at = bench.plan.part(&part).unwrap()[0].symbol.at;
                let by = Spot::new(dice.below(9) as i64 - 4, dice.below(9) as i64 - 4);
                let to = Moving {
                    at: Some((at + by.times(2 * GRID)).on_grid()),
                    turn: (dice.below(2) == 0).then(|| Turn::new(90.0, None)),
                    place: None,
                };
                let moved = bench.plan.move_part(&part, None, to, true);
                moved.map(|_| "moved")
            }
            2 => {
                let fields = [
                    ("Value".to_string(), "4k7 \"1 %\"".to_string()),
                    ("LCSC".to_string(), "C1234".to_string()),
                ];
                bench.plan.set_fields(&part, &fields).map(|()| "changed")
            }
            3 => {
                let marks = Marks {
                    dnp: Some(true),
                    in_bom: Some(false),
                    in_pos: Some(false),
                };
                bench.plan.set_marks(&part, marks).map(|()| "not fitted")
            }
            4 => match pin(&bench.plan, &part, dice) {
                Some(ends) => bench.plan.disconnect(&ends).map(|()| "disconnected"),
                None => continue,
            },
            _ => {
                let ends = [&part, &other].map(|name| pin(&bench.plan, name, dice));
                let [Some(one), Some(two)] = ends else {
                    continue;
                };
                let ends = [one, two].concat();
                bench.plan.connect(&ends, false).map(|_| "connected")
            }
        };
        match result {
            Ok(what) => done.push(format!("{part} {what} ({other})")),
            Err(why) => done.push(format!("  not {part}: {why}")),
        }
    }
    done
}

/// A copy of a demo project in the format of this KiCad.
fn demo(name: &str) -> (ScratchDir, PathBuf) {
    let folder = ScratchDir::new("demo");
    let files = std::fs::read_dir(Path::new("/usr/share/kicad/demos").join(name)).unwrap();
    for file in files.map(|file| file.unwrap().path()) {
        if file.is_file() {
            let to = folder.join(file.file_name().unwrap());
            std::fs::copy(&file, &to).unwrap();
            if to.extension().is_some_and(|end| end == "kicad_sch") {
                write_again(&to);
            }
        }
    }
    let main = folder.join(name).with_extension("kicad_sch");
    (folder, main)
}

#[test]
#[ignore = "runs the installed kicad-cli on its demo projects, about 60 s of CPU"]
fn the_installed_kicad_reads_changed_demos_as_they_were_planned() {
    let demos = ["video", "complex_hierarchy", "kit-dev-coldfire-xilinx_5213"];
    let demos = demos.map(demo);
    let jobs = demos
        .iter()
        .flat_map(|(_, main)| (1..=4).map(move |seed| (main, seed)));
    let jobs = std::sync::Mutex::new(jobs.collect::<Vec<(&PathBuf, u64)>>());
    let next = || jobs.lock().unwrap().pop();
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while let Some((main, seed)) = next() {
                    let mut bench = Bench::new(main);
                    let old = bench.plan.original().clone();
                    let done = shuffle(
                        &mut bench,
                        &mut Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
                    );
                    let drawing = bench.plan.draw();
                    assert_eq!(drawing.mistakes, [], "{}: {done:#?}", main.display());
                    let (new, _) = drawing.schematic.with_ids(&old, ids());
                    let copy = check(main, &old, &new);
                    if seed == 1 {
                        for page in &new.pages {
                            copy.svg(&page.name).unwrap();
                        }
                    }
                }
            });
        }
    });
}
