//! Board outlines in the coordinates of the `.kicad_pcb` file: millimetres, Y grows
//! downward on screen, as in pcbnew.

mod area;
pub mod arrange;
mod clearance;
mod contact;
mod corners;
mod custom;
mod draft;
mod edge_grid;
mod facts;
mod frame;
mod islands;
pub mod maze;
mod nanometre;
mod necks;
mod offset;
mod own_rules;
mod patches;
mod plate;
mod pour;
mod print;
mod raster;
mod rim;
pub use area::NamedArea;
pub use clearance::{apply_clearance, ClearanceRules, NetClass, NetPattern, NetRule};
pub use contact::{contact, crossings, is_joined, thickness, Contact};
pub use corners::{bend_degrees, cut_ways, track_paths, TrackAngle};
pub use custom::{
    is_drilled, millimetres, parse_condition, AreaAsk, Asked, AskedLengths, Bans, CustomRule,
    CustomRules, Demands, Expr, Item, ItemKind, Layers, Lengths, Limit, Listed, Nowhere, Places,
    Quantity, Side, Unread, Yard, FILLED_LENGTHS,
};
pub use draft::{footprint_motion, joined_copper, map_outline, opposite_layer, Change, Placement};
pub use edge_grid::EdgeGrid;
pub use facts::{BoardFacts, Dielectric, EmptyZone, USUAL_THICKNESS_MM};
pub use islands::{Cells, Each, Islands};
pub use nanometre::{is_below, whole_nm};
pub use necks::{distances, necks, Neck};
use offset::offset_path;
pub use offset::outline_area;
pub use own_rules::{Minimum, OwnRule, OwnRules};
pub use plate::{BarePlate, Edges};
pub use pour::{Forbids, IslandRule, PadLink, Pour, Relief};
pub use print::{is_print_layer, NewPrint, Print, PrintChange, Restyle, Text};
pub use raster::Grid;
pub use rim::{Piece, Rim, Spot};
mod routing;
mod separation;
mod snag;
mod strips;
mod unroute;
pub mod ways;
use separation::{curves, path_box};

pub use frame::{
    render_frame, square_around, FrameUnit, PixelFrame, RenderFrame, KICAD_FIT, KICAD_MIN_ZOOM,
    KICAD_WHOLE_BOARD_MARGIN,
};

pub use routing::{
    arc_sweep_degrees, arc_travel, corner_degrees, PadAt, PieceKind, Routed, TrackLayout,
    TrackPiece, ViaAt, JOIN_MM,
};
pub use separation::{
    boundary_gap, boundary_segments, closest_on_segment, filled_separation, overlap, overlap_depth,
    segment_distance, Separation,
};
pub use snag::Snag;
pub use strips::{smallest_rectangle, Strips};
pub use unroute::{Beside, CopperItem, Hold, Locks, Pick, Picked};

use thiserror::Error;

const EPS: f64 = 1e-9;

