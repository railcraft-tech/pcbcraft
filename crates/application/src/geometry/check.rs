//! "May I put this here?": a via or a track that is not on the board yet,
//! measured against everything that is, with the clearance its net needs.

use std::sync::Arc;

use pcbcraft_domain::geometry::{
    boundary_gap, contact, contains, filled_separation, map_outline, outline_window, overlap_depth,
    stadium, window_gap, BoardGeometry, Change, ClearanceClass, ClearanceRules, GeometryError,
    Item, ItemKind, Outline, PadForm, Point, Quantity, Shape, Source, Window,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Value};

use super::custom::{beside_hole, name_unread, Custom};
use super::dump::{described, round_mm};

/// Smaller overlaps and shortfalls are rounding.
const SLACK: f64 = 1e-6;
/// What most fabricators can etch, for a board without a minimum of its own.
const LEAST_GAP: f64 = 0.1;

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

impl Candidate {
    /// The new copper of a change with its net, when the change is a via or a
    /// track.
    pub(super) fn of(change: &Change) -> Option<(&str, Self)> {
        match change {
            Change::Track {
                net,
                layer,
                width,
                points,
            } => Some((
                net,
                Self::Track {
                    points: points.clone(),
                    layer: layer.clone(),
                    width: Some(*width),
                },
            )),
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => Some((
                net,
                Self::Via {
                    at: *at,
                    diameter: Some(*diameter),
                    drill: Some(*drill),
                },
            )),
            _ => None,
        }
    }
}

/// One rule measured between the candidate and one object, or one size. It is
/// a violation when [`Measure::broken`]. The name of a rule for a largest size
/// ends in `-max`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Measure {
    pub rule: &'static str,
    pub gap: f64,
    pub required: f64,
    pub at: Option<Point>,
    /// The other object, as an index into the board. `None` for a size rule.
    pub other: Option<usize>,
    /// The custom rule that asks for this, when it is one.
    pub custom: Option<Arc<str>>,
}

impl Measure {
    pub(super) fn broken(&self) -> bool {
        // A gap that may be less than nothing is a rule that is switched off.
        self.margin() < -SLACK || (self.required.abs() <= SLACK && self.gap <= SLACK)
    }

    pub(super) fn is_most(&self) -> bool {
        self.rule.ends_with("-max")
    }

    pub(super) fn margin(&self) -> f64 {
        match self.is_most() {
            true => self.required - self.gap,
            false => self.gap - self.required,
        }
    }

    /// For a size that is refused before a place is looked for.
    pub(super) fn told(&self) -> String {
        let least = if self.is_most() {
            "at most"
        } else {
            "at least"
        };
        let by = match &self.custom {
            Some(rule) => format!("the custom rule '{rule}' wants {least}"),
            None => "the board minimum is".into(),
        };
        let rule = self.rule.trim_end_matches("-max");
        format!("{rule} {} ({by} {})", self.gap, self.required)
    }
}

/// The sizes of new copper, measured against the custom rules, or else against
/// the minimums of the board.
struct Sizes<'a> {
    custom: Custom<'a>,
    broken: Vec<Measure>,
}

impl Sizes<'_> {
    /// The size that is given, or else the one that the rules prefer.
    fn take(
        &self,
        (name, what): (&str, Quantity),
        piece: &Outline,
        given: Option<f64>,
        class: Option<f64>,
    ) -> Result<f64, GeometryError> {
        let usual = || self.custom.lengths(what, piece).usual(class);
        size(name, given.or_else(usual), None)
    }

    fn check(
        &mut self,
        (least, most): (&'static str, &'static str),
        what: Quantity,
        piece: &Outline,
        (value, minimum): (f64, f64),
    ) {
        let asked = self.custom.lengths(what, piece);
        let mut measure = |rule, (required, custom)| {
            let measure = Measure {
                rule,
                gap: value,
                required,
                at: None,
                other: None,
                custom,
            };
            if measure.margin() < -SLACK && !self.broken.contains(&measure) {
                self.broken.push(measure);
            }
        };
        let own = asked.least.map(|own| (own.mm, Some(own.rule)));
        measure(least, own.unwrap_or((minimum, None)));
        if let Some(own) = asked.most {
            measure(most, (own.mm, Some(own.rule)));
        }
    }
}

