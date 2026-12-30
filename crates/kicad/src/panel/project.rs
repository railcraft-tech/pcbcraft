//! The project of a panel: the rules of the board, the class of each net under
//! its new names, and which board it is a panel of.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::ClearanceRules;
use pcbcraft_domain::panel::Panel;
use serde_json::{json, Map, Value};

/// Text variables of the project. KiCad keeps them when it saves the panel.
const PANEL_OF: &str = "PANEL_OF";
const BOARD_SHA256: &str = "PANEL_BOARD_SHA256";
/// These are about a schematic, or about the sheets of one.
const NOT_OF_A_PANEL: [&str; 5] = ["boards", "cvpcb", "erc", "schematic", "sheets"];

pub(super) struct Source<'a> {
    /// The way from the panel to the board.
    pub board: &'a str,
    pub sha256: &'a str,
    /// The text of the project of the board, when it has one.
    pub project: Option<&'a str>,
    pub rules: Option<&'a ClearanceRules>,
}

pub(super) fn panel_project(
    source: &Source,
    panel: &Panel,
    nets: &BTreeSet<String>,
    file_name: &str,
) -> Result<String> {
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
    nets_of.insert("netclass_assignments".into(), classes(source, panel, nets));
    let variables = within(root, &["text_variables"]);
    variables.insert(PANEL_OF.into(), source.board.into());
    variables.insert(BOARD_SHA256.into(), source.sha256.into());
    Ok(serde_json::to_string_pretty(&project)? + "\n")
}

/// The classes of every net that has others than the default one.
fn classes(source: &Source, panel: &Panel, nets: &BTreeSet<String>) -> Value {
    let Some(rules) = source.rules else {
        return Value::Null;
    };
    let mut found = Map::new();
    for net in nets {
        let mut classes = rules.net_rule(Some(net)).classes;
        classes.retain(|class| class != "Default");
        if classes.is_empty() {
            continue;
        }
        for copy in &panel.copies {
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

/// What the text variables of a project say about the board of the panel: the
/// way to it, and the SHA-256 it had.
pub(super) fn panel_of(project: &str) -> Option<(String, String)> {
    let project: Value = serde_json::from_str(project).ok()?;
    let variables = project.get("text_variables")?;
    let text = |key: &str| Some(variables.get(key)?.as_str()?.to_string());
    Some((text(PANEL_OF)?, text(BOARD_SHA256).unwrap_or_default()))
}
