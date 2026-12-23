use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pcbcraft_domain::schematic::{drawn, shown, Look, Nets, Schematic};

use super::read;
use crate::command::KiCadCli;
use crate::netlist::parse_design;
use crate::scratch::ScratchDir;

/// The pins of parts by net, `U1.3`.
pub(crate) type Pins = BTreeMap<String, BTreeSet<String>>;

pub(crate) fn nets_of(schematic: &Schematic) -> Pins {
    let nets = Nets::of(schematic);
    let mut found = Pins::new();
    for (index, net) in nets.nets.iter().enumerate() {
        let pins = nets.pins(index).flat_map(|(page, symbol, pin)| {
            let page = &schematic.pages[page];
            let symbol = &schematic.sheets[page.sheet].symbols[symbol];
            let reference = symbol.reference(&page.path);
            let numbers = symbol.lib.pins[pin].numbers().into_iter();
            let numbers = numbers.filter(|_| symbol.is_part());
            let pins = numbers.map(|number| format!("{reference}.{number}"));
            pins.collect::<Vec<_>>()
        });
        let pins: BTreeSet<String> = pins.collect();
        if !pins.is_empty() {
            found.insert(shown(&net.name), pins);
        }
    }
    found
}

/// What KiCad itself connects, from its netlist.
fn nets_of_kicad(file: &Path) -> Pins {
    let scratch = ScratchDir::new("demo-nets");
    let output = scratch.join("nets.xml");
    let words = [
        "sch", "export", "netlist", "--format", "kicadxml", "--output",
    ];
    let mut args: Vec<String> = words.map(str::to_string).to_vec();
    args.extend([output.display().to_string(), file.display().to_string()]);
    KiCadCli::from_env().run(&args).unwrap();
    let (_, groups) = parse_design(&std::fs::read_to_string(&output).unwrap()).unwrap();
    let nets = groups.into_iter().map(|group| {
        let pins = group.pins.into_iter();
        let pins = pins.map(|pin| format!("{}.{}", pin.reference, pin.number));
        (shown(&group.name), pins.collect())
    });
    nets.collect()
}

/// The main sheets of the projects that come with KiCad.
fn demos() -> Vec<PathBuf> {
    let folders = std::fs::read_dir("/usr/share/kicad/demos").expect("KiCad's demo projects");
    let mut found = Vec::new();
    for folder in folders {
        let Ok(files) = std::fs::read_dir(folder.unwrap().path()) else {
            continue;
        };
        let files = files.map(|file| file.unwrap().path());
        let projects = files.filter(|file| file.extension().is_some_and(|end| end == "kicad_pro"));
        let sheets = projects.map(|project| project.with_extension("kicad_sch"));
        found.extend(sheets.filter(|sheet| sheet.exists()));
    }
    found.sort();
    found
}

#[test]
#[ignore = "runs the installed kicad-cli on its demo projects, about 20 s of CPU"]
fn the_installed_kicad_connects_its_demos_the_same_way() {
    let demos = Mutex::new(demos());
    let next = || demos.lock().unwrap().pop();
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while let Some(file) = next() {
                    let mut own = nets_of(&read(&file).unwrap());
                    let kicad = nets_of_kicad(&file);
                    // KiCad 11 lists pads, so a pin without one is missing.
                    let known: BTreeSet<_> = kicad.values().flatten().collect();
                    let all: usize = own.values().map(BTreeSet::len).sum();
                    own.values_mut()
                        .for_each(|pins| pins.retain(|pin| known.contains(pin)));
                    own.retain(|_, pins| !pins.is_empty());
                    assert!(all - known.len() <= 4, "{}", file.display());
                    let sets = |nets: &Pins| nets.values().cloned().collect::<BTreeSet<_>>();
                    let (ours, theirs) = (sets(&own), sets(&kicad));
                    let apart: Vec<_> = ours.symmetric_difference(&theirs).take(5).collect();
                    assert!(apart.is_empty(), "{}: {apart:?}", file.display());
                    // Of several equal names for a net KiCad takes the one that
                    // it comes across first.
                    let renamed = kicad.keys().filter(|name| !own.contains_key(*name));
                    let renamed: Vec<_> = renamed.collect();
                    assert!(renamed.len() * 50 <= kicad.len(), "{renamed:?}");
                }
            });
        }
    });
}

