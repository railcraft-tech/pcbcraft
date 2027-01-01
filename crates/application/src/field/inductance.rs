//! The inductance between a pad and the plane of a net: how good a capacitor, a
//! via, or the ground of a clamp is for a fast current. No program is needed.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::field::{Bridge, Goal, Stack, Way, WayArea, Ways};
use pcbcraft_domain::geometry::{distance, outline_window, BoardGeometry, Point, Window};
use pcbcraft_domain::names::{is_unconnected, letters, natural};
use pcbcraft_domain::net::roles::{is_ground, is_power};
use serde::Deserialize;
use serde_json::{json, Value};
use thiserror::Error;

use super::{because_of_zones, short, Names, Plate};
use crate::geometry::{covered, PLANE_FILL};
use crate::workers::{processors, side_by_side};

/// How far around a pad the copper counts at first, and by how much more next.
const REACH_MM: f64 = 6.0;
const FARTHER: f64 = 2.0;
/// A wider look that changes the answer by less than this share was not needed.
const SAME: f64 = 0.03;
/// The squares of the pours are others then, and what is in them changes by more.
const SAME_IN_POURS: f64 = 0.15;
/// The letters of parts with a current through them. A clamp can have several
/// lines.
const WAYS: [&str; 8] = ["C", "D", "FB", "L", "R", "RV", "TVS", "Z"];
/// Places and parts in an answer.
const NAMED: usize = 5;
/// A smaller share of the current is not worth a line.
const LEAST_SHARE: f64 = 0.02;
/// Copper without a plane under it is worth a word from this share on.
const UNCOVERED: f64 = 0.1;

const ASSUMED: &str = "assumed: a fast current, above some 10 MHz, spread evenly over the width of tracks and vias; pads as one piece with the part on them";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InductanceArgs {
    /// The parts that the current goes through. Without them the capacitors that
    /// join the net of the pad to the other net.
    #[serde(default)]
    through: Option<Names>,
    /// The pad where the current goes back, instead of a plane.
    #[serde(default)]
    to: Option<String>,
    /// The copper layers of the planes.
    #[serde(default)]
    plane: Option<Names>,
}

/// What one pad is asked about.
struct Question {
    /// `U1.3`.
    from: String,
    /// All shapes of the pad on the side of its part.
    pads: Vec<usize>,
    /// The other net first.
    nets: Vec<String>,
    bridges: Vec<Bridge>,
    planes: Vec<usize>,
}

/// Why a pad has no answer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Error)]
enum NoWay {
    #[error("connected to nothing")]
    Open,
    #[error("no capacitor joins the net to {0}. Name the parts that the current goes through with through")]
    NoCapacitor(String),
    #[error("no copper leads to {0}")]
    NoCopper(String),
}

/// The way from a pad, or from each pad of a part, to a plane of `net`.
/// `unfitted` are the parts that nobody solders.
pub fn inductance(
    plate: Plate,
    from: &str,
    net: &str,
    args: &InductanceArgs,
    unfitted: &BTreeSet<String>,
) -> Result<Value> {
    plate.board.known_net(net)?;
    let stack = plate.stack()?;
    let back = match &args.to {
        Some(to) => Some((to.clone(), pads_of(plate, to)?)),
        None => None,
    };
    let ask = Ask {
        plate,
        stack: &stack,
        net,
        args,
        unfitted,
        back,
    };
    let shapes = plate.terminal(None, from, 0.0)?.shapes;
    let part = plate.board.shapes[shapes[0]].reference.as_deref();
    if part == Some(from) {
        return ask.table(from, &shapes);
    }
    let own = ask.pad(from).map_err(|err| {
        let gaps = plate.gaps(&stack, &[]);
        because_of_zones(err.context(from.to_string()), &gaps)
    })?;
    let mut answer = own.row;
    answer["net"] = json!(net);
    answer["leftOut"] = json!(ask.left_out(own.nets, own.left_out));
    Ok(answer)
}

