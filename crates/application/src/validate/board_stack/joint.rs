//! What is plugged into what: the pins of this board, and what each of them meets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::{BoardGeometry, Point};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::net::roles::{is_ground, leaf};
use pcbcraft_domain::stack::{Boards, Connector, Contact, Doubt, Fit, Mate, Nets};

use super::super::attributes::is_mounting_hole;
use super::super::emc::{is_called_connector, is_external_footprint};
use super::super::validator::some;
use super::{BoardSpec, Checked, Connectors, Pins, Side};
use crate::ports::{BoardSource, SolidSource};
use crate::solids::Scene;

/// Connectors named in one message.
const NAMED: usize = 8;

/// One board as its files have it.
pub(super) struct Board {
    pub project: PathBuf,
    pub parts: Arc<Vec<Footprint>>,
    pub geometry: Arc<BoardGeometry>,
    pub thickness_mm: f64,
}

/// This board and one that is plugged into it.
pub(super) struct Joint<'a> {
    pub name: String,
    pub spec: &'a BoardSpec,
    pub known: BTreeMap<String, Vec<String>>,
    pub pins: Vec<Pin>,
    /// None for a module: nobody knows how it looks.
    pub stacked: Option<Stacked>,
}

/// A pin of this board, and the one of the other board that it meets.
pub(super) struct Pin {
    /// The number of its connectors in [`Stacked::mates`].
    pub mate: usize,
    pub reference: String,
    pub own: Contact,
    pub other_reference: String,
    pub other: Contact,
}

/// The other board where it lies on this one.
pub(super) struct Stacked {
    pub board: Board,
    pub mates: Vec<Mate>,
    pub fit: Fit,
    /// The side of this board that the other one is on. None when the connectors
    /// are on both and nobody said it.
    pub side: Option<Side>,
    /// More connectors would lie on each other when the other board were turned
    /// over, against what the file says.
    pub is_wrong_way: bool,
    /// The connectors that lie on their boards. The other board stands on this one
    /// then, or is beside it, and nothing but the pins can be compared.
    pub lying: Vec<String>,
}

/// A part that is only a hole for a screw.
pub(super) struct Hole<'a> {
    pub part: &'a Footprint,
    pub at: Point,
    pub width: f64,
}

impl Board {
    pub fn read(project: &str, boards: &dyn BoardSource) -> Result<Self> {
        let project = Path::new(project);
        Ok(Self {
            project: project.into(),
            parts: boards.footprints(project)?,
            geometry: boards.load(project)?,
            thickness_mm: boards.facts(project)?.thickness(),
        })
    }

    fn part(&self, name: &str) -> Result<&Footprint, String> {
        let part = self.parts.iter().find(|part| part.reference == name);
        part.ok_or_else(|| {
            let known = self.parts.iter().map(|part| part.reference.as_str());
            unknown("part", name, &known.collect::<Vec<&str>>())
        })
    }

    pub fn has_ground(&self) -> bool {
        let mut pads = self.parts.iter().flat_map(|part| &part.pads);
        pads.any(|pad| pad.net.as_deref().is_some_and(is_ground))
    }

    /// Parts under `ignore` that the board does not have.
    pub fn unknown_ignored(&self, names: &[String]) -> Vec<String> {
        let wrong = names.iter().filter_map(|name| self.part(name).err());
        wrong.map(|text| format!("ignore: {text}")).collect()
    }

    pub fn scene<'s>(&'s self, solids: &'s dyn SolidSource) -> Scene<'s> {
        Scene {
            project: &self.project,
            board: &self.geometry,
            parts: &self.parts,
            thickness_mm: self.thickness_mm,
            solids,
        }
    }

