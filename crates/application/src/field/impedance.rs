//! The impedance of the tracks of a net, from cuts across them.

use std::collections::BTreeMap;
use std::thread;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::field::{places, Cut, Impedance, Place, Stack};
use pcbcraft_domain::geometry::{distance, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{short, Left, Plate, MASK_AND_SIDES};
use crate::ports::FieldSolver;
use crate::workers::{processors, side_by_side};

/// How often to look at what is around a track.
const STEP_MM: f64 = 1.0;
/// Different cuts to calculate, those with the most track first.
const SECTIONS: usize = 8;
const MOST_SECTIONS: usize = 40;
/// Cuts to calculate at once. Each keeps two processors busy.
const AT_ONCE: usize = 4;
/// Pieces this near to each other are one stretch. At a corner they are nearer
/// than one step, and with one between them that is in order they are farther.
const NEXT_MM: f64 = 1.5 * STEP_MM;
const NO_TIME: &str = "there was no time left for the field";
/// Of light, in millimetres per picosecond.
const LIGHT: f64 = 0.299_792_458;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpedanceArgs {
    #[serde(default)]
    sections: Option<usize>,
}

/// Which of the different cuts of a line are calculated: those with the most
/// track first, until one of the two is reached.
#[derive(Debug, Clone, Copy)]
pub struct Depth {
    sections: usize,
    /// Of the length that has a cut.
    share: f64,
}

impl Depth {
    /// Says about what a line has.
    pub const FEW: Self = Self {
        sections: SECTIONS,
        share: 0.9,
    };
    /// What is left out does not change the number by much: many short ends, each
    /// with a cut of its own.
    pub const MOST: Self = Self {
        sections: MOST_SECTIONS,
        share: 0.9,
    };
}

/// Pieces of track with the same cut.
struct Section {
    cut: Cut,
    /// The middle of each piece, and how long it is.
    pieces: Vec<(Place, f64)>,
    length: f64,
}

/// The tracks of a net, or of a pair, as cuts across them.
struct Line {
    /// Those with the most track first.
    sections: Vec<Section>,
    /// How many of them are calculated.
    wanted: usize,
    /// Without the partner beside it, or without any other copper near.
    alone: f64,
    /// In pads and corners.
    wider: f64,
    arcs: f64,
}

impl Line {
    fn of(plate: Plate, stack: &Stack, net: &str, partner: Option<&str>) -> Result<Self> {
        for net in [Some(net), partner].into_iter().flatten() {
            plate.board.known_net(net)?;
        }
        ensure!(partner != Some(net), "a pair takes two different nets");
        let (places, arcs) = places(plate.board, stack, net, STEP_MM);
        ensure!(!places.is_empty(), "{net} has no straight tracks");

        let mut sections: BTreeMap<String, Section> = BTreeMap::new();
        let (mut alone, mut wider) = (0.0, 0.0);
        for (place, length) in places {
            let Some(cut) = Cut::across(plate.board, stack, place, net, partner) else {
                alone += length;
                continue;
            };
            if cut.is_wider(place) {
                wider += length;
                continue;
            }
            let section = sections.entry(cut.key()).or_insert(Section {
                cut,
                pieces: Vec::new(),
                length: 0.0,
            });
            section.pieces.push((place, length));
            section.length += length;
        }
        if sections.is_empty() {
            ensure!(
                wider == 0.0,
                "{net} has no track that is longer than its pads"
            );
            match partner {
                Some(partner) => bail!("no track of {partner} runs beside {net} on the same layer"),
                None => {
                    bail!("there is no other copper near {net}, so its tracks have no impedance")
                }
            }
        }
        let mut sections: Vec<Section> = sections.into_values().collect();
        sections.sort_by(|a, b| b.length.total_cmp(&a.length));
        Ok(Self {
            wanted: sections.len(),
            sections,
            alone,
            wider,
            arcs,
        })
    }

    fn take(&mut self, depth: Depth) {
        let whole = length(&self.sections);
        let mut reached = 0.0;
        let enough = self.sections.iter().take(depth.sections);
        let enough = enough.take_while(|own| {
            let is_wanted = reached < depth.share * whole;
            reached += own.length;
            is_wanted
        });
        self.wanted = enough.count();
    }

    /// The cuts that are calculated, and the others.
    fn parts(&self) -> (&[Section], &[Section]) {
        self.sections.split_at(self.wanted)
    }

    /// Of the cuts that are calculated.
    fn solved(&self) -> f64 {
        length(self.parts().0)
    }

    /// Each cut counts as much as it has track.
    fn mean(&self, found: &[Impedance], of: impl Fn(&Impedance) -> f64) -> f64 {
        let all = self.parts().0.iter().zip(found);
        all.map(|(section, own)| of(own) * section.length)
            .sum::<f64>()
            / self.solved()
    }

    fn routed(&self, plate: Plate, stack: &Stack, found: &[Impedance]) -> Routed {
        let [lowest, highest] = range(found);
        let usual = &self.sections[0];
        let layer = |index: usize| plate.board.copper_layers[index].clone();
        let planes = usual.cut.references(stack).into_iter().map(layer);
        let solved = self.parts().0.iter().zip(found);
        let pieces = solved.flat_map(|(section, own)| {
            let pieces = section.pieces.iter();
            pieces.map(|(place, length)| Piece {
                at: place.at,
                layer: layer(place.layer),
                length: *length,
                ohms: own.ohms,
            })
        });
        Routed {
            ohms: self.mean(found, |own| own.ohms),
            lowest,
            highest,
            length: self.solved(),
            skipped: length(self.parts().1),
            whole: length(&self.sections) + self.alone + self.wider + self.arcs,
            at: usual.pieces[0].0.at,
            layer: layer(usual.cut.layer),
            width: usual.cut.width(),
            gap: usual.cut.between().unwrap_or(0.0),
            planes: planes.collect(),
            pieces: pieces.collect(),
        }
    }
}

/// How much track has one of these cuts.
fn length(sections: &[Section]) -> f64 {
    sections.iter().map(|own| own.length).sum()
}

/// The lowest and the highest.
fn range(found: &[Impedance]) -> [f64; 2] {
    let ohms = found.iter().map(|own| own.ohms);
    [
        ohms.clone().fold(f64::INFINITY, f64::min),
        ohms.fold(0.0, f64::max),
    ]
}

/// Of one net against the copper around it, or between two.
pub fn impedance(
    solver: &dyn FieldSolver,
    plate: Plate,
    net: &str,
    partner: Option<&str>,
    args: &ImpedanceArgs,
    left: Left,
) -> Result<Value> {
    let most = args.sections.unwrap_or(SECTIONS);
    ensure!(
        (1..=MOST_SECTIONS).contains(&most),
        "sections is from 1 to {MOST_SECTIONS}"
    );
    let stack = plate.stack()?.known()?;
    let depth = Depth {
        sections: most,
        share: 1.0,
    };
    let mut line = Line::of(plate, &stack, net, partner)?;
    line.take(depth);
    let (sections, others) = line.parts();
    let cuts: Vec<&Cut> = sections.iter().map(|own| &own.cut).collect();
    let found = solve_all(solver, &stack, &cuts, left);
    let found: Vec<Impedance> = found.into_iter().collect::<Result<_>>()?;

    let delay = |own: &Impedance| own.epsilon.sqrt() / LIGHT;
    let rows = sections.iter().zip(&found).map(|(section, own)| {
        let layer = |index: usize| plate.board.copper_layers[index].as_str();
        let cut = &section.cut;
        let at = section.pieces[0].0.at;
        let planes = cut.references(&stack);
        let mut row = json!({
            "ohms": short(own.ohms),
            "lengthMm": short(section.length),
            "layer": layer(cut.layer),
            "widthMm": short(cut.width()),
            "planes": planes.iter().map(|index| layer(*index)).collect::<Vec<_>>(),
            "nearestCopperMm": short(cut.gap),
            "epsilonEff": short(own.epsilon),
            "at": [short(at.x), short(at.y)],
        });
        if let Some(gap) = cut.between() {
            row["gapMm"] = json!(short(gap));
        }
        row
    });
    let rows: Vec<Value> = rows.collect();

    let nets: Vec<&str> = [Some(net), partner].into_iter().flatten().collect();
    let Line {
        alone, wider, arcs, ..
    } = line;
    let skipped = length(others);
    let mut gaps = plate.gaps(&stack, &[]);
    gaps.push(MASK_AND_SIDES.into());
    gaps.push("vias; and other tracks count as grounded copper".into());
    gaps.push(format!(
        "gaps in the planes that are shorter than {STEP_MM} mm along the track, because they fall between two cuts"
    ));
    if arcs > 0.0 {
        gaps.push(format!("arcs, {} mm of {net}", short(arcs)));
    }
    if wider > 0.0 {
        gaps.push(format!("{} mm of {net} in pads and corners", short(wider)));
    }
    if alone > 0.0 {
        let why = match partner {
            Some(partner) => format!("where {partner} is not beside it"),
            None => "with no other copper near".into(),
        };
        gaps.push(format!("{} mm of {net} {why}", short(alone)));
    }
    if skipped > 0.0 {
        gaps.push(format!(
            "{} mm in {} other sections; pass sections for more than {most}",
            short(skipped),
            others.len()
        ));
    }
    let [lowest, highest] = range(&found);
    Ok(json!({
        "nets": nets,
        "kind": if partner.is_some() { "differential" } else { "single" },
        "ohms": short(line.mean(&found, |own| own.ohms)),
        "minOhms": short(lowest),
        "maxOhms": short(highest),
        "lengthMm": short(line.solved() + skipped + alone + wider + arcs),
        "psPerMm": short(line.mean(&found, delay)),
        "sections": rows,
        "leftOut": gaps,
    }))
}

/// The impedance between two nets, for a test that asks about many pairs.
#[derive(Debug, Clone, PartialEq)]
pub struct Routed {
    /// Each piece of the line counts as much as it is long.
    pub ohms: f64,
    pub lowest: f64,
    pub highest: f64,
    /// How much of the line was calculated.
    pub length: f64,
    /// How much was not, because it has other cuts.
    pub skipped: f64,
    /// All of the line, also arcs, and where the partner is not beside it.
    pub whole: f64,
    /// Where and what most of the line is.
    pub at: Point,
    pub layer: String,
    pub width: f64,
    pub gap: f64,
    pub planes: Vec<String>,
    /// All that was calculated.
    pieces: Vec<Piece>,
}

/// A millimetre of a line, or less.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    at: Point,
    layer: String,
    length: f64,
    ohms: f64,
}