/// New copper with its sizes known, as pieces and maybe a hole.
#[derive(Clone)]
pub(super) struct Placed<'a> {
    /// What custom rules see it as.
    pub item: Item<'a>,
    net: Option<&'a str>,
    /// The part it belongs to, whose other shapes do not count.
    part: Option<&'a str>,
    /// Empty for a hole without copper of its own.
    copper: Vec<Outline>,
    /// `None` means every copper layer.
    layer: Option<&'a str>,
    drill: Option<Outline>,
    clearance: f64,
    /// Whether that is a clearance of the pad's own, not of its net.
    is_own: bool,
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

    /// `shape` as a map, with the `draft` id when it is proposed copper, and
    /// with its own when it is a track or via of the board.
    pub(super) fn described(&self, board: &BoardGeometry, index: usize) -> Value {
        let mut value = described(json!({}), &board.shapes[index]);
        if let Some(id) = self.of(index) {
            value["draft"] = json!(id);
        } else if let Some(item) = board.copper_with(index) {
            value["id"] = json!(item.id);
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

/// A size that is given, or else the one of the net class.
pub(super) fn size(
    what: &str,
    given: Option<f64>,
    class: Option<f64>,
) -> Result<f64, GeometryError> {
    let value = given.or(class).ok_or_else(|| {
        GeometryError::Unknown(format!(
            "no {what} is given, and the net class of the project has none"
        ))
    })?;
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(GeometryError::BadLength(format!("{what} {value}")))
    }
}

/// A via has copper around its drill.
pub(super) fn has_ring(diameter: f64, drill: f64) -> Result<(), GeometryError> {
    if drill < diameter {
        return Ok(());
    }
    Err(GeometryError::BadLength(format!(
        "via drill {drill} is not smaller than its diameter {diameter}"
    )))
}

pub(super) fn place<'a>(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    net: &'a str,
    candidate: &'a Candidate,
) -> Result<(Placed<'a>, Vec<Measure>, Value), GeometryError> {
    board.known_net(net)?;
    let rule = rules.net_rule(Some(net));
    let sizes = |item: &Item| Sizes {
        custom: Custom::of(board, rules, item),
        broken: Vec::new(),
    };
    let (item, copper, drill, violations, described) = match candidate {
        Candidate::Via {
            at,
            diameter,
            drill,
        } => {
            let item = Item::via(net);
            let mut sizes = sizes(&item);
            let circle = |size: f64| Outline::Circle {
                center: *at,
                radius: size / 2.0,
            };
            let middle = circle(0.0);
            let what = ("via diameter", Quantity::ViaDiameter);
            let diameter = sizes.take(what, &middle, *diameter, rule.via_diameter)?;
            let what = ("via drill", Quantity::HoleSize);
            let drill = sizes.take(what, &middle, *drill, rule.via_drill)?;
            has_ring(diameter, drill)?;
            let copper = circle(diameter);
            for (names, what, value, minimum) in [
                (
                    ("via-diameter", "via-diameter-max"),
                    Quantity::ViaDiameter,
                    diameter,
                    rules.min_via_diameter,
                ),
                (
                    ("via-drill", "via-drill-max"),
                    Quantity::HoleSize,
                    drill,
                    rules.min_via_drill,
                ),
                (
                    ("annular-ring", "annular-ring-max"),
                    Quantity::AnnularWidth,
                    (diameter - drill) / 2.0,
                    rules.min_via_annular_width,
                ),
            ] {
                sizes.check(names, what, &copper, (value, minimum));
            }
            let described = json!({
                "kind": "via",
                "at": [round_mm(at.x), round_mm(at.y)],
                "diameter": diameter,
                "drill": drill
            });
            (
                item,
                vec![copper],
                Some(circle(drill)),
                sizes.broken,
                described,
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
            let what = Quantity::TrackWidth;
            let usual = sizes(&Item::track(net, layer, rule.track_width));
            let line = stadium(points[0], points[1], 0.0);
            let width = usual.take(("track width", what), &line, *width, rule.track_width)?;
            let item = Item::track(net, layer, Some(width));
            let mut sizes = sizes(&item);
            let pieces = points.windows(2);
            let pieces: Vec<Outline> = pieces
                .map(|pair| stadium(pair[0], pair[1], width))
                .collect();
            for piece in &pieces {
                let names = ("track-width", "track-width-max");
                sizes.check(names, what, piece, (width, rules.min_track_width));
            }
            let line: Vec<Value> = points
                .iter()
                .map(|point| json!([round_mm(point.x), round_mm(point.y)]))
                .collect();
            let described =
                json!({"kind": "track", "points": line, "layer": layer, "width": width});
            (item, pieces, None, sizes.broken, described)
        }
    };
    let placed = Placed {
        item,
        net: Some(net),
        part: None,
        copper,
        layer: item.layer,
        drill,
        clearance: rule.clearance,
        is_own: false,
        classes: rule.classes,
    };
    Ok((placed, violations, described))
}

impl<'a> Placed<'a> {
    /// A track of a size that is known to be legal.
    pub(super) fn track(
        net: &'a str,
        (points, layer, width): (&[Point], &'a str, f64),
        clearance: f64,
    ) -> Self {
        let pieces = points.windows(2);
        Self {
            item: Item::track(net, layer, Some(width)),
            net: Some(net),
            part: None,
            copper: pieces
                .map(|pair| stadium(pair[0], pair[1], width))
                .collect(),
            layer: Some(layer),
            drill: None,
            clearance,
            is_own: false,
            classes: Vec::new(),
        }
    }

    /// What is on the board already, such as a pad or a hole of a part. `None`
    /// for shapes no copper rule is about.
    pub(super) fn of_shape(shape: &'a Shape) -> Option<Self> {
        let copper = matches!(shape.clearance_class, ClearanceClass::Copper { .. });
        if !copper && shape.source != Source::Hole {
            return None;
        }
        let outline = shape.occupied.clone();
        Some(Self {
            item: Item::of(shape),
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
            is_own: shape.own_clearance_mm.is_some(),
            classes: Vec::new(),
        })
    }

    /// The gap that the rules want between this and a shape, wherever the two
    /// are, as if they were on the same layer. `None` when none is about them.
    pub(super) fn wanted(
        &self,
        board: &BoardGeometry,
        rules: &ClearanceRules,
        index: usize,
    ) -> Option<f64> {
        let layer = Some(board.shapes[index].layer.as_str());
        let layer = layer.filter(|layer| layer.ends_with(".Cu"));
        let layer = self.layer.map(|own| layer.unwrap_or(own));
        let there = Placed {
            item: Item { layer, ..self.item },
            part: None,
            layer,
            ..self.clone()
        };
        let mut measures = Vec::new();
        there.against(&Custom::of(board, rules, &there.item), index, &mut measures);
        let wanted = measures.iter().map(|measure| measure.required);
        wanted.reduce(f64::max)
    }

    /// The same thing of a part so far away from where it is.
    pub(super) fn shifted(&self, by: Point) -> Self {
        let shift = |outline: &Outline| {
            map_outline(outline, |point| Point::new(point.x + by.x, point.y + by.y))
        };
        Self {
            copper: self.copper.iter().map(shift).collect(),
            drill: self.drill.as_ref().map(shift),
            classes: Vec::new(),
            ..*self
        }
    }

    /// The same via somewhere else, without resolving its net again.
    pub(super) fn move_via(&mut self, to: Point) {
        for outline in self.copper.iter_mut().chain(&mut self.drill) {
            if let Outline::Circle { center, .. } = outline {
                *center = to;
            }
        }
    }

    /// A straight track of the same net, without resolving the net again.
    pub(super) fn straight(&self, layer: &'a str, (from, to): (Point, Point), width: f64) -> Self {
        Self {
            item: Item {
                layer: Some(layer),
                width: Some(width),
                ..self.item
            },
            copper: vec![stadium(from, to, width)],
            layer: Some(layer),
            drill: None,
            classes: Vec::new(),
            ..*self
        }
    }

    fn on_layer(&self, shape: &Shape) -> bool {
        self.layer
            .map_or(shape.layer.ends_with(".Cu"), |layer| layer == shape.layer)
    }

    /// Whether a rule area is about what this is.
    pub(super) fn forbidden_in(&self, area: &Shape) -> bool {
        let ClearanceClass::Keepout(forbids) = area.clearance_class else {
            return false;
        };
        match self.item.kind {
            ItemKind::Track => forbids.tracks,
            ItemKind::Via => forbids.vias,
            _ => self.part.is_some() && (forbids.pads || forbids.parts),
        }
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

    /// The gap that KiCad wants between this and other copper. A clearance of a
    /// pad's own holds instead of those of the nets, the larger one of two.
    pub(super) fn clearance_to(&self, shape: &Shape) -> f64 {
        match (self.is_own, shape.own_clearance_mm.is_some()) {
            (false, _) => shape.gap_to(self.clearance),
            (true, false) => self.clearance,
            (true, true) => self.clearance.max(shape.clearance_mm),
        }
    }

    /// The gap from some of its pieces to an object, where most is missing. A
    /// custom rule can ask for another gap at each piece.
    fn measure(
        &self,
        (rule, what): (&'static str, Quantity),
        pieces: &[Outline],
        (index, here): (usize, Option<&str>),
        (custom, usual): (&Custom, f64),
    ) -> Option<Measure> {
        let shape = &custom.board.shapes[index];
        let is_own = self.is_own || shape.own_clearance_mm.is_some();
        let has_own = what == Quantity::Clearance && is_own;
        let measures = pieces.iter().map(|piece| {
            let gap = filled_separation(piece, &shape.occupied);
            let asked = || custom.gap(what, piece, (shape, here));
            let asked = (!has_own).then(asked).flatten();
            Measure {
                rule,
                gap: gap.distance,
                required: asked.as_ref().map_or(usual, |asked| asked.mm),
                at: Some(gap.at),
                other: Some(index),
                custom: asked.map(|asked| asked.rule),
            }
        });
        measures.min_by(|left, right| left.margin().total_cmp(&right.margin()))
    }

    /// Every rule between this and one object. Pours of other nets forbid
    /// nothing: they are refilled around new copper.
    fn against(&self, custom: &Custom, index: usize, out: &mut Vec<Measure>) {
        let rules = custom.rules;
        let shape = &custom.board.shapes[index];
        if self.part.is_some() && shape.reference.as_deref() == self.part {
            return;
        }
        let same = self.same_net(shape);
        let drill = self.drill.as_slice();
        let hole = |usual| ("hole-clearance", Quantity::HoleClearance, usual);
        match shape.source {
            Source::Track | Source::Pad | Source::Via | Source::Graphic
                if matches!(shape.clearance_class, ClearanceClass::Copper { .. }) && !same =>
            {
                let on = (index, Some(shape.layer.as_str()));
                if self.on_layer(shape) {
                    let what = ("clearance", Quantity::Clearance);
                    let usual = (custom, self.clearance_to(shape));
                    out.extend(self.measure(what, &self.copper, on, usual));
                }
                // A hole without copper of its own is one of a part.
                let (rule, what, usual) = hole(if self.copper.is_empty() {
                    self.clearance
                } else {
                    rules.min_hole_clearance
                });
                out.extend(self.measure((rule, what), drill, on, (custom, usual)));
            }
            Source::Hole => {
                if !same {
                    let (rule, _, usual) = hole(shape.clearance_mm);
                    let what = (rule, beside_hole(shape));
                    let on = (index, self.layer);
                    out.extend(self.measure(what, &self.copper, on, (custom, usual)));
                }
                let what = ("hole-to-hole", Quantity::HoleToHole);
                let usual = (custom, rules.min_hole_to_hole);
                out.extend(self.measure(what, drill, (index, None), usual));
            }
            Source::Keepout => out.extend(self.kept_out(shape, index)),
            Source::Edge => out.extend(self.to_edge(custom, index)),
            _ => {}
        }
    }

    /// Whether it lies in a rule area that is about it. `other` is what the
    /// broken rule is shown at.
    fn kept_out(&self, area: &Shape, other: usize) -> Option<Measure> {
        if !self.forbidden_in(area) || !self.on_layer(area) {
            return None;
        }
        let mut gaps = self
            .body()
            .map(|piece| filled_separation(piece, &area.occupied));
        let inside = gaps.find(|gap| gap.distance <= SLACK)?;
        Some(Measure {
            rule: "keepout",
            gap: 0.0,
            required: 0.0,
            at: Some(inside.at),
            other: Some(other),
            custom: None,
        })
    }

    fn to_edge(&self, custom: &Custom, index: usize) -> Vec<Measure> {
        let shape = &custom.board.shapes[index];
        let measures = self.body().map(|piece| {
            let gap = if shape.inset {
                boundary_gap(piece, &shape.occupied)
            } else {
                filled_separation(piece, &shape.occupied)
            };
            let inside = !shape.inset || contains(&shape.occupied, middle(piece));
            let usual = match self.copper.is_empty() {
                true => 0.0,
                false => shape.clearance_mm,
            };
            let asked = custom.gap(Quantity::EdgeClearance, piece, (shape, None));
            Measure {
                rule: "board-edge",
                gap: if inside { gap.distance } else { 0.0 },
                required: asked.as_ref().map_or(usual, |asked| asked.mm),
                at: Some(gap.at),
                other: Some(index),
                custom: asked.map(|asked| asked.rule),
            }
        });
        measures.collect()
    }

    /// How much farther away this would have to be for a broken rule. What
    /// overlaps has to move out first, which a gap of 0 does not say.
    pub(super) fn missing(&self, board: &BoardGeometry, measure: &Measure) -> f64 {
        let other = measure.other.map(|index| &board.shapes[index]);
        let copper = self.copper.iter().filter(|_| {
            other.is_some_and(|other| other.source == Source::Hole || self.on_layer(other))
        });
        missing(measure, other, copper.chain(&self.drill))
    }

    /// The custom rule that forbids it, as a rule that is broken.
    fn ban(&self, custom: &Custom) -> Option<Measure> {
        let (rule, at) = custom.ban(self.body())?;
        Some(Measure {
            rule: "disallow",
            gap: 0.0,
            required: 0.0,
            at: Some(at),
            other: None,
            custom: Some(rule),
        })
    }

    /// Whether nothing `among` forbids the candidate. Stops at the first that does.
    pub(super) fn fits(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        reach: f64,
    ) -> bool {
        let custom = Custom::of(board, rules, &self.item);
        if self.ban(&custom).is_some() {
            return false;
        }
        let window = self.window();
        let mut out = Vec::new();
        among.iter().all(|&index| {
            if close(board, index, window, reach) {
                out.clear();
                self.against(&custom, index, &mut out);
                return !out.iter().any(Measure::broken);
            }
            true
        })
    }

    /// Where this is joined badly to copper of its own net: by a neck, or with
    /// a gap beside it that nobody can etch.
    pub(super) fn bad_joints(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        owners: Owners,
    ) -> Vec<Measure> {
        let mut found = self.necks(board, among, rules, owners);
        found.extend(self.slits(board, among, rules, owners));
        found
    }

    /// [`Self::fits`], and is joined well to copper of its net.
    pub(super) fn fits_well(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        reach: f64,
    ) -> bool {
        let bad = || self.bad_joints(board, among, rules, Owners::default());
        self.fits(board, among, rules, reach) && bad().is_empty()
    }

    /// Every rule between this and the objects `among`, broken or not, and a
    /// custom rule that forbids it.
    pub(super) fn measures(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        owners: Owners,
    ) -> Vec<Measure> {
        let custom = Custom::of(board, rules, &self.item);
        let mut out: Vec<Measure> = self.ban(&custom).into_iter().collect();
        for &index in among {
            if !owners.skips(index) {
                self.against(&custom, index, &mut out);
            }
        }
        out
    }

    /// Where the copper is joined to other copper of its net by less than the
    /// board or a custom rule allows. KiCad calls that the connection width.
    /// Two pieces of one track are not looked at, and neither are pours, which
    /// are filled later.
    pub(super) fn necks(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        owners: Owners,
    ) -> Vec<Measure> {
        if !rules.has_least_connection() || self.net.is_none() || self.part.is_some() {
            return Vec::new();
        }
        let custom = Custom::of(board, rules, &self.item);
        let own: Vec<usize> = among
            .iter()
            .copied()
            .filter(|&index| {
                let shape = &board.shapes[index];
                matches!(shape.source, Source::Track | Source::Via | Source::Pad)
                    && !owners.skips(index)
                    && self.same_net(shape)
                    && self.on_layer(shape)
            })
            .collect();
        let mut found = Vec::new();
        for piece in &self.copper {
            let window = outline_window(piece);
            for &index in own
                .iter()
                .filter(|&&index| close(board, index, window, SLACK))
            {
                let shape = &board.shapes[index];
                let on = (shape, Some(shape.layer.as_str()));
                let asked = custom.gap(Quantity::ConnectionWidth, piece, on);
                let least = asked.as_ref().map_or(rules.min_connection, |own| own.mm);
                let Some(neck) = contact(piece, &shape.occupied, least) else {
                    continue;
                };
                // More copper over an end of it makes the place wider.
                let beside = own.iter().filter(|&&other| other != index);
                let beside = beside.map(|&other| &board.shapes[other]);
                let beside = beside.filter(|other| other.layer == shape.layer);
                let beside = beside.map(|other| &other.occupied);
                let rest = self.copper.iter().filter(|own| !std::ptr::eq(*own, piece));
                let mut rest = beside.chain(rest);
                if !rest.any(|own| neck.ends.iter().any(|end| is_inside(own, *end))) {
                    found.push(Measure {
                        rule: "connection-width",
                        gap: neck.width,
                        required: least,
                        at: Some(neck.middle()),
                        other: Some(index),
                        custom: asked.map(|asked| asked.rule),
                    });
                }
            }
        }
        found
    }

    /// Gaps between this and copper of its own net that are too narrow to be
    /// etched. No rule of KiCad is about them. A gap that other copper of the
    /// net covers is none, and pours are filled later.
    pub(super) fn slits(
        &self,
        board: &BoardGeometry,
        among: &[usize],
        rules: &ClearanceRules,
        owners: Owners,
    ) -> Vec<Measure> {
        let least = least_gap(rules);
        let own = among.iter().copied().filter(|&index| {
            let shape = &board.shapes[index];
            !owners.skips(index) && self.same_net(shape) && self.on_layer(shape)
        });
        let own: Vec<usize> = own.collect();
        let mut found = Vec::new();
        for &index in &own {
            let shape = &board.shapes[index];
            let same_part = self.part.is_some() && shape.reference.as_deref() == self.part;
            let is_solid = matches!(
                shape.source,
                Source::Track | Source::Via | Source::Pad | Source::Graphic
            );
            if same_part || !is_solid {
                continue;
            }
            let covered = |at: Point| {
                let beside = own.iter().map(|&other| &board.shapes[other]);
                let beside = beside.filter(|other| other.layer == shape.layer);
                let mut copper = beside.map(|other| &other.occupied).chain(&self.copper);
                copper.any(|own| contains(own, at))
            };
            let pieces = self.copper.iter();
            let gaps = pieces.map(|piece| filled_separation(piece, &shape.occupied));
            let gaps = gaps.filter(|gap| gap.distance > SLACK && gap.distance + SLACK < least);
            let gaps = gaps.filter(|gap| !covered(gap.at));
            let narrowest = gaps.min_by(|one, other| one.distance.total_cmp(&other.distance));
            found.extend(narrowest.map(|gap| Measure {
                rule: "narrow-gap",
                gap: gap.distance,
                required: least,
                at: Some(gap.at),
                other: Some(index),
                custom: None,
            }));
        }
        found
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

/// The narrowest gap that the board can have between any two pieces of copper.
pub(super) fn least_gap(rules: &ClearanceRules) -> f64 {
    if rules.min_clearance > 0.0 {
        rules.min_clearance
    } else {
        LEAST_GAP
    }
}

/// How much farther apart `pieces` and the other object of a broken rule have to
/// be. `pieces` are those that can meet it.
pub(super) fn missing<'a>(
    measure: &Measure,
    other: Option<&Shape>,
    pieces: impl Iterator<Item = &'a Outline>,
) -> f64 {
    let short = measure.required - measure.gap;
    let Some(other) = other.filter(|other| other.source != Source::Edge) else {
        return short;
    };
    // What overlaps can have a gap of a little more than nothing.
    if measure.gap > SLACK {
        return short;
    }
    let depths = pieces.map(|piece| overlap_depth(piece, &other.occupied));
    short + depths.fold(0.0, f64::max)
}

/// Whether a point is in copper, not only at the rim of it.
fn is_inside(outline: &Outline, at: Point) -> bool {
    let dot = Outline::Circle {
        center: at,
        radius: 0.0,
    };
    contains(outline, at) && boundary_gap(&dot, outline).distance > SLACK
}

fn middle(outline: &Outline) -> Point {
    outline_window(outline).center()
}

/// What lies in a rule area of a part and may not, without the part itself:
/// whatever its own pads break there they break at every place.
pub(super) fn caught<'a>(
    board: &'a BoardGeometry,
    area: &'a Shape,
    among: &'a [usize],
) -> impl Iterator<Item = Measure> + 'a {
    let others = among.iter().filter_map(|&index| {
        let shape = &board.shapes[index];
        // The hole of a via or a pad with copper would be the same thing twice.
        let is_ring = shape.source == Source::Hole && shape.pad_form != Some(PadForm::NonPlated);
        let counts = shape.reference != area.reference && !is_ring;
        Some((index, Placed::of_shape(shape).filter(|_| counts)?))
    });
    others.filter_map(|(index, placed)| placed.kept_out(area, index))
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
            rules.custom_reach(),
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
    measures.extend(placed.necks(board, &among, rules, owners));
    let slits = placed.slits(board, &among, rules, owners);
    let violations = violations_json(board, measures, owners);
    let (connects, pours) = placed.touched(board, &among, owners);
    let mut answer = json!({
        "unit": "mm",
        "ok": violations.is_empty(),
        "candidate": sizes,
        "net": net,
        "netClasses": placed.classes,
        "clearanceMm": round_mm(placed.clearance),
        "violations": violations,
        "narrowGaps": violations_json(board, slits, owners),
        "connects": connects,
        "cutsPours": pours,
    });
    name_unread(&mut answer, rules, [placed.item]);
    Ok(answer)
}

/// One measured rule with the object it is about.
pub(super) fn measure_json(board: &BoardGeometry, measure: &Measure, owners: Owners) -> Value {
    let mut entry = measure
        .other
        .map_or_else(|| json!({}), |index| owners.described(board, index));
    entry["rule"] = json!(measure.rule);
    entry["gapMm"] = json!(round_mm(measure.gap));
    let required = if measure.is_most() {
        "atMostMm"
    } else {
        "requiredMm"
    };
    entry[required] = json!(round_mm(measure.required));
    if let Some(rule) = &measure.custom {
        entry["customRule"] = json!(rule.as_ref());
    }
    if let Some(at) = measure.at {
        entry["at"] = json!([round_mm(at.x), round_mm(at.y)]);
    }
    entry
}

/// The broken rules among `measures`, worst first.
pub(super) fn violations_json(
    board: &BoardGeometry,
    measures: Vec<Measure>,
    owners: Owners,
) -> Vec<Value> {
    violations_with(board, measures, owners, |_, _| {})
}

/// [`violations_json`] of `placed`, each with how much is missing.
pub(super) fn in_the_way(
    board: &BoardGeometry,
    placed: &Placed,
    measures: Vec<Measure>,
    owners: Owners,
) -> Vec<Value> {
    violations_with(board, measures, owners, |measure, entry| {
        entry["missingMm"] = json!(round_mm(placed.missing(board, measure)));
    })
}

/// [`violations_json`] with more to say about each.
pub(super) fn violations_with(
    board: &BoardGeometry,
    mut measures: Vec<Measure>,
    owners: Owners,
    more: impl Fn(&Measure, &mut Value),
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
        more(measure, &mut entry);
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
    use std::sync::Arc;

    use super::super::custom::tests::{least, with};
    use super::super::draft::Draft;
    use super::*;
    use pcbcraft_domain::geometry::{apply_clearance, rectangle, Forbids, NetClass, PadForm};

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
                Source::Courtyard => ClearanceClass::None,
                Source::Keepout => ClearanceClass::Keepout(Forbids {
                    tracks: true,
                    vias: true,
                    pads: true,
                    pours: true,
                    parts: true,
                }),
                _ => ClearanceClass::Copper {
                    net: net.map(Into::into),
                },
            },
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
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
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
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
    fn copper_that_only_just_meets_its_own_net_is_joined_too_narrowly() {
        let rules = ClearanceRules {
            min_connection: 0.15,
            ..rules()
        };
        let mut draft = Draft::new(Arc::new(board()), Arc::new(rules));
        // The side of the pad is at x = 5.5, that of the via at 5.495.
        let shallow = via(5.795, 5.0);
        let answer = draft.add("GND", &shallow, false).unwrap();
        assert_eq!(broken(&answer), ["connection-width"], "{answer}");
        let neck = &answer["violations"][0];
        assert_eq!(
            (&neck["gapMm"], &neck["requiredMm"]),
            (&json!(0.109087), &json!(0.15)),
            "{neck}"
        );
        draft.add("GND", &shallow, true).unwrap();
        assert_eq!(broken(&draft.summary(None).unwrap()), ["connection-width"]);
        // A track from one to the other makes up for it.
        let bridge = Candidate::Track {
            points: vec![Point::new(5.0, 5.0), Point::new(5.795, 5.0)],
            layer: "B.Cu".into(),
            width: None,
        };
        assert_eq!(draft.add("GND", &bridge, false).unwrap()["ok"], true);
        assert_eq!(draft.summary(None).unwrap()["ok"], true);
        // A board without the rule does not ask for it.
        let check = |rules: ClearanceRules| check_json(&board(), &rules, "GND", &shallow).unwrap();
        assert_eq!(check(super::tests::rules())["ok"], true);
        // A custom rule asks for more or for less than the board.
        let asks = |mm| least(Quantity::ConnectionWidth, mm, "A.NetName == 'GND'");
        let more = check(with(super::tests::rules(), vec![asks(0.2)]));
        assert_eq!(more["violations"][0]["customRule"], "connection_width 0.2");
        assert_eq!(more["violations"][0]["requiredMm"], 0.2);
        let mut less = with(super::tests::rules(), vec![asks(0.1)]);
        less.min_connection = 0.15;
        assert_eq!(check(less)["ok"], true);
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
    fn a_gap_to_the_own_net_that_nobody_can_etch_is_named_and_breaks_no_rule() {
        let (mut board, rules) = (board(), rules());
        let gaps = |board: &BoardGeometry, net: &str, x: f64| {
            let answer = check_json(board, &rules, net, &via(x, 5.0)).unwrap();
            let gaps = answer["narrowGaps"].as_array().unwrap().clone();
            let rules = broken(&answer);
            assert!(!rules.contains(&"narrow-gap"), "{answer}");
            gaps
        };
        // The pad of GND ends at 5.5, and the via is 0.6 wide.
        let found = gaps(&board, "GND", 5.85);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["gapMm"], 0.05);
        assert_eq!(found[0]["requiredMm"], 0.1);
        assert_eq!(found[0]["layers"], json!(["B.Cu"]));
        assert!(gaps(&board, "GND", 5.75).is_empty(), "it touches");
        assert!(gaps(&board, "GND", 5.95).is_empty(), "it is wide enough");
        assert!(gaps(&board, "VCC", 5.85).is_empty(), "that is a clearance");
        // A track over the gap closes it.
        let over = stadium(Point::new(5.0, 5.0), Point::new(5.85, 5.0), 0.3);
        board.push_shape(shape(Source::Track, "B.Cu", Some("GND"), over));
        assert!(gaps(&board, "GND", 5.85).is_empty());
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

    /// Whether a track of SIG fits at a distance from one pad or hole, by the
    /// same cases that KiCad's DRC was asked about.
    fn fits_beside(mut object: Shape, own: Option<f64>, gap: f64) -> bool {
        object.own_clearance_mm = own;
        let mut board = board();
        board.shapes.truncate(1);
        board.shapes.push(object);
        board.shapes.push(shape(
            Source::Pad,
            "F.Cu",
            Some("SIG"),
            rectangle(Point::new(-8.0, -8.0), 1.0, 1.0),
        ));
        apply_clearance(&mut board, &rules());
        let y = 0.5 + gap + 0.125;
        let track = Candidate::Track {
            points: vec![Point::new(-3.0, y), Point::new(3.0, y)],
            layer: "F.Cu".into(),
            width: None,
        };
        check_json(&board, &rules(), "SIG", &track).unwrap()["ok"] == true
    }

    #[test]
    fn a_clearance_of_the_pads_own_holds_instead_of_the_net_class() {
        let copper = rectangle(Point::new(0.0, 0.0), 1.0, 1.0);
        let pad = || shape(Source::Pad, "F.Cu", Some("GND"), copper.clone());
        for (own, gap, fits) in [
            (None, 0.205, true),
            (None, 0.195, false),
            (Some(0.5), 0.3, false),
            (Some(0.5), 0.505, true),
            (Some(0.16), 0.165, true),
            // The minimum of the board, 0.1, holds all the same.
            (Some(0.05), 0.09, false),
        ] {
            assert_eq!(fits_beside(pad(), own, gap), fits, "{own:?} {gap}");
        }
        // Between two of them the larger one counts.
        let placed = |own: f64| {
            let mut pad = pad();
            pad.own_clearance_mm = Some(own);
            pad.clearance_mm = own;
            pad
        };
        let (small, large) = (placed(0.16), placed(0.18));
        let gap = |one: &Shape, other: &Shape| Placed::of_shape(one).unwrap().clearance_to(other);
        assert_eq!(gap(&small, &large), 0.18);
        assert_eq!(gap(&large, &small), 0.18);
        let mut plain = pad();
        plain.clearance_mm = 0.2;
        assert_eq!(gap(&small, &plain), 0.16);
    }

    #[test]
    fn a_hole_can_ask_for_more_and_a_slot_is_an_edge() {
        let hole = |long: f64, form| {
            let outline = stadium(Point::new(-long, 0.0), Point::new(long, 0.0), 1.0);
            let mut hole = shape(Source::Hole, "drill", None, outline);
            hole.pad_form = Some(form);
            hole.width = Some(1.0);
            hole.drill_length_mm = Some(1.0 + 2.0 * long);
            hole
        };
        let bare = PadForm::NonPlated;
        for (object, own, gap, fits) in [
            (hole(0.0, bare), None, 0.3, true),
            (hole(0.0, bare), None, 0.2, false),
            (hole(0.0, bare), Some(0.5), 0.3, false),
            // Less than the minimum of the board changes nothing.
            (hole(0.0, bare), Some(0.16), 0.2, false),
            // A slot without plating is milled: 0.5 as for the board edge.
            (hole(0.5, bare), None, 0.3, false),
            (hole(0.5, bare), None, 0.52, true),
            (hole(0.5, PadForm::Through), None, 0.3, true),
        ] {
            let case = format!("{:?} {own:?} {gap}", object.drill_length_mm);
            assert_eq!(fits_beside(object, own, gap), fits, "{case}");
        }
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