/// Around a loop: from some pads through a part and back to other pads of a net.
/// Returns an error when the estimate is unavailable, including when no copper
/// joins the pads or the model exceeds the EMC solver's piece limit.
pub(crate) fn loop_nh(plate: Plate, from: &[usize], through: &str, to: &[usize]) -> Result<f64> {
    // At most 4,096 pieces in the dense solver for an EMC report. Its
    // matrices and temporary copies grow quadratically with that count.
    const MAX_PIECES: usize = 4096;
    let stack = plate.stack()?;
    let net = to
        .first()
        .and_then(|&pad| plate.board.shapes[pad].net.as_deref())
        .ok_or_else(|| anyhow::anyhow!("no return pad with a net"))?;
    let args = InductanceArgs {
        through: Some(Names::One(through.into())),
        ..InductanceArgs::default()
    };
    let ask = Ask {
        plate,
        stack: &stack,
        net,
        args: &args,
        unfitted: &BTreeSet::new(),
        back: Some((String::new(), to.to_vec())),
    };
    let question = ask.question(String::new(), from.to_vec())?;
    Ok(ask.way_with_limit(&question, MAX_PIECES)?.nh)
}

/// The answer for one pad.
struct Answer {
    row: Value,
    nets: Vec<String>,
    left_out: Vec<String>,
}

struct Ask<'a> {
    plate: Plate<'a>,
    stack: &'a Stack,
    net: &'a str,
    args: &'a InductanceArgs,
    unfitted: &'a BTreeSet<String>,
    /// The pad where the current goes back, and its shapes.
    back: Option<(String, Vec<usize>)>,
}