/// Pieces of a line one behind the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub ohms: f64,
    pub length: f64,
    /// About its middle.
    pub at: Point,
    pub layer: String,
}

impl Routed {
    /// The longest stretch that is below the two limits all along, or above them.
    pub fn longest_outside(&self, [low, high]: [f64; 2]) -> Option<Stretch> {
        let is_low = |own: &&Piece| own.ohms < low;
        let is_high = |own: &&Piece| own.ohms > high;
        let low = stretches(self.pieces.iter().filter(is_low).collect());
        let high = stretches(self.pieces.iter().filter(is_high).collect());
        let all = low.into_iter().chain(high);
        all.max_by(|one, other| one.length.total_cmp(&other.length))
    }
}

/// The pieces in groups that hang together.
fn stretches(mut left: Vec<&Piece>) -> Vec<Stretch> {
    let mut found = Vec::new();
    while let Some(first) = left.pop() {
        let mut own = vec![first];
        let mut done = 0;
        while let Some(piece) = own.get(done) {
            let is_next = |other: &&Piece| distance(other.at, piece.at) <= NEXT_MM;
            let (next, others) = left.into_iter().partition(is_next);
            left = others;
            own.extend::<Vec<&Piece>>(next);
            done += 1;
        }
        let length: f64 = own.iter().map(|piece| piece.length).sum();
        let mean = |of: fn(&Piece) -> f64| {
            let all = own.iter().map(|piece| of(piece) * piece.length);
            all.sum::<f64>() / length
        };
        let middle = Point::new(mean(|own| own.at.x), mean(|own| own.at.y));
        let away = |piece: &Piece| distance(piece.at, middle);
        let nearest = own.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
        let nearest = nearest.unwrap_or(&first);
        found.push(Stretch {
            ohms: mean(|own| own.ohms),
            length,
            at: nearest.at,
            layer: nearest.layer.clone(),
        });
    }
    found
}

