use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Result};
use pcbcraft_domain::footprint::{Footprint, Pad, PadKind, Placed};
use pcbcraft_domain::geometry::{sample_outline, BarePlate, BoardGeometry, Outline};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::solid::{meet, Meeting, Pose, Solid, Tree, Vector};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::ports::{ModelProblem, PartModels, SolidSource};

/// A model whose lowest point is this far under the board has its pins.
const REACHES_MM: f64 = 0.1;
/// Smaller holes take the heat away and hold no pin.
const PIN_HOLE_MM: f64 = 0.5;
/// How far a round pin may be off as a body with flat sides.
const ROUND_MM: f64 = 0.01;

/// A file with solids, and where it is.
#[derive(Debug, Clone)]
pub struct Case {
    pub path: PathBuf,
    /// Where the zero of the file is on the board, in millimetres. The third
    /// number goes up from the top of the board.
    pub at: [f64; 3],
    /// Degrees about the x, y, and z axis of the file, counter-clockwise.
    pub turn: [f64; 3],
}

/// How `at` of a case is written: on the top of the board, or above it.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged, expecting = "at is [x, y] or [x, y, z] in millimetres")]
pub enum CaseAt {
    Top([f64; 2]),
    Above([f64; 3]),
}

impl From<CaseAt> for [f64; 3] {
    fn from(at: CaseAt) -> Self {
        match at {
            CaseAt::Top([x, y]) => [x, y, 0.0],
            CaseAt::Above(at) => at,
        }
    }
}

/// How `turn` of a case is written: as it lies on the board, or about each axis.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged, expecting = "turn is an angle or [x, y, z] in degrees")]
pub enum CaseTurn {
    Flat(f64),
    About([f64; 3]),
}