#[derive(Debug, Error, PartialEq)]
pub enum GeometryError {
    #[error("clearance rules are missing")]
    MissingRules,
    #[error("detailed precision must be a positive number of millimetres")]
    BadPrecision,
    #[error("window '{0}' is not XMIN-XMAXxYMIN-YMAX")]
    BadWindow(String),
    /// A footprint reference that is not on the board. `message` names the
    /// close references.
    #[error("{message}")]
    NoSymbol { reference: String, message: String },
    /// A layer or net filter that matches nothing on the board.
    #[error("{0}")]
    Unknown(String),
    #[error("length '{0}' is not a number of millimetres")]
    BadLength(String),
    #[error("outline: {0}")]
    BadOutline(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line { to: Point },
    Arc { to: Point, mid: Point },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathOutline {
    pub start: Point,
    pub segments: Vec<Curve>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    Path(PathOutline),
    Circle { center: Point, radius: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadForm {
    Smd,
    /// On one layer too, but nothing is soldered to it: a contact for a card, a
    /// plug, or a test pin. KiCad calls it an edge connector, and rules about
    /// SMD pads are not about it.
    Contact,
    Through,
    NonPlated,
}

impl PadForm {
    /// Without a hole, so on one layer.
    pub fn is_flat(self) -> bool {
        matches!(self, Self::Smd | Self::Contact)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Track,
    Pad,
    Via,
    Zone,
    Keepout,
    Courtyard,
    Hole,
    Edge,
    Graphic,
}

impl Source {
    pub const ALL: [Self; 9] = [
        Self::Track,
        Self::Pad,
        Self::Via,
        Self::Zone,
        Self::Keepout,
        Self::Courtyard,
        Self::Hole,
        Self::Edge,
        Self::Graphic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Pad => "pad",
            Self::Via => "via",
            Self::Zone => "zone",
            Self::Keepout => "keepout",
            Self::Courtyard => "courtyard",
            Self::Hole => "hole",
            Self::Edge => "edge",
            Self::Graphic => "graphic",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == text)
    }
}

/// Which KiCad rule grows the occupied area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClearanceClass {
    Copper {
        net: Option<String>,
    },
    Hole,
    /// Closed board outline. The clearance is an inset, not an outward halo.
    Edge,
    /// A rule area. It has no clearance around it.
    Keepout(Forbids),
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub source: Source,
    pub layer: String,
    pub reference: Option<String>,
    pub pad: Option<String>,
    /// Which of the pads with this reference and number it is, from 0. Several
    /// parts can have the same reference.
    pub pad_nth: u16,
    pub net: Option<String>,
    pub width: Option<f64>,
    pub blocks: bool,
    pub clearance_class: ClearanceClass,
    pub clearance_mm: f64,
    /// Solder-mask opening growth beyond the copper pad. Zero keeps the opening 1:1.
    pub mask_expansion_mm: f64,
    /// Longer axis of an oval drill. A round hole leaves this empty.
    pub drill_length_mm: Option<f64>,
    pub pad_form: Option<PadForm>,
    /// Height of the letters of a text, on any layer. Other drawings leave this
    /// empty.
    pub text_height_mm: Option<f64>,
    /// Of the copper of a pad: how pours of its net are tied to it.
    pub relief: Option<Relief>,
    /// Set on the pad or its footprint. It holds instead of the clearances of
    /// the nets, and `clearance_mm` has it already.
    pub own_clearance_mm: Option<f64>,
    /// Closed board outline: clearance is inset and blocks outside that inset.
    pub inset: bool,
    /// Filled by [`apply_clearance`] when `inset` is set.
    pub inward: bool,
    pub occupied: Outline,
    pub clearance: Outline,
}

impl Shape {
    /// Whether it is an area of copper that belongs to a net: a pour, or a shape
    /// that somebody drew on a copper layer and gave a net. KiCad counts both as
    /// connected. A pour is filled anew around other copper, a drawn shape stays.
    pub fn is_area_of_net(&self) -> bool {
        let is_copper = matches!(self.clearance_class, ClearanceClass::Copper { .. });
        is_copper && self.net.is_some() && matches!(self.source, Source::Zone | Source::Graphic)
    }

    /// The ends of a track, or of a line or an arc that somebody drew. An area
    /// has none, also when it looks like a wide line, such as an oblong cutout.
    pub fn line_ends(&self) -> Option<[Point; 2]> {
        let is_drawn = matches!(
            self.source,
            Source::Track | Source::Graphic | Source::Edge | Source::Courtyard
        );
        let (from, to, radius) = match &self.occupied {
            _ if !is_drawn => return None,
            Outline::Circle { center, radius } => (*center, *center, *radius),
            Outline::Path(path) => match stadium_axis(path) {
                Some(axis) => axis,
                None => arc_axis(path).map(|(from, _, to, radius)| (from, to, radius))?,
            },
        };
        let pen = self.width.unwrap_or_default().max(THINNEST_PEN_MM);
        (2.0 * radius <= pen + 1e-6).then_some([from, to])
    }

    /// The lines and arcs around the board or a cutout, when they are closed.
    pub fn edge_pieces(&self) -> Option<Vec<Piece>> {
        let is_closed = self.source == Source::Edge && self.line_ends().is_none();
        is_closed.then(|| Rim::of(&self.occupied).pieces().to_vec())
    }

    /// How far copper of another net keeps away that asks for `clearance`.
    pub fn gap_to(&self, clearance: f64) -> f64 {
        if self.own_clearance_mm.is_some() {
            self.clearance_mm
        } else {
            clearance.max(self.clearance_mm)
        }
    }

    /// The same object with other outlines. The outlines it has are not
    /// copied first; those of a pour are most of its size.
    pub fn with_outlines(&self, occupied: Outline, clearance: Outline) -> Self {
        Self {
            source: self.source,
            layer: self.layer.clone(),
            reference: self.reference.clone(),
            pad: self.pad.clone(),
            net: self.net.clone(),
            width: self.width,
            blocks: self.blocks,
            clearance_class: self.clearance_class.clone(),
            clearance_mm: self.clearance_mm,
            mask_expansion_mm: self.mask_expansion_mm,
            drill_length_mm: self.drill_length_mm,
            pad_form: self.pad_form,
            text_height_mm: self.text_height_mm,
            relief: self.relief,
            own_clearance_mm: self.own_clearance_mm,
            pad_nth: self.pad_nth,
            inset: self.inset,
            inward: self.inward,
            occupied,
            clearance,
        }
    }
}

/// One footprint placed on the board, as pcbnew's properties show it.
#[derive(Debug, Clone, PartialEq)]
pub struct FootprintName {
    pub reference: String,
    /// Library footprint, for example `Resistor_SMD:R_0402_1005Metric`.
    pub name: String,
    pub value: String,
    /// The footprint anchor in board millimetres.
    pub at: Point,
    /// Degrees counter-clockwise on screen, as pcbnew shows it.
    pub rotation: f64,
    /// Mounted on the back face.
    pub back: bool,
    pub locked: bool,
    /// What keeps KiCad's API from moving it.
    pub snags: Vec<Snag>,
}

impl FootprintName {
    /// A footprint known only by reference and library name, at the origin.
    pub fn named(reference: &str, name: &str) -> Self {
        Self {
            reference: reference.into(),
            name: name.into(),
            value: String::new(),
            at: Point::new(0.0, 0.0),
            rotation: 0.0,
            back: false,
            locked: false,
            snags: Vec::new(),
        }
    }

    pub fn placement(&self) -> Placement {
        Placement {
            at: self.at,
            rotation: self.rotation,
            back: self.back,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoardGeometry {
    pub copper_layers: Vec<String>,
    pub shapes: Vec<Shape>,
    pub outer_copper_mm: Option<f64>,
    pub inner_copper_mm: Option<f64>,
    pub footprints: Vec<FootprintName>,
    /// The tracks and vias of the file, by the ids it gives them.
    pub copper: Vec<CopperItem>,
    /// The copper zones of the file.
    pub pours: Vec<Pour>,
    /// The zones and rule areas with a name, those of parts too.
    pub areas: Vec<NamedArea>,
    /// The texts and lines beside the copper.
    pub prints: Vec<Print>,
    /// Filled on first use by [`BoardGeometry::shape_windows`]. Leave it at
    /// `Default::default()`; [`apply_clearance`] clears it.
    pub windows: WindowCache,
}

/// Boxes of one shape: around its occupied outline, and around occupied and
/// clearance together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeWindows {
    pub occupied: Window,
    pub outer: Window,
}

/// Lazily computed [`ShapeWindows`] per shape. It is derived data, so two
/// boards compare equal whether or not their caches are filled.
#[derive(Debug, Clone, Default)]
pub struct WindowCache(std::sync::OnceLock<Vec<ShapeWindows>>);

impl PartialEq for WindowCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl BoardGeometry {
    /// The error for a reference that is not on this board, with close ones.
    pub fn no_symbol(&self, reference: &str) -> GeometryError {
        let mut references: Vec<&str> = self
            .footprints
            .iter()
            .map(|footprint| footprint.reference.as_str())
            .collect();
        references.extend(
            self.shapes
                .iter()
                .filter_map(|shape| shape.reference.as_deref()),
        );
        GeometryError::NoSymbol {
            reference: reference.to_string(),
            message: crate::names::unknown("footprint", reference, &references),
        }
    }

    /// Boxes of `shapes[index]`. Computed once per board, so repeated window
    /// tests do not walk every outline again.
    pub fn shape_window(&self, index: usize) -> ShapeWindows {
        let cached = self
            .windows
            .0
            .get_or_init(|| self.shapes.iter().map(ShapeWindows::of).collect());
        match cached.get(index) {
            // Shapes edited after the cache filled are measured afresh.
            Some(windows) if cached.len() == self.shapes.len() => *windows,
            _ => ShapeWindows::of(&self.shapes[index]),
        }
    }

    /// Whether `shapes[index]` (occupied or clearance) reaches into `window`.
    pub fn shape_meets(&self, index: usize, window: Window) -> bool {
        windows_overlap(self.shape_window(index).outer, window)
    }
}

impl ShapeWindows {
    pub fn of(shape: &Shape) -> Self {
        let occupied = outline_bounds(&shape.occupied);
        let clearance = outline_bounds(&shape.clearance);
        Self {
            occupied: occupied.window(),
            outer: Bounds {
                min_x: occupied.min_x.min(clearance.min_x),
                min_y: occupied.min_y.min(clearance.min_y),
                max_x: occupied.max_x.max(clearance.max_x),
                max_y: occupied.max_y.max(clearance.max_y),
            }
            .window(),
        }
    }
}

fn windows_overlap(a: Window, b: Window) -> bool {
    a.x_max >= b.x_min - EPS
        && a.x_min <= b.x_max + EPS
        && a.y_max >= b.y_min - EPS
        && a.y_min <= b.y_max + EPS
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Window {
    pub fn square(x: f64, y: f64, side: f64) -> Self {
        let half = side / 2.0;
        Self {
            x_min: x - half,
            x_max: x + half,
            y_min: y - half,
            y_max: y + half,
        }
    }

    /// The smallest one that holds all points.
    pub fn around(points: impl Iterator<Item = Point>) -> Self {
        let nothing = Self {
            x_min: f64::INFINITY,
            x_max: f64::NEG_INFINITY,
            y_min: f64::INFINITY,
            y_max: f64::NEG_INFINITY,
        };
        points.fold(nothing, |window, at| Self {
            x_min: window.x_min.min(at.x),
            x_max: window.x_max.max(at.x),
            y_min: window.y_min.min(at.y),
            y_max: window.y_max.max(at.y),
        })
    }

    pub fn corners(&self) -> [Point; 4] {
        [
            Point::new(self.x_min, self.y_min),
            Point::new(self.x_max, self.y_min),
            Point::new(self.x_max, self.y_max),
            Point::new(self.x_min, self.y_max),
        ]
    }

    pub fn contains_x(&self, x: f64) -> bool {
        x >= self.x_min - EPS && x <= self.x_max + EPS
    }

    pub fn contains_y(&self, y: f64) -> bool {
        y >= self.y_min - EPS && y <= self.y_max + EPS
    }

    /// Middle of the window. Board files store no footprint origin, so this is
    /// what "centre of a symbol" means in a report.
    pub fn center(&self) -> Point {
        Point::new(
            (self.x_min + self.x_max) / 2.0,
            (self.y_min + self.y_max) / 2.0,
        )
    }

    pub fn width(&self) -> f64 {
        self.x_max - self.x_min
    }

    pub fn height(&self) -> f64 {
        self.y_max - self.y_min
    }

    /// The longer of the width and the height.
    pub fn longer_side(&self) -> f64 {
        (self.x_max - self.x_min).max(self.y_max - self.y_min)
    }

    /// The same window so far away from where it is.
    pub fn shifted(&self, by: Point) -> Self {
        Self {
            x_min: self.x_min + by.x,
            x_max: self.x_max + by.x,
            y_min: self.y_min + by.y,
            y_max: self.y_max + by.y,
        }
    }

    /// Grow the window by `margin` on every side.
    pub fn grown(&self, margin: f64) -> Self {
        Self {
            x_min: self.x_min - margin,
            x_max: self.x_max + margin,
            y_min: self.y_min - margin,
            y_max: self.y_max + margin,
        }
    }
}

/// Straight-line gap between two windows. Zero when they touch or overlap.
pub fn window_gap(a: Window, b: Window) -> f64 {
    let dx = (b.x_min - a.x_max).max(a.x_min - b.x_max).max(0.0);
    let dy = (b.y_min - a.y_max).max(a.y_min - b.y_max).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

pub fn parse_window(text: &str) -> Result<Window, GeometryError> {
    let Some((x_part, y_part)) = text.split_once(['x', 'X']) else {
        return Err(GeometryError::BadWindow(text.into()));
    };
    let (x0, x1) = parse_range(x_part).map_err(|_| GeometryError::BadWindow(text.into()))?;
    let (y0, y1) = parse_range(y_part).map_err(|_| GeometryError::BadWindow(text.into()))?;
    Ok(Window {
        x_min: x0.min(x1),
        x_max: x0.max(x1),
        y_min: y0.min(y1),
        y_max: y0.max(y1),
    })
}

pub fn outline_window(outline: &Outline) -> Window {
    let bounds = outline_bounds(outline);
    Window {
        x_min: bounds.min_x,
        x_max: bounds.max_x,
        y_min: bounds.min_y,
        y_max: bounds.max_y,
    }
}

pub fn shape_meets_window(shape: &Shape, window: Window) -> bool {
    bounds_meet(outline_bounds(&shape.occupied), window)
        || bounds_meet(outline_bounds(&shape.clearance), window)
}

/// Smallest window that contains every occupied and clearance outline.
pub fn union_window(shapes: &[&Shape]) -> Window {
    let mut bounds: Option<Bounds> = None;
    for shape in shapes {
        for outline in [&shape.occupied, &shape.clearance] {
            let next = outline_bounds(outline);
            bounds = Some(match bounds {
                Some(mut so_far) => {
                    so_far.include(Point::new(next.min_x, next.min_y));
                    so_far.include(Point::new(next.max_x, next.max_y));
                    so_far
                }
                None => next,
            });
        }
    }
    match bounds {
        Some(bounds) => Window {
            x_min: bounds.min_x,
            x_max: bounds.max_x,
            y_min: bounds.min_y,
            y_max: bounds.max_y,
        },
        None => Window {
            x_min: 0.0,
            x_max: 0.0,
            y_min: 0.0,
            y_max: 0.0,
        },
    }
}

/// Smallest window that contains every occupied outline. Clearance halos are ignored.
pub fn occupied_window(shapes: &[&Shape]) -> Option<Window> {
    let mut bounds: Option<Bounds> = None;
    for shape in shapes {
        let next = outline_bounds(&shape.occupied);
        bounds = Some(match bounds {
            Some(mut so_far) => {
                so_far.include(Point::new(next.min_x, next.min_y));
                so_far.include(Point::new(next.max_x, next.max_y));
                so_far
            }
            None => next,
        });
    }
    bounds.map(|bounds| Window {
        x_min: bounds.min_x,
        x_max: bounds.max_x,
        y_min: bounds.min_y,
        y_max: bounds.max_y,
    })
}

/// `2`, `2mm`, and `2 mm` are millimetres. Any other unit is rejected.
pub fn parse_millimetres(text: &str) -> Result<f64, GeometryError> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    let number = lower.strip_suffix("mm").unwrap_or(&lower);
    if number.is_empty() || number.chars().any(|c| c.is_ascii_alphabetic()) {
        return Err(GeometryError::BadLength(text.to_string()));
    }
    let value: f64 = number
        .parse()
        .map_err(|_| GeometryError::BadLength(text.to_string()))?;
    if value < 0.0 {
        return Err(GeometryError::BadLength(text.to_string()));
    }
    Ok(value)
}

/// Board outline when Edge.Cuts exists, otherwise every occupied shape.
pub fn board_window(board: &BoardGeometry) -> Window {
    let edges: Vec<&Shape> = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Edge)
        .collect();
    if let Some(window) = occupied_window(&edges) {
        return window;
    }
    occupied_window(&board.shapes.iter().collect::<Vec<_>>()).unwrap_or(Window {
        x_min: 0.0,
        x_max: 0.0,
        y_min: 0.0,
        y_max: 0.0,
    })
}

/// Which face of the board a render shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Front,
    Back,
}

impl Face {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "front" => Some(Self::Front),
            "back" => Some(Self::Back),
            _ => None,
        }
    }

    /// `kicad-cli pcb render --side` name for this face.
    pub fn render_side(self) -> &'static str {
        match self {
            Self::Front => "top",
            Self::Back => "bottom",
        }
    }
}

/// Face of one footprint. A back courtyard decides it. Otherwise every
/// `B.*` layer and no `F.*` layer means the back. Copper on both sides,
/// as on a through-hole pad, stays on the front unless the courtyard says so.
pub fn symbol_face(shapes: &[&Shape]) -> Face {
    // A rule area can be on the other face, or on both.
    let shapes: Vec<_> = shapes
        .iter()
        .filter(|shape| shape.source != Source::Keepout)
        .collect();
    let courtyard_back = shapes.iter().any(|shape| is_courtyard(&shape.layer, 'B'));
    let courtyard_front = shapes.iter().any(|shape| is_courtyard(&shape.layer, 'F'));
    if courtyard_back && !courtyard_front {
        return Face::Back;
    }
    if courtyard_front {
        return Face::Front;
    }
    let back = shapes.iter().any(|shape| shape.layer.starts_with('B'));
    let front = shapes.iter().any(|shape| shape.layer.starts_with('F'));
    if back && !front {
        Face::Back
    } else {
        Face::Front
    }
}

fn is_courtyard(layer: &str, face: char) -> bool {
    layer.starts_with(face) && layer.contains("CrtYd")
}

/// Face a layer name belongs to. `None` for inner copper, `drill`, and
/// `Edge.Cuts`, which sit on neither face.
pub fn layer_face(layer: &str) -> Option<Face> {
    if layer.starts_with("F.") {
        Some(Face::Front)
    } else if layer.starts_with("B.") {
        Some(Face::Back)
    } else {
        None
    }
}

pub fn point_blocked(shape: &Shape, point: Point) -> bool {
    if !shape.blocks {
        return false;
    }
    if shape.inward {
        !contains(&shape.clearance, point)
    } else {
        contains(&shape.clearance, point)
    }
}

/// Paths with more segments than this are cut down to the window.
const CLIP_ABOVE: usize = 32;

/// One side of a clip window: keeps a point, and cuts a segment where it crosses.
type Keep = fn(Point, Window) -> bool;
type Cut = fn(Point, Point, Window) -> Point;

/// Arcs in a clipped path are flattened to within this many millimetres.
const CLIP_FLATTEN_MM: f64 = 5e-4;

/// The part of `outline` that lies inside `window`, so the area inside the
/// window stays the same. Big polygons (zone fills and their clearance) are
/// cut with Sutherland-Hodgman. Their arcs become short lines, and the result
/// may gain edges along the window border. Circles and small paths are
/// returned as they are. `None` means no area is left.
pub fn clip_outline(outline: &Outline, window: Window) -> Option<Outline> {
    let path = match outline {
        Outline::Path(path) if path.segments.len() > CLIP_ABOVE => path,
        _ => return bounds_meet(outline_bounds(outline), window).then(|| outline.clone()),
    };
    // The exact box of a big outline is costly when it has many arcs, so the
    // rough one and the corners decide first.
    if window_gap(path_box(path), window) > EPS {
        return None;
    }
    let holds = |point: Point| window.contains_x(point.x) && window.contains_y(point.y);
    if curves(path).all(|(start, _)| holds(start)) {
        let bounds = outline_bounds(outline).window();
        if holds(Point::new(bounds.x_min, bounds.y_min))
            && holds(Point::new(bounds.x_max, bounds.y_max))
        {
            return Some(outline.clone());
        }
    }
    let mut points = sample_path(path, CLIP_FLATTEN_MM, Some(window));
    // Each side: is the point kept, and where does a segment cross that side.
    let sides: [(Keep, Cut); 4] = [
        (|p, w| p.x >= w.x_min, |a, b, w| cut_x(a, b, w.x_min)),
        (|p, w| p.x <= w.x_max, |a, b, w| cut_x(a, b, w.x_max)),
        (|p, w| p.y >= w.y_min, |a, b, w| cut_y(a, b, w.y_min)),
        (|p, w| p.y <= w.y_max, |a, b, w| cut_y(a, b, w.y_max)),
    ];
    for (keep, cut) in sides {
        let mut next = Vec::with_capacity(points.len());
        for index in 0..points.len() {
            let current = points[index];
            let previous = points[(index + points.len() - 1) % points.len()];
            match (keep(previous, window), keep(current, window)) {
                (true, true) => next.push(current),
                (true, false) => next.push(cut(previous, current, window)),
                (false, true) => {
                    next.push(cut(previous, current, window));
                    next.push(current);
                }
                (false, false) => {}
            }
        }
        points = next;
        if points.len() < 3 {
            return None;
        }
    }
    Some(polygon(&points))
}

fn cut_x(a: Point, b: Point, x: f64) -> Point {
    let t = (x - a.x) / (b.x - a.x);
    Point::new(x, a.y + (b.y - a.y) * t)
}

fn cut_y(a: Point, b: Point, y: f64) -> Point {
    let t = (y - a.y) / (b.y - a.y);
    Point::new(a.x + (b.x - a.x) * t, y)
}

pub fn sample_outline(outline: &Outline, tolerance: f64) -> Vec<Point> {
    match outline {
        Outline::Circle { center, radius } => sample_circle(*center, *radius, tolerance),
        Outline::Path(path) => sample_path(path, tolerance, None),
    }
}

pub fn format_points(points: &[Point], step: f64) -> Vec<String> {
    let mut out = Vec::new();
    for point in points {
        let text = format!(
            "{}x{}",
            format_coord(point.x, step),
            format_coord(point.y, step)
        );
        if out.last() != Some(&text) {
            out.push(text);
        }
    }
    out
}

pub fn offset_outline(outline: &Outline, distance: f64) -> Outline {
    if distance.abs() < EPS {
        return outline.clone();
    }
    match outline {
        Outline::Circle { center, radius } => Outline::Circle {
            center: *center,
            radius: (radius + distance).max(0.0),
        },
        Outline::Path(path) => Outline::Path(offset_path(path, distance)),
    }
}

pub fn contains(outline: &Outline, point: Point) -> bool {
    match outline {
        Outline::Circle { center, radius } => distance(point, *center) <= *radius + 1e-7,
        Outline::Path(path) => point_in_path(path, point),
    }
}

/// Positive distances where the ray `origin + t * direction` meets the outline.
pub fn ray_hits(outline: &Outline, origin: Point, direction: Point) -> Vec<f64> {
    match outline {
        Outline::Circle { center, radius } => ray_circle(origin, direction, *center, *radius),
        Outline::Path(path) => {
            let mut hits = Vec::new();
            let mut cursor = path.start;
            for curve in &path.segments {
                match curve {
                    Curve::Line { to } => {
                        if let Some(t) = ray_segment(origin, direction, cursor, *to) {
                            hits.push(t);
                        }
                        cursor = *to;
                    }
                    Curve::Arc { to, mid } => {
                        if let Some((center, radius)) = circle_through(cursor, *mid, *to) {
                            for t in ray_circle(origin, direction, center, radius) {
                                let at = add(origin, scale(direction, t));
                                if on_arc(cursor, *mid, *to, center, at) {
                                    hits.push(t);
                                }
                            }
                        }
                        cursor = *to;
                    }
                }
            }
            hits
        }
    }
}

/// What has no width, or less than this, is drawn with this one: an arc, and the
/// lines of an outline that is not closed.
pub const THINNEST_PEN_MM: f64 = 0.05;

/// The ends of the middle line of a straight track, or of anything else that
/// [`stadium`] made.
pub fn middle_line(outline: &Outline) -> Option<(Point, Point)> {
    match outline {
        Outline::Circle { center, .. } => Some((*center, *center)),
        Outline::Path(path) => stadium_axis(path).map(|(from, to, _)| (from, to)),
    }
}

/// The middle line of a track, straight or an arc, as points from end to end. An
/// arc stays within 0.01 mm of the lines between them.
pub fn centre_line(outline: &Outline) -> Option<Vec<Point>> {
    const FLAT_MM: f64 = 0.01;
    if let Some((from, to)) = middle_line(outline) {
        return Some(vec![from, to]);
    }
    let Outline::Path(path) = outline else {
        return None;
    };
    let (from, over, to, _) = arc_axis(path)?;
    let (center, radius) = circle_through(from, over, to)?;
    let sweep = signed_sweep(from, over, to, center);
    let step = 2.0 * (1.0 - FLAT_MM / radius.max(2.0 * FLAT_MM)).acos();
    let count = (sweep.abs() / step).ceil().clamp(2.0, 256.0) as usize;
    let start = angle_of(sub(from, center));
    let at = |index: usize| {
        let angle = start + sweep * index as f64 / count as f64;
        Point::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        )
    };
    Some((0..=count).map(at).collect())
}

