//! JLCPCB process limits from the published capability tables.
//!
//! A value below the documented minimum fails. A value between that minimum
//! and a documented recommendation is a warning. One published number, described
//! as a capability minimum, has no warning band. Silk and package-spacing
//! numbers are warnings: the board is still fabricated.

mod assembly;
mod bodies;
mod copper;
mod edge;
mod holes;
mod marking;
mod smallest;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::fab::{self, Limits};
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::{is_below, BoardGeometry, Point, Shape, Window};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{checks_schema, spec_schema, worse, Job, Line, ValidatorInterface};
use crate::ports::{Finding, TestStatus};

use copper::{clearance_line, Copper, EdgeBands, Hit};
use holes::{holes, Owners};

pub(crate) use bodies::body_shapes;
pub use smallest::{smallest, Smallest};

const SEARCH: f64 = 0.5;
/// Copper that is nearer than this touches.
const CONTACT: f64 = 0.005;
const OZ_MM: f64 = 0.035;
/// JLCPCB recommends this between tracks of one net.
const SAME_NET_WARN_MM: f64 = 0.25;
const SAME_NET_VIAS: &str = "gap between vias or plated pads of one net";
/// Site lines kept per subtest; the rest are counted.
const DETAIL_CAP: usize = 25;

/// Every subtest, in the order of the report.
const CHECKS: [&str; 32] = [
    "different-net-spacing",
    "same-net-spacing",
    "same-net-via-spacing",
    "smd-pad-to-track",
    "smd-pad-spacing",
    "mask-bridge",
    "mask-to-trace",
    "annular-ring",
    "via-diameter",
    "plated-hole",
    "via-hole-to-copper",
    "pth-to-copper",
    "npth-to-copper",
    "inner-via-hole-to-copper",
    "inner-pth-to-copper",
    "copper-to-edge",
    "npth-diameter",
    "npth-annular",
    "plated-slot",
    "npth-slot",
    "slot-length",
    "castellated-hole",
    "via-hole-spacing",
    "pth-hole-spacing",
    "silk-width",
    "silk-height",
    "silk-to-pad",
    "smd-pad-size",
    "hole-in-smd-pad",
    "body-to-edge",
    "body-spacing",
    "assembly-size",
];

pub struct JLCPCBDFM;

#[derive(Debug, Deserialize)]
struct Spec {
    project: String,
    #[serde(default = "green", rename = "maskColor")]
    mask_color: String,
    #[serde(default)]
    rails: Vec<String>,
    #[serde(default, rename = "allowOverhang")]
    allow_overhang: Vec<String>,
    #[serde(default, rename = "outerCopperOz")]
    outer_copper_oz: Option<f64>,
    #[serde(default, rename = "innerCopperOz")]
    inner_copper_oz: Option<f64>,
    #[serde(default, rename = "vCut")]
    v_cut: bool,
    #[serde(default, rename = "sameNetSpacingMm")]
    same_net_spacing_mm: Option<f64>,
    #[serde(default, rename = "sameNetViaSpacingMm")]
    same_net_via_spacing_mm: Option<f64>,
    #[serde(default)]
    checks: BTreeMap<String, CheckSettings>,
}

#[derive(Debug, Default, Deserialize)]
struct CheckSettings {
    /// Parts that the check says nothing about.
    #[serde(default)]
    allow: BTreeSet<String>,
}

fn green() -> String {
    "green".into()
}

/// One limit: below `fail_below` fails, below `warn_below` warns. An empty
/// `what` adds no "minimum is" line to the report.
#[derive(Clone, Copy, Debug)]
struct Band {
    what: &'static str,
    fail_below: Option<f64>,
    warn_below: Option<f64>,
    unit: &'static str,
}

impl Band {
    fn new(what: &'static str, fail_below: Option<f64>, warn_below: Option<f64>) -> Self {
        Self {
            what,
            fail_below,
            warn_below,
            unit: " mm",
        }
    }

    fn fail(what: &'static str, limit: f64) -> Self {
        Self::new(what, Some(limit), None)
    }

    fn warn(what: &'static str, limit: f64) -> Self {
        Self::new(what, None, Some(limit))
    }

    fn ratio(self) -> Self {
        Self { unit: "×", ..self }
    }

