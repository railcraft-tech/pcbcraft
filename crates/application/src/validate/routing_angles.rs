//! Bends in routed tracks stay near 45 degrees. A right angle warns. A sharper bend fails.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::geometry::{
    arc_sweep_degrees, arc_travel, corner_degrees, PieceKind, Point, TrackLayout, TrackPiece,
    JOIN_MM,
};
use serde::Deserialize;
use serde_json::Value;

use super::scheduler::TestContext;
use super::validator::{
    ready_jobs, severity_rank, spec_schema, worse, Job, Line, ValidatorInterface,
};
use crate::ports::{Finding, TestStatus};

const SLACK_DEG: f64 = 0.5;
/// Bends printed per net; the rest are counted.
const DETAIL_CAP: usize = 25;
const DEFAULT_MIN: f64 = 0.0;
const DEFAULT_MAX: f64 = 45.0;
const DEFAULT_MIN_ERROR: f64 = 90.0;
/// Twice a typical 0.25 mm signal track: an arc this round is a smooth turn,
/// not a corner, so its sweep is not judged as a bend.
/// Radius an arc needs when neither the spec nor the file gives a width.
const DEFAULT_ARC_MIN_RADIUS_MM: f64 = 0.5;
/// Without `arcMinRadius`, an arc of at least this many track widths is a smooth turn.
const ARC_WIDTH_FACTOR: f64 = 2.0;

pub struct RoutingAngles;

#[derive(Deserialize)]
struct Spec {
    project: String,
    #[serde(default)]
    min: Option<String>,
    #[serde(default)]
    max: Option<String>,
    #[serde(default, rename = "minError")]
    min_error: Option<String>,
    #[serde(default, rename = "arcMinRadius")]
    arc_min_radius: Option<String>,
    #[serde(default)]
    nets: BTreeMap<String, NetSpec>,
}

#[derive(Deserialize, Default)]
struct NetSpec {
    #[serde(default)]
    min: Option<String>,
    #[serde(default)]
    max: Option<String>,
    #[serde(default, rename = "minError")]
    min_error: Option<String>,
    #[serde(default, rename = "arcMinRadius")]
    arc_min_radius: Option<String>,
}

struct Limits {
    min: f64,
    max: f64,
    min_error: f64,
    /// Arcs at least this round (mm) pass whatever their sweep. `None` asks
    /// for `ARC_WIDTH_FACTOR` times the arc's own track width.
    arc_min_radius: Option<f64>,
}

struct Bands {
    default: Limits,
    nets: BTreeMap<String, Limits>,
}

impl Bands {
    fn for_net(&self, net: &str) -> &Limits {
        self.nets.get(net).unwrap_or(&self.default)
    }
}

struct Bend {
    net: String,
    layer: String,
    at: Point,
    degrees: f64,
    /// The largest bend that passes on this net.
    max: f64,
    status: TestStatus,
    left: String,
    right: String,
}

impl ValidatorInterface for RoutingAngles {
    fn type_name(&self) -> &'static str {
        "RoutingAngles"
    }

    fn scaffold(&self, project: &str) -> Value {
        serde_json::json!({
            "project": project,
            "min": "0deg",
            "max": "45deg",
            "minError": "90deg",
            "nets": {}
        })
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        spec_schema(
            serde_json::json!({
                "project": { "type": "string", "minLength": 1 },
                "min": { "type": "string", "minLength": 1 },
                "max": { "type": "string", "minLength": 1 },
                "minError": { "type": "string", "minLength": 1 },
                "arcMinRadius": { "type": "string", "minLength": 1 },
                "nets": {
                    "type": "object",
                    "additionalProperties": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "min": { "type": "string", "minLength": 1 },
                            "max": { "type": "string", "minLength": 1 },
                            "minError": { "type": "string", "minLength": 1 },
                            "arcMinRadius": { "type": "string", "minLength": 1 }
                        }
                    }
                }
            }),
            &["project"],
        )
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec RoutingAngles")?;
        let bands = bands(&spec)?;
        let layout = ctx.boards.tracks(Path::new(&spec.project))?;
        Ok(ready_jobs(file_name, lines(file_name, &layout, &bands)))
    }
}