/// The middle line of an arc with round ends, as its first point, one on the
/// way, and its last, and half its width.
pub fn arc_axis(path: &PathOutline) -> Option<(Point, Point, Point, f64)> {
    // One side, an end, the other side backwards, and the other end.
    let [Curve::Arc { to: a, mid: one }, Curve::Arc { to: b, mid: tip }, Curve::Arc { to: c, mid: other }, Curve::Arc { mid: tail, .. }] =
        path.segments[..]
    else {
        return None;
    };
    // From the middle of a round end, its corner and its tip are as far away and
    // at a right angle. The other corner does not help: in a bend that is tighter
    // than half the width it lies somewhere else.
    let radius = distance(a, tip) / std::f64::consts::SQRT_2;
    let inside = |side: Point, other: Point| add(side, scale(norm(sub(other, side)), radius));
    let (from, over, to) = (inside(path.start, c), inside(one, other), inside(a, b));
    let is_end = |middle: Point, tip: Point| (distance(middle, tip) - radius).abs() < 1e-6;
    (is_end(from, tail) && is_end(to, tip)).then_some((from, over, to, radius))
}

/// The middle line and the radius of an outline that [`stadium`] made.
pub fn stadium_axis(path: &PathOutline) -> Option<(Point, Point, f64)> {
    let [Curve::Line { to: a }, Curve::Arc { to: b, mid: tip }, Curve::Line { to: c }, Curve::Arc { to: d, mid: tail }] =
        path.segments[..]
    else {
        return None;
    };
    let middle = |a: Point, b: Point| scale(add(a, b), 0.5);
    let (from, to) = (middle(c, d), middle(a, b));
    let radius = distance(a, b) / 2.0;
    let along = norm(sub(to, from));
    let same = |one: Point, other: Point| distance(one, other) < 1e-6;
    (same(d, path.start)
        && same(tip, add(to, scale(along, radius)))
        && same(tail, sub(from, scale(along, radius)))
        && same(sub(a, b), sub(d, c)))
    .then_some((from, to, radius))
}