/// Why there is no number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAnswer {
    /// The two do not run beside each other, or have no tracks.
    NoLine(String),
    /// The program gave no answer, or not in time.
    NotSolved(String),
}

/// The impedance of many pairs of one board. A cut that several of them have is
/// calculated once, and stays known for the next question.
pub struct PairFields<'a> {
    solver: &'a dyn FieldSolver,
    plate: Plate<'a>,
    stack: Stack,
    left: Left<'a>,
    lines: BTreeMap<[String; 2], Result<Line, NoAnswer>>,
    /// By the key of the cut.
    known: BTreeMap<String, Result<Impedance, String>>,
}

impl<'a> PairFields<'a> {
    pub fn new(solver: &'a dyn FieldSolver, plate: Plate<'a>, left: Left<'a>) -> Result<Self> {
        Ok(Self {
            solver,
            plate,
            stack: plate.stack()?.known()?,
            left,
            lines: BTreeMap::new(),
            known: BTreeMap::new(),
        })
    }

    pub fn of(&mut self, pairs: &[[&str; 2]], depth: Depth) -> Vec<Result<Routed, NoAnswer>> {
        self.find_lines(pairs);
        for pair in pairs {
            if let Some(Ok(line)) = self.lines.get_mut(&pair.map(String::from)) {
                line.take(depth);
            }
        }
        let lines = pairs
            .iter()
            .map(|pair| &self.lines[&pair.map(String::from)]);
        let lines: Vec<&Result<Line, NoAnswer>> = lines.collect();
        // Pair by pair, so that some are complete when the time runs out.
        let (mut keys, mut cuts) = (Vec::new(), Vec::new());
        let chosen = lines.iter().filter_map(|line| line.as_ref().ok());
        for section in chosen.flat_map(|line| line.parts().0) {
            let key = section.cut.key();
            if !self.known.contains_key(&key) && !keys.contains(&key) {
                keys.push(key);
                cuts.push(&section.cut);
            }
        }
        let found = solve_all(self.solver, &self.stack, &cuts, self.left).into_iter();
        let found = found.map(|own| own.map_err(|err| format!("{err:#}")));
        self.known.extend(keys.into_iter().zip(found));
        let answers = lines.into_iter().map(|line| {
            let line = line.as_ref().map_err(Clone::clone)?;
            let own = line.parts().0.iter().map(|own| &self.known[&own.cut.key()]);
            let own: Result<Vec<Impedance>, String> = own.cloned().collect();
            let own = own.map_err(NoAnswer::NotSolved)?;
            Ok(line.routed(self.plate, &self.stack, &own))
        });
        answers.collect()
    }