fn bands(spec: &Spec) -> Result<Bands> {
    let default = Limits {
        min: optional_degrees(spec.min.as_deref(), DEFAULT_MIN)?,
        max: optional_degrees(spec.max.as_deref(), DEFAULT_MAX)?,
        min_error: optional_degrees(spec.min_error.as_deref(), DEFAULT_MIN_ERROR)?,
        arc_min_radius: spec
            .arc_min_radius
            .as_deref()
            .map(millimetres)
            .transpose()?,
    };
    check_order(&default, None)?;
    let mut nets = BTreeMap::new();
    for (name, over) in &spec.nets {
        let limits = Limits {
            min: optional_degrees(over.min.as_deref(), default.min)?,
            max: optional_degrees(over.max.as_deref(), default.max)?,
            min_error: optional_degrees(over.min_error.as_deref(), default.min_error)?,
            arc_min_radius: match over.arc_min_radius.as_deref() {
                Some(text) => Some(millimetres(text)?),
                None => default.arc_min_radius,
            },
        };
        check_order(&limits, Some(name))?;
        nets.insert(name.clone(), limits);
    }
    Ok(Bands { default, nets })
}

fn optional_degrees(text: Option<&str>, fallback: f64) -> Result<f64> {
    text.map(degrees)
        .transpose()
        .map(|value| value.unwrap_or(fallback))
}

fn millimetres(text: &str) -> Result<f64> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    let number = lower.strip_suffix("mm").unwrap_or(lower.as_str());
    let value = number
        .parse::<f64>()
        .with_context(|| format!("length '{text}' is not millimetres"))?;
    if !value.is_finite() || value < 0.0 {
        bail!("length '{text}' must be zero or more millimetres");
    }
    Ok(value)
}

fn check_order(limits: &Limits, net: Option<&str>) -> Result<()> {
    if limits.min > limits.max {
        match net {
            Some(net) => bail!("min is above max for {net}"),
            None => bail!("min is above max"),
        }
    }
    Ok(())
}

fn degrees(text: &str) -> Result<f64> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    let number = lower
        .strip_suffix("deg")
        .or_else(|| lower.strip_suffix('°'))
        .unwrap_or(lower.as_str());
    number
        .parse::<f64>()
        .with_context(|| format!("angle '{text}' is not degrees"))
}

fn lines(file_name: &str, layout: &TrackLayout, bands: &Bands) -> Vec<Line> {
    let unknown = unknown_nets(layout, bands);
    let mut lines = routed_lines(file_name, layout, bands);
    if !unknown.is_empty() {
        // The board's own lines stay; a passing summary line would hide the typo.
        lines.retain(|line| line.subtest || line.status != TestStatus::Passed);
        lines.splice(0..0, unknown);
    }
    lines
}

/// A per-net override naming a net the board does not have fails, with the
/// closest names: the net it meant is then checked against the default band.
fn unknown_nets(layout: &TrackLayout, bands: &Bands) -> Vec<Line> {
    let mut known: Vec<&str> = layout
        .pieces
        .iter()
        .map(|piece| piece.net.as_str())
        .collect();
    known.extend(layout.pads.iter().map(|pad| pad.net.as_str()));
    bands
        .nets
        .keys()
        .filter(|net| !known.contains(&net.as_str()))
        .map(|net| Line {
            name: format!("nets.{net}"),
            subtest: true,
            status: TestStatus::Failed,
            details: vec![pcbcraft_domain::names::unknown("net", net, &known).into()],
            assertions: 1,
            ..Line::default()
        })
        .collect()
}