pub fn stadium(start: Point, end: Point, width: f64) -> Outline {
    let radius = width / 2.0;
    if distance(start, end) < EPS {
        return Outline::Circle {
            center: start,
            radius,
        };
    }
    let direction = norm(sub(end, start));
    let side = Point::new(direction.y, -direction.x);
    let left_start = add(start, scale(side, radius));
    let left_end = add(end, scale(side, radius));
    let right_end = add(end, scale(side, -radius));
    let right_start = add(start, scale(side, -radius));
    Outline::Path(PathOutline {
        start: left_start,
        segments: vec![
            Curve::Line { to: left_end },
            Curve::Arc {
                to: right_end,
                mid: add(end, scale(direction, radius)),
            },
            Curve::Line { to: right_start },
            Curve::Arc {
                to: left_start,
                mid: add(start, scale(direction, -radius)),
            },
        ],
    })
}

pub fn round_rect(
    center: Point,
    width: f64,
    height: f64,
    radius: f64,
    rotation_deg: f64,
) -> Outline {
    let radius = radius.clamp(0.0, width.min(height) / 2.0);
    let hx = width / 2.0;
    let hy = height / 2.0;
    let local = if radius < EPS {
        rectangle(Point::new(0.0, 0.0), width, height)
    } else {
        let arc = |cx: f64, cy: f64, a0: f64, a1: f64| -> Curve {
            let mid = a0 + (a1 - a0) / 2.0;
            Curve::Arc {
                to: Point::new(cx + radius * a1.cos(), cy + radius * a1.sin()),
                mid: Point::new(cx + radius * mid.cos(), cy + radius * mid.sin()),
            }
        };
        let start = Point::new(-hx + radius, -hy);
        Outline::Path(PathOutline {
            start,
            segments: vec![
                Curve::Line {
                    to: Point::new(hx - radius, -hy),
                },
                arc(hx - radius, -hy + radius, -std::f64::consts::FRAC_PI_2, 0.0),
                Curve::Line {
                    to: Point::new(hx, hy - radius),
                },
                arc(hx - radius, hy - radius, 0.0, std::f64::consts::FRAC_PI_2),
                Curve::Line {
                    to: Point::new(-hx + radius, hy),
                },
                arc(
                    -hx + radius,
                    hy - radius,
                    std::f64::consts::FRAC_PI_2,
                    std::f64::consts::PI,
                ),
                Curve::Line {
                    to: Point::new(-hx, -hy + radius),
                },
                arc(
                    -hx + radius,
                    -hy + radius,
                    std::f64::consts::PI,
                    std::f64::consts::PI + std::f64::consts::FRAC_PI_2,
                ),
            ],
        })
    };
    rotate_outline(local, center, rotation_deg)
}

pub fn rectangle(center: Point, width: f64, height: f64) -> Outline {
    let hx = width / 2.0;
    let hy = height / 2.0;
    let start = Point::new(center.x - hx, center.y - hy);
    Outline::Path(PathOutline {
        start,
        segments: vec![
            Curve::Line {
                to: Point::new(center.x + hx, center.y - hy),
            },
            Curve::Line {
                to: Point::new(center.x + hx, center.y + hy),
            },
            Curve::Line {
                to: Point::new(center.x - hx, center.y + hy),
            },
            Curve::Line { to: start },
        ],
    })
}

pub fn polygon(points: &[Point]) -> Outline {
    let mut unique = points.to_vec();
    if unique.len() >= 2 && distance(unique[0], *unique.last().unwrap()) < 1e-7 {
        unique.pop();
    }
    let start = unique.first().copied().unwrap_or(Point::new(0.0, 0.0));
    let mut segments: Vec<Curve> = unique
        .iter()
        .skip(1)
        .map(|point| Curve::Line { to: *point })
        .collect();
    if !unique.is_empty() {
        segments.push(Curve::Line { to: start });
    }
    Outline::Path(PathOutline { start, segments })
}

