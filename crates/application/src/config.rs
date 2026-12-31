//! `pcbcraft.yaml` next to the project.

mod edit;

use std::collections::BTreeMap;
use std::path::PathBuf;

use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_yaml::{Mapping, Value};
use thiserror::Error;

use crate::live::OnErrors;
use crate::product::{self, Product};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub skipped: Vec<String>,
    pub groups: BTreeMap<String, Vec<String>>,
    /// Scripts the project names, for `pcbcraft script run --name`.
    pub scripts: BTreeMap<String, NamedScript>,
    /// Panels the project names, for `pcbcraft panel make NAME`.
    pub panels: BTreeMap<String, NamedPanel>,
    pub kicad: KicadConfig,
    pub export: ExportConfig,
    pub product: Product,
}

/// One entry under `panels`: the arguments of `panel make`, each under the name of
/// its flag. The command reads their values as it reads those of its flags, so both
/// always know the same ones.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(transparent)]
pub struct NamedPanel(pub serde_json::Map<String, serde_json::Value>);

/// All but `dry_run`, which says something about one call and not about the panel.
pub const PANEL_KEYS: [&str; 16] = [
    "input",
    "board",
    "rows",
    "columns",
    "outside",
    "cut",
    "gap",
    "rails",
    "rail_width",
    "tab_width",
    "tab_sides",
    "tab_at",
    "marks",
    "fab",
    "output",
    "on_errors",
];

/// The files for the fabricator.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExportConfig {
    /// The turns and offsets of the project for the CPL, relative to
    /// `pcbcraft.yaml`.
    pub corrections: Option<PathBuf>,
}

/// Work on the board that is open in KiCad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KicadConfig {
    /// For an `apply` that does not say it itself.
    pub on_errors: OnErrors,
}

/// One entry under `scripts`: a file relative to the project directory.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedScript {
    pub file: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("pcbcraft.yaml: {0}")]
    Yaml(String),
    #[error("pcbcraft.yaml: skipped entry must not be empty")]
    EmptySkip,
    #[error("pcbcraft.yaml: group name must not be empty")]
    EmptyGroupName,
    #[error("pcbcraft.yaml: group entry must not be empty")]
    EmptyGroupEntry,
    #[error("pcbcraft.yaml: group '{group}' repeats '{name}'")]
    RepeatedGroupEntry { group: String, name: String },
    #[error("pcbcraft.yaml: script '{0}' needs a name and a file")]
    EmptyScript(String),
    #[error("pcbcraft.yaml: product.{0}")]
    Product(String),
    #[error("pcbcraft.yaml: '{0}' is no name for a panel, because its file is called like it")]
    PanelName(String),
    #[error("pcbcraft.yaml: panel '{panel}': {what}")]
    PanelKey { panel: String, what: String },
    #[error("pcbcraft.yaml is written in a way that nothing can be added to it without losing its comments. Add it yourself, under tests.groups.{group}: {names}")]
    OwnStyle { group: String, names: String },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    #[serde(default)]
    tests: TestsConfig,
    #[serde(default)]
    scripts: BTreeMap<String, NamedScript>,
    #[serde(default)]
    panels: BTreeMap<String, NamedPanel>,
    #[serde(default)]
    kicad: KicadConfig,
    #[serde(default)]
    export: ExportConfig,
    #[serde(default)]
    product: product::Written,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TestsConfig {
    #[serde(default)]
    skipped: Vec<String>,
    #[serde(default)]
    groups: BTreeMap<String, Vec<String>>,
}

pub fn parse_config(text: &str) -> Result<Config, ConfigError> {
    if text.trim().is_empty() {
        return Ok(Config::default());
    }
    let file: FileConfig =
        serde_yaml::from_str(text).map_err(|err| ConfigError::Yaml(err.to_string()))?;
    if file
        .tests
        .skipped
        .iter()
        .any(|entry| entry.trim().is_empty())
    {
        return Err(ConfigError::EmptySkip);
    }
    if let Some((name, _)) = file
        .scripts
        .iter()
        .find(|(name, script)| name.trim().is_empty() || script.file.trim().is_empty())
    {
        return Err(ConfigError::EmptyScript(name.clone()));
    }
    for (name, panel) in &file.panels {
        ensure_panel(name, panel)?;
    }
    let product = file.product.read();
    let product = product.map_err(|err| ConfigError::Product(format!("{err:#}")))?;
    Ok(Config {
        skipped: file.tests.skipped,
        groups: normalize_groups(file.tests.groups)?,
        scripts: file.scripts,
        panels: file.panels,
        kicad: file.kicad,
        export: file.export,
        product,
    })
}