    pub fn holes(&self) -> Vec<Hole<'_>> {
        let parts = self.parts.iter();
        let parts = parts.filter(|part| is_mounting_hole(&part.id) || part.is_screw_hole());
        let holes = parts.filter_map(|part| {
            let hole = part.screw_holes().into_iter().next()?;
            Some(Hole {
                part,
                at: hole.at,
                width: hole.width,
            })
        });
        holes.collect()
    }
}

impl<'a> Joint<'a> {
    /// The joint, or what is wrong in the file.
    pub fn of(
        own: &Board,
        spec: &'a BoardSpec,
        name: String,
        boards: &dyn BoardSource,
    ) -> Result<Checked<Self>> {
        let known = spec.nets.iter();
        let known = known.map(|(own, others)| (own.clone(), others.all()));
        let mut joint = Self {
            name,
            spec,
            known: known.collect(),
            pins: Vec::new(),
            stacked: None,
        };
        let problems = match (&spec.project, &spec.pins) {
            (Some(project), None) => {
                let other = Board::read(project, boards)?;
                joint.stack(own, other)
            }
            (None, Some(pins)) => joint.plug(own, pins),
            _ => vec!["say either project or pins: a board, or the pins of a module".into()],
        };
        if !problems.is_empty() {
            return Ok(Err(problems));
        }
        let wrong = joint.unknown_nets(own);
        Ok(match wrong.is_empty() {
            true => Ok(joint),
            false => Err(wrong),
        })
    }

    fn unknown_nets(&self, own: &Board) -> Vec<String> {
        let all = |parts: &[Footprint]| -> BTreeSet<String> {
            let pads = parts.iter().flat_map(|part| &part.pads);
            pads.filter_map(|pad| pad.net.clone()).collect()
        };
        let own_nets = all(&own.parts);
        let other_nets = match &self.stacked {
            Some(stacked) => all(&stacked.board.parts),
            None => self.pins.iter().map(|pin| pin.other.net.clone()).collect(),
        };
        let wrong = |name: &String, nets: &BTreeSet<String>| {
            let is_known = nets.iter().any(|net| net == name || leaf(net) == name);
            let nets: Vec<&str> = nets.iter().map(String::as_str).collect();
            (!is_known).then(|| format!("nets: {}", unknown("net", name, &nets)))
        };
        let own_wrong = self.known.keys().filter_map(|name| wrong(name, &own_nets));
        let others = self.known.values().flatten();
        let others_wrong = others.filter_map(|name| wrong(name, &other_nets));
        own_wrong.chain(others_wrong).collect()
    }

