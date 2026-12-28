//! The impedance of the tracks of a net, from cuts across them.

use std::collections::BTreeMap;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::field::{places, Cut, Impedance, Place, Stack};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{short, Left, Plate};
use crate::ports::FieldSolver;

/// How often to look at what is around a track.
const STEP_MM: f64 = 1.0;
/// Different cuts to calculate, those with the most track first.
const SECTIONS: usize = 8;
const MOST_SECTIONS: usize = 40;
/// Of light, in millimetres per picosecond.
const LIGHT: f64 = 0.299_792_458;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpedanceArgs {
    #[serde(default)]
    sections: Option<usize>,
}

/// Pieces of track with the same cut.
struct Section {
    cut: Cut,
    /// The middle of the first piece.
    place: Place,
    length: f64,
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
    for net in [Some(net), partner].into_iter().flatten() {
        plate.board.known_net(net)?;
    }
    ensure!(partner != Some(net), "a pair takes two different nets");
    let stack = plate.stack()?.known()?;
    let (places, arcs) = places(plate.board, &stack, net, STEP_MM);
    ensure!(!places.is_empty(), "{net} has no straight tracks");

    let mut sections: BTreeMap<String, Section> = BTreeMap::new();
    let (mut alone, mut wider) = (0.0, 0.0);
    for (place, length) in places {
        let Some(cut) = Cut::across(plate.board, &stack, place, net, partner) else {
            alone += length;
            continue;
        };
        if cut.is_wider(place) {
            wider += length;
            continue;
        }
        let section = sections.entry(cut.key()).or_insert(Section {
            cut,
            place,
            length: 0.0,
        });
        section.length += length;
    }
    if sections.is_empty() {
        ensure!(
            wider == 0.0,
            "{net} has no track that is longer than its pads"
        );
        match partner {
            Some(partner) => bail!("no track of {partner} runs beside {net} on the same layer"),
            None => bail!("there is no other copper near {net}, so its tracks have no impedance"),
        }
    }
    let mut sections: Vec<Section> = sections.into_values().collect();
    sections.sort_by(|a, b| b.length.total_cmp(&a.length));
    let whole: f64 = sections.iter().map(|own| own.length).sum();
    let skipped: f64 = sections.iter().skip(most).map(|own| own.length).sum();
    let count = sections.len();
    sections.truncate(most);

    let mut found = Vec::new();
    for section in &sections {
        found.push(solve(solver, &stack, &section.cut, left)?);
    }
    let solved = whole - skipped;
    let mean = |of: &dyn Fn(&Impedance) -> f64| {
        let all = sections.iter().zip(&found);
        all.map(|(section, own)| of(own) * section.length)
            .sum::<f64>()
            / solved
    };
    let ohms = found.iter().map(|own| own.ohms);
    let delay = |own: &Impedance| own.epsilon.sqrt() / LIGHT;
    let rows = sections.iter().zip(&found).map(|(section, own)| {
        let layer = |index: usize| plate.board.copper_layers[index].as_str();
        let cut = &section.cut;
        let planes = cut.references(&stack);
        let mut row = json!({
            "ohms": short(own.ohms),
            "lengthMm": short(section.length),
            "layer": layer(cut.layer),
            "widthMm": short(cut.width()),
            "planes": planes.iter().map(|index| layer(*index)).collect::<Vec<_>>(),
            "nearestCopperMm": short(cut.gap),
            "epsilonEff": short(own.epsilon),
            "at": [short(section.place.at.x), short(section.place.at.y)],
        });
        if let Some(gap) = cut.between() {
            row["gapMm"] = json!(short(gap));
        }
        row
    });
    let rows: Vec<Value> = rows.collect();

    let nets: Vec<&str> = [Some(net), partner].into_iter().flatten().collect();
    let mut gaps = plate.gaps(&stack, &[]);
    gaps.push(
        "assumed: solder mask of 0.02 mm with a permittivity of 3.5; tracks with straight sides"
            .into(),
    );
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
            count - most
        ));
    }
    Ok(json!({
        "nets": nets,
        "kind": if partner.is_some() { "differential" } else { "single" },
        "ohms": short(mean(&|own| own.ohms)),
        "minOhms": short(ohms.clone().fold(f64::INFINITY, f64::min)),
        "maxOhms": short(ohms.fold(0.0, f64::max)),
        "lengthMm": short(whole + alone + wider + arcs),
        "psPerMm": short(mean(&delay)),
        "sections": rows,
        "leftOut": gaps,
    }))
}

/// Two fields: with the insulation, and in a vacuum. They do not wait for each
/// other.
fn solve(solver: &dyn FieldSolver, stack: &Stack, cut: &Cut, left: Left) -> Result<Impedance> {
    let questions = cut.questions(stack);
    let limit = left();
    let (filled, empty) = std::thread::scope(|scope| {
        let other = scope.spawn(|| solver.solve(&questions[1], limit));
        let own = solver.solve(&questions[0], limit);
        (own, other.join().expect("the solver does not panic"))
    });
    Ok(cut.impedance(&questions, [&filled?, &empty?]))
}