fn routed_lines(file_name: &str, layout: &TrackLayout, bands: &Bands) -> Vec<Line> {
    let bends = bends(layout, bands);
    let checked = bends.len();
    let mut offending: Vec<&Bend> = bends
        .iter()
        .filter(|bend| bend.status != TestStatus::Passed)
        .collect();
    if offending.is_empty() {
        return vec![Line {
            name: file_name.to_string(),
            subtest: false,
            status: TestStatus::Passed,
            details: vec![count_detail(checked).into()],
            assertions: 1,
            ..Line::default()
        }];
    }
    offending.sort_by(|left, right| {
        left.net
            .cmp(&right.net)
            .then(left.at.x.total_cmp(&right.at.x))
    });
    let mut nets: Vec<String> = offending.iter().map(|bend| bend.net.clone()).collect();
    nets.dedup();
    nets.into_iter()
        .map(|net| {
            let group: Vec<&Bend> = offending
                .iter()
                .copied()
                .filter(|bend| bend.net == net)
                .collect();
            let status = group
                .iter()
                .fold(TestStatus::Passed, |worst, bend| worse(worst, bend.status));
            let mut found: Vec<(u8, Finding)> = group
                .iter()
                .map(|bend| (severity_rank(bend.status), bend.finding()))
                .collect();
            found.sort_by(|left, right| (left.0, &left.1.text).cmp(&(right.0, &right.1.text)));
            let details = found.into_iter().map(|(_, finding)| finding).collect();
            Line {
                name: if net.is_empty() { "(none)".into() } else { net },
                subtest: true,
                status,
                details,
                cap: Some(DETAIL_CAP),
                assertions: 1,
                ..Line::default()
            }
        })
        .collect()
}

fn count_detail(count: usize) -> String {
    match count {
        0 => "no bends".into(),
        1 => "1 bend".into(),
        n => format!("{n} bends"),
    }
}

impl Bend {
    fn finding(&self) -> Finding {
        let text = format!(
            "{} on {} at {:.2},{:.2} between {} and {}, passes up to {}",
            format_deg(self.degrees),
            self.layer,
            self.at.x,
            self.at.y,
            self.left,
            self.right,
            format_deg(self.max)
        );
        Finding::new(self.status, text)
            .net(&self.net)
            .on(&self.layer)
            .at(self.at)
            .measured(self.degrees, self.max, "deg")
    }
}

fn format_deg(angle: f64) -> String {
    let tenths = (angle * 10.0).round() / 10.0;
    if (tenths - tenths.round()).abs() < 0.05 {
        format!("{}deg", tenths.round() as i64)
    } else {
        format!("{tenths:.1}deg")
    }
}

fn classify(angle: f64, limits: &Limits) -> TestStatus {
    if angle + SLACK_DEG >= limits.min && angle - SLACK_DEG <= limits.max {
        TestStatus::Passed
    } else if angle - SLACK_DEG <= limits.min_error {
        TestStatus::Warning
    } else {
        TestStatus::Failed
    }
}

struct Tip {
    piece: usize,
    at: Point,
    away: Point,
    far: Point,
}