fn ensure_panel(name: &str, panel: &NamedPanel) -> Result<(), ConfigError> {
    // `panel make` tells a name from a file by the ending.
    let is_path = name.contains(['/', '\\', ':']) || name.contains(".kicad_");
    if name.trim().is_empty() || is_path {
        return Err(ConfigError::PanelName(name.into()));
    }
    let is_known = |key: &String| PANEL_KEYS.contains(&key.as_str());
    match panel.0.keys().find(|key| !is_known(key)) {
        Some(key) => Err(ConfigError::PanelKey {
            panel: name.into(),
            what: unknown("key", key, &PANEL_KEYS),
        }),
        None => Ok(()),
    }
}

/// Add test names under `tests.groups`. An empty name list still creates the group.
/// Names already present are left in place, and so is the rest of the text with
/// its comments. A broken document is returned as an error.
pub fn ensure_groups(text: &str, additions: &[(&str, &[&str])]) -> Result<String, ConfigError> {
    for (group, names) in additions {
        if group.trim().is_empty() {
            return Err(ConfigError::EmptyGroupName);
        }
        for name in *names {
            normalize_test_name(name)?;
        }
    }

    let mut root: Value = if text.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(text).map_err(|err| ConfigError::Yaml(err.to_string()))?
    };
    if root.is_null() {
        root = Value::Mapping(Mapping::new());
    }
    let Some(root_map) = root.as_mapping_mut() else {
        return Err(ConfigError::Yaml("document must be a mapping".into()));
    };
    ensure_mapping(root_map, "tests")?;
    let tests = root_map
        .get_mut("tests")
        .and_then(Value::as_mapping_mut)
        .expect("tests mapping");
    ensure_mapping(tests, "groups")?;
    let groups = tests
        .get_mut("groups")
        .and_then(Value::as_mapping_mut)
        .expect("groups mapping");

    let mut missing = Vec::new();
    for (group, names) in additions {
        ensure_sequence(groups, group)?;
        let seq = groups
            .get_mut(*group)
            .and_then(Value::as_sequence_mut)
            .expect("group list");
        let mut normalized = Vec::new();
        for item in seq.iter() {
            let Some(raw) = item.as_str() else {
                return Err(ConfigError::Yaml(format!(
                    "group '{group}' entries must be strings"
                )));
            };
            let name = normalize_test_name(raw)?;
            if normalized.iter().any(|existing| existing == &name) {
                return Err(ConfigError::RepeatedGroupEntry {
                    group: (*group).to_string(),
                    name,
                });
            }
            normalized.push(name);
        }
        let mut new = Vec::new();
        for name in *names {
            let name = normalize_test_name(name)?;
            if !normalized.contains(&name) && !new.contains(&name) {
                new.push(name);
            }
        }
        seq.extend(new.iter().cloned().map(Value::String));
        missing.push((*group, new));
    }

    let mut edited = Some(text.to_string());
    for (group, names) in &missing {
        let path = ["tests", "groups", group];
        edited = edited.and_then(|text| edit::add_to_list(&text, &path, names));
    }
    let says_it = |text: &String| serde_yaml::from_str::<Value>(text).is_ok_and(|own| own == root);
    if let Some(edited) = edited.filter(says_it) {
        return Ok(edited);
    }
    if let (true, Some((group, names))) = (text.contains('#'), missing.first()) {
        return Err(ConfigError::OwnStyle {
            group: group.to_string(),
            names: names.join(", "),
        });
    }
    serde_yaml::to_string(&root).map_err(|err| ConfigError::Yaml(err.to_string()))
}