impl Ask<'_> {
    fn pad(&self, from: &str) -> Result<Answer> {
        let question = self.question(from.into(), pads_of(self.plate, from)?)?;
        let way = self.way(&question)?;
        let left_out = self.assumed(&question).into_iter();
        Ok(Answer {
            row: self.row(&question, &way),
            left_out: left_out.chain(uncovered(self.net, &way)).collect(),
            nets: question.nets,
        })
    }

    /// All pads of a part.
    fn table(&self, part: &str, shapes: &[usize]) -> Result<Value> {
        let shapes = shapes.iter().map(|index| &self.plate.board.shapes[*index]);
        let numbers = shapes.filter_map(|own| own.pad.as_deref());
        let mut numbers: Vec<&str> = numbers.filter(|own| !own.is_empty()).collect();
        numbers.sort_by_cached_key(|number| natural(number));
        numbers.dedup();
        let answers = side_by_side(&numbers, processors(), |number| {
            self.pad(&format!("{part}.{number}"))
        });
        let mut rows = Vec::new();
        let mut nets: BTreeSet<String> = BTreeSet::new();
        let mut left_out: Vec<String> = Vec::new();
        let mut without: BTreeMap<NoWay, Vec<&str>> = BTreeMap::new();
        for (number, answer) in numbers.iter().zip(answers) {
            match answer {
                Ok(own) => {
                    rows.push(own.row);
                    nets.extend(own.nets);
                    for text in own.left_out {
                        if !left_out.contains(&text) {
                            left_out.push(text);
                        }
                    }
                }
                // Anything else is wrong with the question, and for all pads.
                Err(err) => without.entry(err.downcast()?).or_default().push(number),
            }
        }
        let without = without.into_iter();
        let without = without.map(|(why, pads)| json!({"pads": pads, "why": why.to_string()}));
        Ok(json!({
            "part": part,
            "net": self.net,
            "pads": rows,
            "without": without.collect::<Vec<_>>(),
            "leftOut": self.left_out(nets.into_iter().collect(), left_out),
        }))
    }

    fn left_out(&self, nets: Vec<String>, more: Vec<String>) -> Vec<String> {
        let nets: Vec<&str> = nets.iter().map(String::as_str).collect();
        let mut own = self.plate.gaps(self.stack, &nets);
        own.push(ASSUMED.into());
        own.extend(more);
        own
    }

    fn question(&self, from: String, pads: Vec<usize>) -> Result<Question> {
        let board = self.plate.board;
        let own = &board.shapes[pads[0]];
        let is_connected = |net: &&str| !net.is_empty() && !is_unconnected(net);
        let Some(own_net) = own.net.as_deref().filter(is_connected) else {
            return Err(NoWay::Open.into());
        };
        let mut nets = vec![self.net.to_string()];
        if own_net != self.net {
            nets.push(own_net.to_string());
        }
        let bridges = match &self.args.through {
            Some(parts) => self.named_parts(&parts.all(), &mut nets)?,
            None if own_net == self.net => Vec::new(),
            None => self.capacitors(own.reference.as_deref(), own_net)?,
        };
        let mut layers = vec![own.layer.as_str()];
        layers.extend(
            bridges
                .iter()
                .map(|own| board.shapes[own.pads[0]].layer.as_str()),
        );
        let planes = self.planes(&layers)?;
        Ok(Question {
            from,
            pads,
            nets,
            bridges,
            planes,
        })
    }

    /// The layers where the current comes back: the inner planes, or on a board
    /// without them the other side.
    fn planes(&self, sides: &[&str]) -> Result<Vec<usize>> {
        let board = self.plate.board;
        if let Some(named) = &self.args.plane {
            let layers = named.all().into_iter().map(|name| {
                let layer = self.stack.layer(&name);
                let has_pour = board.shapes.iter().any(|own| {
                    own.layer == name
                        && own.net.as_deref() == Some(self.net)
                        && own.is_area_of_net()
                });
                match layer {
                    Some(layer) if has_pour => Ok(layer),
                    Some(_) => bail!("{} has no pour on {name}", self.net),
                    None => bail!("the board has no copper layer {name}"),
                }
            });
            return layers.collect();
        }
        let full = covered(board, PLANE_FILL, |net| net == self.net);
        let last = full.len() - 1;
        let all: Vec<usize> = (0..=last).filter(|layer| full[*layer]).collect();
        let inner: Vec<usize> = all
            .iter()
            .copied()
            .filter(|own| *own != 0 && *own != last)
            .collect();
        if !inner.is_empty() {
            return Ok(inner);
        }
        // What is on the same side as a part is copper beside it, and no mirror.
        let own_side = self.stack.layer(sides[0]);
        let across: Vec<usize> = all
            .into_iter()
            .filter(|own| Some(*own) != own_side)
            .collect();
        if across.is_empty() && self.back.is_none() {
            bail!(
                "{} has no plane: none of its pours covers a quarter of the board on another layer than {}. \
                 Name the layer with plane, or the pad where the current goes back with to",
                self.net,
                sides[0]
            );
        }
        Ok(across)
    }

    /// The capacitors between two nets. A part that is asked about itself is the
    /// way when a current goes through it, and not into it as into a chip.
    fn capacitors(&self, own: Option<&str>, own_net: &str) -> Result<Vec<Bridge>> {
        let nets = [own_net, self.net];
        let parts = self.nets_of_parts();
        let joins = |part: &str| {
            let own = parts.get(part);
            own.is_some_and(|own| nets.iter().all(|net| own.contains(net)))
        };
        let is_way = |part: &&str| WAYS.contains(&letters(part).as_str());
        if let Some(own) = own.filter(is_way).filter(|own| joins(own)) {
            return Ok(self.bridges(own, nets));
        }
        let all = parts.keys().filter(|part| letters(part) == "C");
        let all = all.filter(|part| joins(part) && !self.unfitted.contains(**part));
        let found: Vec<Bridge> = all.flat_map(|part| self.bridges(part, nets)).collect();
        match found.is_empty() {
            true => Err(NoWay::NoCapacitor(self.net.into()).into()),
            false => Ok(found),
        }
    }

    /// Parts in a row or side by side, and the nets between them.
    fn named_parts(&self, names: &[String], nets: &mut Vec<String>) -> Result<Vec<Bridge>> {
        let parts = self.nets_of_parts();
        let mut found = Vec::new();
        for name in names {
            let Some(own) = parts.get(name.as_str()) else {
                return Err(self.plate.board.no_symbol(name).into());
            };
            let both: Vec<&str> = match own.len() {
                2 => own.iter().copied().collect(),
                _ => {
                    let own = own.iter().copied();
                    own.filter(|net| nets.iter().any(|known| known == net))
                        .collect()
                }
            };
            let [one, other] = both[..] else {
                bail!(
                    "{name} is on {} nets, so nobody can say which way the current takes through it",
                    own.len()
                );
            };
            for net in [one, other] {
                if !nets.iter().any(|own| own == net) {
                    nets.push(net.into());
                }
            }
            found.extend(self.bridges(name, [one, other]));
        }
        Ok(found)
    }

    fn nets_of_parts(&self) -> BTreeMap<&str, BTreeSet<&str>> {
        let mut own: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for shape in &self.plate.board.shapes {
            if let (Some(part), Some(_), Some(net)) = (&shape.reference, &shape.pad, &shape.net) {
                if !net.is_empty() {
                    own.entry(part).or_default().insert(net);
                }
            }
        }
        own
    }

    /// From each pad of a part on one net to the nearest one on the other.
    fn bridges(&self, part: &str, [one, other]: [&str; 2]) -> Vec<Bridge> {
        let board = self.plate.board;
        let side = side_of(board, part);
        let on = |net: &str| -> Vec<usize> {
            let shapes = board.shapes.iter().enumerate();
            let own = shapes.filter(|(_, own)| {
                own.reference.as_deref() == Some(part)
                    && own.pad.is_some()
                    && own.net.as_deref() == Some(net)
                    && own.layer == side
            });
            own.map(|(index, _)| index).collect()
        };
        let (from, to) = (on(one), on(other));
        let middle = |index: usize| outline_window(&board.shapes[index].occupied).center();
        let nearest = |own: usize, among: &[usize]| {
            let far = |other: &usize| distance(middle(own), middle(*other));
            among
                .iter()
                .copied()
                .min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        let mut pairs: BTreeSet<[usize; 2]> = BTreeSet::new();
        pairs.extend(
            from.iter()
                .filter_map(|own| Some([*own, nearest(*own, &to)?])),
        );
        pairs.extend(
            to.iter()
                .filter_map(|own| Some([nearest(*own, &from)?, *own])),
        );
        let pairs = pairs.into_iter().map(|pads| Bridge {
            part: part.into(),
            pads,
        });
        pairs.collect()
    }

    /// Looks around the pad, and farther when the current goes far.
    fn way(&self, question: &Question) -> Result<Way> {
        self.way_with_limit(question, usize::MAX)
    }

    fn way_with_limit(&self, question: &Question, max_pieces: usize) -> Result<Way> {
        let board = self.plate.board;
        let mut own = shapes_window(board, &question.pads);
        if let Some((_, back)) = &self.back {
            own = both(own, shapes_window(board, back));
        }
        if self.args.through.is_some() {
            let pads: Vec<usize> = question.bridges.iter().flat_map(|own| own.pads).collect();
            own = both(own, shapes_window(board, &pads));
        }
        let whole = board.shapes.iter().map(|own| outline_window(&own.occupied));
        let whole = whole.reduce(both).unwrap_or(own);
        let middle = shapes_window(board, &question.pads).center();
        let mut joined = vec![question.pads.clone()];
        joined.extend(self.back.iter().map(|own| own.1.clone()));
        let mut reach = REACH_MM;
        let mut found: Option<Way> = None;
        loop {
            let window = own.grown(reach);
            let area = WayArea {
                nets: &question.nets,
                planes: &question.planes,
                bridges: &question.bridges,
                joined: &joined,
                window,
                close: own,
            };
            let ways = Ways::new(board, self.stack, &area);
            anyhow::ensure!(
                ways.piece_count() <= max_pieces,
                "the copper model exceeds the {max_pieces}-piece limit for this estimate"
            );
            let goal = match &self.back {
                Some((_, pads)) => Goal::Pads(pads),
                None => Goal::Plane,
            };
            let next = ways.to(goal, &question.pads);
            let next = next.and_then(|own| own.from(question.pads[0]));
            let is_whole = window.x_min <= whole.x_min
                && window.x_max >= whole.x_max
                && window.y_min <= whole.y_min
                && window.y_max >= whole.y_max;
            if let Some(next) = next {
                let far = self.how_far(&next, middle);
                let same = SAME * next.nh + SAME_IN_POURS * next.pours.abs();
                let is_same = found.is_some_and(|own| (own.nh - next.nh).abs() <= same);
                if is_whole || is_same || far * FARTHER <= reach {
                    return Ok(next);
                }
                found = Some(next);
            } else if is_whole {
                let to = match &self.back {
                    Some((to, _)) => to.clone(),
                    None => format!("a plane of {}", self.net),
                };
                return Err(NoWay::NoCopper(to).into());
            }
            reach *= FARTHER;
        }
    }

    /// The mean distance of the places where the current goes on.
    fn how_far(&self, way: &Way, middle: Point) -> f64 {
        let vias = way.into_plane.iter().map(|(at, share)| (*at, *share));
        let parts = way.through.iter().map(|(part, share)| {
            let shapes = self.plate.board.shapes.iter().enumerate();
            let own = shapes.filter(|(_, own)| own.reference.as_ref() == Some(part));
            let own: Vec<usize> = own.map(|(index, _)| index).collect();
            (shapes_window(self.plate.board, &own).center(), *share)
        });
        let mean = |own: Vec<(Point, f64)>| {
            let all: f64 = own.iter().map(|own| own.1).sum();
            let sum = own.iter().map(|(at, share)| distance(*at, middle) * share);
            sum.sum::<f64>() / all.max(1e-9)
        };
        mean(vias.collect()).max(mean(parts.collect()))
    }

    fn row(&self, question: &Question, way: &Way) -> Value {
        let named = |own: &&(Point, f64)| own.1 >= LEAST_SHARE;
        let into: Vec<Value> = way
            .into_plane
            .iter()
            .filter(named)
            .take(NAMED)
            .map(|(at, share)| json!({"at": [short(at.x), short(at.y)], "share": share_of(*share)}))
            .collect();
        let layers = question.planes.iter();
        let layers: Vec<&String> = layers.map(|own| &self.stack.copper[*own].name).collect();
        let mut own = json!({
            "from": question.from,
            "nh": short(way.nh),
            "tracksNh": short(way.tracks),
            "viasNh": short(way.vias),
            "poursNh": short(way.pours),
            "partsNh": short(way.parts),
            "planes": layers,
            "vias": into,
        });
        if !question.bridges.is_empty() {
            let through = way.through.iter().filter(|own| own.1 >= LEAST_SHARE);
            let through = through.take(NAMED);
            let through =
                through.map(|(part, share)| json!({"part": part, "share": share_of(*share)}));
            own["through"] = json!(through.collect::<Vec<_>>());
        }
        if let Some((to, _)) = &self.back {
            own["to"] = json!(to);
        }
        own
    }

    /// What is taken for granted for this pad.
    fn assumed(&self, question: &Question) -> Vec<String> {
        let mut own = Vec::new();
        let name = |layer: usize| self.stack.copper[layer].name.as_str();
        if question.planes.is_empty() {
            own.push(format!(
                "a plane: {} has none, so this is the loop in air, and copper close to it makes it less",
                self.net
            ));
        } else {
            let names: Vec<&str> = question.planes.iter().map(|own| name(*own)).collect();
            own.push(format!(
                "assumed: the planes of {} on {} are whole, have no inductance of their own, and carry the current back",
                self.net,
                names.join(" and ")
            ));
        }
        if !question.bridges.is_empty() {
            own.push("assumed: in a part the current flows over the board at a sixth of the distance between its pads, and its capacitance counts as a short, which it is above its resonance".into());
        }
        // A plane of another net carries some of the current back when it is closer.
        let board = self.plate.board;
        let full = covered(board, PLANE_FILL, |net| is_ground(net) || is_power(net));
        let side = &board.shapes[question.pads[0]].layer;
        if let (Some(side), Some(plane)) = (
            self.stack.layer(side),
            question
                .planes
                .iter()
                .copied()
                .min_by_key(|own| self.stack.layer(side).map_or(0, |side| side.abs_diff(*own))),
        ) {
            let between = side.min(plane) + 1..side.max(plane);
            let closer: Vec<&str> = between.filter(|own| full[*own]).map(name).collect();
            if !closer.is_empty() {
                own.push(format!(
                    "the planes of other nets on {}, which are closer to {side_name}: with capacitors between them and {} it is less",
                    closer.join(" and "),
                    self.net,
                    side_name = name(side),
                ));
            }
        }
        own
    }
}

