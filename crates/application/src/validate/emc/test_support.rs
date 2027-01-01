//! Board builders shared by the EMC check tests.

use std::sync::LazyLock;

use pcbcraft_domain::geometry::{
    rectangle, BoardFacts, BoardGeometry, ClearanceClass, Dielectric, Outline, PadForm, Point,
    Shape, Source,
};
use serde_json::{json, Value};

use super::model::Design;
use super::{evaluate, Answer, Solver};
use crate::ports::ProgramMissing;
use crate::validate::scheduler::tests::no_elmer;
use crate::validate::validator::Line;

pub fn spec_only() -> Value {
    json!({ "project": "board.kicad_pro" })
}

/// Every check with default settings except one, which gets `settings`.
pub fn spec_with(check: &str, settings: Value) -> Value {
    json!({
        "project": "board.kicad_pro",
        "checks": { check: { "enabled": true, "settings": settings } }
    })
}

pub fn run(board: &BoardGeometry, spec: &Value) -> Vec<Line> {
    run_with_facts(board, &BoardFacts::default(), spec)
}

pub fn run_with_facts(board: &BoardGeometry, facts: &BoardFacts, spec: &Value) -> Vec<Line> {
    run_with(board, facts, &Design::default(), spec, no_solver())
}

pub fn no_solver() -> Solver<'static> {
    static MISSING: LazyLock<ProgramMissing> = LazyLock::new(no_elmer);
    Err(&MISSING)
}

pub fn run_with(
    board: &BoardGeometry,
    facts: &BoardFacts,
    design: &Design,
    spec: &Value,
    solver: Solver<'_>,
) -> Vec<Line> {
    let answers = evaluate(board, facts, design, spec, &|_| false)
        .unwrap()
        .into_iter();
    let lines = answers.map(|(_, answer)| match answer {
        Answer::Now(line) => line,
        Answer::Later(work) => work(board, facts, solver),
    });
    lines.collect()
}

/// A stackup with these dielectric heights, top to bottom, and εr 4.
pub fn stackup(heights: &[f64]) -> BoardFacts {
    BoardFacts {
        dielectrics: heights
            .iter()
            .map(|height| Dielectric {
                thickness_mm: *height,
                epsilon_r: Some(4.0),
            })
            .collect(),
        ..BoardFacts::default()
    }
}

pub fn run_with_values(board: &BoardGeometry, values: &[(&str, &str)], spec: &Value) -> Vec<Line> {
    let values = values
        .iter()
        .map(|(reference, value)| (reference.to_string(), value.to_string()))
        .collect();
    let design = Design {
        values,
        ..Design::default()
    };
    run_with_design(board, &design, spec)
}

pub fn run_with_design(board: &BoardGeometry, design: &Design, spec: &Value) -> Vec<Line> {
    run_with(board, &BoardFacts::default(), design, spec, no_solver())
}

pub fn line<'a>(lines: &'a [Line], name: &str) -> &'a Line {
    lines.iter().find(|line| line.name == name).unwrap()
}

/// A 100 × 80 mm two-layer board with a full B.Cu ground pour and a 10 mm
/// grid of ground vias.
pub fn quiet() -> BoardGeometry {
    let mut board = bare();
    let mut x = 5.0;
    while x < 100.0 {
        let mut y = 5.0;
        while y < 80.0 {
            board.shapes.push(via("GND", Point::new(x, y)));
            y += 10.0;
        }
        x += 10.0;
    }
    board
}

pub fn bare() -> BoardGeometry {
    BoardGeometry {
        copper: Vec::new(),
        pours: Vec::new(),
        areas: Vec::new(),
        prints: Vec::new(),
        windows: Default::default(),
        copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
        outer_copper_mm: Some(0.035),
        inner_copper_mm: None,
        footprints: Vec::new(),
        shapes: vec![
            edge(),
            zone("GND", "B.Cu", Point::new(50.0, 40.0), 100.0, 80.0),
        ],
    }
}