fn bends(layout: &TrackLayout, bands: &Bands) -> Vec<Bend> {
    let ends = Ends::new(layout);
    let mut found = Vec::new();
    let mut tips: Vec<Tip> = Vec::new();
    for (index, piece) in layout.pieces.iter().enumerate() {
        tips.extend(tips_of(index, piece));
        if let Some(bend) = arc_bend(&ends, bands, index, piece) {
            found.push(bend);
        }
    }
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, tip) in tips.iter().enumerate() {
        grid.entry(cell(tip.at)).or_default().push(index);
    }
    let mut candidates = Vec::new();
    for left in 0..tips.len() {
        // Two tips within JOIN_MM sit in the same or a neighbouring cell. Ascending `right` keeps the order of
        // the plain all-pairs scan.
        let (bx, by) = cell(tips[left].at);
        candidates.clear();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(found) = grid.get(&(bx + dx, by + dy)) {
                    candidates.extend(found.iter().copied().filter(|right| *right > left));
                }
            }
        }
        candidates.sort_unstable();
        for &right in &candidates {
            let a = &tips[left];
            let b = &tips[right];
            if a.piece == b.piece || !same_point(a.at, b.at) {
                continue;
            }
            let left_piece = &layout.pieces[a.piece];
            let right_piece = &layout.pieces[b.piece];
            if left_piece.net != right_piece.net || left_piece.layer != right_piece.layer {
                continue;
            }
            let Some(degrees) = corner_degrees(a.at, a.away, b.away) else {
                continue;
            };
            if degrees <= SLACK_DEG {
                continue;
            }
            found.push(Bend {
                net: left_piece.net.clone(),
                layer: left_piece.layer.clone(),
                at: a.at,
                degrees,
                max: bands.for_net(&left_piece.net).max,
                status: classify(degrees, bands.for_net(&left_piece.net)),
                left: symbol(
                    &ends,
                    &left_piece.net,
                    a.far,
                    &left_piece.layer,
                    Some(a.piece),
                ),
                right: symbol(
                    &ends,
                    &right_piece.net,
                    b.far,
                    &right_piece.layer,
                    Some(b.piece),
                ),
            });
        }
    }
    found
}

fn tips_of(index: usize, piece: &TrackPiece) -> Vec<Tip> {
    match piece.kind {
        PieceKind::Segment { start, end } => {
            if same_point(start, end) {
                return Vec::new();
            }
            vec![
                Tip {
                    piece: index,
                    at: start,
                    away: end,
                    far: end,
                },
                Tip {
                    piece: index,
                    at: end,
                    away: start,
                    far: start,
                },
            ]
        }
        PieceKind::Arc { start, mid, end } => {
            let Some(leave) = arc_travel(start, mid, end, false) else {
                return Vec::new();
            };
            let Some(arrive) = arc_travel(start, mid, end, true) else {
                return Vec::new();
            };
            vec![
                Tip {
                    piece: index,
                    at: start,
                    away: Point::new(start.x + leave.x, start.y + leave.y),
                    far: end,
                },
                Tip {
                    piece: index,
                    at: end,
                    away: Point::new(end.x - arrive.x, end.y - arrive.y),
                    far: start,
                },
            ]
        }
    }
}

fn arc_bend(ends: &Ends, bands: &Bands, index: usize, piece: &TrackPiece) -> Option<Bend> {
    let PieceKind::Arc { start, mid, end } = piece.kind else {
        return None;
    };
    let degrees = arc_sweep_degrees(start, mid, end)?;
    if degrees <= SLACK_DEG {
        return None;
    }
    let limits = bands.for_net(&piece.net);
    let needed = limits.arc_min_radius.unwrap_or(if piece.width > 0.0 {
        ARC_WIDTH_FACTOR * piece.width
    } else {
        DEFAULT_ARC_MIN_RADIUS_MM
    });
    let smooth = arc_radius(start, mid, end).is_some_and(|radius| radius >= needed);
    Some(Bend {
        net: piece.net.clone(),
        layer: piece.layer.clone(),
        at: mid,
        degrees,
        max: limits.max,
        status: if smooth {
            TestStatus::Passed
        } else {
            classify(degrees, limits)
        },
        left: symbol(ends, &piece.net, start, &piece.layer, Some(index)),
        right: symbol(ends, &piece.net, end, &piece.layer, Some(index)),
    })
}

/// Radius of the circle through three points: `abc / 4·area`.
fn arc_radius(start: Point, mid: Point, end: Point) -> Option<f64> {
    let side = |p: Point, q: Point| ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt();
    let cross = (mid.x - start.x) * (end.y - start.y) - (mid.y - start.y) * (end.x - start.x);
    if cross.abs() < 1e-12 {
        return None;
    }
    Some(side(start, mid) * side(mid, end) * side(end, start) / (2.0 * cross.abs()))
}