fn uncovered(net: &str, way: &Way) -> Option<String> {
    (way.uncovered > UNCOVERED).then(|| {
        format!(
            "gaps in the plane: {:.0} % of the inductance is copper without {net} under it, so it is more than this",
            way.uncovered * 100.0
        )
    })
}

/// Two digits are more than the model deserves. Beside a loop of ground a piece
/// can carry a little more than all of the current.
fn share_of(share: f64) -> f64 {
    (share.min(1.0) * 100.0).round() / 100.0
}

/// The shapes of a pad on the side of its part, where the terminal is.
fn pads_of(plate: Plate, name: &str) -> Result<Vec<usize>> {
    let all = plate.terminal(None, name, 0.0)?.shapes;
    let first = &plate.board.shapes[all[0]];
    let part = first.reference.as_deref().unwrap_or_default();
    ensure!(
        name != part,
        "{name} is a part: name one of its pads, such as {name}.{}",
        first.pad.as_deref().unwrap_or("1")
    );
    let side = side_of(plate.board, part);
    let is_there = |own: &usize| plate.board.shapes[*own].layer == side;
    let own: Vec<usize> = all.iter().copied().filter(is_there).collect();
    Ok(if own.is_empty() { all } else { own })
}

/// The copper layer that a part lies on.
fn side_of<'a>(board: &'a BoardGeometry, part: &str) -> &'a str {
    let is_back = board
        .footprints
        .iter()
        .any(|own| own.reference == part && own.back);
    let layers = &board.copper_layers;
    let own = if is_back {
        layers.last()
    } else {
        layers.first()
    };
    own.map_or("F.Cu", String::as_str)
}