    fn status(&self, value: f64) -> TestStatus {
        if self.fail_below.is_some_and(|limit| is_below(value, limit)) {
            TestStatus::Failed
        } else if self.warn_below.is_some_and(|limit| is_below(value, limit)) {
            TestStatus::Warning
        } else {
            TestStatus::Passed
        }
    }

    /// A finding about these shapes when `value` is under this band, else `None`.
    fn site(&self, value: f64, about: &[&Shape], label: impl FnOnce() -> String) -> Option<Site> {
        let status = self.status(value);
        (status != TestStatus::Passed).then(|| Site {
            distance: value,
            status,
            band: *self,
            label: label(),
            at: None,
            parts: parts_of(about),
            body: None,
        })
    }

    fn note(&self, status: TestStatus) -> Option<String> {
        if self.what.is_empty() {
            return None;
        }
        let (limit, word) = match status {
            TestStatus::Failed => (self.fail_below?, "minimum"),
            TestStatus::Warning => (self.warn_below?, "recommendation"),
            _ => return None,
        };
        Some(format!("{} {word} is {limit:.3}{}", self.what, self.unit))
    }
}

#[derive(Clone, Debug)]
struct Site {
    distance: f64,
    status: TestStatus,
    band: Band,
    label: String,
    at: Option<Point>,
    /// The parts that it is about: one or two, and none for a track, a via, or a
    /// pour alone.
    parts: Vec<String>,
    /// The rectangle of the part that was measured.
    body: Option<Window>,
}

impl Site {
    fn finding(self) -> Finding {
        let limit = match self.status {
            TestStatus::Failed => self.band.fail_below,
            _ => self.band.warn_below,
        };
        let mut found = Finding::new(self.status, self.label);
        let mut parts = self.parts.into_iter();
        (found.reference, found.other_ref) = (parts.next(), parts.next());
        if let Some(at) = self.at {
            found = found.at(at);
        }
        if let Some(body) = self.body {
            found = found.body(body);
        }
        // Checks that only ask yes or no have a band as wide as the rounding.
        match limit.filter(|limit| *limit > CONTACT) {
            Some(limit) => found.measured(self.distance, limit, self.band.unit.trim()),
            None => found,
        }
    }
}

/// The parts that shapes belong to, each once.
fn parts_of(shapes: &[&Shape]) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for reference in shapes.iter().filter_map(|shape| shape.reference.as_ref()) {
        if !parts.contains(reference) {
            parts.push(reference.clone());
        }
    }
    parts
}

/// What one subtest found.
struct Check {
    name: &'static str,
    sites: Vec<Site>,
}

impl Check {
    fn new(name: &'static str, sites: Vec<Site>) -> Self {
        Self { name, sites }
    }

    /// The line of the report, without the findings that are only about allowed
    /// parts. One between an allowed part and another stays: nobody allowed that.
    fn line(self, allowed: &BTreeSet<String>) -> Line {
        let is_allowed = |site: &Site| {
            !site.parts.is_empty() && site.parts.iter().all(|part| allowed.contains(part))
        };
        let (left_out, sites): (Vec<_>, Vec<_>) = self.sites.into_iter().partition(is_allowed);
        let mut line = line_from_sites(self.name, sites);
        if !left_out.is_empty() {
            let parts: BTreeSet<&str> = left_out
                .iter()
                .flat_map(|site| site.parts.iter().map(String::as_str))
                .collect();
            let parts: Vec<&str> = parts.into_iter().collect();
            let note = format!("{} allowed for {}", left_out.len(), parts.join(", "));
            line.notes.push(note);
        }
        line
    }
}