    /// The nets of all pins that meet.
    pub fn nets(&self) -> Nets<'_> {
        let pairs = self.pins.iter();
        Nets {
            pairs: pairs
                .map(|pin| (pin.own.net.as_str(), pin.other.net.as_str()))
                .collect(),
            known: &self.known,
            are_functions: self.stacked.is_none(),
        }
    }

    /// A module: a name for each pad of the connectors of this board.
    fn plug(&mut self, own: &Board, pins: &BTreeMap<String, Pins>) -> Vec<String> {
        let mut problems = Vec::new();
        for (index, (reference, pins)) in pins.iter().enumerate() {
            let part = match own.part(reference) {
                Ok(part) => part,
                Err(wrong) => {
                    problems.push(format!("pins: {wrong}"));
                    continue;
                }
            };
            let connector = Connector::of(part);
            let pads = connector.contacts.iter();
            let mut numbers: Vec<&str> = pads.map(|own| own.number.as_str()).collect();
            numbers.dedup();
            let named: BTreeMap<&str, &str> = match pins {
                Pins::InOrder(names) if names.len() > numbers.len() => {
                    problems.push(format!(
                        "pins: {reference} has {} pads, and there are {} names",
                        numbers.len(),
                        names.len()
                    ));
                    continue;
                }
                Pins::InOrder(names) => {
                    let names = names.iter().map(|name| name.as_deref().unwrap_or_default());
                    numbers.iter().copied().zip(names).collect()
                }
                Pins::ByNumber(names) => {
                    let names = names.iter();
                    names
                        .map(|(pad, name)| (pad.as_str(), name.as_str()))
                        .collect()
                }
            };
            let wrong = named.keys().filter(|pad| !numbers.contains(*pad));
            problems.extend(wrong.map(|pad| {
                let kind = format!("pad of {reference}");
                format!("pins: {}", unknown(&kind, pad, &numbers))
            }));
            let pads = connector.contacts.iter();
            self.pins.extend(pads.filter_map(|own| {
                let name = named.get(own.number.as_str())?;
                Some(Pin {
                    mate: index,
                    reference: reference.clone(),
                    other_reference: reference.clone(),
                    other: Contact {
                        net: name.to_string(),
                        ..own.clone()
                    },
                    own: own.clone(),
                })
            }));
        }
        problems
    }

    /// A board of its own: the connectors say how it lies, and that says which pins
    /// meet.
    fn stack(&mut self, own: &Board, other: Board) -> Vec<String> {
        let mut problems = other.unknown_ignored(&self.spec.ignore);
        let mates = match self.mates(own, &other) {
            Ok(mates) => mates,
            Err(wrong) => {
                problems.extend(wrong);
                return problems;
            }
        };
        let holes =
            |board: &Board| -> Vec<Point> { board.holes().iter().map(|hole| hole.at).collect() };
        let nets = self.nets_of(&[]);
        let boards = Boards {
            mates: &mates,
            own_holes: &holes(own),
            other_holes: &holes(&other),
            agree: &|own, other| nets.agree(own, other),
        };
        let faces = self.spec.faces;
        let fit = match boards.fit(faces.map(|[own, other]| own == other)) {
            Ok(fit) => fit,
            Err(doubt) => {
                problems.push(asked(doubt, &mates));
                return problems;
            }
        };
        let turned = boards.fit(Some(!fit.place.on_back));
        let is_wrong_way = turned.is_ok_and(|turned| turned.is_better(&fit));
        let side = side(faces, &mates, &fit);
        let lying = mates.iter().filter(|mate| {
            let own = own.part(&mate.own.reference).ok();
            let parts = own
                .into_iter()
                .chain(other.part(&mate.other.reference).ok());
            parts.into_iter().any(|part| is_lying(&part.id))
        });
        // Whoever knows the distance between the boards knows that they are parallel.
        let lying = lying.filter(|_| self.spec.standoff_mm.is_none());
        let lying: Vec<String> = lying.map(|mate| mate.own.reference.clone()).collect();
        if self.spec.standoff_mm.is_some() && side.is_none() {
            problems.push(
                "standoffMm needs faces: the connectors are on both sides of this board, so \
                 nobody knows on which one the other board is"
                    .into(),
            );
        }
        for (index, (mate, met)) in mates.iter().zip(&fit.mates).enumerate() {
            self.pins.extend(met.pairs.iter().map(|(own, other)| Pin {
                mate: index,
                reference: mate.own.reference.clone(),
                own: mate.own.contacts[*own].clone(),
                other_reference: mate.other.reference.clone(),
                other: mate.other.contacts[*other].clone(),
            }));
        }
        self.stacked = Some(Stacked {
            board: other,
            mates,
            fit,
            side,
            is_wrong_way,
            lying,
        });
        problems
    }

    fn nets_of<'n>(&'n self, pairs: &[(&'n str, &'n str)]) -> Nets<'n> {
        Nets {
            pairs: pairs.to_vec(),
            known: &self.known,
            are_functions: false,
        }
    }

    fn mates(&self, own: &Board, other: &Board) -> Checked<Vec<Mate>> {
        let pairs: Vec<(&str, &str)> = match &self.spec.connectors {
            Some(Connectors::Same(names)) => names
                .iter()
                .map(|name| (name.as_str(), name.as_str()))
                .collect(),
            Some(Connectors::Pairs(pairs)) => {
                let pairs = pairs.iter();
                pairs
                    .map(|(own, other)| (own.as_str(), other.as_str()))
                    .collect()
            }
            None => shared(own, other),
        };
        if pairs.is_empty() {
            return Err(vec![
                "say in connectors which ones go into each other: no connector has the same name \
                 and the same pads on both boards"
                    .into(),
            ]);
        }
        let mut mates = Vec::new();
        let mut problems = Vec::new();
        for (one, two) in pairs {
            match (own.part(one), other.part(two)) {
                (Ok(one), Ok(two)) => mates.push(Mate {
                    own: Connector::of(one),
                    other: Connector::of(two),
                }),
                (one, two) => {
                    let wrong = [one.err(), two.err()].into_iter().flatten();
                    problems.extend(wrong.map(|text| format!("connectors: {text}")));
                }
            }
        }
        match problems.is_empty() {
            true => Ok(mates),
            false => Err(problems),
        }
    }
}