/// Track ends, vias and pads bucketed by `JOIN_MM` cell, so following a net
/// from a point looks at its neighbourhood instead of the whole board.
struct Ends<'a> {
    layout: &'a TrackLayout,
    pieces: HashMap<(i64, i64), Vec<usize>>,
    vias: HashMap<(i64, i64), Vec<usize>>,
    pads: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Ends<'a> {
    fn new(layout: &'a TrackLayout) -> Self {
        let mut pieces: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, piece) in layout.pieces.iter().enumerate() {
            let (PieceKind::Segment { start, end } | PieceKind::Arc { start, end, .. }) =
                piece.kind;
            pieces.entry(cell(start)).or_default().push(index);
            if cell(end) != cell(start) {
                pieces.entry(cell(end)).or_default().push(index);
            }
        }
        let mut vias: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, via) in layout.vias.iter().enumerate() {
            vias.entry(cell(via.at)).or_default().push(index);
        }
        let mut pads: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, pad) in layout.pads.iter().enumerate() {
            pads.entry(cell(pad.at)).or_default().push(index);
        }
        Self {
            layout,
            pieces,
            vias,
            pads,
        }
    }

    /// Indices in `map` near `point`, ascending, so callers see the order of a full scan.
    fn around(map: &HashMap<(i64, i64), Vec<usize>>, point: Point) -> Vec<usize> {
        let (x, y) = cell(point);
        let mut found = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(items) = map.get(&(x + dx, y + dy)) {
                    found.extend_from_slice(items);
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn pad_at(&self, net: &str, point: Point, layer: &str) -> Option<String> {
        Self::around(&self.pads, point)
            .into_iter()
            .find_map(|index| {
                let pad = &self.layout.pads[index];
                (pad.net == net
                    && pad.layers.iter().any(|item| item == layer)
                    && near(pad.at, point))
                .then(|| pad.reference.clone())
            })
    }
}

fn symbol(ends: &Ends, net: &str, start: Point, layer: &str, skip: Option<usize>) -> String {
    let layout = ends.layout;
    if let Some(name) = ends.pad_at(net, start, layer) {
        return name;
    }
    let mut queue = VecDeque::from([(start, layer.to_string())]);
    let mut seen = HashSet::from([(bucket(start), layer.to_string())]);
    while let Some((point, here)) = queue.pop_front() {
        for index in Ends::around(&ends.pieces, point) {
            let piece = &layout.pieces[index];
            if skip == Some(index) || piece.net != net || piece.layer != here {
                continue;
            }
            let Some(other) = other_end(piece, point) else {
                continue;
            };
            if let Some(name) = ends.pad_at(net, other, &here) {
                return name;
            }
            if seen.insert((bucket(other), here.clone())) {
                queue.push_back((other, here.clone()));
            }
        }
        for index in Ends::around(&ends.vias, point) {
            let via = &layout.vias[index];
            if via.net != net || !near(via.at, point) {
                continue;
            }
            if !via.layers.iter().any(|item| item == &here) {
                continue;
            }
            for other_layer in &via.layers {
                if let Some(name) = ends.pad_at(net, via.at, other_layer) {
                    return name;
                }
                if seen.insert((bucket(via.at), other_layer.clone())) {
                    queue.push_back((via.at, other_layer.clone()));
                }
            }
        }
    }
    "(none)".into()
}

fn other_end(piece: &TrackPiece, point: Point) -> Option<Point> {
    let (start, end) = match piece.kind {
        PieceKind::Segment { start, end } | PieceKind::Arc { start, end, .. } => (start, end),
    };
    if near(start, point) && !near(end, point) {
        Some(end)
    } else if near(end, point) && !near(start, point) {
        Some(start)
    } else {
        None
    }
}

fn near(left: Point, right: Point) -> bool {
    let dx = left.x - right.x;
    let dy = left.y - right.y;
    dx * dx + dy * dy <= JOIN_MM * JOIN_MM
}

fn same_point(left: Point, right: Point) -> bool {
    near(left, right)
}

fn bucket(point: Point) -> (i64, i64) {
    (
        (point.x / JOIN_MM).round() as i64,
        (point.y / JOIN_MM).round() as i64,
    )
}

/// Grid cell `JOIN_MM` wide. `floor` keeps points up to `JOIN_MM` apart in
/// adjacent cells; `round` would split ±0.5 across two cells.
fn cell(point: Point) -> (i64, i64) {
    (
        (point.x / JOIN_MM).floor() as i64,
        (point.y / JOIN_MM).floor() as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::PadAt;
    use pcbcraft_domain::geometry::ViaAt;

    fn segment(net: &str, start: (f64, f64), end: (f64, f64)) -> TrackPiece {
        TrackPiece {
            net: net.into(),
            layer: "F.Cu".into(),
            width: 0.25,
            kind: PieceKind::Segment {
                start: Point::new(start.0, start.1),
                end: Point::new(end.0, end.1),
            },
        }
    }

    fn pad(net: &str, reference: &str, at: (f64, f64)) -> PadAt {
        PadAt {
            net: net.into(),
            reference: reference.into(),
            number: "1".into(),
            at: Point::new(at.0, at.1),
            layers: vec!["F.Cu".into()],
            outlines: Vec::new(),
        }
    }

    fn defaults() -> Bands {
        Bands {
            default: Limits {
                min: 0.0,
                max: 45.0,
                min_error: 90.0,
                arc_min_radius: None,
            },
            nets: BTreeMap::new(),
        }
    }

    fn layout(pieces: Vec<TrackPiece>, pads: Vec<PadAt>) -> TrackLayout {
        TrackLayout {
            pieces,
            pads,
            vias: Vec::new(),
        }
    }

    #[test]
    fn a_forty_five_degree_bend_passes_in_the_summary() {
        let lines = lines(
            "angles",
            &layout(
                vec![
                    segment("GND", (0.0, 0.0), (1.0, 0.0)),
                    segment("GND", (1.0, 0.0), (2.0, 1.0)),
                ],
                vec![pad("GND", "R1", (0.0, 0.0)), pad("GND", "R2", (2.0, 1.0))],
            ),
            &defaults(),
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert!(!lines[0].subtest);
        assert_eq!(lines[0].texts(), ["1 bend"]);
    }

    #[test]
    fn a_right_angle_warns_with_the_symbols_at_each_end() {
        let lines = lines(
            "angles",
            &layout(
                vec![
                    segment("GND", (0.0, 0.0), (1.0, 0.0)),
                    segment("GND", (1.0, 0.0), (1.0, 2.0)),
                ],
                vec![pad("GND", "R1", (0.0, 0.0)), pad("GND", "U3", (1.0, 2.0))],
            ),
            &defaults(),
        );
        assert_eq!(lines.len(), 1);
        assert!(lines[0].subtest);
        assert_eq!(lines[0].name, "GND");
        assert_eq!(lines[0].status, TestStatus::Warning);
        assert_eq!(
            lines[0].texts(),
            ["90deg on F.Cu at 1.00,0.00 between R1 and U3, passes up to 45deg"]
        );
        let bend = &lines[0].details[0];
        assert_eq!(bend.net.as_deref(), Some("GND"));
        assert_eq!(bend.at, Some([1.0, 0.0]));
        assert_eq!((bend.value, bend.limit), (Some(90.0), Some(45.0)));
    }

    #[test]
    fn a_bend_past_a_right_angle_fails_and_a_via_reaches_the_other_layer() {
        let mut board = layout(
            vec![
                segment("GND", (0.0, 0.0), (1.0, 0.0)),
                segment("GND", (1.0, 0.0), (0.0, 0.2)),
            ],
            vec![pad("GND", "R1", (0.0, 0.0))],
        );
        board.pieces.push(TrackPiece {
            net: "GND".into(),
            layer: "B.Cu".into(),
            width: 0.25,
            kind: PieceKind::Segment {
                start: Point::new(0.0, 0.2),
                end: Point::new(0.0, 2.0),
            },
        });
        board.vias.push(ViaAt {
            net: "GND".into(),
            at: Point::new(0.0, 0.2),
            layers: vec!["F.Cu".into(), "B.Cu".into()],
            size: 0.6,
        });
        board.pads.push(PadAt {
            net: "GND".into(),
            reference: "U3".into(),
            number: "1".into(),
            at: Point::new(0.0, 2.0),
            layers: vec!["B.Cu".into()],
            outlines: Vec::new(),
        });
        let lines = lines("angles", &board, &defaults());
        assert_eq!(lines[0].name, "GND");
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert!(
            lines[0]
                .details
                .iter()
                .any(|line| line.text.contains("R1") && line.text.contains("U3")),
            "{:?}",
            lines[0].details
        );
    }

    #[test]
    fn a_net_override_raises_its_pass_band() {
        let mut bands = defaults();
        bands.nets.insert(
            "GND".into(),
            Limits {
                min: 0.0,
                max: 90.0,
                min_error: 120.0,
                arc_min_radius: None,
            },
        );
        let lines = lines(
            "angles",
            &layout(
                vec![
                    segment("GND", (0.0, 0.0), (1.0, 0.0)),
                    segment("GND", (1.0, 0.0), (1.0, 1.0)),
                    segment("VCC", (0.0, 5.0), (1.0, 5.0)),
                    segment("VCC", (1.0, 5.0), (1.0, 6.0)),
                ],
                vec![],
            ),
            &bands,
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].name, "VCC");
        assert_eq!(lines[0].status, TestStatus::Warning);
    }

    #[test]
    fn an_empty_board_passes() {
        let lines = lines("angles", &TrackLayout::default(), &defaults());
        assert_eq!(lines[0].texts(), ["no bends"]);
    }

    fn arc(net: &str, start: (f64, f64), mid: (f64, f64), end: (f64, f64)) -> TrackPiece {
        TrackPiece {
            net: net.into(),
            layer: "F.Cu".into(),
            width: 0.25,
            kind: PieceKind::Arc {
                start: Point::new(start.0, start.1),
                mid: Point::new(mid.0, mid.1),
                end: Point::new(end.0, end.1),
            },
        }
    }

    /// A 90 degree turn of radius `r` from heading +x to heading +y, entered
    /// by a straight run ending at the origin.
    fn rounded_corner(r: f64) -> Vec<TrackPiece> {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        vec![
            segment("SIG", (-1.0, 0.0), (0.0, 0.0)),
            arc("SIG", (0.0, 0.0), (r * half, r - r * half), (r, r)),
            segment("SIG", (r, r), (r, r + 1.0)),
        ]
    }

    #[test]
    fn a_rounded_right_angle_arc_passes() {
        let lines = lines("angles", &layout(rounded_corner(1.0), vec![]), &defaults());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].texts(), ["1 bend"]);
    }

    #[test]
    fn without_a_radius_setting_an_arc_needs_twice_its_track_width() {
        let mut thin = rounded_corner(0.6);
        thin[1].width = 0.25;
        let lines_thin = lines("angles", &layout(thin, vec![]), &defaults());
        assert_eq!(lines_thin[0].status, TestStatus::Passed, "{lines_thin:?}");

        let mut wide = rounded_corner(0.6);
        wide[1].width = 0.5;
        let lines_wide = lines("angles", &layout(wide, vec![]), &defaults());
        assert_eq!(lines_wide[0].status, TestStatus::Warning, "{lines_wide:?}");
    }

    #[test]
    fn a_tiny_radius_arc_is_still_a_sharp_bend() {
        let lines = lines("angles", &layout(rounded_corner(0.1), vec![]), &defaults());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].name, "SIG");
        assert_eq!(lines[0].status, TestStatus::Warning);
        assert!(lines[0].texts()[0].starts_with("90deg"), "{lines:?}");
    }

    #[test]
    fn the_arc_radius_threshold_is_configurable_per_net() {
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "project": "board.kicad_pro",
            "arcMinRadius": "0.05mm",
            "nets": { "SIG": { "arcMinRadius": "2" } }
        }))
        .unwrap();
        let bands = bands(&spec).unwrap();
        assert_eq!(bands.default.arc_min_radius, Some(0.05));
        assert_eq!(bands.for_net("SIG").arc_min_radius, Some(2.0));
        let lines = lines("angles", &layout(rounded_corner(1.0), vec![]), &bands);
        assert_eq!(lines[0].status, TestStatus::Warning);
        assert!(millimetres("-1mm").is_err());
        assert!(millimetres("wide").is_err());
    }

    #[test]
    fn the_schema_accepts_the_arc_radius() {
        let schema = RoutingAngles.schema();
        assert!(schema["properties"]["arcMinRadius"].is_object());
        assert!(
            schema["properties"]["nets"]["additionalProperties"]["properties"]["arcMinRadius"]
                .is_object()
        );
    }

    /// The all-pairs endpoint scan `bends` used before the bucket grid.
    fn corners_by_all_pairs(layout: &TrackLayout) -> Vec<(String, f64, f64, f64)> {
        let tips: Vec<Tip> = layout
            .pieces
            .iter()
            .enumerate()
            .flat_map(|(index, piece)| tips_of(index, piece))
            .collect();
        let mut found = Vec::new();
        for left in 0..tips.len() {
            for right in (left + 1)..tips.len() {
                let (a, b) = (&tips[left], &tips[right]);
                let (pa, pb) = (&layout.pieces[a.piece], &layout.pieces[b.piece]);
                if a.piece == b.piece
                    || !same_point(a.at, b.at)
                    || pa.net != pb.net
                    || pa.layer != pb.layer
                {
                    continue;
                }
                let Some(degrees) = corner_degrees(a.at, a.away, b.away) else {
                    continue;
                };
                if degrees > SLACK_DEG {
                    found.push((pa.net.clone(), a.at.x, a.at.y, degrees));
                }
            }
        }
        found
    }

    #[test]
    fn bucketed_endpoint_matching_finds_the_same_bends_as_all_pairs() {
        let mut pieces = Vec::new();
        // Short zigzags on several nets; joints are nudged by just under
        // JOIN_MM so matching tips straddle bucket boundaries.
        for chain in 0..400 {
            let net = format!("N{}", chain % 5);
            let origin = ((chain % 20) as f64 * 3.0, (chain / 20) as f64 * 3.0);
            let mut previous = origin;
            for step in 1..5 {
                let jitter = if step % 2 == 0 { 0.0008 } else { 0.0004 };
                let next = (
                    origin.0 + step as f64 * 0.5,
                    origin.1 + if step % 2 == 0 { 0.0 } else { 0.5 },
                );
                pieces.push(segment(&net, previous, next));
                previous = (next.0 + jitter, next.1 - jitter * 0.5);
            }
        }
        // A tip just outside the tolerance must stay unmatched.
        pieces.push(segment("N0", (0.0, -5.0), (1.0, -5.0)));
        pieces.push(segment("N0", (1.0011, -5.0), (1.0011, -4.0)));
        // Exactly JOIN_MM apart across zero, where rounding would skip a cell.
        pieces.push(segment("N1", (-1.0, -8.0), (-0.0005, -8.0)));
        pieces.push(segment("N1", (0.0005, -8.0), (0.0005, -7.0)));
        let board = layout(pieces, vec![]);
        let bends = bends(&board, &defaults());
        let got: Vec<(String, f64, f64, f64)> = bends
            .iter()
            .map(|bend| (bend.net.clone(), bend.at.x, bend.at.y, bend.degrees))
            .collect();
        let want = corners_by_all_pairs(&board);
        assert!(want.len() >= 1200, "{}", want.len());
        assert_eq!(got, want);
        assert!(got.iter().any(|(net, _, y, _)| net == "N1" && *y == -8.0));
        assert!(!got.iter().any(|(_, _, y, _)| *y == -5.0));
    }
}