/// Each text of KiCad's drawing of a page, with the box around its strokes in
/// millimetres.
fn texts_of(svg: &str) -> Vec<(String, [f64; 4])> {
    let mut found = Vec::new();
    let mut pieces = svg.split("<g class=\"stroked-text\"><desc>");
    let mut before = pieces.next().unwrap_or_default();
    let mut pen = 0.0;
    for piece in pieces {
        if let Some(width) = before.rsplit("stroke-width:").next() {
            let width = width.split(';').next().unwrap_or_default();
            pen = width.trim().parse().unwrap_or(pen);
        }
        let (text, rest) = piece.split_once("</desc>").unwrap();
        let (strokes, after) = rest.split_once("</g>").unwrap();
        let text = text
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"");
        let mut numbers = strokes
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|word| word.parse::<f64>().ok());
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        while let (Some(x), Some(y)) = (numbers.next(), numbers.next()) {
            area = [
                area[0].min(x - pen / 2.0),
                area[1].min(y - pen / 2.0),
                area[2].max(x + pen / 2.0),
                area[3].max(y + pen / 2.0),
            ];
        }
        found.push((text.replace("&amp;", "&"), area));
        before = after;
    }
    found
}

#[test]
#[ignore = "runs the installed kicad-cli on its demo projects, about 5 s of CPU"]
fn the_installed_kicad_draws_texts_where_we_expect_them() {
    let names = ["stickhub", "complex_hierarchy", "video", "tiny_tapeout"];
    let demos = demos().into_iter().filter(|file| {
        let folder = file.parent().unwrap().file_name().unwrap();
        names.iter().any(|name| folder == *name)
    });
    for file in demos {
        let scratch = ScratchDir::new("demo-texts");
        let words = [
            "sch",
            "export",
            "svg",
            "--exclude-drawing-sheet",
            "--output",
        ];
        let mut args: Vec<String> = words.map(str::to_string).to_vec();
        args.extend([scratch.join(""), file.clone()].map(|path| path.display().to_string()));
        KiCadCli::from_env().run(&args).unwrap();
        let schematic = read(&file).unwrap();
        let (mut texts, mut near) = (0, 0);
        for page in &schematic.pages {
            let own = drawn(&schematic.sheets[page.sheet], &page.path);
            let mut name = file.file_stem().unwrap().to_string_lossy().into_owned();
            for part in page.name.split('/').filter(|part| !part.is_empty()) {
                name = format!("{name}-{part}");
            }
            let svg = std::fs::read_to_string(scratch.join(format!("{name}.svg"))).unwrap();
            for (text, area) in texts_of(&svg) {
                let parts = own.iter().flat_map(|drawn| &drawn.parts);
                let mut same = parts.filter(|(look, _)| *look == Look::Text(text.clone()));
                texts += 1;
                near += usize::from(same.any(|(_, area_here)| {
                    let (min, max) = (area_here.min.mm(), area_here.max.mm());
                    let sides = [min[0], min[1], max[0], max[1]].into_iter().zip(area);
                    sides
                        .into_iter()
                        .all(|(own, kicad)| (own - kicad).abs() < 0.7)
                }));
            }
        }
        // Notes of several lines are one text here and several in the drawing.
        assert!(
            near * 100 >= texts * 90,
            "{}: {near} of {texts}",
            file.display()
        );
    }
}

#[test]
#[ignore = "reads the demo projects of the installed KiCad, about 5 s of CPU"]
fn files_of_the_installed_kicad_keep_their_layout() {
    let mut folders = vec![PathBuf::from("/usr/share/kicad/demos")];
    let mut checked = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let ending = path.extension().unwrap_or_default();
            if ending != "kicad_sch" && ending != "kicad_sym" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let format = text.split("(version ").nth(1).unwrap_or_default();
            let format = format.split(')').next().and_then(|word| word.parse().ok());
            // Before KiCad 9 they were laid out in another way.
            if format.unwrap_or(0) >= 20_250_114 {
                let own = crate::layout::laid_out(&text, 0) + "\n";
                assert!(own == text, "{}", path.display());
                checked += 1;
            }
        }
    }
    assert!(checked > 50, "{checked} files");
}