fn rotate_outline(outline: Outline, origin: Point, rotation_deg: f64) -> Outline {
    match outline {
        Outline::Circle { center, radius } => Outline::Circle {
            center: rotate_point(center, origin, rotation_deg),
            radius,
        },
        Outline::Path(path) => Outline::Path(PathOutline {
            start: rotate_point(path.start, origin, rotation_deg),
            segments: path
                .segments
                .into_iter()
                .map(|curve| match curve {
                    Curve::Line { to } => Curve::Line {
                        to: rotate_point(to, origin, rotation_deg),
                    },
                    Curve::Arc { to, mid } => Curve::Arc {
                        to: rotate_point(to, origin, rotation_deg),
                        mid: rotate_point(mid, origin, rotation_deg),
                    },
                })
                .collect(),
        }),
    }
}

pub fn rotate_point(point: Point, origin: Point, rotation_deg: f64) -> Point {
    if rotation_deg.abs() < EPS && origin.x.abs() < EPS && origin.y.abs() < EPS {
        return point;
    }
    let radians = rotation_deg.to_radians();
    let (sin, cos) = radians.sin_cos();
    Point::new(
        origin.x + point.x * cos - point.y * sin,
        origin.y + point.x * sin + point.y * cos,
    )
}

#[derive(Clone, Copy)]
struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

fn outline_bounds(outline: &Outline) -> Bounds {
    match outline {
        Outline::Circle { center, radius } => Bounds {
            min_x: center.x - radius,
            min_y: center.y - radius,
            max_x: center.x + radius,
            max_y: center.y + radius,
        },
        Outline::Path(path) => {
            let mut bounds = Bounds {
                min_x: path.start.x,
                min_y: path.start.y,
                max_x: path.start.x,
                max_y: path.start.y,
            };
            let mut cursor = path.start;
            for curve in &path.segments {
                match curve {
                    Curve::Line { to } => {
                        bounds.include(*to);
                        cursor = *to;
                    }
                    Curve::Arc { to, mid } => {
                        bounds.include(*mid);
                        bounds.include(*to);
                        if let Some((center, radius)) = circle_through(cursor, *mid, *to) {
                            for extreme in [
                                Point::new(center.x + radius, center.y),
                                Point::new(center.x - radius, center.y),
                                Point::new(center.x, center.y + radius),
                                Point::new(center.x, center.y - radius),
                            ] {
                                if on_arc(cursor, *mid, *to, center, extreme) {
                                    bounds.include(extreme);
                                }
                            }
                        }
                        cursor = *to;
                    }
                }
            }
            bounds
        }
    }
}

impl Bounds {
    fn window(self) -> Window {
        Window {
            x_min: self.min_x,
            x_max: self.max_x,
            y_min: self.min_y,
            y_max: self.max_y,
        }
    }

    fn include(&mut self, point: Point) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
    }
}

fn bounds_meet(bounds: Bounds, window: Window) -> bool {
    bounds.max_x >= window.x_min - EPS
        && bounds.min_x <= window.x_max + EPS
        && bounds.max_y >= window.y_min - EPS
        && bounds.min_y <= window.y_max + EPS
}

/// Corners of the path, and points along its arcs. An arc whose circle stays out
/// of `window` is only its chord: nothing between the two is inside the window.
fn sample_path(path: &PathOutline, tolerance: f64, window: Option<Window>) -> Vec<Point> {
    let seen = |start: Point, curve: &Curve| {
        window.is_none_or(|window| window_gap(curve_box(start, curve), window) <= tolerance)
    };
    let mut points = vec![path.start];
    let mut cursor = path.start;
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => points.push(*to),
            Curve::Arc { to, .. } if !seen(cursor, curve) => points.push(*to),
            Curve::Arc { to, mid } => {
                if let Some((center, radius)) = circle_through(cursor, *mid, *to) {
                    let sweep = signed_sweep(cursor, *mid, *to, center);
                    let step = chord_step(radius, tolerance);
                    let count = (sweep.abs() / step).ceil().max(1.0) as usize;
                    for index in 1..count {
                        let angle =
                            angle_of(sub(cursor, center)) + sweep * (index as f64 / count as f64);
                        points.push(add(
                            center,
                            Point::new(radius * angle.cos(), radius * angle.sin()),
                        ));
                    }
                }
                points.push(*to);
            }
        }
        cursor = match curve {
            Curve::Line { to } | Curve::Arc { to, .. } => *to,
        };
    }
    if points.len() >= 2 && distance(points[0], *points.last().unwrap()) < 1e-7 {
        points.pop();
    }
    points
}

fn sample_circle(center: Point, radius: f64, tolerance: f64) -> Vec<Point> {
    let step = chord_step(radius, tolerance);
    let count = ((std::f64::consts::TAU) / step).ceil().max(4.0) as usize;
    (0..count)
        .map(|index| {
            let angle = std::f64::consts::TAU * (index as f64 / count as f64);
            add(
                center,
                Point::new(radius * angle.cos(), radius * angle.sin()),
            )
        })
        .collect()
}

fn chord_step(radius: f64, tolerance: f64) -> f64 {
    if radius <= tolerance || tolerance <= 0.0 {
        return std::f64::consts::PI;
    }
    let ratio = (1.0 - tolerance / radius).clamp(-1.0, 1.0);
    2.0 * ratio.acos()
}

fn format_coord(value: f64, step: f64) -> String {
    let snapped = (value / step).round() * step;
    let decimals = (0..=8usize)
        .find(|decimals| {
            let scaled = step.abs() * 10f64.powi(*decimals as i32);
            (scaled - scaled.round()).abs() < 1e-6
        })
        .unwrap_or(8);
    let mut text = format!("{snapped:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        "0".into()
    } else {
        text
    }
}

fn parse_range(text: &str) -> Result<(f64, f64), ()> {
    let (start, rest) = take_number(text)?;
    let rest = rest.strip_prefix('-').ok_or(())?;
    let (end, rest) = take_number(rest)?;
    if rest.is_empty() {
        Ok((start, end))
    } else {
        Err(())
    }
}

fn take_number(text: &str) -> Result<(f64, &str), ()> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err(());
    }
    let mut end = 0;
    if bytes[0] == b'+' || bytes[0] == b'-' {
        end = 1;
    }
    let digits_at = end;
    while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
        end += 1;
    }
    if end == digits_at {
        return Err(());
    }
    let number: f64 = text[..end].parse().map_err(|_| ())?;
    Ok((number, &text[end..]))
}

fn point_in_path(path: &PathOutline, point: Point) -> bool {
    if on_path(path, point, 1e-6) {
        return true;
    }
    // The parity of the edges that a ray towards +X crosses. An arc is its
    // chord and the area between the two, which turns inside and outside
    // around. Both ask `is_left`, so rounding cannot count a corner twice.
    let mut inside = false;
    let mut start = path.start;
    // Rounding can leave a hair between the last point and the first.
    let closing = Curve::Line { to: path.start };
    for curve in path.segments.iter().chain([&closing]) {
        let (Curve::Line { to } | Curve::Arc { to, .. }) = *curve;
        let left = is_left(start, to, point);
        if (start.y > point.y) != (to.y > point.y) && left == (to.y > start.y) {
            inside = !inside;
        }
        if let Curve::Arc { mid, .. } = *curve {
            let bulges_left = cross(sub(mid, start), sub(to, start)) < 0.0;
            if left == bulges_left
                && circle_through(start, mid, to)
                    .is_some_and(|(center, radius)| distance(point, center) < radius)
            {
                inside = !inside;
            }
        }
        start = to;
    }
    inside
}

/// Whether `point` is to the left of the way from `start` to `end`. On the
/// line it counts as a hair above and beside it, as in [`point_in_path`],
/// where a corner at the height of the point is not above it.
fn is_left(start: Point, end: Point, point: Point) -> bool {
    let way = sub(end, start);
    let side = cross(way, sub(point, start));
    if side != 0.0 {
        side > 0.0
    } else if way.x != 0.0 {
        way.x > 0.0
    } else {
        way.y < 0.0
    }
}

/// A box that holds the edge from `start`. An arc counts with its whole circle,
/// which is cheap and never too small.
fn curve_box(start: Point, curve: &Curve) -> Window {
    let (to, mid) = match curve {
        Curve::Line { to } => (*to, None),
        Curve::Arc { to, mid } => (*to, Some(*mid)),
    };
    let mut bounds = Bounds {
        min_x: start.x,
        min_y: start.y,
        max_x: start.x,
        max_y: start.y,
    };
    bounds.include(to);
    // Three points on a line have no circle and are measured as one edge.
    if let Some((center, radius)) = mid.and_then(|mid| circle_through(start, mid, to)) {
        bounds.include(Point::new(center.x - radius, center.y - radius));
        bounds.include(Point::new(center.x + radius, center.y + radius));
    }
    bounds.window()
}

