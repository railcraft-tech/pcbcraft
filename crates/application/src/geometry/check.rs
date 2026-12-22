//! "May I put this here?": a via or a track that is not on the board yet,
//! measured against everything that is, with the clearance its net needs.

use pcbcraft_domain::geometry::{
    boundary_gap, contains, filled_separation, outline_window, stadium, window_gap, BoardGeometry,
    ClearanceClass, ClearanceRules, GeometryError, Outline, Point, Shape, Source, Window,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Value};

use super::dump::{described, round_mm};

/// Smaller overlaps and shortfalls are rounding.
const SLACK: f64 = 1e-6;

#[derive(Debug, Clone, PartialEq)]
pub enum Candidate {
    /// A through via. Omitted sizes come from the net class.
    Via {
        at: Point,
        diameter: Option<f64>,
        drill: Option<f64>,
    },
    /// Straight pieces through `points` on one layer. An omitted width comes
    /// from the net class.
    Track {
        points: Vec<Point>,
        layer: String,
        width: Option<f64>,
    },
}

/// One rule measured between the candidate and one object, or one size. It is
/// a violation when [`Measure::broken`].
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Measure {
    pub rule: &'static str,
    pub gap: f64,
    pub required: f64,
    pub at: Option<Point>,
    /// The other object, as an index into the board. `None` for a size rule.
    pub other: Option<usize>,
}

impl Measure {
    pub(super) fn broken(&self) -> bool {
        self.gap + SLACK < self.required || (self.required <= 0.0 && self.gap <= SLACK)
    }

    pub(super) fn margin(&self) -> f64 {
        self.gap - self.required
    }
}

/// New copper with its sizes known, as pieces and maybe a hole.
pub(super) struct Placed<'a> {
    net: Option<&'a str>,
    /// The part it belongs to, whose other shapes do not count.
    part: Option<&'a str>,
    /// Empty for a hole without copper of its own.
    copper: Vec<Outline>,
    /// `None` means every copper layer.
    layer: Option<&'a str>,
    drill: Option<Outline>,
    clearance: f64,
    classes: Vec<String>,
}

/// Which proposed change each shape of a board belongs to. A board without
/// changes has none.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Owners<'a> {
    /// Shapes from this index on are proposed copper, one id for each.
    pub first: usize,
    pub ids: &'a [u32],
    /// The change being measured, whose own shapes do not count.
    pub skip: Option<u32>,
}

impl Owners<'_> {
    pub(super) fn of(&self, index: usize) -> Option<u32> {
        let own = index.checked_sub(self.first)?;
        self.ids.get(own).copied()
    }

    fn skips(&self, index: usize) -> bool {
        self.skip.is_some() && self.of(index) == self.skip
    }

    /// `shape` as a map, with the `draft` id when it is proposed copper.
    pub(super) fn described(&self, board: &BoardGeometry, index: usize) -> Value {
        let mut value = described(json!({}), &board.shapes[index]);
        if let Some(id) = self.of(index) {
            value["draft"] = json!(id);
        }
        value
    }
}

/// `12.5,8` or `12.5, 8`.
pub fn parse_point(text: &str) -> Result<Point, GeometryError> {
    let bad =
        || GeometryError::BadOutline(format!("'{text}' is not a point; write X,Y in millimetres"));
    let (x, y) = text.split_once(',').ok_or_else(bad)?;
    let number = |text: &str| {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(bad)
    };
    Ok(Point::new(number(x)?, number(y)?))
}

fn size(what: &str, given: Option<f64>, class: Option<f64>) -> Result<f64, GeometryError> {
    let value = given.or(class).ok_or_else(|| {
        GeometryError::BadLength(format!("{what} (not given, and not in the net class)"))
    })?;
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(GeometryError::BadLength(format!("{what} {value}")))
    }
}