fn normalize_groups(
    groups: BTreeMap<String, Vec<String>>,
) -> Result<BTreeMap<String, Vec<String>>, ConfigError> {
    let mut out = BTreeMap::new();
    for (group, names) in groups {
        if group.trim().is_empty() {
            return Err(ConfigError::EmptyGroupName);
        }
        let mut seen = Vec::new();
        for name in names {
            let normalized = normalize_test_name(&name)?;
            if seen.iter().any(|existing| existing == &normalized) {
                return Err(ConfigError::RepeatedGroupEntry {
                    group,
                    name: normalized,
                });
            }
            seen.push(normalized);
        }
        out.insert(group, seen);
    }
    Ok(out)
}

fn normalize_test_name(name: &str) -> Result<String, ConfigError> {
    let stripped = name.strip_suffix(".json").unwrap_or(name);
    if stripped.trim().is_empty() {
        Err(ConfigError::EmptyGroupEntry)
    } else {
        Ok(stripped.to_string())
    }
}

fn ensure_mapping(parent: &mut Mapping, key: &str) -> Result<(), ConfigError> {
    match parent.get(key) {
        None | Some(Value::Null) => {
            parent.insert(
                Value::String(key.to_string()),
                Value::Mapping(Mapping::new()),
            );
            Ok(())
        }
        Some(Value::Mapping(_)) => Ok(()),
        Some(_) => Err(ConfigError::Yaml(format!("{key} must be a mapping"))),
    }
}