/// Distance from `point` to `window`; 0 inside.
fn point_window_gap(point: Point, window: Window) -> f64 {
    window_gap(Window::square(point.x, point.y, 0.0), window)
}

/// Whether `point` lies on the path, give or take `tolerance`.
fn on_path(path: &PathOutline, point: Point, tolerance: f64) -> bool {
    let mut cursor = path.start;
    path.segments.iter().any(|curve| {
        let start = cursor;
        cursor = match curve {
            Curve::Line { to } | Curve::Arc { to, .. } => *to,
        };
        // Most edges of a pour are nowhere near, and their box says so cheaply.
        point_window_gap(point, curve_box(start, curve)) <= 2.0 * tolerance
            && distance_to_curve(start, curve, point) <= tolerance
    })
}

fn distance_to_curve(start: Point, curve: &Curve, point: Point) -> f64 {
    match curve {
        Curve::Line { to } => distance_to_segment(point, start, *to),
        Curve::Arc { to, mid } => {
            let Some((center, radius)) = circle_through(start, *mid, *to) else {
                return f64::MAX;
            };
            let ends = distance(point, start).min(distance(point, *to));
            let toward = norm(sub(point, center));
            if on_arc(start, *mid, *to, center, add(center, scale(toward, radius))) {
                ends.min((distance(point, center) - radius).abs())
            } else {
                ends
            }
        }
    }
}

/// Distance from `point` to the nearest point of the segment `start`–`end`.
pub fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    let length_sq = distance(start, end).powi(2);
    if length_sq < EPS {
        return distance(point, start);
    }
    let t = ((point.x - start.x) * (end.x - start.x) + (point.y - start.y) * (end.y - start.y))
        / length_sq;
    let t = t.clamp(0.0, 1.0);
    distance(point, add(start, scale(sub(end, start), t)))
}