impl From<CaseTurn> for [f64; 3] {
    fn from(turn: CaseTurn) -> Self {
        match turn {
            CaseTurn::Flat(angle) => [0.0, 0.0, angle],
            CaseTurn::About(angles) => angles,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClearanceOptions {
    pub case: Option<Case>,
    /// None means all of them.
    pub parts: Option<Vec<String>>,
    /// The parts that these are measured against. Without them and without a
    /// case, `parts` are measured against each other.
    pub to: Vec<String>,
    pub ignore: Vec<String>,
    /// Whether the bare board is measured against the case too.
    pub with_board: bool,
    /// How far pins stick out of the other side of the board, when the model of
    /// their part does not show it.
    pub pin_length: Option<f64>,
    /// What is farther apart is not told.
    pub within: f64,
}

impl Default for ClearanceOptions {
    fn default() -> Self {
        Self {
            case: None,
            parts: None,
            to: Vec::new(),
            ignore: Vec::new(),
            with_board: true,
            pin_length: None,
            within: 5.0,
        }
    }
}

/// The board that is looked at. Its parts are where `board` says, which can be a
/// draft, and look as `parts` says.
pub struct Scene<'a> {
    pub project: &'a Path,
    pub board: &'a BoardGeometry,
    pub parts: &'a [Footprint],
    pub thickness_mm: f64,
    pub solids: &'a dyn SolidSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Part(String),
    /// A pin that the model of the part does not have, by its pad. It is as thick
    /// as its hole.
    Pin(String, String),
    Board,
    /// A piece of the case.
    Case(String),
}

#[derive(Debug, Clone)]
pub struct Pair {
    pub from: Body,
    pub to: Body,
    pub meeting: Meeting,
}

#[derive(Debug, Clone, Default)]
pub struct Clearance {
    /// The deepest ones first, then the closest.
    pub pairs: Vec<Pair>,
    /// Parts that nobody gave a model.
    pub without_model: Vec<String>,
    /// Models that could not be read: the part, the file, and why.
    pub unread: Vec<(String, String, ModelProblem)>,
    /// Parts with holes for pins whose model shows none under the board, when
    /// nobody said how long they are.
    pub without_pins: Vec<String>,
}

/// Two boards that are plugged together, measured against each other.
#[derive(Debug, Clone)]
pub struct Between {
    /// The first of a pair is of this board and the second of the other one. They
    /// are in the order of [`Clearance::pairs`].
    pub pairs: Vec<Pair>,
    /// The parts of this board and of the other one that have no model, or one that
    /// cannot be read.
    pub without_model: [Vec<String>; 2],
}

struct Named {
    body: Body,
    /// The number of its footprint.
    part: Option<usize>,
    tree: Tree,
}

impl Clearance {
    pub fn of(scene: &Scene, options: &ClearanceOptions) -> Result<Self> {
        let known: Vec<&str> = scene
            .parts
            .iter()
            .map(|own| own.reference.as_str())
            .collect();
        let asked = options.parts.iter().flatten();
        for name in asked.chain(&options.to).chain(&options.ignore) {
            ensure!(
                known.contains(&name.as_str()),
                unknown("part", name, &known)
            );
        }
        let has = |list: &[String], name: &str| list.iter().any(|own| own == name);
        let is_from = |name: &str| {
            let asked = options.parts.as_ref();
            asked.is_none_or(|asked| has(asked, name)) && !has(&options.ignore, name)
        };
        let is_alone = options.case.is_none() && options.to.is_empty();
        let is_to = |name: &str| match is_alone {
            true => is_from(name),
            false => has(&options.to, name) && !has(&options.ignore, name),
        };
        let wanted = |name: &str| is_from(name) || is_to(name);
        let models = scene.solids.models(scene.project, &wanted)?;

        let mut found = Self::default();
        let mut bodies = found.bodies(scene, &models, options.pin_length, None);
        let sides = bodies.iter().map(|own| {
            let name = own.part.map_or("", |part| known[part]);
            (is_from(name), is_to(name))
        });
        let sides: Vec<(bool, bool)> = sides.collect();
        for (one, from) in bodies.iter().enumerate() {
            for (two, to) in bodies.iter().enumerate() {
                let is_asked = sides[one].0 && sides[two].1 && from.part != to.part;
                // Both can be among the parts and among those they are measured to.
                let was_asked = two < one && sides[two].0 && sides[one].1;
                if is_asked && !was_asked {
                    found.pairs.extend(pair(from, to, options.within));
                }
            }
        }
        if let Some(case) = &options.case {
            let mut asked = sides.iter();
            bodies.retain(|_| asked.next().is_some_and(|own| own.0));
            if options.with_board {
                bodies.push(bare_board(scene, None)?);
            }
            for piece in pieces(scene, case)? {
                let pairs = bodies.iter();
                let pairs = pairs.filter_map(|from| pair(from, &piece, options.within));
                found.pairs.extend(pairs);
            }
        }
        deepest_first(&mut found.pairs);
        Ok(found)
    }

    /// The models and the pins of the parts, in the frame of the board, or in that
    /// of the board that this one is plugged into.
    fn bodies(
        &mut self,
        scene: &Scene,
        models: &[PartModels],
        pin_length: Option<f64>,
        lies: Option<&Pose>,
    ) -> Vec<Named> {
        let places = places(scene);
        let bottom = -scene.thickness_mm;
        let mut bodies = Vec::new();
        for own in models {
            let part = &scene.parts[own.footprint];
            let name = || part.reference.clone();
            let mut push = |body: Body, solid: Solid| {
                if !solid.is_empty() {
                    let pose = Pose::of_part(&places[own.footprint], scene.thickness_mm);
                    let pose = lies.map_or(pose, |lies| pose.within(lies));
                    bodies.push(Named {
                        body,
                        part: Some(own.footprint),
                        tree: Tree::new(solid.placed(&pose)),
                    });
                }
            };
            let mut shown = Solid::default();
            for model in &own.models {
                match &model.solid {
                    Ok(solid) => shown.add(solid),
                    Err(problem) => self.unread.push((name(), model.file.clone(), *problem)),
                }
            }
            let pins: Vec<(&Pad, Outline)> = part.pads.iter().filter_map(pin).collect();
            let lowest = shown.extent().map_or(0.0, |own| own.min.z);
            if own.models.is_empty() && !part.pads.is_empty() {
                self.without_model.push(name());
            }
            push(Body::Part(name()), shown);
            if pins.is_empty() || lowest < bottom - REACHES_MM {
                continue;
            }
            let Some(length) = pin_length else {
                self.without_pins.push(name());
                continue;
            };
            for (pad, hole) in pins {
                let corners = sample_outline(&hole, ROUND_MM);
                let solid = Solid::prism(&corners, bottom - length, 0.0);
                push(Body::Pin(name(), pad.number.clone()), solid);
            }
        }
        for names in [&mut self.without_model, &mut self.without_pins] {
            names.sort_by_cached_key(|name| natural(name));
            names.dedup();
        }
        bodies
    }

    pub fn json(&self, limit: usize) -> Value {
        let point = |at: Vector| json!([at.x, at.y, at.z].map(thousandths));
        let pairs = self.pairs.iter().take(limit).map(|own| {
            let Meeting {
                distance_mm,
                depth_mm,
                at: [from, to],
                ..
            } = own.meeting;
            json!({
                "from": own.from.json(),
                "to": own.to.json(),
                "distanceMm": thousandths(distance_mm),
                "through": own.meeting.is_through(),
                "depthMm": thousandths(depth_mm),
                "at": point(from),
                "toAt": point(to),
            })
        });
        let nearest = self
            .pairs
            .first()
            .map(|own| thousandths(own.meeting.distance_mm));
        let unread = self.unread.iter().map(|(part, file, problem)| {
            let problem = match problem {
                ModelProblem::NotFound => "the file is not there",
                ModelProblem::Unreadable => "KiCad finds no solids in it",
            };
            json!({ "ref": part, "file": file, "problem": problem })
        });
        json!({
            "distanceMm": nearest,
            "through": self.pairs.iter().any(|own| own.meeting.is_through()),
            "pairs": pairs.collect::<Vec<Value>>(),
            "total": self.pairs.len(),
            "withoutModel": self.without_model,
            "withoutPins": self.without_pins,
            "unreadModels": unread.collect::<Vec<Value>>(),
        })
    }
}

impl Between {
    /// `lies` is where the other board is, seen from this one. `is_judged` leaves
    /// out what touches on purpose, such as two connectors.
    pub fn of(
        own: &Scene,
        other: &Scene,
        lies: &Pose,
        is_judged: &dyn Fn(&Body, &Body) -> bool,
        within: f64,
    ) -> Result<Self> {
        let (own, own_without) = with_board(own, None)?;
        let (other, other_without) = with_board(other, Some(lies))?;
        let mut pairs = Vec::new();
        for from in &own {
            let to = other.iter().filter(|to| is_judged(&from.body, &to.body));
            pairs.extend(to.filter_map(|to| pair(from, to, within)));
        }
        deepest_first(&mut pairs);
        Ok(Self {
            pairs,
            without_model: [own_without, other_without],
        })
    }
}

/// The bodies of a board, and the parts whose models are not there.
fn with_board(scene: &Scene, lies: Option<&Pose>) -> Result<(Vec<Named>, Vec<String>)> {
    let models = scene.solids.models(scene.project, &|_| true)?;
    let mut found = Clearance::default();
    let mut bodies = found.bodies(scene, &models, None, lies);
    bodies.push(bare_board(scene, lies)?);
    let mut without = found.without_model;
    without.extend(found.unread.into_iter().map(|own| own.0));
    without.sort_by_cached_key(|name| natural(name));
    without.dedup();
    Ok((bodies, without))
}

impl fmt::Display for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Part(part) => write!(f, "{part}"),
            Self::Pin(part, pad) => write!(f, "{part} pin {pad}"),
            Self::Board => write!(f, "the board"),
            Self::Case(piece) => write!(f, "{piece}"),
        }
    }
}