impl ValidatorInterface for JLCPCBDFM {
    fn type_name(&self) -> &'static str {
        "JLCPCBDFM"
    }

    fn scaffold(&self, project: &str) -> Value {
        serde_json::json!({
            "project": project,
            "maskColor": "green",
            "rails": [],
            "allowOverhang": []
        })
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "maskColor": { "type": "string", "enum": ["green", "red", "yellow", "blue", "white", "black", "purple"] },
                "rails": {
                    "type": "array",
                    "items": { "type": "string", "enum": ["top", "bottom", "left", "right"] }
                },
                "allowOverhang": { "type": "array", "items": { "type": "string" } },
                "outerCopperOz": { "type": "number", "exclusiveMinimum": 0 },
                "innerCopperOz": {
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "Inner-layer copper weight. Picks the inner track and spacing floor on boards with three or more layers. Default: read from the board stackup, else the lightest step."
                },
                "vCut": {
                    "type": "boolean",
                    "description": "The board edges are V-scored, as in a V-cut panel. Copper to edge then needs 0.4 mm instead of 0.2 mm. KiCad has no standard V-cut marking, so the board file cannot tell. Default false."
                },
                "sameNetSpacingMm": {
                    "type": "number",
                    "minimum": 0,
                    "description": "same-net-spacing fails below this gap between tracks, pads, and pours of one net. Default: the track spacing minimum."
                },
                "sameNetViaSpacingMm": {
                    "type": "number",
                    "minimum": 0,
                    "description": "same-net-via-spacing fails below this gap between the copper of two vias or plated pads of one net. Default: nothing fails, and a gap below the track spacing minimum warns."
                },
                "checks": checks_schema(&CHECKS, |_| json!({
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "allow": {
                            "type": "array",
                            "items": { "type": "string", "minLength": 1 },
                            "description": "Parts that this check says nothing about, such as [\"U4\"]. A finding between two parts is left out only when both are listed."
                        }
                    }
                }))
            }),
            &["project"],
        )
    }

    /// A part in `allow` that is not on the board: the one it meant would fail,
    /// or the finding that it was for is long repaired.
    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let Ok(board) = ctx.boards.load(Path::new(&spec.project)) else {
            return Vec::new();
        };
        not_on_the_board(&board, &spec)
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let parsed: Spec = serde_json::from_value(spec.clone()).context("spec JLCPCBDFM")?;
        let project = Path::new(&parsed.project);
        let board = ctx.boards.load(project)?;
        let parts = ctx.boards.footprints(project)?;
        Ok(super::validator::ready_jobs(
            file_name,
            report(&board, &parts, &parsed)?,
        ))
    }
}

fn floors(board: &BoardGeometry, spec: &Spec) -> Result<Limits> {
    let outer_oz = spec
        .outer_copper_oz
        .unwrap_or_else(|| ounces(board.outer_copper_mm, 1.0));
    let inner_mm = spec
        .inner_copper_oz
        .map(|oz| oz * OZ_MM)
        .or(board.inner_copper_mm);
    fab::limits_with_inner(
        &fab::jlcpcb(),
        board.copper_layers.len().max(1) as u32,
        outer_oz * OZ_MM,
        inner_mm,
        &spec.mask_color,
    )
}

fn not_on_the_board(board: &BoardGeometry, spec: &Spec) -> Vec<String> {
    let footprints = board.footprints.iter();
    let references: Vec<&str> = footprints.map(|part| part.reference.as_str()).collect();
    let mut problems = Vec::new();
    for (check, settings) in &spec.checks {
        let allowed = settings.allow.iter();
        let missing = allowed.filter(|part| !references.contains(&part.as_str()));
        problems.extend(missing.map(|part| {
            let message = unknown("footprint", part, &references);
            format!("checks.{check}.allow: {message}")
        }));
    }
    problems
}

/// The references that no machine places. One that two parts share, and one of
/// them is placed, is not among them.
fn placed_by_hand(parts: &[Footprint]) -> HashSet<&str> {
    let (placed, others): (Vec<_>, Vec<_>) = parts.iter().partition(|part| part.is_placed());
    let placed: HashSet<&str> = placed.iter().map(|part| part.reference.as_str()).collect();
    let others = others.into_iter().map(|part| part.reference.as_str());
    others.filter(|own| !placed.contains(own)).collect()
}

fn report(board: &BoardGeometry, parts: &[Footprint], spec: &Spec) -> Result<Vec<Line>> {
    let nothing = BTreeSet::new();
    let checks = checks(board, parts, spec)?.into_iter();
    let lines = checks.map(|check| {
        let settings = spec.checks.get(check.name);
        check.line(settings.map_or(&nothing, |own| &own.allow))
    });
    Ok(lines.collect())
}