    /// The cuts across lines that are not known yet. On a large board that takes
    /// long as well, so what is left after half of the time goes without.
    fn find_lines(&mut self, pairs: &[[&str; 2]]) {
        let is_new = |pair: &&[&str; 2]| !self.lines.contains_key(&pair.map(String::from));
        let new: Vec<[&str; 2]> = pairs.iter().filter(is_new).copied().collect();
        let half = (self.left)() / 2;
        let found = side_by_side(&new, processors(), |[net, partner]| {
            if (self.left)() <= half {
                return Err(NoAnswer::NotSolved(NO_TIME.into()));
            }
            let line = Line::of(self.plate, &self.stack, net, Some(partner));
            line.map_err(|err| NoAnswer::NoLine(format!("{err:#}")))
        });
        let new = new.into_iter().map(|pair| pair.map(String::from));
        self.lines.extend(new.zip(found));
    }
}

/// Each of the cuts, some of them at the same time.
fn solve_all(
    solver: &dyn FieldSolver,
    stack: &Stack,
    cuts: &[&Cut],
    left: Left,
) -> Vec<Result<Impedance>> {
    let workers = (processors() / 2).clamp(1, AT_ONCE);
    side_by_side(cuts, workers, |cut| solve(solver, stack, cut, left))
}

/// Two fields: with the insulation, and in a vacuum. They do not wait for each
/// other.
pub(super) fn solve(
    solver: &dyn FieldSolver,
    stack: &Stack,
    cut: &Cut,
    left: Left,
) -> Result<Impedance> {
    let limit = left();
    ensure!(!limit.is_zero(), NO_TIME);
    let questions = cut.questions(stack);
    let (filled, empty) = thread::scope(|scope| {
        let other = scope.spawn(|| solver.solve(&questions[1], limit));
        let own = solver.solve(&questions[0], limit);
        (own, other.join().expect("the solver does not panic"))
    });
    Ok(cut.impedance(&questions, [&filled?, &empty?]))
}
