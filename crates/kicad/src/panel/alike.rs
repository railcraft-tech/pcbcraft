//! How a board is made, so that boards that cannot be one piece are found.

use anyhow::Result;
use pcbcraft_domain::geometry::BoardGeometry;
use pcbcraft_domain::panel::Make;

use crate::form::Form;
use crate::geometry::parse_facts;

/// About a place on the board, or how it is shown and plotted.
const NOT_OF_THE_BOARD: [&str; 5] = [
    "stackup",
    "aux_axis_origin",
    "grid_origin",
    "pcbplotparams",
    "zone_defaults",
];

/// `text` is as KiCad has just written it, so that two boards say the same thing
/// in the same way.
pub(super) fn make_of(text: &str, geometry: &BoardGeometry) -> Result<Make> {
    let facts = parse_facts(text)?;
    let setup = Form::first(text).and_then(|root| root.child(text, "setup"));
    let rows = setup.map_or_else(Vec::new, |setup| setup.children(text));
    let settings = rows.iter().map(|row| {
        let name = row.head(text);
        let words: Vec<&str> = row.text(text).split_whitespace().collect();
        let value = words.join(" ");
        let value = value[1 + name.len()..value.len() - 1].trim();
        (name.to_string(), value.to_string())
    });
    let settings = settings.filter(|(name, _)| !NOT_OF_THE_BOARD.contains(&name.as_str()));
    let stackup = setup.and_then(|setup| setup.child(text, "stackup"));
    let rows = stackup.map_or_else(Vec::new, |stackup| stackup.children(text));
    let color = |layer: &str| {
        let row = rows
            .iter()
            .find(|row| row.string(text, 0).as_deref() == Some(layer));
        row?.child(text, "color")?.string(text, 0)
    };
    let finish = stackup.and_then(|own| own.child(text, "copper_finish"));
    // Without a word about it, there is none.
    let is_on = |form: Option<Form>, name: &str| {
        let own = form.and_then(|form| form.child(text, name));
        let own = own.map(|own| own.text(text).trim_end_matches(')'));
        let own = own.and_then(|own| own.split_whitespace().nth(1));
        Some(own.unwrap_or("no").to_string())
    };
    let plot = setup.and_then(|setup| setup.child(text, "pcbplotparams"));
    let choices = [
        ("edge plating", is_on(stackup, "edge_plating")),
        ("castellated pads", is_on(stackup, "castellated_pads")),
        ("edge connector", is_on(stackup, "edge_connector")),
        (
            "impedance control",
            is_on(stackup, "dielectric_constraints"),
        ),
        (
            "silkscreen cut away over openings of the mask",
            is_on(plot, "subtractmaskfromsilk"),
        ),
        ("solder mask", color("F.Mask")),
        ("solder mask at the back", color("B.Mask")),
        ("silkscreen", color("F.SilkS")),
        ("copper finish", finish.and_then(|own| own.string(text, 0))),
    ];
    let choices = choices.into_iter();
    Ok(Make {
        copper_layers: geometry.copper_layers.len(),
        thickness_mm: facts.thickness_mm,
        outer_copper_mm: geometry.outer_copper_mm,
        inner_copper_mm: geometry.inner_copper_mm,
        insulation: facts.dielectrics,
        settings: settings.collect(),
        choices: choices
            .filter_map(|(what, own)| Some((what, own?)))
            .filter(|(_, own)| !matches!(own.as_str(), "" | "None" | "Not specified"))
            .collect(),
    })
}