pub(super) fn place<'a>(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    net: &'a str,
    candidate: &'a Candidate,
) -> Result<(Placed<'a>, Vec<Measure>, Value), GeometryError> {
    let nets: Vec<&str> = board
        .shapes
        .iter()
        .filter_map(|shape| shape.net.as_deref())
        .collect();
    if !nets.contains(&net) {
        return Err(GeometryError::Unknown(unknown("net", net, &nets)));
    }
    let rule = rules.net_rule(Some(net));
    let mut violations = Vec::new();
    let mut minimum = |rule: &'static str, gap: f64, required: f64| {
        if gap + SLACK < required {
            violations.push(Measure {
                rule,
                gap,
                required,
                at: None,
                other: None,
            });
        }
    };
    let (copper, layer, drill, sizes) = match candidate {
        Candidate::Via {
            at,
            diameter,
            drill,
        } => {
            let diameter = size("via diameter", *diameter, rule.via_diameter)?;
            let drill = size("via drill", *drill, rule.via_drill)?;
            if drill >= diameter {
                return Err(GeometryError::BadLength(format!(
                    "via drill {drill} is not smaller than its diameter {diameter}"
                )));
            }
            minimum("via-diameter", diameter, rules.min_via_diameter);
            minimum("via-drill", drill, rules.min_via_drill);
            minimum(
                "annular-ring",
                (diameter - drill) / 2.0,
                rules.min_via_annular_width,
            );
            let circle = |size: f64| Outline::Circle {
                center: *at,
                radius: size / 2.0,
            };
            (
                vec![circle(diameter)],
                None,
                Some(circle(drill)),
                json!({
                    "kind": "via",
                    "at": [round_mm(at.x), round_mm(at.y)],
                    "diameter": diameter,
                    "drill": drill
                }),
            )
        }
        Candidate::Track {
            points,
            layer,
            width,
        } => {
            if points.len() < 2 {
                return Err(GeometryError::BadOutline(
                    "a track needs at least two points".into(),
                ));
            }
            let copper: Vec<&str> = board.copper_layers.iter().map(String::as_str).collect();
            if !copper.contains(&layer.as_str()) {
                return Err(GeometryError::Unknown(unknown(
                    "copper layer",
                    layer,
                    &copper,
                )));
            }
            let width = size("track width", *width, rule.track_width)?;
            minimum("track-width", width, rules.min_track_width);
            let line: Vec<Value> = points
                .iter()
                .map(|point| json!([round_mm(point.x), round_mm(point.y)]))
                .collect();
            (
                points
                    .windows(2)
                    .map(|pair| stadium(pair[0], pair[1], width))
                    .collect(),
                Some(layer.as_str()),
                None,
                json!({"kind": "track", "points": line, "layer": layer, "width": width}),
            )
        }
    };
    let placed = Placed {
        net: Some(net),
        part: None,
        copper,
        layer,
        drill,
        clearance: rule.clearance,
        classes: rule.classes,
    };
    Ok((placed, violations, sizes))
}

impl<'a> Placed<'a> {
    /// A pad or a hole of a part, as it lies on the board. `None` for shapes
    /// no copper rule is about.
    pub(super) fn of_part(shape: &'a Shape) -> Option<Self> {
        let copper = matches!(shape.clearance_class, ClearanceClass::Copper { .. });
        if !copper && shape.source != Source::Hole {
            return None;
        }
        let outline = shape.occupied.clone();
        Some(Self {
            net: shape.net.as_deref(),
            part: shape.reference.as_deref(),
            copper: if copper {
                vec![outline.clone()]
            } else {
                Vec::new()
            },
            layer: copper.then_some(shape.layer.as_str()),
            drill: (!copper).then_some(outline),
            clearance: shape.clearance_mm,
            classes: Vec::new(),
        })
    }

    /// The same via somewhere else, without resolving its net again.
    pub(super) fn move_via(&mut self, to: Point) {
        for outline in self.copper.iter_mut().chain(&mut self.drill) {
            if let Outline::Circle { center, .. } = outline {
                *center = to;
            }
        }
    }

    fn on_layer(&self, shape: &Shape) -> bool {
        self.layer
            .map_or(shape.layer.ends_with(".Cu"), |layer| layer == shape.layer)
    }