fn ensure_sequence(parent: &mut Mapping, key: &str) -> Result<(), ConfigError> {
    match parent.get(key) {
        None | Some(Value::Null) => {
            parent.insert(Value::String(key.to_string()), Value::Sequence(Vec::new()));
            Ok(())
        }
        Some(Value::Sequence(_)) => Ok(()),
        Some(_) => Err(ConfigError::Yaml(format!("group '{key}' must be a list"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::Radio;

    #[test]
    fn reads_named_scripts() {
        let config = parse_config(
            "scripts:\n  route-hint:\n    file: scripts/route.rhai\n    description: Draw a route\n  bare:\n    file: b.rhai\n",
        )
        .unwrap();
        assert_eq!(config.scripts["route-hint"].file, "scripts/route.rhai");
        assert_eq!(config.scripts["route-hint"].description, "Draw a route");
        assert_eq!(config.scripts["bare"].description, "");
        assert_eq!(
            parse_config("scripts:\n  x:\n    file: ''\n").unwrap_err(),
            ConfigError::EmptyScript("x".into())
        );
        assert!(parse_config("scripts:\n  x:\n    path: a.rhai\n").is_err());
    }

    #[test]
    fn a_panel_has_the_keys_of_the_flags() {
        let text = "panels:\n  order:\n    input: [main.kicad_pro, relay.kicad_pro]\n    rows: [1, relay:3]\n    gap: 2.5\n    marks: false\n";
        let config = parse_config(text).unwrap();
        let own = serde_json::json!({"input": ["main.kicad_pro", "relay.kicad_pro"],
            "rows": [1, "relay:3"], "gap": 2.5, "marks": false});
        assert_eq!(
            serde_json::Value::Object(config.panels["order"].0.clone()),
            own
        );

        let error = |text: &str| parse_config(text).unwrap_err().to_string();
        let said = error("panels:\n  order:\n    tab-side: left\n");
        let expected = "pcbcraft.yaml: panel 'order': no key 'tab-side'; did you mean 'tab_sides'?";
        assert_eq!(said, expected);
        assert!(error("panels:\n  order:\n    dry_run: true\n").contains("no key"));
        for name in ["''", "a/b", "main.kicad_pro"] {
            let said = error(&format!("panels:\n  {name}:\n    rows: 2\n"));
            assert!(said.contains("no name for a panel"), "{said}");
        }
    }

    #[test]
    fn a_product_says_what_a_cable_reaches_and_what_switches() {
        let text = "product:\n  ports:\n    J1: { cable: 1.5m }\n    J2: { cable: 2000mm, shielded: true }\n    SW1:\n  frequencies:\n    U3: 500kHz ±20%\n    CLK: 25e6\n";
        let product = parse_config(text).unwrap().product;
        let ports = product.ports.unwrap();
        let cables: Vec<_> = ports.values().map(|port| port.cable).collect();
        assert_eq!(cables, [Some(1.5), Some(2.0), None]);
        assert!(ports["J2"].is_shielded && !ports["J1"].is_shielded);
        let own = ["U3", "CLK"].map(|name| product.frequencies[name]);
        assert_eq!(own.map(|own| own.hertz), [500e3, 25e6]);
        assert_eq!(own.map(|own| own.tolerance), [Some(0.2), None]);
        assert_eq!(parse_config("tests: {}\n").unwrap().product.ports, None);

        let error = |text: &str| parse_config(text).unwrap_err().to_string();
        let said = error("product:\n  ports:\n    J1: { cable: long }\n");
        assert!(said.contains("product.ports.J1.cable: "), "{said}");
        let said = error("product:\n  frequencies: { U3: 0Hz }\n");
        assert_eq!(
            said,
            "pcbcraft.yaml: product.frequencies.U3: has to be above 0"
        );
        assert!(error("product:\n  ports:\n    J1: { cabel: 1m }\n").contains("cabel"));
    }

    #[test]
    fn a_radio_says_what_it_sends_and_what_nobody_knows_stays_open() {
        let text = "product:\n  radio:\n    - { part: U1, band: 2.4GHz, power: 17dBm, chains: 2, gain: -2.5dBi, loss: 1dB }\n    - { part: U1, name: stub, band: 868MHz, external: true }\n";
        let radio = parse_config(text).unwrap().product.radio;
        let numbers = |own: &Radio| (own.band, own.power, own.gain, own.loss);
        assert_eq!(
            numbers(&radio[0]),
            (2.4e9, Some(17.0), Some(-2.5), Some(1.0))
        );
        assert_eq!(numbers(&radio[1]), (868e6, None, None, None));
        assert_eq!([radio[0].chains, radio[1].chains], [Some(2), None]);
        assert!(radio[1].is_external && !radio[0].is_external);
        assert_eq!(radio[1].name.as_deref(), Some("stub"));

        let error = |own: &str| {
            let text = format!("product:\n  radio:\n    - {{ part: U1, {own} }}\n");
            parse_config(&text).unwrap_err().to_string()
        };
        for (own, wanted) in [
            ("band: 2.4GHz, power: 50mW", "radio, entry 1 (U1): power: "),
            ("band: 2.4GHz, gain: 2dB", "gain: "),
            ("band: 2.4GHz, loss: -1dB", "loss: has to be 0dB or more"),
            ("band: 0Hz", "band: has to be above 0"),
            ("band: 2.4GHz, chains: 0", "chains: has to be 1 or more"),
            ("band: 2.4GHz, chains: 1.5", "1.5"),
            ("band: 2.4GHz, chains: -2", "-2"),
            ("power: 17dBm", "band"),
            ("band: 2.4GHz, limit: 20dBm", "limit"),
        ] {
            let said = error(own);
            assert!(said.contains(wanted), "{said}");
        }
    }

    #[test]
    fn a_product_names_what_only_a_document_can_show() {
        let text =
            "product:\n  documents:\n    radiated emissions:\n    discharge at J1: lab/esd.pdf\n";
        let documents = parse_config(text).unwrap().product.documents;
        let file = PathBuf::from("lab/esd.pdf");
        assert_eq!(documents["discharge at J1"], Some(file));
        assert_eq!(documents["radiated emissions"], None);
        let err = parse_config("product:\n  documents: { esd: '' }\n").unwrap_err();
        assert!(err.to_string().contains("product.documents.esd: "), "{err}");
    }

    #[test]
    fn a_board_can_keep_changes_that_the_drc_refuses() {
        let on_errors = |text: &str| parse_config(text).map(|config| config.kicad.on_errors);
        assert_eq!(on_errors("tests: {}\n"), Ok(OnErrors::TakeBack));
        assert_eq!(on_errors("kicad:\n  on_errors: keep\n"), Ok(OnErrors::Keep));
        let err = on_errors("kicad:\n  on_errors: ignore\n").unwrap_err();
        assert!(err.to_string().contains("take_back"), "{err}");
    }

    #[test]
    fn a_project_can_name_its_corrections_of_the_cpl() {
        let config = parse_config("export:\n  corrections: jlcpcb/turns.yaml\n").unwrap();
        let file = PathBuf::from("jlcpcb/turns.yaml");
        assert_eq!(config.export.corrections, Some(file));
        assert!(parse_config("export:\n  local: turns.yaml\n").is_err());
    }

    #[test]
    fn reads_skipped_ids() {
        let config = parse_config("tests:\n  skipped:\n    - VoltageRating.C21\n").unwrap();
        assert_eq!(config.skipped, vec!["VoltageRating.C21"]);
        assert!(config.groups.is_empty());
    }

    #[test]
    fn an_unknown_key_is_rejected() {
        let err = parse_config("tests:\n  skip:\n    - VoltageRating.C21\n").unwrap_err();
        assert!(err.to_string().contains("pcbcraft.yaml"));
    }

    #[test]
    fn a_blank_skip_is_rejected() {
        assert_eq!(
            parse_config("tests:\n  skipped: ['']\n").unwrap_err(),
            ConfigError::EmptySkip
        );
    }

    #[test]
    fn reads_groups_and_strips_the_json_suffix() {
        let config = parse_config(
            "tests:\n  groups:\n    supplier:\n      - availability-test.json\n    quick: []\n",
        )
        .unwrap();
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some([].as_slice())
        );
    }

    #[test]
    fn a_blank_group_name_or_entry_is_rejected() {
        assert_eq!(
            parse_config("tests:\n  groups:\n    '':\n      - power\n").unwrap_err(),
            ConfigError::EmptyGroupName
        );
        assert_eq!(
            parse_config("tests:\n  groups:\n    quick:\n      - ''\n").unwrap_err(),
            ConfigError::EmptyGroupEntry
        );
    }

    #[test]
    fn a_repeated_group_entry_is_rejected() {
        assert_eq!(
            parse_config("tests:\n  groups:\n    quick:\n      - power\n      - power.json\n")
                .unwrap_err(),
            ConfigError::RepeatedGroupEntry {
                group: "quick".into(),
                name: "power".into(),
            }
        );
    }

    #[test]
    fn ensure_groups_creates_a_file_and_keeps_skipped_entries() {
        let updated = ensure_groups(
            "tests:\n  skipped:\n    - VoltageRating.C21\n",
            &[("supplier", &["availability-test.json"]), ("quick", &[])],
        )
        .unwrap();
        let config = parse_config(&updated).unwrap();
        assert_eq!(config.skipped, vec!["VoltageRating.C21"]);
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some([].as_slice())
        );
        assert!(!config.groups["quick"]
            .iter()
            .any(|name| name == "availability-test"));

        let again = ensure_groups(
            &updated,
            &[("supplier", &["availability-test"]), ("quick", &[])],
        )
        .unwrap();
        let config = parse_config(&again).unwrap();
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
    }

    #[test]
    fn ensure_groups_keeps_other_groups_and_a_foreign_key() {
        let updated = ensure_groups(
            "board: radio\ntests:\n  groups:\n    quick:\n      - resistor-power\n    fab:\n      - drc-test\n",
            &[("supplier", &["availability-test"]), ("quick", &[])],
        )
        .unwrap();
        assert!(updated.contains("board:"), "{updated}");
        assert!(updated.contains("radio"), "{updated}");
        let err = parse_config(&updated).unwrap_err();
        assert!(err.to_string().contains("pcbcraft.yaml"), "{err}");
        let without_foreign = updated
            .lines()
            .filter(|line| !line.starts_with("board:"))
            .collect::<Vec<_>>()
            .join("\n");
        let config = parse_config(&without_foreign).unwrap();
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some(["resistor-power".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("fab").map(Vec::as_slice),
            Some(["drc-test".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
    }

    #[test]
    fn a_way_to_write_that_nobody_can_add_to_never_loses_a_comment() {
        let text = "tests: { groups: { quick: [a] } }\n";
        let additions: [(&str, &[&str]); 1] = [("quick", &["b"])];
        let config = parse_config(&ensure_groups(text, &additions).unwrap()).unwrap();
        assert_eq!(config.groups["quick"], ["a", "b"]);
        let err = ensure_groups(&format!("{text}# mine\n"), &additions).unwrap_err();
        assert!(err.to_string().ends_with("tests.groups.quick: b"), "{err}");
    }

    #[test]
    fn a_broken_document_is_not_rewritten() {
        let err = ensure_groups("tests: [\n", &[("quick", &[])]).unwrap_err();
        assert!(err.to_string().contains("pcbcraft.yaml"), "{err}");
    }
}
