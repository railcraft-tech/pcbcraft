//! The project of a panel: the rules of a board, the class of each of its nets
//! under their new names, and of which boards it is a panel.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::ClearanceRules;
use pcbcraft_domain::panel::Panel;
use serde_json::{json, Map, Value};

/// Text variables of the project. KiCad keeps them when it saves the panel. Those
/// of a second board have `_2` behind them, and so on.
const PANEL_OF: &str = "PANEL_OF";
const BOARD_SHA256: &str = "PANEL_BOARD_SHA256";
/// How many copies a board has, when there are several boards.
const COPIES: &str = "PANEL_COPIES";
/// The names of the copies that are turned by 180 degrees, when there are any. What
/// is written about a place on the board is the other way around on them.
const TURNED: &str = "PANEL_TURNED";
/// These are about a schematic, or about the sheets of one.
const NOT_OF_A_PANEL: [&str; 5] = ["boards", "cvpcb", "erc", "schematic", "sheets"];

/// A board, for the project.
pub(super) struct Source<'a> {
    /// The way from the panel to it.
    pub board: String,
    pub sha256: String,
    /// The text of its project, when it has one.
    pub project: Option<&'a str>,
    pub rules: Option<&'a ClearanceRules>,
    pub nets: &'a BTreeSet<String>,
}

/// With the settings of the board that has this index.
pub(super) fn panel_project(
    sources: &[Source],
    index: usize,
    panel: &Panel,
    file_name: &str,
) -> Result<String> {
    let source = &sources[index];
    let project = source.project.map(serde_json::from_str).transpose();
    let project = project.context("the project of the board is not JSON")?;
    let mut project = project.unwrap_or_else(|| json!({}));
    let root = project.as_object_mut();
    let root = root.context("the project of the board is not a JSON object")?;
    for name in NOT_OF_A_PANEL {
        root.remove(name);
    }
    within(root, &["meta"]).insert("filename".into(), file_name.into());
    let settings = within(root, &["board", "design_settings"]);
    settings.insert("drc_exclusions".into(), json!([]));
    // The board was compared with its libraries. The panel is where none are. And
    // the holes of a tab may be in a courtyard: nothing is screwed into them.
    let severities = within(settings, &["rule_severities"]);
    for kind in [
        "lib_footprint_issues",
        "lib_footprint_mismatch",
        "npth_inside_courtyard",
    ] {
        severities.insert(kind.into(), "ignore".into());
    }
    let nets_of = within(root, &["net_settings"]);
    nets_of.insert("net_colors".into(), Value::Null);
    nets_of.insert("netclass_patterns".into(), json!([]));
    nets_of.insert("netclass_assignments".into(), classes(source, index, panel));
    let variables = within(root, &["text_variables"]);
    for (index, own) in sources.iter().enumerate() {
        variables.insert(key(PANEL_OF, index), own.board.clone().into());
        variables.insert(key(BOARD_SHA256, index), own.sha256.clone().into());
        if sources.len() > 1 {
            let copies = panel.copies.iter().filter(|copy| copy.board == index);
            variables.insert(key(COPIES, index), copies.count().to_string().into());
        }
    }
    let turned = panel.copies.iter().filter(|copy| copy.is_turned);
    let turned: Vec<String> = turned.map(|copy| copy.name(panel.names)).collect();
    if !turned.is_empty() {
        variables.insert(TURNED.into(), turned.join(" ").into());
    }
    Ok(serde_json::to_string_pretty(&project)? + "\n")
}

fn key(name: &str, index: usize) -> String {
    match index {
        0 => name.to_string(),
        index => format!("{name}_{}", index + 1),
    }
}

/// The classes of every net of a board that has others than the default one.
fn classes(source: &Source, index: usize, panel: &Panel) -> Value {
    let Some(rules) = source.rules else {
        return Value::Null;
    };
    let mut found = Map::new();
    for net in source.nets {
        let mut classes = rules.net_rule(Some(net)).classes;
        classes.retain(|class| class != "Default");
        if classes.is_empty() {
            continue;
        }
        for copy in panel.copies.iter().filter(|copy| copy.board == index) {
            found.insert(panel.names.net(copy.number, net), json!(classes));
        }
    }
    match found.is_empty() {
        true => Value::Null,
        false => Value::Object(found),
    }
}

/// The object at the end of a path, made when it is not there.
fn within<'a>(root: &'a mut Map<String, Value>, path: &[&str]) -> &'a mut Map<String, Value> {
    path.iter().fold(root, |object, key| {
        let slot = object.entry(*key).or_insert_with(|| json!({}));
        if !slot.is_object() {
            *slot = json!({});
        }
        slot.as_object_mut().expect("it is an object now")
    })
}

/// What the project of a panel says about one of its boards.
#[derive(Debug, PartialEq)]
pub(super) struct Of {
    /// The way to it.
    pub board: String,
    /// What it had when the panel was made.
    pub sha256: String,
    /// `None` when all copies are of this one.
    pub copies: Option<usize>,
}

/// The names of the copies that are turned.
pub(super) fn turned_of(project: &str) -> Vec<String> {
    let project: Option<Value> = serde_json::from_str(project).ok();
    let variables = project.as_ref().and_then(|own| own.get("text_variables"));
    let turned = variables.and_then(|own| own.get(TURNED)?.as_str());
    let turned = turned.into_iter().flat_map(str::split_whitespace);
    turned.map(str::to_string).collect()
}

/// The boards of a panel, in the order of their copies. `None` when it is no panel.
pub(super) fn panel_of(project: &str) -> Option<Vec<Of>> {
    let project: Value = serde_json::from_str(project).ok()?;
    let variables = project.get("text_variables")?;
    let boards = (0..).map_while(|index| {
        let text = |name: &str| Some(variables.get(key(name, index))?.as_str()?.to_string());
        Some(Of {
            board: text(PANEL_OF)?,
            sha256: text(BOARD_SHA256).unwrap_or_default(),
            copies: text(COPIES).and_then(|own| own.parse().ok()),
        })
    });
    let boards: Vec<Of> = boards.collect();
    (!boards.is_empty()).then_some(boards)
}