    /// The nearest piece of copper to `outline`.
    fn gap(&self, outline: &Outline) -> Option<(f64, Point)> {
        self.copper
            .iter()
            .map(|piece| {
                let gap = filled_separation(piece, outline);
                (gap.distance, gap.at)
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
    }

    fn touches(&self, shape: &Shape) -> bool {
        self.on_layer(shape) && self.gap(&shape.occupied).is_some_and(|gap| gap.0 <= SLACK)
    }

    fn same_net(&self, shape: &Shape) -> bool {
        self.net.is_some() && shape.net.as_deref() == self.net
    }

    /// The copper, or the hole when there is none.
    fn body(&self) -> impl Iterator<Item = &Outline> {
        let hole = self.drill.iter().filter(|_| self.copper.is_empty());
        self.copper.iter().chain(hole)
    }

    pub(super) fn window(&self) -> Window {
        let mut windows = self.body().map(outline_window);
        let first = windows.next().expect("a candidate has copper");
        windows.fold(first, |all, next| Window {
            x_min: all.x_min.min(next.x_min),
            x_max: all.x_max.max(next.x_max),
            y_min: all.y_min.min(next.y_min),
            y_max: all.y_max.max(next.y_max),
        })
    }

    /// Every rule between this and one object. Pours of other nets forbid
    /// nothing: they are refilled around new copper.
    fn against(
        &self,
        board: &BoardGeometry,
        index: usize,
        rules: &ClearanceRules,
        out: &mut Vec<Measure>,
    ) {
        let shape = &board.shapes[index];
        if self.part.is_some() && shape.reference.as_deref() == self.part {
            return;
        }
        let same = self.same_net(shape);
        let mut report = |rule: &'static str, gap: f64, required: f64, at: Point| {
            out.push(Measure {
                rule,
                gap,
                required,
                at: Some(at),
                other: Some(index),
            });
        };
        match shape.source {
            Source::Track | Source::Pad | Source::Via | Source::Graphic
                if matches!(shape.clearance_class, ClearanceClass::Copper { .. }) && !same =>
            {
                if self.on_layer(shape) {
                    if let Some((gap, at)) = self.gap(&shape.occupied) {
                        report("clearance", gap, self.clearance.max(shape.clearance_mm), at);
                    }
                }
                if let Some(drill) = &self.drill {
                    let gap = filled_separation(drill, &shape.occupied);
                    report(
                        "hole-clearance",
                        gap.distance,
                        rules.min_hole_clearance,
                        gap.at,
                    );
                }
            }
            Source::Hole => {
                if !same {
                    if let Some((gap, at)) = self.gap(&shape.occupied) {
                        report("hole-clearance", gap, rules.min_hole_clearance, at);
                    }
                }
                if let Some(drill) = &self.drill {
                    let gap = filled_separation(drill, &shape.occupied);
                    report("hole-to-hole", gap.distance, rules.min_hole_to_hole, gap.at);
                }
            }
            Source::Keepout if shape.blocks && self.on_layer(shape) => {
                match self.gap(&shape.occupied) {
                    Some((gap, at)) if gap <= SLACK => report("keepout", 0.0, 0.0, at),
                    _ => {}
                }
            }
            Source::Edge => {
                let required = if self.copper.is_empty() {
                    0.0
                } else {
                    shape.clearance_mm
                };
                for piece in self.body() {
                    let gap = if shape.inset {
                        boundary_gap(piece, &shape.occupied)
                    } else {
                        filled_separation(piece, &shape.occupied)
                    };
                    let inside = !shape.inset || contains(&shape.occupied, middle(piece));
                    let distance = if inside { gap.distance } else { 0.0 };
                    report("board-edge", distance, required, gap.at);
                }
            }
            _ => {}
        }
    }

    /// Whether nothing `among` forbids the candidate. Stops at the first that does.
    pub(super) fn fits(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        reach: f64,
    ) -> bool {
        let window = self.window();
        let mut out = Vec::new();
        among.iter().all(|&index| {
            if close(board, index, window, reach) {
                out.clear();
                self.against(board, index, rules, &mut out);
                return !out.iter().any(Measure::broken);
            }
            true
        })
    }

    /// Every rule between this and the objects `among`, broken or not.
    pub(super) fn measures(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        owners: Owners,
    ) -> Vec<Measure> {
        let mut out = Vec::new();
        for &index in among {
            if !owners.skips(index) {
                self.against(board, index, rules, &mut out);
            }
        }
        out
    }

    /// Copper of the same net it touches, and pours of other nets it cuts.
    pub(super) fn touched(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        owners: Owners,
    ) -> (Vec<Value>, Vec<Value>) {
        let mut connects: Vec<Value> = Vec::new();
        let mut pours: Vec<Value> = Vec::new();
        for &index in among {
            let shape = &board.shapes[index];
            if owners.skips(index) || !self.touches(shape) {
                continue;
            }
            let list = if self.same_net(shape) {
                &mut connects
            } else if shape.source == Source::Zone {
                &mut pours
            } else {
                continue;
            };
            let entry = owners.described(board, index);
            if !list.contains(&entry) {
                list.push(entry);
            }
        }
        (connects, pours)
    }
}

fn middle(outline: &Outline) -> Point {
    outline_window(outline).center()
}

/// The largest distance any rule asks for. Nothing farther away matters.
pub(super) fn reach(board: &BoardGeometry, rules: &ClearanceRules) -> f64 {
    let shapes = board.shapes.iter().map(|shape| shape.clearance_mm);
    let classes = rules.classes.iter().filter_map(|class| class.clearance);
    shapes
        .chain(classes)
        .chain([
            rules.min_clearance,
            rules.min_hole_clearance,
            rules.min_hole_to_hole,
        ])
        .fold(0.0, f64::max)
}

/// Shapes within `reach` of `window`, and the board edge, which also blocks
/// from far away.
pub(super) fn near(board: &BoardGeometry, window: Window, reach: f64) -> Vec<usize> {
    (0..board.shapes.len())
        .filter(|&index| close(board, index, window, reach))
        .collect()
}

pub(super) fn close(board: &BoardGeometry, index: usize, window: Window, reach: f64) -> bool {
    board.shapes[index].source == Source::Edge
        || window_gap(window, board.shape_window(index).occupied) <= reach + SLACK
}

/// Whether the candidate can go on the board: `ok`, every rule it breaks with
/// the object, the gap, and the distance needed, and what it would connect to.
pub fn check_json(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    net: &str,
    candidate: &Candidate,
) -> Result<Value, GeometryError> {
    check_among(board, rules, net, candidate, Owners::default())
}

/// [`check_json`] on a board with proposed changes on it. `owners` names them.
pub(super) fn check_among(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    net: &str,
    candidate: &Candidate,
    owners: Owners,
) -> Result<Value, GeometryError> {
    let (placed, mut measures, sizes) = place(board, rules, net, candidate)?;
    let among = near(board, placed.window(), reach(board, rules));
    measures.extend(placed.measures(board, &among, rules, owners));
    let violations = violations_json(board, measures, owners);
    let (connects, pours) = placed.touched(board, &among, owners);
    Ok(json!({
        "unit": "mm",
        "ok": violations.is_empty(),
        "candidate": sizes,
        "net": net,
        "netClasses": placed.classes,
        "clearanceMm": round_mm(placed.clearance),
        "violations": violations,
        "connects": connects,
        "cutsPours": pours,
    }))
}

/// One measured rule with the object it is about.
pub(super) fn measure_json(board: &BoardGeometry, measure: &Measure, owners: Owners) -> Value {
    let mut entry = measure
        .other
        .map_or_else(|| json!({}), |index| owners.described(board, index));
    entry["rule"] = json!(measure.rule);
    entry["gapMm"] = json!(round_mm(measure.gap));
    entry["requiredMm"] = json!(round_mm(measure.required));
    if let Some(at) = measure.at {
        entry["at"] = json!([round_mm(at.x), round_mm(at.y)]);
    }
    entry
}

/// The broken rules among `measures`, worst first.
pub(super) fn violations_json(
    board: &BoardGeometry,
    mut measures: Vec<Measure>,
    owners: Owners,
) -> Vec<Value> {
    measures.retain(Measure::broken);
    measures.sort_by(|left, right| {
        left.margin()
            .total_cmp(&right.margin())
            .then_with(|| left.rule.cmp(right.rule))
    });
    let mut listed: Vec<Value> = Vec::new();
    for measure in &measures {
        let mut entry = measure_json(board, measure, owners);
        // A via or a through pad breaks the same rule on each of its layers.
        let layer = entry
            .as_object_mut()
            .and_then(|entry| entry.remove("layer"));
        let known = listed.iter_mut().find(|have| {
            let mut bare = (*have).clone();
            if let Some(bare) = bare.as_object_mut() {
                bare.remove("layers");
            }
            bare == entry
        });
        match (known, layer) {
            (Some(have), Some(layer)) => {
                if let Some(layers) = have["layers"].as_array_mut() {
                    if !layers.contains(&layer) {
                        layers.push(layer);
                    }
                }
            }
            (Some(_), None) => {}
            (None, layer) => {
                if let Some(layer) = layer {
                    entry["layers"] = json!([layer]);
                }
                listed.push(entry);
            }
        }
    }
    listed
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{apply_clearance, rectangle, NetClass};

    pub(crate) fn shape(source: Source, layer: &str, net: Option<&str>, outline: Outline) -> Shape {
        Shape {
            source,
            layer: layer.into(),
            reference: None,
            pad: None,
            net: net.map(Into::into),
            width: None,
            blocks: true,
            clearance_class: match source {
                Source::Edge => ClearanceClass::Edge,
                Source::Hole => ClearanceClass::Hole,
                Source::Courtyard | Source::Keepout => ClearanceClass::None,
                _ => ClearanceClass::Copper {
                    net: net.map(Into::into),
                },
            },
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            inset: source == Source::Edge,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
    }

    pub(crate) fn rules() -> ClearanceRules {
        ClearanceRules {
            min_clearance: 0.1,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            min_hole_to_hole: 0.25,
            min_via_diameter: 0.5,
            classes: vec![NetClass {
                name: "Default".into(),
                clearance: Some(0.2),
                track_width: Some(0.25),
                via_diameter: Some(0.6),
                via_drill: Some(0.3),
                priority: 9,
            }],
            ..ClearanceRules::default()
        }
    }

    /// A 20 × 20 board with an SDA track along y = 0 on F.Cu, a GND pad at
    /// (5, 5) on B.Cu, and a VCC pour over B.Cu.
    pub(crate) fn board() -> BoardGeometry {
        let at = Point::new;
        let mut board = BoardGeometry {
            copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
            shapes: vec![
                shape(
                    Source::Edge,
                    "Edge.Cuts",
                    None,
                    rectangle(at(0.0, 0.0), 20.0, 20.0),
                ),
                shape(
                    Source::Track,
                    "F.Cu",
                    Some("SDA"),
                    stadium(at(-5.0, 0.0), at(5.0, 0.0), 0.25),
                ),
                shape(
                    Source::Pad,
                    "B.Cu",
                    Some("GND"),
                    rectangle(at(5.0, 5.0), 1.0, 1.0),
                ),
                shape(
                    Source::Zone,
                    "B.Cu",
                    Some("VCC"),
                    rectangle(at(0.0, 0.0), 18.0, 18.0),
                ),
            ],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            windows: Default::default(),
        };
        apply_clearance(&mut board, &rules());
        board
    }

    fn via(x: f64, y: f64) -> Candidate {
        Candidate::Via {
            at: Point::new(x, y),
            diameter: None,
            drill: None,
        }
    }

    fn broken(value: &Value) -> Vec<&str> {
        value["violations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["rule"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn a_via_needs_the_clearance_of_its_net_and_may_cut_a_pour() {
        let clear = check_json(&board(), &rules(), "GND", &via(0.0, 0.7)).unwrap();
        assert_eq!(clear["ok"], true, "{clear}");
        assert_eq!(clear["candidate"]["diameter"], 0.6);
        assert_eq!(clear["cutsPours"][0]["net"], "VCC");
        let close = check_json(&board(), &rules(), "GND", &via(0.0, 0.5)).unwrap();
        assert_eq!(broken(&close), ["clearance", "hole-clearance"], "{close}");
        assert_eq!(close["violations"][0]["gapMm"], 0.075);
        assert_eq!(close["violations"][0]["requiredMm"], 0.2);
        assert_eq!(close["violations"][0]["net"], "SDA");
    }

    #[test]
    fn copper_of_the_same_net_connects_instead_of_blocking() {
        let on_pad = check_json(&board(), &rules(), "GND", &via(5.0, 5.0)).unwrap();
        assert_eq!(on_pad["ok"], true, "{on_pad}");
        assert_eq!(on_pad["connects"][0]["source"], "pad");
    }

    #[test]
    fn the_board_edge_and_the_size_minimums_count() {
        let edge = check_json(&board(), &rules(), "GND", &via(9.5, 9.5)).unwrap();
        assert_eq!(broken(&edge), ["board-edge"]);
        let outside = check_json(&board(), &rules(), "GND", &via(40.0, 0.0)).unwrap();
        assert_eq!(broken(&outside), ["board-edge"]);
        let small = Candidate::Via {
            at: Point::new(0.0, 5.0),
            diameter: Some(0.4),
            drill: Some(0.2),
        };
        let small = check_json(&board(), &rules(), "GND", &small).unwrap();
        assert_eq!(broken(&small), ["via-diameter"]);
    }

    #[test]
    fn a_track_is_checked_piece_by_piece_on_its_own_layer() {
        let track = |layer: &str| Candidate::Track {
            points: vec![
                Point::new(0.0, -3.0),
                Point::new(3.0, -3.0),
                Point::new(3.0, 3.0),
            ],
            layer: layer.into(),
            width: None,
        };
        let front = check_json(&board(), &rules(), "GND", &track("F.Cu")).unwrap();
        assert_eq!(broken(&front), ["clearance"]);
        assert_eq!(front["violations"][0]["layers"], json!(["F.Cu"]));
        let back = check_json(&board(), &rules(), "GND", &track("B.Cu")).unwrap();
        assert_eq!(back["ok"], true, "{back}");
        let err = check_json(&board(), &rules(), "GND", &track("F.Cuu")).unwrap_err();
        assert!(err.to_string().contains("did you mean 'F.Cu'"), "{err}");
        let err = check_json(&board(), &rules(), "gnd", &track("F.Cu")).unwrap_err();
        assert!(err.to_string().contains("did you mean 'GND'"), "{err}");
    }

    #[test]
    fn a_point_is_two_numbers() {
        assert_eq!(parse_point("12.5, -8").unwrap(), Point::new(12.5, -8.0));
        assert!(parse_point("12.5").is_err());
        assert!(parse_point("1,nan").is_err());
    }
}