impl Body {
    fn json(&self) -> Value {
        match self {
            Self::Part(part) => json!({ "kind": "part", "ref": part }),
            Self::Pin(part, pad) => json!({ "kind": "pin", "ref": part, "pad": pad }),
            Self::Board => json!({ "kind": "board" }),
            Self::Case(piece) => json!({ "kind": "case", "name": piece }),
        }
    }
}

/// KiCad cuts round faces into triangles that are a hundredth off.
fn thousandths(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}

fn deepest_first(pairs: &mut [Pair]) {
    let rank = |own: &Pair| own.meeting.distance_mm - own.meeting.depth_mm;
    pairs.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
}

fn pair(from: &Named, to: &Named, within: f64) -> Option<Pair> {
    Some(Pair {
        from: from.body.clone(),
        to: to.body.clone(),
        meeting: meet(&from.tree, &to.tree, within)?,
    })
}

/// A hole that a pin goes through.
fn pin(pad: &Pad) -> Option<(&Pad, Outline)> {
    let (width, height) = pad.drill?;
    let is_pin = pad.kind == PadKind::Through && width.min(height) >= PIN_HOLE_MM;
    is_pin.then(|| Some((pad, pad.hole()?)))?
}

/// Where the parts are. A draft moves them on the board, but not in the
/// footprints, and several can have the same reference.
fn places(scene: &Scene) -> Vec<Placed> {
    let mut known: HashMap<&str, VecDeque<Placed>> = HashMap::new();
    for own in &scene.board.footprints {
        known.entry(&own.reference).or_default().push_back(Placed {
            at: own.at,
            turn: own.rotation,
            on_back: own.back,
        });
    }
    let parts = scene.parts.iter().map(|part| {
        let places = known.get_mut(part.reference.as_str());
        places.and_then(VecDeque::pop_front).unwrap_or(part.place)
    });
    parts.collect()
}