fn checks(board: &BoardGeometry, parts: &[Footprint], spec: &Spec) -> Result<Vec<Check>> {
    let floors = floors(board, spec)?;
    let pad_track_min = floors.smd_pad_to_track_mm.unwrap_or(floors.track_space_mm);
    let mask_bridge = floors.mask_bridge_mm.unwrap_or(0.10);
    let mask_trace = floors.mask_to_copper_mm.unwrap_or(0.09);
    let annular_min = floors.annular_fail_mm.unwrap_or(0.15);

    let holes = holes(board);
    let owners = Owners::new(board);
    let copper = Copper::new(board);
    let hits = copper.hits();
    let spacing = |hit: &Hit, what: &'static str, inner_what: &'static str, warn| {
        if hit.inner {
            Band::new(inner_what, Some(floors.inner_track_space_mm), warn)
        } else {
            Band::new(what, Some(floors.track_space_mm), warn)
        }
    };

    let mut lines = vec![
        clearance_line(
            "different-net-spacing",
            &hits,
            |hit| !hit.same_net && !is_contact(hit.distance),
            |hit| hit.distance,
            |hit| {
                spacing(
                    hit,
                    "different-net copper",
                    "inner different-net copper",
                    None,
                )
            },
        ),
        clearance_line(
            "same-net-spacing",
            &hits,
            |hit| hit.same_net && !hit.is_drilled && !is_contact(hit.distance),
            |hit| hit.distance,
            |hit| match spec.same_net_spacing_mm {
                Some(minimum) => {
                    Band::new("same-net copper", Some(minimum), Some(SAME_NET_WARN_MM))
                }
                None => spacing(
                    hit,
                    "same-net copper",
                    "inner same-net copper",
                    Some(SAME_NET_WARN_MM),
                ),
            },
        ),
        clearance_line(
            "same-net-via-spacing",
            &hits,
            |hit| hit.same_net && hit.is_drilled && !is_contact(hit.distance),
            |hit| hit.distance,
            |hit| {
                let floor = if hit.inner {
                    floors.inner_track_space_mm
                } else {
                    floors.track_space_mm
                };
                Band::new(SAME_NET_VIAS, spec.same_net_via_spacing_mm, Some(floor))
            },
        ),
        clearance_line(
            "smd-pad-to-track",
            &hits,
            |hit| !hit.same_net && hit.smd_to_track && !is_contact(hit.distance),
            |hit| hit.distance,
            |_| Band::fail("SMD pad to track", pad_track_min),
        ),
        clearance_line(
            "smd-pad-spacing",
            &hits,
            |hit| !hit.same_net && hit.smd_to_smd && !is_contact(hit.distance),
            |hit| hit.distance,
            |_| {
                Band::fail(
                    "SMD pad to SMD pad",
                    floors.smd_pad_spacing_mm.unwrap_or(0.15),
                )
            },
        ),
        clearance_line(
            "mask-bridge",
            &hits,
            |hit| !hit.same_net && hit.smd_to_smd && !is_contact(hit.mask_gap),
            |hit| hit.mask_gap,
            |_| Band::fail("solder-mask bridge", mask_bridge),
        ),
        clearance_line(
            "mask-to-trace",
            &hits,
            |hit| !hit.same_net && hit.smd_to_track && !is_contact(hit.mask_gap),
            |hit| hit.mask_gap,
            |_| Band::fail("solder-mask opening to trace", mask_trace),
        ),
        holes::annular_line(
            &holes,
            &owners,
            Band::new("annular ring", Some(annular_min), floors.annular_warn_mm),
        ),
        holes::via_diameter_line(
            &holes,
            &owners,
            Band::new(
                "via diameter above the hole",
                Some(floors.via_extra_fail_mm.unwrap_or(0.10)),
                floors.via_extra_warn_mm.or(Some(0.15)),
            ),
        ),
        holes::hole_size_line(
            &holes,
            floors.pth_drill_fail_mm.unwrap_or(0.15),
            floors.via_drill_fail_mm.unwrap_or(0.15),
            floors.via_drill_warn_mm,
        ),
    ];
    lines.extend(holes::hole_copper_lines(&holes, &copper, &floors));

    let outer_edge = copper::outer_edge(board);
    let castellated = holes::castellated(&holes, outer_edge);
    let routed = Band::fail(
        "copper to board edge",
        floors.copper_to_edge_mm.unwrap_or(0.20),
    );
    let scored = Band::fail(
        "copper to V-cut edge",
        floors.copper_to_vcut_mm.unwrap_or(0.40),
    );
    lines.push(copper::copper_edge_line(
        board,
        &castellated.pads,
        EdgeBands {
            outline: if spec.v_cut { scored } else { routed },
            cutout: routed,
        },
    ));
    lines.push(holes::npth_diameter_line(
        &holes,
        floors.npth_drill_fail_mm.unwrap_or(0.50),
    ));
    lines.push(holes::npth_annular_line(
        &holes,
        &owners,
        floors.npth_annular_warn_mm.unwrap_or(0.45),
    ));
    lines.push(holes::slot_line(
        &holes,
        true,
        floors.plated_slot_mm.unwrap_or(0.50),
    ));
    lines.push(holes::slot_line(
        &holes,
        false,
        floors.npth_slot_mm.unwrap_or(1.0),
    ));
    lines.push(holes::slot_length_line(&holes));
    lines.push(holes::castellation_line(board, &castellated));
    lines.push(holes::hole_spacing_line(
        &holes,
        true,
        floors.via_hole_spacing_mm.unwrap_or(0.20),
    ));
    lines.push(holes::hole_spacing_line(
        &holes,
        false,
        floors.pth_hole_spacing_mm.unwrap_or(0.45),
    ));
    lines.push(marking::silk_width_line(
        board,
        floors.silk_stroke_mm.unwrap_or(0.15),
    ));
    lines.push(marking::silk_height_line(
        board,
        floors.silk_height_mm.unwrap_or(1.0),
    ));
    lines.push(marking::silk_pad_line(
        board,
        floors.silk_to_pad_mm.unwrap_or(0.15),
    ));
    lines.push(marking::pad_size_line(board));
    lines.push(marking::hole_in_pad_line(board, &holes));
    let by_hand = placed_by_hand(parts);
    lines.push(bodies::body_edge_line(board, &by_hand, spec));
    lines.push(bodies::body_spacing_line(board));
    lines.push(assembly::assembly_size_check(board, parts));
    Ok(lines)
}