fn shapes_window(board: &BoardGeometry, shapes: &[usize]) -> Window {
    let windows = shapes
        .iter()
        .map(|own| outline_window(&board.shapes[*own].occupied));
    windows
        .reduce(both)
        .unwrap_or(Window::square(0.0, 0.0, 0.0))
}

fn both(a: Window, b: Window) -> Window {
    Window {
        x_min: a.x_min.min(b.x_min),
        x_max: a.x_max.max(b.x_max),
        y_min: a.y_min.min(b.y_min),
        y_max: a.y_max.max(b.y_max),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use pcbcraft_domain::geometry::{
        rectangle, stadium, BoardFacts, ClearanceClass, Outline, Shape, Source,
    };

    const FOUR: [&str; 4] = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];

    fn shape(source: Source, layer: &str, net: &str, outline: Outline) -> Shape {
        Shape {
            source,
            layer: layer.into(),
            reference: None,
            pad: None,
            pad_nth: 0,
            net: Some(net.into()),
            width: None,
            blocks: true,
            clearance_class: ClearanceClass::Copper { net: None },
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            inset: false,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
    }

    /// `U1.2`, 0.4 mm × 0.4 mm.
    fn pad(name: &str, net: &str, x: f64, y: f64) -> Shape {
        let (reference, number) = name.split_once('.').unwrap();
        Shape {
            reference: Some(reference.into()),
            pad: Some(number.into()),
            ..shape(
                Source::Pad,
                "F.Cu",
                net,
                rectangle(Point::new(x, y), 0.4, 0.4),
            )
        }
    }

    fn track(net: &str, from: (f64, f64), to: (f64, f64)) -> Shape {
        let [from, to] = [from, to].map(|(x, y)| Point::new(x, y));
        Shape {
            width: Some(0.2),
            ..shape(Source::Track, "F.Cu", net, stadium(from, to, 0.2))
        }
    }

    fn via(layers: &[&str], net: &str, x: f64, y: f64) -> Vec<Shape> {
        let center = Point::new(x, y);
        let circle = |radius| Outline::Circle { center, radius };
        let rings = layers.iter();
        let rings = rings.map(|layer| shape(Source::Via, layer, net, circle(0.2)));
        let hole = shape(Source::Hole, "drill", net, circle(0.1));
        rings.chain([hole]).collect()
    }

    /// 20 mm × 20 mm around the parts.
    fn plane(layer: &str) -> Shape {
        let whole = rectangle(Point::new(0.0, 0.0), 20.0, 20.0);
        shape(Source::Zone, layer, "GND", whole)
    }

    /// U1 with a pad on ground, one on VCC, one that no capacitor joins to ground,
    /// and one that is open. C1 is close to it, C2 is far, and C3, the closest one,
    /// is not there. R1 and C4 in a row lead from SW to ground.
    pub(crate) fn board(layers: &[&str], planes: &[&str]) -> BoardGeometry {
        let mut shapes = vec![
            pad("U1.1", "GND", 0.0, 0.0),
            pad("U1.2", "VCC", 0.0, 1.0),
            pad("U1.3", "SW", 0.0, 2.0),
            pad("U1.10", "", 0.0, 3.0),
            track("GND", (0.0, 0.0), (-0.6, 0.0)),
            track("VCC", (0.0, 1.0), (6.0, 1.0)),
            track("SW", (0.0, 2.0), (1.0, 2.0)),
            pad("R1.1", "SW", 1.0, 2.0),
            pad("R1.2", "MID", 2.0, 2.0),
            track("MID", (2.0, 2.0), (3.0, 2.0)),
            pad("C4.1", "MID", 3.0, 2.0),
            pad("C4.2", "GND", 4.0, 2.0),
        ];
        shapes.extend(via(layers, "GND", -0.6, 0.0));
        shapes.extend(via(layers, "GND", 4.0, 2.0));
        for (part, x) in [("C3", 1.0), ("C1", 2.0), ("C2", 6.0)] {
            shapes.push(pad(&format!("{part}.1"), "VCC", x, 1.0));
            shapes.push(pad(&format!("{part}.2"), "GND", x, 0.0));
            shapes.extend(via(layers, "GND", x, 0.0));
        }
        shapes.extend(planes.iter().map(|layer| plane(layer)));
        shapes.push(Shape {
            net: None,
            ..shape(Source::Edge, "Edge.Cuts", "", plane("").occupied)
        });
        BoardGeometry {
            copper_layers: layers.iter().map(|own| own.to_string()).collect(),
            outer_copper_mm: Some(0.035),
            inner_copper_mm: Some(0.0175),
            shapes,
            ..BoardGeometry::default()
        }
    }

    fn ask(board: &BoardGeometry, from: &str, net: &str, args: Value) -> Result<Value> {
        let plate = Plate {
            board,
            facts: &BoardFacts::default(),
            refilled: &[],
        };
        let args = serde_json::from_value(args).unwrap();
        let unfitted = BTreeSet::from(["C3".to_string()]);
        inductance(plate, from, net, &args, &unfitted)
    }

    fn nh(own: &Value) -> f64 {
        own["nh"].as_f64().unwrap()
    }

    #[test]
    fn a_table_has_each_pad_and_says_why_some_have_no_way() {
        let own = board(&FOUR, &["In1.Cu"]);
        let table = ask(&own, "U1", "GND", json!({})).unwrap();
        let names = table["pads"].as_array().unwrap().iter();
        let names: Vec<&Value> = names.map(|own| &own["from"]).collect();
        assert_eq!(names, ["U1.1", "U1.2"]);
        // The capacitor that nobody solders is not in it.
        let through = &table["pads"][1]["through"];
        assert_eq!([&through[0]["part"], &through[1]["part"]], ["C1", "C2"]);
        assert!(through[0]["share"].as_f64().unwrap() > 0.6);
        assert_eq!(table["pads"][0]["planes"], json!(["In1.Cu"]));
        assert_eq!(table["pads"][0]["vias"][0]["at"], json!([-0.6, 0.0]));
        assert_eq!(
            table["without"][0],
            json!({"pads": ["10"], "why": "connected to nothing"})
        );
        assert_eq!(table["without"][1]["pads"], json!(["3"]));
        // One pad gives what the table has.
        let one = ask(&own, "U1.2", "GND", json!({})).unwrap();
        assert_eq!(one["nh"], table["pads"][1]["nh"]);
    }

    #[test]
    fn the_way_goes_through_the_parts_that_somebody_names() {
        let own = board(&FOUR, &["In1.Cu"]);
        let far = ask(&own, "U1.2", "GND", json!({"through": "C2"})).unwrap();
        let near = ask(&own, "U1.2", "GND", json!({"through": ["C1"]})).unwrap();
        assert!(nh(&far) > nh(&near) + 1.0, "{far} {near}");
        // A resistor and a capacitor in a row, in any order.
        for parts in [["C4", "R1"], ["R1", "C4"]] {
            let row = ask(&own, "U1.3", "GND", json!({"through": parts})).unwrap();
            assert_eq!(row["through"].as_array().unwrap().len(), 2, "{row}");
        }
        // A capacitor asked about itself needs no name.
        let alone = ask(&own, "C2.1", "GND", json!({})).unwrap();
        assert_eq!(alone["through"], json!([{"part": "C2", "share": 1.0}]));
        // So does a clamp for several lines, but no chip.
        let mut clamp = own.clone();
        for shape in &mut clamp.shapes {
            if shape.reference.as_deref() == Some("U1") {
                shape.reference = Some("D1".into());
            }
        }
        let clamp = ask(&clamp, "D1.3", "GND", json!({})).unwrap();
        assert_eq!(clamp["through"], json!([{"part": "D1", "share": 1.0}]));
    }

    #[test]
    fn the_current_can_go_back_to_a_pad() {
        let own = board(&FOUR, &["In1.Cu"]);
        let to_plane = ask(&own, "U1.2", "GND", json!({"through": "C1"})).unwrap();
        let around = json!({"through": "C1", "to": "U1.1"});
        let around = ask(&own, "U1.2", "GND", around).unwrap();
        assert!(nh(&around) > nh(&to_plane), "{around} {to_plane}");
        assert_eq!(around["to"], "U1.1");
        // Without a plane there has to be such a pad, and copper to it.
        let bare = board(&FOUR, &[]);
        let err = ask(&bare, "U1.1", "GND", json!({})).unwrap_err();
        assert!(format!("{err:#}").contains("GND has no plane"), "{err:#}");
        let around = json!({"through": "C1", "to": "U1.1"});
        let err = ask(&bare, "U1.2", "GND", around).unwrap_err();
        assert_eq!(format!("{err:#}"), "U1.2: no copper leads to U1.1");
    }

    #[test]
    fn the_plane_of_two_layers_is_the_pour_on_the_other_side() {
        let own = board(&["F.Cu", "B.Cu"], &["F.Cu", "B.Cu"]);
        let below = ask(&own, "C1.1", "GND", json!({})).unwrap();
        assert_eq!(below["planes"], json!(["B.Cu"]));
        let four = board(&FOUR, &["In1.Cu"]);
        let closer = ask(&four, "C1.1", "GND", json!({})).unwrap();
        assert!(nh(&below) > nh(&closer), "{below} {closer}");
        let err = ask(&four, "C1.1", "GND", json!({"plane": "In2.Cu"})).unwrap_err();
        assert!(format!("{err:#}").ends_with("GND has no pour on In2.Cu"));
        let err = ask(&four, "C1.1", "GND", json!({"plane": "In9.Cu"})).unwrap_err();
        assert!(format!("{err:#}").contains("no copper layer In9.Cu"));
    }

    #[test]
    fn a_name_that_the_board_does_not_have_is_an_error() {
        let own = board(&FOUR, &["In1.Cu"]);
        for (from, net) in [("U1.4", "GND"), ("U9", "GND"), ("U1.1", "GDN")] {
            assert!(ask(&own, from, net, json!({})).is_err(), "{from} {net}");
        }
        let err = ask(&own, "U1", "GND", json!({"through": "C99"})).unwrap_err();
        assert!(err.to_string().contains("C99"), "{err}");
        // A chip has more ends than two.
        let err = ask(&own, "R1.2", "GND", json!({"through": "U1"})).unwrap_err();
        assert!(format!("{err:#}").contains("U1 is on 3 nets"), "{err:#}");
    }
}