fn bare_board(scene: &Scene, lies: Option<&Pose>) -> Result<Named> {
    let plate = BarePlate::of(scene.board, scene.thickness_mm);
    let solid = scene.solids.board(&plate)?;
    Ok(Named {
        body: Body::Board,
        part: None,
        tree: Tree::new(match lies {
            Some(lies) => solid.placed(lies),
            None => (*solid).clone(),
        }),
    })
}

/// The solids of a file, each with its own name: a lid may be close to a part
/// though the part stands on the bottom of the case.
fn pieces(scene: &Scene, case: &Case) -> Result<Vec<Named>> {
    let solid = scene.solids.file(&case.path)?;
    let [x, y, z] = case.at;
    let solid = solid.placed(&Pose::of_file(Vector::new(x, y, z), case.turn));
    let file = case.path.file_stem().unwrap_or_default().to_string_lossy();
    let pieces = solid.split().into_iter().map(|(name, piece)| Named {
        body: Body::Case(if name.is_empty() { &file } else { name }.to_string()),
        part: None,
        tree: Tree::new(piece),
    });
    Ok(pieces.collect())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{FootprintName, Point};

    use super::*;
    use crate::ports::PartModel;

    fn block(at: [f64; 3], size: [f64; 3]) -> Solid {
        let [x, y, z] = at;
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let corners = corners.map(|(a, b)| Point::new(x + a * size[0], y + b * size[1]));
        Solid::prism(&corners, z, z + size[2])
    }

    /// Every part is a block of 2 by 2 by 1 mm around its middle, but `J` has no
    /// model, and the file of `U9` is not there. The case has a floor under the
    /// board, and a lid.
    struct Blocks {
        lid: f64,
    }

    impl SolidSource for Blocks {
        fn models(&self, _: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<PartModels>> {
            let parts = parts();
            let parts = parts.iter().enumerate();
            let parts = parts.filter(|(_, part)| wanted(&part.reference));
            let found = parts.map(|(footprint, part)| PartModels {
                footprint,
                models: match part.reference.as_str() {
                    "J1" => Vec::new(),
                    "U9" => vec![PartModel {
                        file: "u9.step".into(),
                        solid: Err(ModelProblem::NotFound),
                    }],
                    _ => vec![PartModel {
                        file: "u.step".into(),
                        solid: Ok(Arc::new(block([-1.0, -1.0, 0.0], [2.0, 2.0, 1.0]))),
                    }],
                },
            });
            Ok(found.collect())
        }

        fn file(&self, _: &Path) -> Result<Arc<Solid>> {
            let mut case = block([0.0, -40.0, -2.6], [40.0, 40.0, 1.0]);
            case.pieces = vec![(0, "Floor".into())];
            let first = case.triangles.len();
            case.add(&block([0.0, -40.0, self.lid], [40.0, 40.0, 1.0]));
            case.pieces.push((first, String::new()));
            Ok(Arc::new(case))
        }

        fn board(&self, _: &BarePlate) -> Result<Arc<Solid>> {
            Ok(Arc::new(block([1.0, 1.0, -1.6], [38.0, 38.0, 1.6])))
        }
    }

    fn part(reference: &str, x: f64, on_back: bool, drill: Option<(f64, f64)>) -> Footprint {
        let mut part = Footprint {
            reference: reference.into(),
            place: Placed {
                at: Point::new(x, 10.0),
                turn: 0.0,
                on_back,
            },
            ..Footprint::default()
        };
        if drill.is_some() {
            part.pads.push(Pad {
                number: "3".into(),
                pin_name: None,
                kind: PadKind::Through,
                shape: "circle".into(),
                at: Point::new(0.0, 0.0),
                turn: 0.0,
                size: (2.0, 2.0),
                offset: Point::new(0.0, 0.0),
                drill,
                corner: 0.0,
                layers: Vec::new(),
                parts: Vec::new(),
                net: None,
                pin_type: None,
                usage: None,
            });
        }
        part
    }

    fn parts() -> Vec<Footprint> {
        vec![
            part("U1", 10.0, false, None),
            part("U2", 13.0, false, None),
            part("U2", 18.0, false, None),
            part("U3", 30.0, true, None),
            part("J1", 25.0, false, Some((1.0, 1.0))),
            part("U9", 35.0, false, None),
        ]
    }

    /// The board as the file has it, with one part moved along x.
    fn clearance(moved: Option<(&str, f64)>, lid: f64, options: ClearanceOptions) -> Clearance {
        let parts = parts();
        let named = parts.iter().map(|part| {
            let mut own = FootprintName::named(&part.reference, "own:Part");
            own.at = part.place.at;
            own.back = part.place.on_back;
            if let Some((_, by)) = moved.filter(|own| own.0 == part.reference) {
                own.at.x += by;
            }
            own
        });
        let board = BoardGeometry {
            footprints: named.collect(),
            ..BoardGeometry::default()
        };
        let scene = Scene {
            project: Path::new("board.kicad_pro"),
            board: &board,
            parts: &parts,
            thickness_mm: 1.6,
            solids: &Blocks { lid },
        };
        Clearance::of(&scene, &options).unwrap()
    }

    fn told(found: &Clearance) -> Vec<String> {
        let pairs = found.pairs.iter().map(|own| {
            let far = own.meeting.distance_mm - own.meeting.depth_mm;
            format!("{} {} {far:.1}", own.from, own.to)
        });
        pairs.collect()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// The zero of the case is the lower left corner of the board.
    fn case() -> Option<Case> {
        Some(Case {
            path: "own case.step".into(),
            at: [0.0, 40.0, 0.0],
            turn: [0.0; 3],
        })
    }

    #[test]
    fn parts_are_measured_against_each_other_once() {
        let options = || ClearanceOptions {
            within: 4.0,
            ..ClearanceOptions::default()
        };
        // Two parts with the same name are two parts.
        assert_eq!(
            told(&clearance(None, 5.0, options())),
            ["U1 U2 1.0", "U2 U2 3.0"]
        );
        let chosen = ClearanceOptions {
            parts: Some(names(&["U1", "U2"])),
            to: names(&["U2", "U1"]),
            ..options()
        };
        assert_eq!(
            told(&clearance(None, 5.0, chosen)),
            ["U1 U2 1.0", "U2 U2 3.0"]
        );
        let ignored = ClearanceOptions {
            ignore: names(&["U1"]),
            ..options()
        };
        assert_eq!(told(&clearance(None, 5.0, ignored)), ["U2 U2 3.0"]);
    }

    #[test]
    fn a_moved_part_is_where_the_draft_has_it() {
        let options = ClearanceOptions {
            parts: Some(names(&["U1"])),
            to: names(&["U2"]),
            within: 2.0,
            ..ClearanceOptions::default()
        };
        assert_eq!(
            told(&clearance(Some(("U1", 1.5)), 5.0, options.clone())),
            ["U1 U2 -0.5"]
        );
        assert!(clearance(Some(("U1", -5.0)), 5.0, options).pairs.is_empty());
    }

    #[test]
    fn a_case_is_measured_piece_by_piece_against_parts_pins_and_the_board() {
        let options = ClearanceOptions {
            case: case(),
            pin_length: Some(0.4),
            within: 2.0,
            ignore: names(&["U2"]),
            ..ClearanceOptions::default()
        };
        // A piece without a name has that of the file. The part on the back is as
        // high as the floor is thick, so its middle is half a millimetre deep.
        let found = clearance(None, 1.8, options);
        assert_eq!(
            told(&found),
            [
                "U3 Floor -0.5",
                "J1 pin 3 Floor -0.4",
                "the board Floor 0.0",
                "U1 own case 0.8",
                "U1 Floor 1.6",
                "J1 pin 3 own case 1.8",
                "the board own case 1.8"
            ]
            .map(String::from)
        );
    }

    #[test]
    fn what_is_not_known_is_told() {
        let found = clearance(None, 5.0, ClearanceOptions::default());
        assert_eq!(found.without_pins, ["J1"]);
        assert_eq!(found.without_model, ["J1"]);
        assert_eq!(
            found.unread,
            [("U9".into(), "u9.step".into(), ModelProblem::NotFound)]
        );
        let json = found.json(1);
        assert_eq!(json["total"], 2);
        assert_eq!(json["pairs"].as_array().unwrap().len(), 1);
        assert_eq!(
            json["pairs"][0]["from"],
            json!({ "kind": "part", "ref": "U1" })
        );
        assert_eq!(json["distanceMm"], 1.0);
        assert_eq!(json["pairs"][0]["at"][0], 11.0);
        assert_eq!(json["pairs"][0]["toAt"][0], 12.0);
    }

    #[test]
    fn a_part_that_is_not_there_is_named() {
        let parts = parts();
        let scene = Scene {
            project: Path::new("board.kicad_pro"),
            board: &BoardGeometry::default(),
            parts: &parts,
            thickness_mm: 1.6,
            solids: &Blocks { lid: 5.0 },
        };
        let options = ClearanceOptions {
            to: names(&["U33"]),
            ..ClearanceOptions::default()
        };
        let err = Clearance::of(&scene, &options).unwrap_err().to_string();
        assert!(err.contains("no part 'U33'"), "{err}");
    }
}
