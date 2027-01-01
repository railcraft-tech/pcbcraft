//! One JSON type per electrical check. `pcbcraft tests init defaults` does not write these files; `pcbcraft tests init type` does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::circuit::{read_written, Unit};
use pcbcraft_domain::electrical::{
    band, divider_span, format_si, parallel_resistance, passive_kind, series_capacitance,
    series_resistance, tau_span, value_within, worst_delta, worst_power, Kind, Span, Tolerance,
};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net::{Component, NetGraph};
use pcbcraft_domain::parts::{
    attribute_quantity, fallback_numbers, parse_quantity, tolerance_window, Dimension, PartRecord,
    Supplier,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::validator::Line;
use crate::ports::{Finding, NetGraphSource, NoResult, PartCards};

mod catalog_value;
mod divider;
mod parallel_passives;
mod resistor_power;
mod series_passives;
mod time_constant;
mod voltage_rating;

pub use catalog_value::CatalogValue;
pub use divider::Divider;
pub use parallel_passives::ParallelPassives;
pub use resistor_power::ResistorPower;
pub use series_passives::SeriesPassives;
pub use time_constant::TimeConstant;
pub use voltage_rating::VoltageRating;

#[derive(Deserialize)]
struct ProjectSpec {
    project: String,
}

#[derive(Deserialize)]
struct Bound {
    min: String,
    max: String,
}

#[derive(Deserialize)]
struct PowerSpec {
    project: String,
    rails: BTreeMap<String, Bound>,
    #[serde(default = "two", rename = "powerHeadroom")]
    power_headroom: f64,
    #[serde(default)]
    headrooms: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
struct VoltageSpec {
    project: String,
    rails: BTreeMap<String, Bound>,
    #[serde(default = "two", rename = "voltageHeadroom")]
    voltage_headroom: f64,
    #[serde(default)]
    headrooms: BTreeMap<String, f64>,
}

/// How many times what it gets a part has to stand.
struct Headroom {
    usual: f64,
    /// For single parts, by reference.
    own: BTreeMap<String, f64>,
}

impl Headroom {
    /// One part against its rating.
    fn judged(&self, part: &Facts, used: f64, rating: f64, dimension: Dimension) -> Line {
        let own = self.own.get(&part.reference);
        let headroom = own.copied().unwrap_or(self.usual);
        let name = format!("{} {}", part.reference, format_si(used, dimension));
        let mut line = if used <= rating / headroom + 1e-12 {
            Line::passed(&name, Vec::new())
        } else {
            let text = format!(
                "{} at headroom {} exceeds the {} rating",
                format_si(used, dimension),
                trim_number(headroom),
                format_si(rating, dimension)
            );
            failed(&name, text)
        };
        if own.is_some() {
            line.notes.push(format!(
                "its own headroom is {}, and that of the others {}",
                trim_number(headroom),
                trim_number(self.usual)
            ));
        }
        line
    }
}

#[derive(Deserialize)]
struct DividerSpec {
    project: String,
    rails: BTreeMap<String, Bound>,
    #[serde(default)]
    expect: BTreeMap<String, Bound>,
}

#[derive(Deserialize)]
struct ExpectSpec {
    project: String,
    #[serde(default)]
    expect: BTreeMap<String, Bound>,
}

/// Below this a resistor is a link: V²/R between two rails says nothing
/// useful, so ResistorPower defers to the part's current rating. Nor is the
/// gap between the rails a voltage over it, so VoltageRating leaves it out.
const JUMPER_OHMS: f64 = 0.1;

fn two() -> f64 {
    2.0
}

struct Facts {
    reference: String,
    kind: Kind,
    nets: Vec<String>,
    /// By its Value, or why that says nothing.
    schematic: Result<f64, String>,
    nominal: Option<f64>,
    tolerance: Option<Tolerance>,
    power: Option<f64>,
    voltage: Option<f64>,
    issue: Option<Finding>,
    /// What the catalog says about the spare parts, by number, or the mistake
    /// in their field.
    spares: Result<Vec<(String, Facts)>, String>,
}

struct Board {
    parts: Vec<Facts>,
    pin_counts: BTreeMap<String, usize>,
}

fn catalog(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: ProjectSpec = serde_json::from_value(spec.clone()).context("spec CatalogValue")?;
    let board = load_board(&spec.project, graph, cards)?;
    let parts: Vec<_> = board
        .parts
        .iter()
        .filter(|part| {
            part.kind == Kind::Resistor
                || part.kind == Kind::Capacitor
                || part.kind == Kind::Inductor
        })
        .collect();
    if parts.is_empty() {
        return Ok(vec![failed_file(
            file_name,
            "no resistors, capacitors, or inductors on the schematic",
        )]);
    }
    Ok(parts.into_iter().map(catalog_line).collect())
}

/// The value has to fit the card of the part and those of its spare parts: one
/// with another value would be ordered without anybody noticing.
fn catalog_line(part: &Facts) -> Line {
    let mut problems: Vec<Finding> = value_problem(part).into_iter().collect();
    match &part.spares {
        Err(mistake) => problems.push(mistake.as_str().into()),
        Ok(spares) => problems.extend(spares.iter().filter_map(|(name, spare)| {
            let mut problem = value_problem(spare)?;
            problem.text = format!("spare part {name}: {}", problem.text);
            Some(problem)
        })),
    }
    match problems.is_empty() {
        true => Line::passed(&part.reference, Vec::new()),
        false => all_failed(&part.reference, problems),
    }
}

/// A fact that somebody has to write down before the test can judge the part.
fn unknown_fact(text: String) -> Finding {
    Finding::from(text).no_result(NoResult::NoData)
}

fn value_problem(part: &Facts) -> Option<Finding> {
    if let Some(issue) = &part.issue {
        return Some(issue.clone());
    }
    let reference = &part.reference;
    let schematic = match &part.schematic {
        Ok(value) => *value,
        Err(why) => return Some(format!("{reference} value cannot be read: {why}").into()),
    };
    let Some(nominal) = part.nominal else {
        return Some(no_catalog_value(part));
    };
    let Some(tolerance) = part.tolerance else {
        return Some(no_tolerance(part));
    };
    if value_within(schematic, nominal, tolerance) {
        return None;
    }
    let dimension = part.kind.dimension();
    let (low, high) = band(nominal, tolerance);
    let text = format!(
        "schematic {} is outside {}-{}",
        format_si(schematic, dimension),
        format_si(low, dimension),
        format_si(high, dimension)
    );
    Some(text.into())
}

fn no_catalog_value(part: &Facts) -> Finding {
    let (reference, key) = (&part.reference, part.kind.value_key());
    unknown_fact(format!("{reference} has no catalog {key}"))
}

fn no_tolerance(part: &Facts) -> Finding {
    unknown_fact(format!("{} has no tolerance", part.reference))
}

fn power(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: PowerSpec = serde_json::from_value(spec.clone()).context("spec ResistorPower")?;
    let rails = match parse_rails(&spec.rails) {
        Ok(rails) => rails,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let headroom = Headroom {
        usual: spec.power_headroom,
        own: spec.headrooms,
    };
    let board = load_board(&spec.project, graph, cards)?;
    let mut lines = Vec::new();
    for part in board
        .parts
        .iter()
        .filter(|part| part.kind == Kind::Resistor)
    {
        let Some((left, right)) = rail_pair(&part.nets, &rails) else {
            continue;
        };
        let value = match ready(part) {
            Ok(value) => value,
            Err(issue) => {
                lines.push(failed(&part.reference, *issue));
                continue;
            }
        };
        if value.nominal < JUMPER_OHMS {
            lines.push(skipped(
                &part.reference,
                &format!(
                    "{} is {}, effectively a link between the rails; check its current rating instead",
                    part.reference,
                    format_si(value.nominal, Dimension::Ohm)
                ),
            ));
            continue;
        }
        let Some(rating) = part.power else {
            let text = format!("{} has no power rating", part.reference);
            lines.push(failed(&part.reference, unknown_fact(text)));
            continue;
        };
        let used = worst_power(left, right, value.nominal, value.tolerance);
        lines.push(headroom.judged(part, used, rating, Dimension::Watt));
    }
    if lines.is_empty() {
        return Ok(vec![failed_file(
            file_name,
            "no resistor between declared rails",
        )]);
    }
    Ok(lines)
}

fn voltage(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: VoltageSpec = serde_json::from_value(spec.clone()).context("spec VoltageRating")?;
    let rails = match parse_rails(&spec.rails) {
        Ok(rails) => rails,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let headroom = Headroom {
        usual: spec.voltage_headroom,
        own: spec.headrooms,
    };
    let board = load_board(&spec.project, graph, cards)?;
    let mut lines = Vec::new();
    for part in &board.parts {
        let Some((left, right)) = rail_pair(&part.nets, &rails) else {
            continue;
        };
        let rated = match part.kind {
            Kind::Capacitor => true,
            Kind::Resistor => {
                let link = part.nominal.is_some_and(|ohms| ohms < JUMPER_OHMS);
                part.voltage.is_some() && !link
            }
            Kind::Inductor => part.voltage.is_some(),
        };
        if !rated {
            continue;
        }
        if let Some(issue) = &part.issue {
            lines.push(failed(&part.reference, issue.clone()));
            continue;
        }
        let Some(rating) = part.voltage else {
            let text = format!("{} has no voltage rating", part.reference);
            lines.push(failed(&part.reference, unknown_fact(text)));
            continue;
        };
        let applied = worst_delta(left, right);
        lines.push(headroom.judged(part, applied, rating, Dimension::Volt));
    }
    if lines.is_empty() {
        return Ok(vec![failed_file(
            file_name,
            "no rated part between declared rails",
        )]);
    }
    Ok(lines)
}

fn divider(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: DividerSpec = serde_json::from_value(spec.clone()).context("spec Divider")?;
    let rails = match parse_rails(&spec.rails) {
        Ok(rails) => rails,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let expect = match parse_expect(&spec.expect, Dimension::Volt) {
        Ok(expect) => expect,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let board = load_board(&spec.project, graph, cards)?;
    let resistors: Vec<&Facts> = board
        .parts
        .iter()
        .filter(|part| part.kind == Kind::Resistor)
        .collect();
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    let outputs = divider_outputs(&resistors, &rails);
    for (output, pair) in outputs {
        seen.insert(output.clone());
        let (left, right) = pair;
        let (a, b) = match ready_pair(left, right) {
            Ok(values) => values,
            Err(issue) => {
                lines.push(failed(&join(&[&left.reference, &right.reference]), *issue));
                continue;
            }
        };
        let span = divider_span(
            rails[&left_rail(left, &rails)],
            rails[&left_rail(right, &rails)],
            a.nominal,
            a.tolerance,
            b.nominal,
            b.tolerance,
        );
        // divider_span assigns r_a to rail a. left's rail is a, right's rail is b.
        let name = format!(
            "{} {}",
            join(&[&left.reference, &right.reference]),
            format_span(span, Dimension::Volt)
        );
        lines.push(expect_line(&name, &output, span, &expect));
    }
    lines.extend(missing_expect(&expect, &seen));
    if lines.is_empty() {
        return Ok(vec![failed_file(
            file_name,
            "no resistor divider on declared rails",
        )]);
    }
    Ok(lines)
}

fn time_constant(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: ExpectSpec = serde_json::from_value(spec.clone()).context("spec TimeConstant")?;
    let expect = match parse_time_expect(&spec.expect) {
        Ok(expect) => expect,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let board = load_board(&spec.project, graph, cards)?;
    let mut groups: BTreeMap<(String, String), Vec<&Facts>> = BTreeMap::new();
    for part in &board.parts {
        if part.nets.len() != 2 {
            continue;
        }
        let mut pair = part.nets.clone();
        pair.sort();
        groups
            .entry((pair[0].clone(), pair[1].clone()))
            .or_default()
            .push(part);
    }
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    for members in groups.values() {
        let resistors: Vec<_> = members
            .iter()
            .copied()
            .filter(|part| part.kind == Kind::Resistor)
            .collect();
        let capacitors: Vec<_> = members
            .iter()
            .copied()
            .filter(|part| part.kind == Kind::Capacitor)
            .collect();
        if resistors.len() != 1 || capacitors.len() != 1 || members.len() != 2 {
            continue;
        }
        let resistor = resistors[0];
        let capacitor = capacitors[0];
        let key = join(&[&resistor.reference, &capacitor.reference]);
        seen.insert(key.clone());
        let (r, c) = match ready_pair(resistor, capacitor) {
            Ok(values) => values,
            Err(issue) => {
                lines.push(failed(&key, *issue));
                continue;
            }
        };
        let span = tau_span(r.nominal, r.tolerance, c.nominal, c.tolerance);
        let name = format!("{key} {}", format_time_span(span));
        lines.push(expect_line(&name, &key, span, &expect));
    }
    lines.extend(missing_expect(&expect, &seen));
    if lines.is_empty() {
        return Ok(vec![failed_file(
            file_name,
            "no parallel resistor and capacitor",
        )]);
    }
    Ok(lines)
}

fn parallel(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: ExpectSpec = serde_json::from_value(spec.clone()).context("spec ParallelPassives")?;
    let expect = match parse_expect(&spec.expect, Dimension::Ohm) {
        Ok(expect) => expect,
        Err(message) => return Ok(vec![failed_file(file_name, &message)]),
    };
    let board = load_board(&spec.project, graph, cards)?;
    let mut groups: BTreeMap<(String, String), Vec<&Facts>> = BTreeMap::new();
    for part in board
        .parts
        .iter()
        .filter(|part| part.kind == Kind::Resistor && part.nets.len() == 2)
    {
        let mut pair = part.nets.clone();
        pair.sort();
        groups
            .entry((pair.remove(0), pair.remove(0)))
            .or_default()
            .push(part);
    }
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    for members in groups.values() {
        if members.len() < 2 {
            continue;
        }
        let refs: Vec<&str> = members.iter().map(|part| part.reference.as_str()).collect();
        let key = join(&refs);
        seen.insert(key.clone());
        let values: Vec<(f64, Tolerance)> = match members
            .iter()
            .map(|part| ready(part).map(|value| (value.nominal, value.tolerance)))
            .collect::<Result<_, _>>()
        {
            Ok(values) => values,
            Err(issue) => {
                lines.push(failed(&key, *issue));
                continue;
            }
        };
        let span = parallel_resistance(&values);
        let name = format!("{key} {}", format_span(span, Dimension::Ohm));
        lines.push(expect_line(&name, &key, span, &expect));
    }
    lines.extend(missing_expect(&expect, &seen));
    if lines.is_empty() {
        return Ok(vec![failed_file(file_name, "no parallel resistors")]);
    }
    Ok(lines)
}

fn series(
    file_name: &str,
    spec: &Value,
    graph: &dyn NetGraphSource,
    cards: &dyn PartCards,
) -> Result<Vec<Line>> {
    let spec: ExpectSpec = serde_json::from_value(spec.clone()).context("spec SeriesPassives")?;
    let board = load_board(&spec.project, graph, cards)?;
    let mut lines = Vec::new();
    let mut seen = BTreeSet::new();
    for part in &board.parts {
        if part.nets.len() != 2 || !matches!(part.kind, Kind::Resistor | Kind::Capacitor) {
            continue;
        }
        for net in &part.nets {
            if board.pin_counts.get(net).copied() != Some(2) {
                continue;
            }
            let Some(other) = board.parts.iter().find(|candidate| {
                candidate.reference != part.reference
                    && candidate.kind == part.kind
                    && candidate.nets.len() == 2
                    && candidate.nets.iter().any(|name| name == net)
            }) else {
                continue;
            };
            if part.reference > other.reference {
                continue;
            }
            let outer_left = part.nets.iter().find(|name| *name != net);
            let outer_right = other.nets.iter().find(|name| *name != net);
            if outer_left == outer_right {
                continue;
            }
            let key = join(&[&part.reference, &other.reference]);
            if !seen.insert(key.clone()) {
                continue;
            }
            let (a, b) = match ready_pair(part, other) {
                Ok(values) => values,
                Err(issue) => {
                    lines.push(failed(&key, *issue));
                    continue;
                }
            };
            let values = [(a.nominal, a.tolerance), (b.nominal, b.tolerance)];
            let (span, dimension) = match part.kind {
                Kind::Resistor => (series_resistance(&values), Dimension::Ohm),
                Kind::Capacitor => (series_capacitance(&values), Dimension::Farad),
                Kind::Inductor => continue,
            };
            let window = match window_for(&spec.expect, &key, dimension) {
                Ok(window) => window,
                Err(message) => return Ok(vec![failed_file(file_name, &message)]),
            };
            let name = format!("{key} {}", format_span(span, dimension));
            lines.push(match window {
                Some(window) => {
                    expect_line(&name, &key, span, &BTreeMap::from([(key.clone(), window)]))
                }
                None => Line::passed(&name, Vec::new()),
            });
        }
    }
    for key in spec.expect.keys() {
        if !seen.contains(key) {
            lines.push(failed(key, format!("no network named {key}")));
        }
    }
    if lines.is_empty() {
        return Ok(vec![Line {
            subtest: false,
            notes: vec!["no two parts in series".into()],
            ..Line::passed(file_name, Vec::new())
        }]);
    }
    Ok(lines)
}

fn schematic_value(kind: Kind, value: &str) -> Result<f64, String> {
    let unit = match kind {
        Kind::Resistor => Unit::Ohm,
        Kind::Capacitor => Unit::Farad,
        Kind::Inductor => Unit::Henry,
    };
    read_written(value, unit).map_err(|why| why.to_string())
}

fn load_board(project: &str, graph: &dyn NetGraphSource, cards: &dyn PartCards) -> Result<Board> {
    let loaded = graph.load(Path::new(project))?;
    let mut parts = Vec::new();
    for component in &loaded.components {
        if component.dnp {
            continue;
        }
        let Some(kind) = passive_kind(&component.reference) else {
            continue;
        };
        parts.push(facts_for(
            component,
            kind,
            &loaded,
            cards,
            Path::new(project),
        )?);
    }
    parts.sort_by_key(|part| natural(&part.reference));
    Ok(Board {
        parts,
        pin_counts: pin_counts(&loaded),
    })
}

fn facts_for(
    component: &Component,
    kind: Kind,
    graph: &NetGraph,
    cards: &dyn PartCards,
    project: &Path,
) -> Result<Facts> {
    let mut nets: Vec<String> = nets_of(graph, &component.reference).into_iter().collect();
    nets.sort();
    let mut fact = Facts {
        reference: component.reference.clone(),
        kind,
        nets,
        schematic: schematic_value(kind, &component.value),
        nominal: None,
        tolerance: None,
        power: None,
        voltage: None,
        issue: None,
        spares: Ok(Vec::new()),
    };
    let Some(lcsc) = component.lcsc.as_deref().filter(|value| !value.is_empty()) else {
        let text = format!("{} has no LCSC part number", component.reference);
        fact.issue = Some(unknown_fact(text));
        return Ok(fact);
    };
    let Some(card) = cards.card(project, Supplier::Lcsc, lcsc)? else {
        fact.issue = Some(unknown_fact(format!(
            "{} ({lcsc}) is not in the component database; run pcbcraft components sync",
            component.reference
        )));
        return Ok(fact);
    };
    fill_card(&mut fact, &card);
    let field = component.lcsc_fallback.as_deref().unwrap_or("");
    fact.spares = match fallback_numbers(&component.reference, lcsc, field) {
        Err(mistake) => Err(mistake.to_string()),
        Ok(numbers) => {
            let spares = numbers.into_iter().map(|number| {
                let spare = Component {
                    lcsc: Some(number.clone()),
                    lcsc_fallback: None,
                    ..component.clone()
                };
                Ok((number, facts_for(&spare, kind, graph, cards, project)?))
            });
            Ok(spares.collect::<Result<_>>()?)
        }
    };
    Ok(fact)
}

fn fill_card(fact: &mut Facts, card: &PartRecord) {
    if let Some(quantity) = attribute_quantity(card, fact.kind.value_key()) {
        fact.nominal = Some(quantity.si);
    }
    if let Some(window) = tolerance_window(card, fact.kind.dimension()) {
        fact.tolerance = Some(window);
    }
    if let Some(quantity) = attribute_quantity(card, "power") {
        fact.power = Some(quantity.si);
    }
    if let Some(quantity) = attribute_quantity(card, "voltage") {
        fact.voltage = Some(quantity.si);
    }
}

/// Catalog value of a part that has everything the interval math needs.
#[derive(Debug, Clone, Copy)]
struct Ready {
    nominal: f64,
    tolerance: Tolerance,
}

fn ready(part: &Facts) -> Result<Ready, Box<Finding>> {
    if let Some(issue) = &part.issue {
        return Err(Box::new(issue.clone()));
    }
    let Some(nominal) = part.nominal else {
        return Err(Box::new(no_catalog_value(part)));
    };
    let Some(tolerance) = part.tolerance else {
        return Err(Box::new(no_tolerance(part)));
    };
    if matches!(tolerance, Tolerance::Relative(fraction) if fraction >= 1.0) {
        let text = format!("{} tolerance must be below 100%", part.reference);
        return Err(Box::new(text.into()));
    }
    Ok(Ready { nominal, tolerance })
}

fn ready_pair(left: &Facts, right: &Facts) -> Result<(Ready, Ready), Box<Finding>> {
    Ok((ready(left)?, ready(right)?))
}

fn rail_pair(nets: &[String], rails: &BTreeMap<String, Span>) -> Option<(Span, Span)> {
    if nets.len() != 2 {
        return None;
    }
    Some((*rails.get(&nets[0])?, *rails.get(&nets[1])?))
}

fn left_rail(part: &Facts, rails: &BTreeMap<String, Span>) -> String {
    part.nets
        .iter()
        .find(|net| rails.contains_key(net.as_str()))
        .cloned()
        .unwrap_or_default()
}

fn divider_outputs<'a>(
    resistors: &[&'a Facts],
    rails: &BTreeMap<String, Span>,
) -> Vec<(String, (&'a Facts, &'a Facts))> {
    let mut found = Vec::new();
    let outputs: BTreeSet<String> = resistors
        .iter()
        .flat_map(|part| {
            part.nets
                .iter()
                .filter(|net| !rails.contains_key(net.as_str()))
                .cloned()
        })
        .collect();
    for output in outputs {
        let touching: Vec<&Facts> = resistors
            .iter()
            .copied()
            .filter(|part| part.nets.iter().any(|net| net == &output))
            .collect();
        if touching.len() != 2 {
            continue;
        }
        let rails_of = |part: &Facts| -> Option<String> {
            let on_rail: Vec<_> = part
                .nets
                .iter()
                .filter(|net| rails.contains_key(net.as_str()))
                .cloned()
                .collect();
            let on_out = part.nets.iter().any(|net| net == &output);
            if on_rail.len() == 1 && on_out && part.nets.len() == 2 {
                Some(on_rail[0].clone())
            } else {
                None
            }
        };
        let (Some(left_name), Some(right_name)) = (rails_of(touching[0]), rails_of(touching[1]))
        else {
            continue;
        };
        if left_name == right_name {
            continue;
        }
        found.push((output, (touching[0], touching[1])));
    }
    found
}

fn parse_rails(raw: &BTreeMap<String, Bound>) -> Result<BTreeMap<String, Span>, String> {
    if raw.is_empty() {
        return Err("no rails in spec".into());
    }
    let mut rails = BTreeMap::new();
    for (name, bound) in raw {
        rails.insert(
            name.clone(),
            parse_span(&bound.min, &bound.max, Dimension::Volt, name)?,
        );
    }
    Ok(rails)
}

fn parse_expect(
    raw: &BTreeMap<String, Bound>,
    dimension: Dimension,
) -> Result<BTreeMap<String, Span>, String> {
    let mut expect = BTreeMap::new();
    for (name, bound) in raw {
        expect.insert(
            name.clone(),
            parse_span(&bound.min, &bound.max, dimension, name)?,
        );
    }
    Ok(expect)
}

fn parse_time_expect(raw: &BTreeMap<String, Bound>) -> Result<BTreeMap<String, Span>, String> {
    let mut expect = BTreeMap::new();
    for (name, bound) in raw {
        let min = parse_seconds(&bound.min).map_err(|error| format!("expect {name}: {error}"))?;
        let max = parse_seconds(&bound.max).map_err(|error| format!("expect {name}: {error}"))?;
        expect.insert(name.clone(), Span::new(min, max));
    }
    Ok(expect)
}

/// A time such as `10ms`, `4.7us`, `4.7µs`, or `0.5s`. A bare number is
/// rejected like a unitless voltage in `parse_quantity`: `10` could as easily
/// mean milliseconds as seconds.
fn parse_seconds(text: &str) -> Result<f64, String> {
    let lower: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(['µ', 'μ'], "u")
        .to_ascii_lowercase();
    let (body, scale) = if let Some(body) = lower.strip_suffix("ms") {
        (body, 1e-3)
    } else if let Some(body) = lower.strip_suffix("us") {
        (body, 1e-6)
    } else if let Some(body) = lower.strip_suffix("ns") {
        (body, 1e-9)
    } else if let Some(body) = lower.strip_suffix('s') {
        (body, 1.0)
    } else if lower.parse::<f64>().is_ok() {
        return Err(format!("time '{text}' needs a unit: s, ms, us or ns"));
    } else {
        return Err(format!("unrecognized time '{text}'"));
    };
    let value: f64 = body
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
        .ok_or_else(|| format!("unrecognized time '{text}'"))?;
    Ok(value * scale)
}

fn window_for(
    raw: &BTreeMap<String, Bound>,
    key: &str,
    dimension: Dimension,
) -> Result<Option<Span>, String> {
    let Some(bound) = raw.get(key) else {
        return Ok(None);
    };
    Ok(Some(parse_span(&bound.min, &bound.max, dimension, key)?))
}

fn parse_span(min: &str, max: &str, dimension: Dimension, name: &str) -> Result<Span, String> {
    let min_q = parse_quantity(min).map_err(|error| format!("{name}: {error}"))?;
    let max_q = parse_quantity(max).map_err(|error| format!("{name}: {error}"))?;
    if min_q.dimension != dimension || max_q.dimension != dimension {
        return Err(format!("{name} must be a {}", dimension_name(dimension)));
    }
    Ok(Span::new(min_q.si, max_q.si))
}

fn expect_line(name: &str, key: &str, span: Span, expect: &BTreeMap<String, Span>) -> Line {
    let Some(window) = expect.get(key) else {
        return Line::passed(name, Vec::new());
    };
    if span.min + 1e-12 >= window.min && span.max - 1e-12 <= window.max {
        Line::passed(name, Vec::new())
    } else {
        failed(name, format!("{key} is outside the expected window"))
    }
}

/// Nets in these maps of the spec that the design does not have, with the
/// closest names: a rail written `VBAT` for the net `/VBAT` would otherwise
/// leave out every part on it and still pass.
fn unknown_nets(spec: &Value, maps: &[&str], graph: &dyn NetGraphSource) -> Vec<String> {
    let project = spec["project"].as_str().unwrap_or_default();
    let Ok(graph) = graph.load(Path::new(project)) else {
        return Vec::new();
    };
    let nets: Vec<&str> = graph.nets.iter().map(|net| net.name.as_str()).collect();
    let wrong = maps
        .iter()
        .flat_map(|map| unknown_keys(spec, map, "net", &nets));
    wrong.collect()
}

/// What a test of ratings names and the design does not have: rails, and parts with a
/// headroom of their own.
fn unknown_rated(spec: &Value, graph: &dyn NetGraphSource) -> Vec<String> {
    let mut wrong = unknown_nets(spec, &["rails"], graph);
    let project = spec["project"].as_str().unwrap_or_default();
    if let Ok(graph) = graph.load(Path::new(project)) {
        let parts = graph.components.iter();
        let parts: Vec<&str> = parts.map(|part| part.reference.as_str()).collect();
        wrong.extend(unknown_keys(spec, "headrooms", "part", &parts));
    }
    wrong
}

/// The keys of one map in the spec that are none of `known`, with the closest ones.
fn unknown_keys(spec: &Value, map: &str, kind: &str, known: &[&str]) -> Vec<String> {
    let keys = spec[map].as_object().into_iter().flatten();
    let wrong = keys.filter(|(name, _)| !known.contains(&name.as_str()));
    wrong
        .map(|(name, _)| format!("{map}: {}", unknown(kind, name, known)))
        .collect()
}

fn missing_expect(expect: &BTreeMap<String, Span>, seen: &BTreeSet<String>) -> Vec<Line> {
    expect
        .keys()
        .filter(|key| !seen.contains(key.as_str()))
        .map(|key| failed(key, format!("no network named {key}")))
        .collect()
}

fn nets_of(graph: &NetGraph, reference: &str) -> BTreeSet<String> {
    let mut nets = BTreeSet::new();
    for net in &graph.nets {
        let hit = net.pins.iter().any(|pin| pin.reference == reference);
        if hit {
            nets.insert(net.name.clone());
        }
    }
    nets
}

fn pin_counts(graph: &NetGraph) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for net in &graph.nets {
        *counts.entry(net.name.clone()).or_insert(0) += net.pins.len();
    }
    counts
}

fn join(references: &[&str]) -> String {
    let mut references: Vec<&str> = references.to_vec();
    references.sort_by_key(|reference| natural(reference));
    references.join("/")
}

fn natural(reference: &str) -> (char, u64, String) {
    let prefix = reference.chars().next().unwrap_or(' ');
    let rest: String = reference.chars().skip(1).collect();
    let number = rest.parse::<u64>().unwrap_or(0);
    (prefix, number, rest)
}

/// A failing whole-file line, for problems with the spec or the board as a whole.
fn failed_file(name: &str, detail: &str) -> Line {
    Line {
        subtest: false,
        ..failed(name, detail)
    }
}

fn failed(name: &str, detail: impl Into<Finding>) -> Line {
    all_failed(name, vec![detail.into()])
}

fn all_failed(name: &str, details: Vec<Finding>) -> Line {
    Line {
        name: name.to_string(),
        subtest: true,
        status: crate::ports::TestStatus::Failed,
        details,
        assertions: 1,
        ..Line::default()
    }
}

fn skipped(name: &str, detail: &str) -> Line {
    Line {
        name: name.to_string(),
        subtest: true,
        status: crate::ports::TestStatus::Skipped,
        details: vec![detail.into()],
        assertions: 1,
        ..Line::default()
    }
}

fn format_span(span: Span, dimension: Dimension) -> String {
    format!(
        "{}-{}",
        format_si(span.min, dimension),
        format_si(span.max, dimension)
    )
}

fn format_time_span(span: Span) -> String {
    format!("{}-{}", format_time(span.min), format_time(span.max))
}

fn format_time(value: f64) -> String {
    let (scale, unit) = if value.abs() >= 1.0 {
        (1.0, "s")
    } else if value.abs() >= 1e-3 {
        (1e-3, "ms")
    } else if value.abs() >= 1e-6 {
        (1e-6, "us")
    } else {
        (1e-9, "ns")
    };
    format!("{}{unit}", trim_number(value / scale))
}

fn trim_number(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn dimension_name(dimension: Dimension) -> &'static str {
    match dimension {
        Dimension::Volt => "voltage",
        Dimension::Ohm => "resistance",
        Dimension::Farad => "capacitance",
        Dimension::Henry => "inductance",
        Dimension::Watt => "power",
        Dimension::Ampere => "current",
        Dimension::Percent => "percent",
    }
}

/// Rails, the headroom under `key`, and the headrooms of single parts.
fn with_headroom(key: &str) -> Value {
    let factor = json!({ "type": "number", "minimum": 1 });
    with_rails(json!({
        key: factor,
        "headrooms": { "type": "object", "additionalProperties": factor }
    }))
}

fn with_rails(mut extra: Value) -> Value {
    let body = json!({
        "project": { "type": "string", "minLength": 1 },
        "rails": rail_object()
    });
    if let (Some(body), Some(extra)) = (body.as_object(), extra.as_object_mut()) {
        let mut merged = body.clone();
        for (key, value) in extra {
            merged.insert(key.clone(), value.clone());
        }
        return json!(merged);
    }
    body
}

fn expect_schema() -> Value {
    json!({ "expect": expect_object() })
}

fn expect_object() -> Value {
    json!({
        "type": "object",
        "additionalProperties": bound_schema()
    })
}

fn rail_object() -> Value {
    json!({
        "type": "object",
        "additionalProperties": bound_schema()
    })
}

fn bound_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["min", "max"],
        "properties": {
            "min": { "type": "string", "minLength": 1 },
            "max": { "type": "string", "minLength": 1 }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::scheduler::tests::{no_elmer, NO_FOOTPRINTS, NO_PRODUCT};
    use super::super::scheduler::TestContext;
    use super::super::validator::find;
    use super::*;
    use crate::ports::{Fabrication, PartStock, SchematicSymbols, TestStatus, UsedParts};
    use pcbcraft_domain::drawing::Side;
    use pcbcraft_domain::net::{copper_net, Component, Pin};
    use pcbcraft_domain::parts::{ElecParam, PartRecord, Supplier};
    use pcbcraft_domain::validate::Violation;

    struct NoBoard;
    impl crate::ports::BoardSource for NoBoard {
        fn load(
            &self,
            _: &std::path::Path,
        ) -> Result<std::sync::Arc<pcbcraft_domain::geometry::BoardGeometry>> {
            Ok(std::sync::Arc::new(
                pcbcraft_domain::geometry::BoardGeometry {
                    copper_layers: Vec::new(),
                    shapes: Vec::new(),
                    outer_copper_mm: None,
                    inner_copper_mm: None,
                    footprints: Vec::new(),
                    copper: Vec::new(),
                    pours: Vec::new(),
                    areas: Vec::new(),
                    prints: Vec::new(),
                    windows: Default::default(),
                },
            ))
        }

        fn tracks(
            &self,
            _: &std::path::Path,
        ) -> Result<std::sync::Arc<pcbcraft_domain::geometry::TrackLayout>> {
            Ok(std::sync::Arc::default())
        }
    }
    const NO_BOARD: NoBoard = NoBoard;

    fn with_context<T>(
        graph: &FixedGraph,
        cards: &FixedCards,
        act: impl FnOnce(&TestContext<'_>) -> T,
    ) -> T {
        act(&TestContext {
            fabrication: &NoFab,
            used_parts: &NoParts,
            stock: &NoStock,
            graph,
            variant: None,
            cards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            schematics: &super::super::scheduler::tests::NoSchematic,
            simulator: &super::super::scheduler::tests::NoSimulator,
            field_solver: Err(no_elmer()),
            logic: &super::super::scheduler::tests::NoSimulator,
            placements: &super::super::scheduler::tests::NoAssembly,
            corrections: None,
            drawings: &super::super::scheduler::tests::NoAssembly,
            solids: &super::super::scheduler::tests::NoSolids,
            files: &super::super::scheduler::tests::NoFiles,
            product: &NO_PRODUCT,
        })
    }

    fn run(
        type_name: &str,
        file_name: &str,
        spec: &Value,
        graph: &FixedGraph,
        cards: &FixedCards,
    ) -> Result<Vec<Line>> {
        let validator = find(type_name).expect(type_name);
        with_context(graph, cards, |ctx| {
            validator
                .run(file_name, spec, ctx)?
                .into_iter()
                .map(|job| (job.run)(ctx))
                .collect()
        })
    }

    struct NoFab;
    impl Fabrication for NoFab {
        fn export_bom(
            &self,
            _: &std::path::Path,
            _: Option<&str>,
            _: &std::path::Path,
        ) -> Result<()> {
            Ok(())
        }
        fn export_pos(
            &self,
            _: &std::path::Path,
            _: Option<&str>,
            _: &std::path::Path,
        ) -> Result<()> {
            Ok(())
        }
        fn export_gerbers(
            &self,
            _: &std::path::Path,
            _: Option<&str>,
            _: &std::path::Path,
        ) -> Result<()> {
            Ok(())
        }
        fn export_drill_split(&self, _: &std::path::Path, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn export_dxf_outline(&self, _: &std::path::Path, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn export_excellon(&self, _: &std::path::Path, _: &std::path::Path) -> Result<()> {
            Ok(())
        }
        fn export_svg(
            &self,
            _: &std::path::Path,
            _: Side,
            _: bool,
            _: &std::path::Path,
        ) -> Result<()> {
            Ok(())
        }
        fn erc(&self, _: &std::path::Path) -> Result<Vec<Violation>> {
            Ok(Vec::new())
        }
        fn drc(&self, _: &std::path::Path) -> Result<Vec<Violation>> {
            Ok(Vec::new())
        }
    }
    struct NoParts;
    impl UsedParts for NoParts {
        fn list(
            &self,
            _: &std::path::Path,
            _: Option<&str>,
        ) -> Result<Vec<crate::ports::UsedPart>> {
            Ok(Vec::new())
        }
    }
    struct NoStock;
    impl PartStock for NoStock {
        fn lookup(&self, _: Supplier, _: &str) -> Result<Option<u64>> {
            Ok(None)
        }
    }
    struct NoSymbols;
    impl SchematicSymbols for NoSymbols {
        fn symbols(&self, _: &Path) -> Result<Vec<crate::ports::SchematicSymbol>> {
            Ok(Vec::new())
        }
    }
    const NO_SYMBOLS: NoSymbols = NoSymbols;

    struct FixedGraph(NetGraph);
    impl NetGraphSource for FixedGraph {
        fn load(&self, _: &Path) -> Result<NetGraph> {
            Ok(self.0.clone())
        }
    }

    struct FixedCards(Vec<PartRecord>);
    impl PartCards for FixedCards {
        fn card(&self, _: &Path, _: Supplier, part_id: &str) -> Result<Option<PartRecord>> {
            Ok(self
                .0
                .iter()
                .find(|record| record.part_id == part_id)
                .cloned())
        }
    }

    fn component(reference: &str, value: &str, lcsc: &str) -> Component {
        Component {
            reference: reference.into(),
            symbol: "Device:R".into(),
            value: value.into(),
            footprint: String::new(),
            description: String::new(),
            lcsc: Some(lcsc.into()),
            lcsc_fallback: None,
            pcbway: None,
            dnp: false,
            in_bom: true,
            in_pos_files: true,
        }
    }

    fn pin(reference: &str, number: &str) -> Pin {
        Pin {
            reference: reference.into(),
            number: number.into(),
            name: String::new(),
        }
    }

    fn card(id: &str, resistance: &str, tolerance: &str, power: &str, voltage: &str) -> PartRecord {
        let mut parameters = vec![
            ElecParam {
                name: "Resistance".into(),
                value: resistance.into(),
                si: Some(parse_quantity(resistance).unwrap().si),
            },
            ElecParam {
                name: "Tolerance".into(),
                value: tolerance.into(),
                si: Some(parse_quantity(tolerance).unwrap().si),
            },
        ];
        if !power.is_empty() {
            parameters.push(ElecParam {
                name: "Power".into(),
                value: power.into(),
                si: Some(parse_quantity(power).unwrap().si),
            });
        }
        if !voltage.is_empty() {
            parameters.push(ElecParam {
                name: "Voltage Rating".into(),
                value: voltage.into(),
                si: Some(parse_quantity(voltage).unwrap().si),
            });
        }
        PartRecord {
            supplier: Supplier::Lcsc,
            part_id: id.into(),
            mpn: id.into(),
            manufacturer: "Yageo".into(),
            package: "0805".into(),
            category: "Resistors".into(),
            description: String::new(),
            stock: Some(100),
            price: None,
            price_quantity: None,
            library: None,
            parameters,
        }
    }

    fn between(
        reference: &str,
        left_net: &str,
        right_net: &str,
        left_pin: &str,
        right_pin: &str,
    ) -> NetGraph {
        let _ = (reference, left_pin, right_pin);
        NetGraph {
            components: vec![component(reference, "10k", "C10")],
            nets: vec![
                copper_net(left_net, vec![pin(reference, "1"), pin("U1", "1")], vec![]),
                copper_net(right_net, vec![pin(reference, "2"), pin("U1", "2")], vec![]),
            ],
            ..NetGraph::default()
        }
    }

    #[test]
    fn catalog_value_fails_when_the_schematic_disagrees() {
        let mut graph = between("R1", "+3V3", "GND", "1", "2");
        graph.components[0].value = "4.7k".into();
        let lines = run(
            "CatalogValue",
            "values",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![card("C10", "10k", "1%", "0.1W", "50V")]),
        )
        .unwrap();
        assert_eq!(lines[0].status, crate::ports::TestStatus::Failed);
        assert!(lines[0].texts()[0].contains("4.7kohm"));
    }

    #[test]
    fn catalog_value_reads_a_value_with_a_rating_and_says_all_that_is_wrong() {
        let line = |value: &str, tolerance: &str| {
            let mut graph = between("R1", "+3V3", "GND", "1", "2");
            graph.components[0].value = value.into();
            let mut own = card("C10", "10k", "1%", "0.1W", "50V");
            if tolerance.is_empty() {
                own.parameters.retain(|one| one.name != "Tolerance");
            }
            let spec = json!({"project": "board.kicad_pro"});
            let cards = FixedCards(vec![own]);
            let lines = run("CatalogValue", "values", &spec, &FixedGraph(graph), &cards);
            lines.unwrap().remove(0)
        };
        assert_eq!(line("10k 1%", "1%").status, TestStatus::Passed);
        let unreadable = line("see BOM", "1%");
        assert!(unreadable.texts()[0].starts_with("R1 value cannot be read: "));
        assert!(unreadable.details[0].no_result.is_none());
        let unknown = line("10k", "");
        assert_eq!(unknown.texts(), ["R1 has no tolerance"]);
        assert_eq!(unknown.details[0].no_result, Some(NoResult::NoData));
    }

    #[test]
    fn a_resistor_without_a_rating_has_no_result() {
        let spec = json!({
            "project": "board.kicad_pro",
            "rails": {
                "+3V3": { "min": "3.0V", "max": "4.2V" },
                "GND": { "min": "0V", "max": "0V" }
            }
        });
        let graph = FixedGraph(between("R1", "+3V3", "GND", "1", "2"));
        let cards = FixedCards(vec![card("C10", "10k", "1%", "", "")]);
        let lines = run("ResistorPower", "power", &spec, &graph, &cards).unwrap();
        assert_eq!(lines[0].texts(), ["R1 has no power rating"]);
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert_eq!(lines[0].details[0].no_result, Some(NoResult::NoData));
    }

    #[test]
    fn a_spare_part_with_another_value_fails() {
        let cards = [
            card("C10", "10k", "1%", "0.1W", "50V"),
            card("C11", "10k", "5%", "0.1W", "50V"),
            card("C12", "100k", "1%", "0.1W", "50V"),
        ];
        let line = |fallback: &str| {
            let mut graph = between("R1", "VCC", "GND", "1", "2");
            graph.components[0].value = "10k".into();
            graph.components[0].lcsc_fallback = Some(fallback.into());
            let spec = json!({"project": "board.kicad_pro"});
            let cards = FixedCards(cards.to_vec());
            let lines = run("CatalogValue", "values", &spec, &FixedGraph(graph), &cards);
            lines.unwrap().remove(0)
        };
        assert_eq!(line("C11").status, crate::ports::TestStatus::Passed);
        for (fallback, expected) in [
            ("C11, C12", "spare part C12: schematic 10kohm is outside"),
            (
                "C13",
                "spare part C13: R1 (C13) is not in the component database",
            ),
            ("C10", "which is the part itself"),
        ] {
            let line = line(fallback);
            assert_eq!(line.status, crate::ports::TestStatus::Failed);
            assert!(line.texts()[0].contains(expected), "{:?}", line.texts());
        }
    }

    #[test]
    fn an_absolute_tolerance_is_applied_in_the_part_unit() {
        let mut graph = between("C14", "RF", "GND", "1", "2");
        graph.components[0].value = "1.5pF".into();
        graph.components[0].symbol = "Device:C".into();
        let lines = run(
            "CatalogValue",
            "values",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![PartRecord {
                supplier: Supplier::Lcsc,
                part_id: "C10".into(),
                mpn: "C".into(),
                manufacturer: "Murata".into(),
                package: "0201".into(),
                category: "Capacitors".into(),
                description: String::new(),
                stock: Some(10),
                price: None,
                price_quantity: None,
                library: None,
                parameters: vec![
                    ElecParam {
                        name: "Capacitance".into(),
                        value: "1.5pF".into(),
                        si: Some(1.5e-12),
                    },
                    ElecParam {
                        name: "Tolerance".into(),
                        value: "±0.25pF".into(),
                        si: Some(0.25e-12),
                    },
                ],
            }]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
    }

    #[test]
    fn a_dnp_symbol_is_not_a_catalog_line() {
        let mut graph = between("C16", "RF", "GND", "1", "2");
        graph.components[0].dnp = true;
        graph.components[0].lcsc = None;
        graph.components[0].value = "DNP".into();
        let lines = run(
            "CatalogValue",
            "values",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![]),
        )
        .unwrap();
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].subtest);
        assert!(lines[0].texts()[0].contains("no resistors"));
    }

    #[test]
    fn a_bare_resistor_number_is_ohms() {
        let mut graph = between("R3", "A", "B", "1", "2");
        graph.components[0].value = "22".into();
        let lines = run(
            "CatalogValue",
            "values",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![card("C10", "22ohm", "1%", "0.1W", "")]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
    }

    #[test]
    fn resistor_power_uses_the_high_end_of_the_rail() {
        let graph = between("R1", "+3V3", "GND", "1", "2");
        let lines = run(
            "ResistorPower",
            "power",
            &json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+3V3": { "min": "3.0V", "max": "4.2V" },
                    "GND": { "min": "0V", "max": "0V" }
                },
                "powerHeadroom": 2
            }),
            &FixedGraph(graph),
            &FixedCards(vec![card("C10", "10k", "1%", "0.001W", "")]),
        )
        .unwrap();
        assert_eq!(lines[0].status, crate::ports::TestStatus::Failed);
        assert!(lines[0].name.starts_with("R1 "));
    }

    #[test]
    fn one_part_can_have_a_headroom_of_its_own() {
        let run_with = |own: Value| {
            let spec = json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+3V3": { "min": "3.0V", "max": "3.3V" },
                    "GND": { "min": "0V", "max": "0V" }
                },
                "headrooms": own
            });
            let graph = FixedGraph(between("R1", "+3V3", "GND", "1", "2"));
            let cards = FixedCards(vec![card("C10", "10k", "1%", "0.0015W", "5V")]);
            let wrong = with_context(&graph, &cards, |ctx| {
                find("ResistorPower").unwrap().unknown_names(&spec, ctx)
            });
            let line = |name: &str| {
                let lines = run(name, "file", &spec, &graph, &cards);
                lines.unwrap().remove(0)
            };
            (line("ResistorPower"), line("VoltageRating"), wrong)
        };
        let (power, voltage, _) = run_with(json!({}));
        assert_eq!(power.status, TestStatus::Failed);
        assert!(power.texts()[0].contains("at headroom 2 exceeds"));
        assert!(power.notes.is_empty());
        assert_eq!(voltage.status, TestStatus::Failed);

        let (power, voltage, wrong) = run_with(json!({"R1": 1.25}));
        for line in [power, voltage] {
            assert_eq!(line.status, TestStatus::Passed, "{line:?}");
            let note = "its own headroom is 1.25, and that of the others 2";
            assert_eq!(line.notes, [note]);
        }
        assert_eq!(wrong, Vec::<String>::new());

        let (_, _, wrong) = run_with(json!({"R2": 1.25}));
        assert_eq!(wrong, ["headrooms: no part 'R2'; known: 'R1'"]);
    }

    #[test]
    fn a_net_that_the_design_does_not_have_is_a_mistake_in_the_file() {
        let graph = FixedGraph(between("R1", "/VBAT", "GND", "1", "2"));
        let span = json!({ "min": "3.0V", "max": "4.2V" });
        let spec = json!({
            "project": "board.kicad_pro",
            "rails": { "VBAT": span, "GND": { "min": "0V", "max": "0V" } },
            "expect": { "/VBATT": span, "/VBAT": span }
        });
        let cards = FixedCards(Vec::new());
        with_context(&graph, &cards, |ctx| {
            let unknown = |name: &str| find(name).unwrap().unknown_names(&spec, ctx);
            let rail = "rails: no net 'VBAT'; did you mean '/VBAT'?";
            assert_eq!(unknown("ResistorPower"), [rail]);
            assert_eq!(unknown("VoltageRating"), [rail]);
            assert_eq!(
                unknown("Divider"),
                [rail, "expect: no net '/VBATT'; did you mean '/VBAT'?"]
            );
            // Its keys are parts.
            assert!(unknown("TimeConstant").is_empty());
        });
    }

    #[test]
    fn a_divider_reports_the_output_span() {
        let graph = NetGraph {
            components: vec![
                component("R1", "10k", "C1"),
                component("R2", "10k", "C2"),
                component("U1", "MCU", ""),
            ],
            nets: vec![
                copper_net("+3V3", vec![pin("R1", "1"), pin("U1", "1")], vec![]),
                copper_net(
                    "MID",
                    vec![pin("R1", "2"), pin("R2", "1"), pin("U1", "2")],
                    vec![],
                ),
                copper_net("GND", vec![pin("R2", "2"), pin("U1", "3")], vec![]),
            ],
            ..NetGraph::default()
        };
        let lines = run(
            "Divider",
            "div",
            &json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+3V3": { "min": "3.3V", "max": "3.3V" },
                    "GND": { "min": "0V", "max": "0V" }
                }
            }),
            &FixedGraph(graph),
            &FixedCards(vec![
                card("C1", "10k", "1%", "0.1W", ""),
                card("C2", "10k", "1%", "0.1W", ""),
            ]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
        assert!(lines[0].name.contains("1.6"));
        assert!(lines[0].subtest);
    }

    fn cap_card(id: &str, capacitance: &str, voltage: &str) -> PartRecord {
        PartRecord {
            supplier: Supplier::Lcsc,
            part_id: id.into(),
            mpn: id.into(),
            manufacturer: "Samsung".into(),
            package: "0402".into(),
            category: "Capacitors".into(),
            description: String::new(),
            stock: Some(100),
            price: None,
            price_quantity: None,
            library: None,
            parameters: vec![
                ElecParam {
                    name: "Capacitance".into(),
                    value: capacitance.into(),
                    si: Some(parse_quantity(capacitance).unwrap().si),
                },
                ElecParam {
                    name: "Tolerance".into(),
                    value: "10%".into(),
                    si: Some(10.0),
                },
                ElecParam {
                    name: "Voltage Rating".into(),
                    value: voltage.into(),
                    si: Some(parse_quantity(voltage).unwrap().si),
                },
            ],
        }
    }

    #[test]
    fn voltage_rating_fails_when_the_rail_exceeds_the_headroom() {
        let mut graph = between("C1", "+3V3", "GND", "1", "2");
        graph.components[0] = component("C1", "100nF", "C100");
        graph.components[0].symbol = "Device:C".into();
        let lines = run(
            "VoltageRating",
            "voltage",
            &json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+3V3": { "min": "3.3V", "max": "3.3V" },
                    "GND": { "min": "0V", "max": "0V" }
                }
            }),
            &FixedGraph(graph),
            &FixedCards(vec![cap_card("C100", "100nF", "6.3V")]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Failed,
            "{:?}",
            lines[0]
        );
        assert!(lines[0].texts()[0].contains("6.3V"));
    }

    #[test]
    fn a_link_between_two_rails_has_no_voltage_to_check() {
        let check = |ohms: &str| {
            let graph = between("R1", "VIN", "VIN_F", "1", "2");
            let rail = json!({ "min": "0V", "max": "22V" });
            let spec = json!({
                "project": "board.kicad_pro",
                "rails": { "VIN": rail, "VIN_F": rail }
            });
            let cards = FixedCards(vec![card("C10", ohms, "1%", "0.05W", "25V")]);
            run(
                "VoltageRating",
                "voltage",
                &spec,
                &FixedGraph(graph),
                &cards,
            )
            .unwrap()
        };
        let resistor = check("10k").remove(0);
        assert_eq!(resistor.name, "R1 22V");
        assert_eq!(resistor.status, crate::ports::TestStatus::Failed);
        let link = check("0ohm").remove(0);
        assert!(link.texts()[0].contains("no rated part"), "{link:?}");
    }

    #[test]
    fn parallel_resistors_report_the_equivalent() {
        let graph = NetGraph {
            components: vec![component("R1", "10k", "C1"), component("R2", "10k", "C2")],
            nets: vec![
                copper_net(
                    "A",
                    vec![pin("R1", "1"), pin("R2", "1"), pin("U1", "1")],
                    vec![],
                ),
                copper_net(
                    "B",
                    vec![pin("R1", "2"), pin("R2", "2"), pin("U1", "2")],
                    vec![],
                ),
            ],
            ..NetGraph::default()
        };
        let lines = run(
            "ParallelPassives",
            "parallel",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![
                card("C1", "10k", "0%", "", ""),
                card("C2", "10k", "0%", "", ""),
            ]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
        assert!(lines[0].name.contains("5kohm"), "{}", lines[0].name);
    }

    #[test]
    fn series_resistors_add() {
        let graph = NetGraph {
            components: vec![component("R1", "10k", "C1"), component("R2", "10k", "C2")],
            nets: vec![
                copper_net("IN", vec![pin("R1", "1"), pin("U1", "1")], vec![]),
                copper_net("MID", vec![pin("R1", "2"), pin("R2", "1")], vec![]),
                copper_net("OUT", vec![pin("R2", "2"), pin("U1", "2")], vec![]),
            ],
            ..NetGraph::default()
        };
        let lines = run(
            "SeriesPassives",
            "series",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![
                card("C1", "10k", "0%", "", ""),
                card("C2", "10k", "0%", "", ""),
            ]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
        assert!(lines[0].name.contains("20kohm"), "{}", lines[0].name);
    }

    #[test]
    fn a_board_without_a_series_pair_fails_only_when_one_is_expected() {
        let graph = || NetGraph {
            components: vec![component("R1", "10k", "C1")],
            nets: vec![
                copper_net("IN", vec![pin("R1", "1"), pin("U1", "1")], vec![]),
                copper_net("OUT", vec![pin("R1", "2"), pin("U1", "2")], vec![]),
            ],
            ..NetGraph::default()
        };
        let lines = |spec: Value| {
            let cards = FixedCards(vec![card("C1", "10k", "0%", "", "")]);
            run(
                "SeriesPassives",
                "series",
                &spec,
                &FixedGraph(graph()),
                &cards,
            )
            .unwrap()
        };
        let nothing = lines(json!({"project": "board.kicad_pro"}));
        assert_eq!(nothing.len(), 1);
        assert_eq!(nothing[0].status, crate::ports::TestStatus::Passed);
        assert_eq!(nothing[0].printed(), ["no two parts in series"]);
        let expect = json!({"R1/R2": {"min": "19k", "max": "21k"}});
        let missing = lines(json!({"project": "board.kicad_pro", "expect": expect}));
        assert_eq!(missing[0].status, crate::ports::TestStatus::Failed);
        assert_eq!(missing[0].name, "R1/R2");
    }

    #[test]
    fn a_parallel_rc_reports_tau() {
        let graph = NetGraph {
            components: vec![
                component("R1", "10k", "C1"),
                component("C1", "100nF", "C100"),
            ],
            nets: vec![
                copper_net(
                    "A",
                    vec![pin("R1", "1"), pin("C1", "1"), pin("U1", "1")],
                    vec![],
                ),
                copper_net(
                    "B",
                    vec![pin("R1", "2"), pin("C1", "2"), pin("U1", "2")],
                    vec![],
                ),
            ],
            ..NetGraph::default()
        };
        let lines = run(
            "TimeConstant",
            "tau",
            &json!({"project": "board.kicad_pro"}),
            &FixedGraph(graph),
            &FixedCards(vec![
                card("C1", "10k", "0%", "", ""),
                cap_card("C100", "100nF", "16V"),
            ]),
        )
        .unwrap();
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{:?}",
            lines[0]
        );
        assert!(lines[0].name.contains("1ms"), "{}", lines[0].name);
    }

    #[test]
    fn each_schema_accepts_its_example_and_rejects_a_foreign_field() {
        use super::super::scheduler::{schema_problems, LoadedTest};
        let samples = [
            ("CatalogValue", json!({"project": "a.kicad_pro"})),
            (
                "ResistorPower",
                json!({"project": "a.kicad_pro", "rails": {"GND": {"min": "0V", "max": "0V"}}, "powerHeadroom": 2}),
            ),
            (
                "VoltageRating",
                json!({"project": "a.kicad_pro", "rails": {"GND": {"min": "0V", "max": "0V"}}}),
            ),
            (
                "Divider",
                json!({"project": "a.kicad_pro", "rails": {"GND": {"min": "0V", "max": "0V"}}}),
            ),
            ("TimeConstant", json!({"project": "a.kicad_pro"})),
            ("ParallelPassives", json!({"project": "a.kicad_pro"})),
            ("SeriesPassives", json!({"project": "a.kicad_pro"})),
        ];
        for (type_name, spec) in samples {
            let test = LoadedTest {
                name: "t".into(),
                type_name: type_name.into(),
                spec,
            };
            assert_eq!(schema_problems(&test), [""; 0], "{type_name}");
        }
        let rejected = LoadedTest {
            name: "t".into(),
            type_name: "CatalogValue".into(),
            spec: json!({"project": "a.kicad_pro", "rails": {}}),
        };
        assert_eq!(schema_problems(&rejected).len(), 1);
    }

    #[test]
    fn empty_rails_fail_the_power_test() {
        let lines = run(
            "ResistorPower",
            "power",
            &json!({"project": "board.kicad_pro", "rails": {}}),
            &FixedGraph(NetGraph::default()),
            &FixedCards(vec![]),
        )
        .unwrap();
        assert_eq!(lines[0].status, crate::ports::TestStatus::Failed);
        assert!(!lines[0].subtest);
        assert!(lines[0].texts()[0].contains("no rails"));
    }

    #[test]
    fn a_time_accepts_the_micro_sign_like_other_quantities() {
        assert_eq!(
            parse_seconds("4.7µs").unwrap(),
            parse_seconds("4.7us").unwrap()
        );
        assert_eq!(
            parse_seconds("4.7μs").unwrap(),
            parse_seconds("4.7us").unwrap()
        );
        assert!((parse_seconds("1 µs").unwrap() - 1e-6).abs() < 1e-18);
        assert_eq!(parse_seconds("2ms").unwrap(), 2e-3);
        assert_eq!(parse_seconds("0.5s").unwrap(), 0.5);
    }

    #[test]
    fn a_bare_time_number_asks_for_a_unit() {
        assert!(parse_seconds("10").unwrap_err().contains("needs a unit"));
        assert!(parse_seconds("abc").unwrap_err().contains("unrecognized"));
        assert!(parse_seconds("infs").is_err());
    }

    #[test]
    fn a_time_constant_window_in_micro_sign_units_is_read() {
        let graph = NetGraph {
            components: vec![
                component("R1", "10k", "C10"),
                Component {
                    symbol: "Device:C".into(),
                    ..component("C1", "100n", "C20")
                },
            ],
            nets: vec![
                copper_net("A", vec![pin("R1", "1"), pin("C1", "1")], vec![]),
                copper_net("B", vec![pin("R1", "2"), pin("C1", "2")], vec![]),
            ],
            ..NetGraph::default()
        };
        let lines = run(
            "TimeConstant",
            "tau",
            &json!({
                "project": "board.kicad_pro",
                "expect": { "C1/R1": { "min": "850µs", "max": "1150μs" } }
            }),
            &FixedGraph(graph),
            &FixedCards(vec![
                card("C10", "10k", "1%", "", ""),
                cap_card("C20", "100nF", "50V"),
            ]),
        )
        .unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(
            lines[0].status,
            crate::ports::TestStatus::Passed,
            "{lines:?}"
        );
    }

    #[test]
    fn a_link_resistor_between_rails_is_skipped_with_a_current_hint() {
        let graph = between("R1", "+5V", "+5V_USB", "1", "2");
        let lines = run(
            "ResistorPower",
            "power",
            &json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+5V": { "min": "4.75V", "max": "5.25V" },
                    "+5V_USB": { "min": "4.5V", "max": "5.5V" }
                }
            }),
            &FixedGraph(graph),
            &FixedCards(vec![card("C10", "0ohm", "1%", "0.125W", "")]),
        )
        .unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].status, crate::ports::TestStatus::Skipped);
        assert_eq!(lines[0].name, "R1");
        assert!(lines[0].texts()[0].contains("current rating"));
    }

    #[test]
    fn a_resistor_just_above_the_link_threshold_is_still_rated_by_power() {
        let graph = between("R1", "+3V3", "GND", "1", "2");
        let lines = run(
            "ResistorPower",
            "power",
            &json!({
                "project": "board.kicad_pro",
                "rails": {
                    "+3V3": { "min": "3.3V", "max": "3.3V" },
                    "GND": { "min": "0V", "max": "0V" }
                }
            }),
            &FixedGraph(graph),
            &FixedCards(vec![card("C10", "1ohm", "1%", "0.25W", "")]),
        )
        .unwrap();
        assert_eq!(lines[0].status, crate::ports::TestStatus::Failed);
        assert!(lines[0].name.starts_with("R1 "));
    }
}