/// The connectors that have the same name and the same pads on both boards. Whoever
/// draws two boards for each other calls them so. A socket for a cable goes into no
/// board, though many boards have one with the same name.
fn shared<'b>(own: &'b Board, other: &Board) -> Vec<(&'b str, &'b str)> {
    let pads = |part: &Footprint| -> BTreeSet<String> {
        let pads = Connector::of(part).contacts.into_iter();
        pads.map(|pad| pad.number).collect()
    };
    let parts = own.parts.iter().filter(|part| {
        let name = part.reference.as_str();
        let own_pads = pads(part);
        let other = other.part(name).ok();
        is_called_connector(name, &part.id)
            && !is_external_footprint(&part.id)
            && own_pads.len() > 1
            && other.is_some_and(|other| pads(other) == own_pads)
    });
    let mut names: Vec<&str> = parts.map(|part| part.reference.as_str()).collect();
    names.sort_by_cached_key(|name| natural(name));
    names.into_iter().map(|name| (name, name)).collect()
}

/// Whether the pins of a connector go in along the board.
fn is_lying(footprint: &str) -> bool {
    let name = footprint.to_ascii_uppercase();
    let words = ["HORIZONTAL", "RIGHTANGLE", "RIGHT_ANGLE", "RIGHT-ANGLE"];
    words.iter().any(|word| name.contains(word))
}

/// On which side of this board the other one is.
fn side(faces: Option<[Side; 2]>, mates: &[Mate], fit: &Fit) -> Option<Side> {
    if let Some([own, _]) = faces {
        return Some(own);
    }
    // Pins that go through a board can be soldered from the other side, and then the
    // side in the board file says nothing.
    let first = mates.first()?.own.on_back;
    let is_sure = |mate: &Mate| {
        let is_turned_over = mate.own.on_back == mate.other.on_back;
        mate.own.on_back == first && is_turned_over == fit.place.on_back
    };
    mates.iter().all(is_sure).then_some(Side::of(first))
}

/// What the author of the file has to say, and why the boards do not.
fn asked(doubt: Doubt, mates: &[Mate]) -> String {
    let names: Vec<String> = mates
        .iter()
        .map(|mate| mate.own.reference.clone())
        .collect();
    let names = some(&names, NAMED);
    let how = "Write in faces which side of this board and which one of the other board are \
               inside, such as [\"front\", \"back\"]";
    match doubt {
        Doubt::Either => format!("nobody can tell from {names} how the boards lie. {how}"),
        Doubt::Sides => {
            let mate = &mates[0];
            let (own, other) = (Side::of(mate.own.on_back), Side::of(mate.other.on_back));
            let (own, other) = (own.word(), other.word());
            format!(
                "{names} on the {own} of this board and on the {other} of the other one are \
                 plugged together when these sides face each other, and then the wrong pins meet. \
                 They only fit when the pins go through one of the boards. {how}"
            )
        }
    }
}