fn is_contact(gap: f64) -> bool {
    is_below(gap, CONTACT)
}

fn pair_name(a: &Shape, b: &Shape) -> String {
    format!("{}–{}", shape_name(a), shape_name(b))
}

fn shape_name(shape: &Shape) -> String {
    match (&shape.reference, &shape.pad) {
        (Some(reference), Some(pad)) if !pad.is_empty() => format!("{reference}.{pad}"),
        (Some(reference), _) => reference.clone(),
        _ => shape.source.as_str().to_string(),
    }
}

fn same_pad(a: &Shape, b: &Shape) -> bool {
    matches!(
        (&a.reference, &a.pad, &b.reference, &b.pad),
        (Some(ar), Some(ap), Some(br), Some(bp)) if ar == br && ap == bp && !ap.is_empty()
    )
}

fn is_outer(layer: &str) -> bool {
    layer == "F.Cu" || layer == "B.Cu"
}

fn severity(status: TestStatus) -> u8 {
    match status {
        TestStatus::Failed => 0,
        TestStatus::Warning => 1,
        _ => 2,
    }
}

/// The worst finding sets the status. Each limit that produced a finding of
/// that status is named once above the findings.
fn line_from_sites(name: &str, mut sites: Vec<Site>) -> Line {
    sites.sort_by(|left, right| {
        severity(left.status)
            .cmp(&severity(right.status))
            .then(left.distance.total_cmp(&right.distance))
    });
    let status = sites.iter().fold(TestStatus::Passed, |status, site| {
        worse(status, site.status)
    });
    let mut notes: Vec<String> = Vec::new();
    for site in sites.iter().filter(|site| site.status == status) {
        if let Some(note) = site.band.note(status) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
    let assertions = 1 + sites.len();
    let details = sites.into_iter().map(Site::finding).collect();
    Line {
        name: name.into(),
        subtest: true,
        status,
        notes,
        details,
        cap: Some(DETAIL_CAP),
        assertions,
        ..Line::default()
    }
}

fn ounces(thickness_mm: Option<f64>, fallback: f64) -> f64 {
    match thickness_mm {
        Some(mm) if mm >= 0.06 => 2.0,
        Some(mm) if mm >= 0.025 => 1.0,
        Some(_) => 0.5,
        None => fallback,
    }
}
