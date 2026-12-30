//! Whether the parts of the two boards have room between them, from their 3D models.

use anyhow::Result;
use pcbcraft_domain::geometry::{BarePlate, Point};
use pcbcraft_domain::names::natural;
use pcbcraft_domain::solid::{Meeting, Pose};

use super::super::validator::{some, Line};
use super::joint::{Board, Joint, Stacked};
use super::lines::{CAP, NAMED};
use super::Side;
use crate::ports::{Finding, SolidSource, TestStatus};
use crate::solids::{Between, Body, Pair};

/// What touches without a clearance is looked at all the same.
const LEAST_WITHIN_MM: f64 = 0.01;

/// None when nobody said how far the boards are apart.
pub(super) fn line(
    own: &Board,
    ignore: &[String],
    joint: &Joint,
    solids: &dyn SolidSource,
) -> Result<Option<Line>> {
    let Some(stacked) = &joint.stacked else {
        return Ok(None);
    };
    let (Some(standoff), Some(side)) = (joint.spec.standoff_mm, stacked.side) else {
        return Ok(None);
    };
    let place = &stacked.fit.place;
    let other = &stacked.board;
    let height = match (side, place.on_back) {
        (Side::Front, true) => standoff,
        (Side::Front, false) => standoff + other.thickness_mm,
        (Side::Back, true) => -own.thickness_mm - standoff - other.thickness_mm,
        (Side::Back, false) => -own.thickness_mm - standoff,
    };
    let least = joint.spec.clearance_mm;
    let found = Between::of(
        &own.scene(solids),
        &other.scene(solids),
        &Pose::at_height(place, height),
        &|from, to| is_judged(ignore, joint, stacked, from, to),
        least.max(LEAST_WITHIN_MM),
    )?;
    let findings = found.pairs.iter();
    let findings = findings.filter_map(|pair| touching(pair, &joint.name, least));
    let (own_plate, other_plate) = (plate(own), plate(other));
    let [own_without, other_without] = &found.without_model;
    let own_open = unseen(own, own_without, |at| {
        other_plate.has(place.in_footprint(at))
    });
    let other_open = unseen(other, other_without, |at| own_plate.has(place.on_board(at)));
    let open = [(own_open, "this board"), (other_open, joint.name.as_str())];
    let notes = open.into_iter().filter(|(parts, _)| !parts.is_empty());
    let notes = notes.map(|(parts, board)| {
        let parts = some(&parts, NAMED);
        format!("without a 3D model on {board}, so not looked at: {parts}")
    });
    Ok(Some(Line {
        notes: notes.collect(),
        ..Line::from_findings("clearance", findings.collect(), CAP)
    }))
}

fn plate(board: &Board) -> BarePlate<'_> {
    BarePlate::of(&board.geometry, board.thickness_mm)
}

/// Two connectors go into each other, and their pins through both boards.
fn is_judged(ignore: &[String], joint: &Joint, stacked: &Stacked, from: &Body, to: &Body) -> bool {
    fn part(body: &Body) -> Option<&String> {
        match body {
            Body::Part(name) | Body::Pin(name, _) => Some(name),
            Body::Board | Body::Case(_) => None,
        }
    }
    let (from, to) = (part(from), part(to));
    let mates = &stacked.mates;
    let is_own_mate = mates.iter().any(|mate| Some(&mate.own.reference) == from);
    let is_other_mate = mates.iter().any(|mate| Some(&mate.other.reference) == to);
    let is_ignored = from.is_some_and(|from| ignore.contains(from))
        || to.is_some_and(|to| joint.spec.ignore.contains(to));
    let is_connector = match (from, to) {
        (Some(_), Some(_)) => is_own_mate && is_other_mate,
        // The other one of a pair is a bare board. Two of these never meet.
        (None, None) => true,
        _ => is_own_mate || is_other_mate,
    };
    !is_ignored && !is_connector
}

/// Parts without a model that lie over the other board. What nobody buys, such as a
/// jumper of solder or a pad for a wire, has no body.
fn unseen(board: &Board, without: &[String], is_over: impl Fn(Point) -> bool) -> Vec<String> {
    let parts = board.parts.iter().filter(|part| {
        let is_bought = part.is_in_bom && !part.is_unfitted && part.pads.len() > 1;
        is_bought && without.contains(&part.reference) && is_over(part.place.at)
    });
    let mut parts: Vec<String> = parts.map(|part| part.reference.clone()).collect();
    parts.sort_by_cached_key(|name| natural(name));
    parts
}

fn touching(pair: &Pair, name: &str, least: f64) -> Option<Finding> {
    let Meeting {
        distance_mm,
        depth_mm,
        at,
        ..
    } = pair.meeting;
    let is_through = pair.meeting.is_through();
    if !is_through && distance_mm >= least {
        return None;
    }
    let to = match &pair.to {
        Body::Board => name.to_string(),
        part => format!("{part} of {name}"),
    };
    let from = match &pair.from {
        Body::Board => "this board".to_string(),
        part => part.to_string(),
    };
    let text = match is_through {
        true => format!("{from} goes {depth_mm:.2} mm into {to}"),
        false => format!("{from} is {distance_mm:.2} mm from {to}, less than {least:.2} mm"),
    };
    let finding = Finding::new(TestStatus::Failed, text)
        .at(at[0].flat())
        .measured(distance_mm, least, "mm");
    let finding = match &pair.from {
        Body::Part(part) | Body::Pin(part, _) => finding.part(part),
        _ => finding,
    };
    Some(match &pair.to {
        Body::Part(part) | Body::Pin(part, _) => finding.other_part(part),
        _ => finding,
    })
}