pub fn four_layers() -> Vec<String> {
    vec![
        "F.Cu".into(),
        "In1.Cu".into(),
        "In2.Cu".into(),
        "B.Cu".into(),
    ]
}

pub fn edge() -> Shape {
    edge_outline(rectangle(Point::new(50.0, 40.0), 100.0, 80.0))
}

pub fn edge_outline(outline: Outline) -> Shape {
    shape(Source::Edge, "Edge.Cuts", None, None, outline, None)
}

pub fn zone(net: &str, layer: &str, center: Point, width: f64, height: f64) -> Shape {
    zone_outline(net, layer, rectangle(center, width, height))
}

pub fn zone_outline(net: &str, layer: &str, outline: Outline) -> Shape {
    shape(Source::Zone, layer, None, Some(net), outline, None)
}

pub fn pad(reference: &str, net: &str, at: Point) -> Shape {
    shape(
        Source::Pad,
        "F.Cu",
        Some(reference),
        Some(net),
        rectangle(at, 0.6, 0.5),
        None,
    )
}

/// A pad with its number, copied onto `layers` the way a through-hole pad is.
pub fn numbered_pad(
    reference: &str,
    number: &str,
    net: &str,
    at: Point,
    layers: &[&str],
) -> Vec<Shape> {
    layers
        .iter()
        .map(|layer| {
            let mut found = pad(reference, net, at);
            found.layer = (*layer).into();
            found.pad = Some(number.into());
            found
        })
        .collect()
}

pub fn via(net: &str, at: Point) -> Shape {
    via_on(net, at, "F.Cu")
}

pub fn via_on(net: &str, at: Point, layer: &str) -> Shape {
    shape(
        Source::Via,
        layer,
        None,
        Some(net),
        Outline::Circle {
            center: at,
            radius: 0.3,
        },
        Some(0.6),
    )
}

/// One via copied onto every layer it spans, as the KiCad parser emits it.
/// The drilled hole of a via, which joins its layers.
pub fn hole(net: &str, at: Point) -> Shape {
    let own = Outline::Circle {
        center: at,
        radius: 0.15,
    };
    shape(Source::Hole, "drill", None, Some(net), own, None)
}

pub fn through_via(net: &str, at: Point, layers: &[String]) -> Vec<Shape> {
    layers.iter().map(|layer| via_on(net, at, layer)).collect()
}

pub fn track(net: &str, layer: &str, origin: Point, length: f64, width: f64) -> Shape {
    shape(
        Source::Track,
        layer,
        None,
        Some(net),
        rectangle(Point::new(origin.x + length / 2.0, origin.y), length, width),
        Some(width),
    )
}

pub fn segment_track(net: &str, layer: &str, from: Point, to: Point, width: f64) -> Shape {
    shape(
        Source::Track,
        layer,
        None,
        Some(net),
        pcbcraft_domain::geometry::stadium(from, to, width),
        Some(width),
    )
}

pub fn shape(
    source: Source,
    layer: &str,
    reference: Option<&str>,
    net: Option<&str>,
    occupied: Outline,
    width: Option<f64>,
) -> Shape {
    let form = if source == Source::Pad {
        Some(PadForm::Smd)
    } else {
        None
    };
    Shape {
        source,
        layer: layer.into(),
        reference: reference.map(str::to_string),
        pad: None,
        net: net.map(str::to_string),
        width,
        blocks: true,
        clearance_class: ClearanceClass::Copper {
            net: net.map(str::to_string),
        },
        clearance_mm: 0.0,
        mask_expansion_mm: 0.0,
        drill_length_mm: None,
        pad_form: form,
        text_height_mm: None,
        relief: None,
        own_clearance_mm: None,
        pad_nth: 0,
        inset: source == Source::Edge,
        inward: false,
        occupied: occupied.clone(),
        clearance: occupied,
    }
}
