use std::fs;
use std::io::Write as _;

use pcbcraft_domain::geometry::{rectangle, stadium, Edges, Outline, Point};
use pcbcraft_domain::solid::Extent;

use super::*;
use crate::scratch::ScratchDir;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn close(a: Vector, b: [f64; 3]) -> bool {
    (a - Vector::new(b[0], b[1], b[2])).length() < 1e-3
}

#[test]
fn the_files_in_a_board_are_found_by_their_names() {
    let text = r#"(kicad_pcb (footprint "a:b" (embedded_files (file (name "in part.step"))))
        (embedded_files (file (name "own (1).step") (type model) (data |KLUv/Q==|) (checksum "A1"))))"#;
    let files = embedded(text);
    assert_eq!(files.keys().collect::<Vec<_>>(), ["own (1).step"]);
    assert!(files["own (1).step"].ends_with(r#"(checksum "A1"))"#));
}

/// KiCad cuts the board, and what it cut is a file with solids then.
#[test]
#[ignore = "needs kicad-cli"]
fn installed_kicad_reads_a_board_and_a_file() {
    let folder = ScratchDir::new("solids-test");
    let kicad = KiCad::from_env();
    let outline = rectangle(Point::new(30.0, 20.0), 40.0, 20.0);
    let cutout = Outline::Circle {
        center: Point::new(30.0, 20.0),
        radius: 5.0,
    };
    let slot = stadium(Point::new(15.0, 25.0), Point::new(20.0, 25.0), 2.0);
    let plate = BarePlate {
        edges: Edges {
            boards: vec![&outline],
            cutouts: vec![&cutout],
        },
        holes: vec![&slot],
        thickness_mm: 1.2,
    };
    let solid = kicad.board(&plate).unwrap();
    let extent = solid.extent().unwrap();
    assert!(close(extent.min, [10.0, 10.0, -1.2]), "{extent:?}");
    assert!(close(extent.max, [50.0, 30.0, 0.0]), "{extent:?}");
    let tree = pcbcraft_domain::solid::Tree::new((*solid).clone());
    let holds = |x: f64, y: f64| tree.holds(Vector::new(x, y, -0.6));
    assert!(holds(12.0, 12.0) && holds(14.0, 26.5));
    assert!(!holds(30.0, 20.0) && !holds(33.0, 17.0) && !holds(14.5, 25.0) && !holds(20.5, 25.0));

    // Several boards in one file, such as a board and its panel of buttons.
    let second = rectangle(Point::new(80.0, 20.0), 20.0, 10.0);
    let two = BarePlate {
        edges: Edges {
            boards: vec![&outline, &second],
            cutouts: Vec::new(),
        },
        holes: Vec::new(),
        thickness_mm: 1.2,
    };
    for _ in 0..2 {
        let extent = kicad.board(&two).unwrap().extent().unwrap();
        assert!(close(extent.min, [10.0, 10.0, -1.2]), "{extent:?}");
        assert!(close(extent.max, [90.0, 30.0, 0.0]), "{extent:?}");
    }

    let step = folder.join("own case.step");
    write_step(&step, &kicad, &plate);
    for _ in 0..2 {
        // The second time it comes from the cache.
        let solid = kicad.file(&step).unwrap();
        let size = solid.extent().unwrap().size();
        assert!((size.x - 40.0).abs() < 1e-3 && (size.y - 20.0).abs() < 1e-3);
        assert!((1.0..=1.2).contains(&size.z), "{size:?}");
    }
    let text = folder.join("text.step");
    write(&text, "no solid");
    let err = kicad.file(&text).unwrap_err().to_string();
    assert!(err.contains("finds no solids"), "{err}");
    assert!(kicad.file(&folder.join("none.step")).is_err());
}

/// The board as a file with solids, without the copper of the outer layers.
fn write_step(step: &Path, kicad: &KiCad, plate: &BarePlate) {
    let board = step.with_extension("kicad_pcb");
    write(&board, &export::plate(plate).unwrap());
    let export = ["pcb", "export", "step", "--board-only", "--output"];
    let mut args: Vec<String> = export.map(String::from).to_vec();
    args.extend([step, &board].map(|path| path.display().to_string()));
    kicad.cli.run(&args).unwrap();
}

/// The extents of the models of a part, in the frame of the part.
fn sizes(own: &PartModels) -> Vec<Result<Extent, ModelProblem>> {
    let models = own.models.iter();
    let found = models.map(|own| own.solid.as_ref().map(|own| own.extent().unwrap()));
    found.map(|own| own.map_err(|problem| *problem)).collect()
}

#[test]
#[ignore = "needs kicad-cli"]
fn installed_kicad_reads_the_models_of_every_part_by_itself() {
    let folder = ScratchDir::new("models-test");
    let kicad = KiCad::from_env();
    let step = folder.join("block.step");
    let outline = rectangle(Point::new(0.0, 0.0), 2.0, 1.0);
    let block = BarePlate {
        edges: Edges {
            boards: vec![&outline],
            cutouts: Vec::new(),
        },
        holes: Vec::new(),
        thickness_mm: 0.67,
    };
    write_step(&step, &kicad, &block);
    let mut packed = zip::ZipWriter::new(fs::File::create(folder.join("packed.stpz")).unwrap());
    let how = zip::write::SimpleFileOptions::default();
    packed.start_file("block.step", how).unwrap();
    packed.write_all(&fs::read(&step).unwrap()).unwrap();
    packed.finish().unwrap();
    write(&folder.join("text.step"), "no solid");
    let part = |name: &str, layer: &str, models: &[(&str, &str)]| {
        let models = models.iter().map(|(file, how)| {
            format!(r#"(model "${{KIPRJMOD}}/{file}" {how} (scale (xyz 1 1 1)))"#)
        });
        let models: String = models.collect();
        format!(
            r#"(footprint "own:part" (layer "{layer}") (at 30 20 90)
              (property "Reference" "{name}" (at 0 0 0) (layer "F.SilkS")) {models})"#
        )
    };
    let moved = "(offset (xyz 3 2 0.5)) (rotate (xyz 0 0 90))";
    let parts = [
        part("R1", "F.Cu", &[("block.step", "")]),
        part("R1", "B.Cu", &[("block.step", moved)]),
        part(
            "U1",
            "F.Cu",
            &[
                ("block.step", ""),
                ("block.step", moved),
                ("text.step", "(hide yes)"),
            ],
        ),
        part(
            "U2",
            "F.Cu",
            &[("none.step", ""), ("text.step", ""), ("block.step", "")],
        ),
        part("U3", "F.Cu", &[("block.wrl", ""), ("packed.stpz", "")]),
        part("U4", "F.Cu", &[]),
    ];
    let board = folder.join("own.kicad_pcb");
    let text = format!(
        r#"(kicad_pcb (version 20260206) (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) {})"#,
        parts.join("\n")
    );
    write(&board, &text);
    write(&board.with_extension("kicad_pro"), "{}");
    let project = board.with_extension("kicad_pro");
    let found = kicad.models(&project, &|_| true).unwrap();
    assert_eq!(
        found.iter().map(|own| own.footprint).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );

    let is_at = |own: Result<Extent, ModelProblem>, min: [f64; 3], max: [f64; 3]| {
        let own = own.unwrap();
        assert!(close(own.min, min) && close(own.max, max), "{own:?}");
    };
    let plain = |own| is_at(own, [-1.0, -0.5, 0.0], [1.0, 0.5, 0.6]);
    // Its offset has y up, and the frame of a part has it down, on both sides.
    let turned = |own| is_at(own, [2.5, -3.0, 0.5], [3.5, -1.0, 1.1]);
    plain(sizes(&found[0])[0]);
    turned(sizes(&found[1])[0]);
    let two = sizes(&found[2]);
    assert_eq!(two.len(), 2);
    plain(two[0]);
    turned(two[1]);
    // Those that cannot be read do not take the others with them.
    let faulty = sizes(&found[3]);
    assert_eq!(faulty[0], Err(ModelProblem::NotFound));
    assert_eq!(faulty[1], Err(ModelProblem::Unreadable));
    plain(faulty[2]);
    sizes(&found[4]).into_iter().for_each(plain);
    assert!(found[5].models.is_empty());

    let one = kicad.models(&project, &|name| name == "U2").unwrap();
    assert_eq!(one.iter().map(|own| own.footprint).collect::<Vec<_>>(), [3]);
}

#[test]
#[ignore = "needs kicad-cli and the demo boards"]
fn installed_kicad_reads_models_that_are_in_the_board() {
    let project = Path::new("/usr/share/kicad/demos/vme-wren/vme-wren.kicad_pro");
    let kicad = KiCad::from_env();
    let parts = kicad.footprints(project).unwrap();
    let own = parts.iter().find(|part| {
        let mut models = part.models.iter();
        models.any(|model| model.file == "kicad-embed://SODFL1608X65N.step")
    });
    let own = own.unwrap();
    let found = kicad
        .models(project, &|name| name == own.reference)
        .unwrap();
    let size = sizes(&found[0])[0].unwrap().size();
    assert!(
        (1.4..1.8).contains(&size.x) && (0.6..1.0).contains(&size.y),
        "{size:?}"
    );
}