fn ray_segment(origin: Point, direction: Point, start: Point, end: Point) -> Option<f64> {
    let edge = sub(end, start);
    let den = cross(direction, edge);
    if den.abs() < 1e-12 {
        return None;
    }
    let delta = sub(start, origin);
    let t = cross(delta, edge) / den;
    let u = cross(delta, direction) / den;
    if t > 1e-8 && (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

fn ray_circle(origin: Point, direction: Point, center: Point, radius: f64) -> Vec<f64> {
    let offset = sub(origin, center);
    let a = dot(direction, direction);
    let b = 2.0 * dot(offset, direction);
    let c = dot(offset, offset) - radius * radius;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 || a.abs() < EPS {
        return Vec::new();
    }
    let root = disc.sqrt();
    let mut hits = Vec::new();
    for sign in [-1.0, 1.0] {
        let t = (-b + sign * root) / (2.0 * a);
        if t > 1e-8 {
            hits.push(t);
        }
    }
    hits.sort_by(f64::total_cmp);
    hits
}

fn on_arc(start: Point, mid: Point, end: Point, center: Point, point: Point) -> bool {
    let sweep = signed_sweep(start, mid, end, center);
    let at = signed_delta(
        angle_of(sub(point, center)) - angle_of(sub(start, center)),
        sweep,
    );
    (at.abs() <= sweep.abs() + 1e-4) && at.signum() == sweep.signum() || at.abs() < 1e-4
}

fn signed_sweep(start: Point, mid: Point, end: Point, center: Point) -> f64 {
    let a0 = angle_of(sub(start, center));
    let am = angle_of(sub(mid, center));
    let a1 = angle_of(sub(end, center));
    let mut to_mid = am - a0;
    let mut to_end = a1 - a0;
    if to_mid > std::f64::consts::PI {
        to_mid -= std::f64::consts::TAU;
    }
    if to_mid < -std::f64::consts::PI {
        to_mid += std::f64::consts::TAU;
    }
    if to_end > std::f64::consts::PI {
        to_end -= std::f64::consts::TAU;
    }
    if to_end < -std::f64::consts::PI {
        to_end += std::f64::consts::TAU;
    }
    if to_mid.signum() == to_end.signum() && to_end.abs() + 1e-6 >= to_mid.abs() {
        to_end
    } else if to_mid > 0.0 {
        if to_end > 0.0 {
            to_end
        } else {
            to_end + std::f64::consts::TAU
        }
    } else if to_end < 0.0 {
        to_end
    } else {
        to_end - std::f64::consts::TAU
    }
}

fn signed_delta(mut delta: f64, sweep: f64) -> f64 {
    if sweep >= 0.0 {
        while delta < -1e-6 {
            delta += std::f64::consts::TAU;
        }
        while delta > std::f64::consts::TAU {
            delta -= std::f64::consts::TAU;
        }
    } else {
        while delta > 1e-6 {
            delta -= std::f64::consts::TAU;
        }
        while delta < -std::f64::consts::TAU {
            delta += std::f64::consts::TAU;
        }
    }
    delta
}

fn circle_through(a: Point, b: Point, c: Point) -> Option<(Point, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.x * a.x + a.y * a.y;
    let b2 = b.x * b.x + b.y * b.y;
    let c2 = c.x * c.x + c.y * c.y;
    let center = Point::new(
        (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
        (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d,
    );
    Some((center, distance(center, a)))
}

fn line_circle(a: Point, b: Point, center: Point, radius: f64) -> Vec<Point> {
    let direction = norm(sub(b, a));
    let offset = sub(a, center);
    let half = dot(offset, direction);
    let disc = half * half - (dot(offset, offset) - radius * radius);
    if disc < 0.0 {
        return Vec::new();
    }
    let root = disc.sqrt();
    vec![
        add(a, scale(direction, -half - root)),
        add(a, scale(direction, -half + root)),
    ]
}

fn circle_circle(one: (Point, f64), two: (Point, f64)) -> Vec<Point> {
    let (c0, r0) = one;
    let (c1, r1) = two;
    let d = distance(c0, c1);
    if d < EPS || d > r0 + r1 || d < (r0 - r1).abs() {
        return Vec::new();
    }
    let along = (r0 * r0 - r1 * r1 + d * d) / (2.0 * d);
    let height = (r0 * r0 - along * along).max(0.0).sqrt();
    let axis = scale(sub(c1, c0), 1.0 / d);
    let base = add(c0, scale(axis, along));
    let side = Point::new(-axis.y, axis.x);
    vec![
        add(base, scale(side, height)),
        add(base, scale(side, -height)),
    ]
}

fn signed_area(points: &[Point]) -> f64 {
    let mut area = 0.0;
    for index in 0..points.len() {
        let next = points[(index + 1) % points.len()];
        area += points[index].x * next.y - next.x * points[index].y;
    }
    area / 2.0
}

fn line_intersect(
    origin: Point,
    direction: Point,
    other: Point,
    other_dir: Point,
) -> Option<Point> {
    let den = cross(direction, other_dir);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = cross(sub(other, origin), other_dir) / den;
    Some(add(origin, scale(direction, t)))
}

fn right_normal(direction: Point) -> Point {
    Point::new(direction.y, -direction.x)
}

fn angle_of(point: Point) -> f64 {
    point.y.atan2(point.x)
}

pub fn distance(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    (d.x * d.x + d.y * d.y).sqrt()
}

fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y)
}

fn scale(point: Point, factor: f64) -> Point {
    Point::new(point.x * factor, point.y * factor)
}

fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

fn cross(a: Point, b: Point) -> f64 {
    a.x * b.y - a.y * b.x
}

fn norm(point: Point) -> Point {
    let length = (point.x * point.x + point.y * point.y).sqrt();
    if length < EPS {
        Point::new(0.0, 0.0)
    } else {
        scale(point, 1.0 / length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> ClearanceRules {
        ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            classes: vec![
                NetClass {
                    name: "Default".into(),
                    clearance: Some(0.2),
                    priority: 100,
                    ..Default::default()
                },
                NetClass {
                    name: "Power".into(),
                    clearance: Some(0.3),
                    priority: 2,
                    ..Default::default()
                },
            ],
            patterns: vec![NetPattern::new("Power", "/VB*")],
            ..Default::default()
        }
    }

    #[test]
    fn window_parses_a_negative_span() {
        let window = parse_window("-10--5x0-40").unwrap();
        assert_eq!(window.x_min, -10.0);
        assert_eq!(window.x_max, -5.0);
        assert_eq!(window.y_max, 40.0);
    }

    /// KiCad matches `netclass_patterns` with wildcards, and `?` is one of them.
    #[test]
    fn a_netclass_pattern_matches_one_character_with_a_question_mark() {
        let one_digit = ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            classes: vec![
                NetClass {
                    name: "Default".into(),
                    clearance: Some(0.2),
                    priority: 100,
                    ..Default::default()
                },
                NetClass {
                    name: "Fast".into(),
                    clearance: Some(0.4),
                    priority: 1,
                    ..Default::default()
                },
            ],
            patterns: vec![NetPattern::new("Fast", "/D?")],
            ..Default::default()
        };
        assert!((one_digit.for_net(Some("/D0")) - 0.4).abs() < 1e-9);
        assert!((one_digit.for_net(Some("/D7")) - 0.4).abs() < 1e-9);
        // As a wildcard, `?` is exactly one character, so not two.
        // KiCad 10 also reads the pattern as a regular expression, so `/D?`
        // takes `/D` as well.
        assert!((one_digit.for_net(Some("/D")) - 0.4).abs() < 1e-9);
        assert!((one_digit.for_net(Some("/D12")) - 0.2).abs() < 1e-9);
        // A star still spans a run: `rules()` carries the pattern `/VB*`.
        assert!((rules().for_net(Some("/VBUS")) - 0.3).abs() < 1e-9);
        assert!((rules().for_net(Some("/VB")) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn a_margin_makes_a_square_around_the_same_centre() {
        let bounds = Window {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 4.0,
        };
        let square = square_around(bounds, 2.0);
        assert!((square.x_max - square.x_min - 14.0).abs() < 1e-9);
        assert!((square.y_max - square.y_min - 14.0).abs() < 1e-9);
        assert!(((square.x_min + square.x_max) / 2.0 - 5.0).abs() < 1e-9);
        assert!(((square.y_min + square.y_max) / 2.0 - 2.0).abs() < 1e-9);
    }

    #[test]
    fn render_frame_points_the_camera_at_the_square() {
        let board = Window {
            x_min: 0.0,
            x_max: 100.0,
            y_min: 0.0,
            y_max: 50.0,
        };
        let square = Window {
            x_min: 40.0,
            x_max: 54.0,
            y_min: 18.0,
            y_max: 32.0,
        };
        let frame = render_frame(board, square);
        assert!((frame.pivot_x_cm - -0.3).abs() < 1e-9);
        assert!((frame.pivot_y_cm - -0.0).abs() < 1e-9);
        assert!((frame.zoom - 100.0 / (KICAD_FIT * 14.0)).abs() < 1e-9);

        let lower = Window {
            y_min: 30.0,
            y_max: 44.0,
            ..square
        };
        let frame = render_frame(board, lower);
        assert!((frame.pivot_y_cm - -1.2).abs() < 1e-9, "3D Y points up");

        let pixels = frame.pixels(board, 1000, 984, 984, false);
        let (x, y) = pixels.to_px(Point::new(47.0, 37.0));
        assert!((x - 492.0).abs() < 1e-6 && (y - 492.0).abs() < 1e-6);
        let (left, _) = pixels.to_px(Point::new(40.0, 37.0));
        assert!(
            (left - (492.0 - 500.0)).abs() < 1e-6,
            "the square is as wide as requested"
        );
    }

    #[test]
    fn a_square_larger_than_the_board_stops_at_the_linear_zoom() {
        let board = Window {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        let square = square_around(board, 50.0);
        assert_eq!(render_frame(board, square).zoom, KICAD_MIN_ZOOM);
    }

    #[test]
    fn millimetres_accept_a_bare_number_and_mm() {
        assert!((parse_millimetres("2mm").unwrap() - 2.0).abs() < 1e-9);
        assert!((parse_millimetres("2 mm").unwrap() - 2.0).abs() < 1e-9);
        assert!((parse_millimetres("2").unwrap() - 2.0).abs() < 1e-9);
        assert!(parse_millimetres("2cm").is_err());
    }

    #[test]
    fn a_back_courtyard_selects_the_back_even_when_pads_are_on_both_sides() {
        let shapes = [
            face_shape("F.Cu"),
            face_shape("B.Cu"),
            face_shape("B.CrtYd"),
        ];
        let borrowed: Vec<&Shape> = shapes.iter().collect();
        assert_eq!(symbol_face(&borrowed), Face::Back);
        assert_eq!(symbol_face(&[&shapes[0], &shapes[1]]), Face::Front);
        let back_pad = face_shape("B.Cu");
        let front_yard = face_shape("F.CrtYd");
        assert_eq!(symbol_face(&[&back_pad]), Face::Back);
        assert_eq!(symbol_face(&[&front_yard]), Face::Front);
    }

    fn face_shape(layer: &str) -> Shape {
        Shape {
            source: Source::Pad,
            layer: layer.into(),
            reference: Some("J1".into()),
            pad: None,
            net: None,
            width: None,
            blocks: true,
            clearance_class: ClearanceClass::None,
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
            inset: false,
            inward: false,
            occupied: Outline::Circle {
                center: Point::new(0.0, 0.0),
                radius: 1.0,
            },
            clearance: Outline::Circle {
                center: Point::new(0.0, 0.0),
                radius: 1.0,
            },
        }
    }

    #[test]
    fn net_class_pattern_beats_the_default() {
        let rules = rules();
        assert!((rules.for_net(Some("/VBUS")) - 0.3).abs() < 1e-9);
        assert!((rules.for_net(Some("GND")) - 0.2).abs() < 1e-9);
        assert!((rules.for_net(None) - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_square_grows_by_the_clearance_including_the_corner_arc() {
        let outline = polygon(&[
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 1.0),
            Point::new(0.0, 1.0),
        ]);
        let grown = offset_outline(&outline, 0.5);
        assert!(contains(&grown, Point::new(-0.4, 0.5)));
        assert!(!contains(&grown, Point::new(-0.6, 0.5)));
        assert!(contains(&grown, Point::new(-0.2, -0.2)));
        assert!(contains(&outline, Point::new(1.0, 0.5)));
    }

    #[test]
    fn track_clearance_is_the_stadium_plus_the_gap() {
        let mut board = BoardGeometry {
            copper_layers: vec!["F.Cu".into()],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes: vec![Shape {
                source: Source::Track,
                layer: "F.Cu".into(),
                reference: None,
                pad: None,
                net: Some("GND".into()),
                width: Some(0.25),
                blocks: true,
                clearance_class: ClearanceClass::Copper {
                    net: Some("GND".into()),
                },
                clearance_mm: 0.0,
                mask_expansion_mm: 0.0,
                drill_length_mm: None,
                pad_form: None,
                text_height_mm: None,
                relief: None,
                own_clearance_mm: None,
                pad_nth: 0,
                inset: false,
                inward: false,
                occupied: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
                clearance: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
            }],
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
        };
        apply_clearance(&mut board, &rules());
        let shape = &board.shapes[0];
        assert!((shape.clearance_mm - 0.2).abs() < 1e-9);
        let beside = Point::new(5.0, 0.2);
        assert!(!contains(&shape.occupied, beside));
        assert!(contains(&shape.clearance, beside));
        assert!(!contains(&shape.clearance, Point::new(5.0, 0.4)));
    }

    #[test]
    fn cached_shape_windows_match_the_outlines_and_reset_with_new_clearance() {
        let mut board = BoardGeometry {
            copper_layers: vec!["F.Cu".into()],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes: vec![Shape {
                source: Source::Track,
                layer: "F.Cu".into(),
                reference: None,
                pad: None,
                net: Some("GND".into()),
                width: Some(0.25),
                blocks: true,
                clearance_class: ClearanceClass::Copper {
                    net: Some("GND".into()),
                },
                clearance_mm: 0.0,
                mask_expansion_mm: 0.0,
                drill_length_mm: None,
                pad_form: None,
                text_height_mm: None,
                relief: None,
                own_clearance_mm: None,
                pad_nth: 0,
                inset: false,
                inward: false,
                occupied: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
                clearance: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
            }],
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
        };
        let unfilled = board.clone();
        let before = board.shape_window(0);
        assert_eq!(before.occupied, outline_window(&board.shapes[0].occupied));
        assert_eq!(board, unfilled, "the cache does not take part in equality");
        let beside = Window {
            x_min: 4.0,
            x_max: 6.0,
            y_min: 0.2,
            y_max: 0.3,
        };
        assert!(!board.shape_meets(0, beside));

        apply_clearance(&mut board, &rules());
        let after = board.shape_window(0);
        assert_eq!(after.occupied, before.occupied);
        assert!(after.outer.y_max > before.outer.y_max + 0.15);
        assert!(board.shape_meets(0, beside));
        assert_eq!(
            board.shape_meets(0, beside),
            shape_meets_window(&board.shapes[0], beside)
        );
    }

    #[test]
    fn clearance_bounds_pull_a_shape_into_the_window() {
        let mut board = BoardGeometry {
            copper_layers: vec!["F.Cu".into()],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes: vec![Shape {
                source: Source::Zone,
                layer: "F.Cu".into(),
                reference: None,
                pad: None,
                net: Some("GND".into()),
                width: None,
                blocks: true,
                clearance_class: ClearanceClass::Copper {
                    net: Some("GND".into()),
                },
                clearance_mm: 0.0,
                mask_expansion_mm: 0.0,
                drill_length_mm: None,
                pad_form: None,
                text_height_mm: None,
                relief: None,
                own_clearance_mm: None,
                pad_nth: 0,
                inset: false,
                inward: false,
                occupied: polygon(&[
                    Point::new(0.0, 0.0),
                    Point::new(4.0, 0.0),
                    Point::new(4.0, 2.0),
                    Point::new(0.0, 2.0),
                ]),
                clearance: polygon(&[
                    Point::new(0.0, 0.0),
                    Point::new(4.0, 0.0),
                    Point::new(4.0, 2.0),
                    Point::new(0.0, 2.0),
                ]),
            }],
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
        };
        apply_clearance(&mut board, &rules());
        let window = parse_window("1-2x2.05-3").unwrap();
        assert!(shape_meets_window(&board.shapes[0], window));
        let missed = parse_window("1-2x3-4").unwrap();
        assert!(!shape_meets_window(&board.shapes[0], missed));
    }

    #[test]
    fn detailed_points_round_and_an_arc_stays_within_the_step() {
        let center = Point::new(0.0, 0.0);
        let outline = Outline::Circle {
            center,
            radius: 1.0,
        };
        let points = sample_outline(&outline, 0.01);
        let formatted = format_points(&points, 0.01);
        assert!(formatted.iter().all(|text| text.contains('x')));
        for point in &points {
            let error = (distance(*point, center) - 1.0).abs();
            assert!(error < 1e-6);
        }
        assert!(points.len() > 8);
        let snapped = format_points(&[Point::new(0.1, 5.5), Point::new(0.104, 5.5)], 0.01);
        assert_eq!(snapped, vec!["0.1x5.5".to_string()]);
    }

    #[test]
    fn clipping_a_big_concave_polygon_keeps_the_area_inside_the_window() {
        // A 96-point star, so the polygon is concave and above the clip threshold.
        let points: Vec<Point> = (0..96)
            .map(|index| {
                let angle = std::f64::consts::TAU * index as f64 / 96.0;
                let radius = if index % 2 == 0 { 50.0 } else { 30.0 };
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        let star = polygon(&points);
        let window = Window {
            x_min: 10.0,
            x_max: 40.0,
            y_min: -8.0,
            y_max: 14.0,
        };
        let clipped = clip_outline(&star, window).unwrap();
        let Outline::Path(path) = &clipped else {
            panic!("path");
        };
        assert!(path.segments.len() < 40, "{}", path.segments.len());
        let mut checked = 0;
        for xi in 0..=60 {
            for yi in 0..=44 {
                let point = Point::new(10.0 + xi as f64 * 0.5, -8.0 + yi as f64 * 0.5);
                // Points on the window border can sit on a bridging edge.
                if xi == 0 || xi == 60 || yi == 0 || yi == 44 {
                    continue;
                }
                assert_eq!(
                    contains(&star, point),
                    contains(&clipped, point),
                    "{point:?}"
                );
                checked += 1;
            }
        }
        assert!(checked > 2000);
        let far = Window {
            x_min: 200.0,
            x_max: 210.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        assert!(clip_outline(&star, far).is_none());
    }

    #[test]
    fn a_cut_that_skips_arcs_outside_the_window_keeps_the_area_inside_it() {
        // A gear of 200 teeth, grown so every corner is an arc.
        let teeth: Vec<Point> = (0..400)
            .map(|index| {
                let angle = std::f64::consts::TAU * f64::from(index) / 400.0;
                let radius = if index % 2 == 0 { 40.0 } else { 40.5 };
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        let whole = offset_outline(&polygon(&teeth), 0.1);
        let Outline::Path(path) = &whole else {
            panic!("a path");
        };
        let flat = polygon(&sample_path(path, CLIP_FLATTEN_MM, None));
        let (mut inside, mut outside) = (0, 0);
        for turn in 0..12 {
            let angle = f64::from(turn) * 0.55;
            let window = Window::square(40.0 * angle.cos(), 40.0 * angle.sin(), 3.0);
            let cut = clip_outline(&whole, window).expect("the border runs through");
            for row in 1..20 {
                for column in 1..20 {
                    let point = Point::new(
                        window.x_min + f64::from(column) * 0.15,
                        window.y_min + f64::from(row) * 0.15,
                    );
                    let expected = contains(&flat, point);
                    assert_eq!(contains(&cut, point), expected, "{point:?}");
                    *(if expected { &mut inside } else { &mut outside }) += 1;
                }
            }
        }
        assert!(inside > 500 && outside > 500, "{inside} {outside}");
    }

    /// The file rounds the numbers of a pad, so a corner, where an edge meets
    /// an arc, is a hair above or below the round number that a track has. A
    /// point there is on the same side as its neighbours.
    #[test]
    fn a_point_at_the_height_of_a_corner_is_on_the_side_of_its_neighbours() {
        let mut checked = 0;
        for turn in 0..48 {
            let turn = f64::from(turn) * 7.5;
            let middle = Point::new(101.125, 103.55);
            let pad = round_rect(middle, 1.15, 1.8, 0.25, turn);
            let Outline::Path(path) = &pad else {
                panic!("a path");
            };
            let flat = polygon(&sample_path(path, 1e-4, None));
            let Outline::Path(flat) = &flat else {
                panic!("a path");
            };
            let hairs = [0.0, 1e-12, -1e-12, 3.5e-7, -3.5e-7];
            for (step, (corner, _)) in (-80..=80)
                .flat_map(|step| separation::curves(path).map(move |corner| (step, corner)))
            {
                for hair in hairs {
                    let point = Point::new(middle.x + f64::from(step) * 0.025, corner.y + hair);
                    if on_path(path, point, 1e-3) {
                        continue;
                    }
                    let near = [-1e-5, 1e-5].map(|off| Point::new(point.x, point.y + off));
                    let expected = near.map(|near| winds_around(flat, near));
                    assert_eq!(expected[0], expected[1], "{turn} {point:?}");
                    assert_eq!(contains(&pad, point), expected[0], "{turn} {point:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 50_000, "{checked}");
    }

    /// The same question answered in another way: how often the corners go
    /// around the point.
    fn winds_around(path: &PathOutline, point: Point) -> bool {
        let turned = separation::curves(path).map(|(start, curve)| {
            let (Curve::Line { to } | Curve::Arc { to, .. }) = curve;
            let (from, to) = (sub(start, point), sub(*to, point));
            cross(from, to).atan2(dot(from, to))
        });
        turned.sum::<f64>().abs() > std::f64::consts::PI
    }

    #[test]
    fn arcs_of_every_size_bulge_to_their_own_side() {
        for (sweep, way) in [30.0_f64, 90.0, 179.0, 181.0, 270.0, 350.0]
            .into_iter()
            .flat_map(|sweep| [(sweep, 1.0), (sweep, -1.0)])
        {
            let on = |radius: f64, part: f64| {
                let angle = (20.0 + way * sweep * part).to_radians();
                Point::new(5.0 + radius * angle.cos(), 7.0 + radius * angle.sin())
            };
            let slice = Outline::Path(PathOutline {
                start: on(2.0, 0.0),
                segments: vec![
                    Curve::Arc {
                        mid: on(2.0, 0.5),
                        to: on(2.0, 1.0),
                    },
                    Curve::Line {
                        to: Point::new(5.0, 7.0),
                    },
                    Curve::Line { to: on(2.0, 0.0) },
                ],
            });
            for part in [0.02, 0.3, 0.5, 0.8, 0.98] {
                assert!(contains(&slice, on(1.99, part)), "{sweep} {way} {part}");
                assert!(contains(&slice, on(0.5, part)), "{sweep} {way} {part}");
                assert!(!contains(&slice, on(2.01, part)), "{sweep} {way} {part}");
            }
            // The end of an outline can miss its beginning by a rounding.
            let Outline::Path(mut open) = slice.clone() else {
                panic!("a path");
            };
            open.start.y += 3e-14;
            let level = Point::new(5.2, open.start.y - 1e-14);
            assert_eq!(
                contains(&Outline::Path(open), level),
                contains(&slice, level)
            );
            let beside = 1.0 + (360.0 - sweep) / sweep / 2.0;
            assert!(!contains(&slice, on(1.0, beside)), "{sweep} {way}");
        }
    }
}
