//! Net classes in `net_settings` of a `.kicad_pro`.
//!
//! Edits keep KiCad's formatting: only the touched class, pattern, or
//! assignment changes. The file is replaced in one rename.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::NetClassStore;
use pcbcraft_domain::net_class::{
    format_mm, NetClass, NetClassRef, NetClassTable, RefKind, LENGTH_FIELDS,
};
use serde_json::Value;

use crate::board_setup::json_edit::{
    append_array_item, class_object, find_value, force_inside, indent_of, insert_key, members,
    remove_member,
};

const CLASSES: &[&str] = &["net_settings", "classes"];
const PATTERNS: &[&str] = &["net_settings", "netclass_patterns"];
const ASSIGNMENTS: &[&str] = &["net_settings", "netclass_assignments"];

pub struct KicadNetClasses;

impl NetClassStore for KicadNetClasses {
    fn read(&self, project: &Path) -> Result<NetClassTable> {
        parse(&read(project)?)
    }

    fn upsert(&self, project: &Path, class: &NetClass) -> Result<()> {
        let mut text = read(project)?;
        upsert_text(&mut text, class)?;
        write(project, &text)
    }

    fn add_patterns(&self, project: &Path, class: &str, patterns: &[String]) -> Result<()> {
        let mut text = read(project)?;
        add_patterns_text(&mut text, class, patterns)?;
        write(project, &text)
    }

    fn remove(
        &self,
        project: &Path,
        name: &str,
        with_references: bool,
    ) -> Result<Vec<NetClassRef>> {
        let mut text = read(project)?;
        let removed = remove_text(&mut text, name, with_references)?;
        write(project, &text)?;
        Ok(removed)
    }
}

fn read(project: &Path) -> Result<String> {
    fs::read_to_string(project).with_context(|| format!("read {}", project.display()))
}

fn write(project: &Path, text: &str) -> Result<()> {
    serde_json::from_str::<Value>(text).context("the edited project is not valid JSON")?;
    let name = project.file_name().context("project file name")?;
    let temp = project.with_file_name(format!(".{}.pcbcraft-tmp", name.to_string_lossy()));
    fs::write(&temp, text).with_context(|| format!("write {}", temp.display()))?;
    fs::rename(&temp, project).with_context(|| format!("replace {}", project.display()))
}

pub fn parse(text: &str) -> Result<NetClassTable> {
    let value: Value = serde_json::from_str(text).context("project file")?;
    let mut table = NetClassTable::default();
    for item in value
        .pointer("/net_settings/classes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let mut class = NetClass::named(name);
        class.priority = item.get("priority").and_then(Value::as_i64);
        for field in LENGTH_FIELDS {
            class.set_length(field, item.get(field).and_then(Value::as_f64));
        }
        table.classes.push(class);
    }
    for item in value
        .pointer("/net_settings/netclass_patterns")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let (Some(class), Some(pattern)) = (
            item.get("netclass").and_then(Value::as_str),
            item.get("pattern").and_then(Value::as_str),
        ) {
            table.references.push(NetClassRef {
                kind: RefKind::Pattern,
                text: pattern.into(),
                class: class.into(),
            });
        }
    }
    if let Some(map) = value
        .pointer("/net_settings/netclass_assignments")
        .and_then(Value::as_object)
    {
        for (net, classes) in map {
            let names: Vec<&str> = match classes {
                Value::String(one) => vec![one.as_str()],
                Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
                _ => vec![],
            };
            for class in names {
                table.references.push(NetClassRef {
                    kind: RefKind::Assignment,
                    text: net.clone(),
                    class: class.into(),
                });
            }
        }
    }
    Ok(table)
}

fn classes_array(text: &str) -> Result<(usize, usize)> {
    match find_value(text, CLASSES) {
        Ok(span) if text.as_bytes()[span.0] == b'[' => Ok(span),
        _ => bail!("the project has no net_settings.classes; open and save it once in KiCad"),
    }
}

pub(crate) fn upsert_text(text: &mut String, class: &NetClass) -> Result<()> {
    let array = classes_array(text)?;
    if class_object(text, CLASSES, &class.name)?.is_none() {
        let mut fields: Vec<(String, String)> = class
            .lengths()
            .into_iter()
            .map(|(field, value)| (field.to_string(), format_mm(value)))
            .collect();
        fields.push(("name".into(), serde_json::to_string(&class.name)?));
        if let Some(priority) = class.priority {
            fields.push(("priority".into(), priority.to_string()));
        }
        fields.sort();
        let literal = object_literal(text, array, &fields)?;
        return append_array_item(text, array, &literal);
    }
    let mut changes = Vec::new();
    let mut set = class.lengths().into_iter().collect::<Vec<_>>();
    if let Some(priority) = class.priority {
        set.push(("priority", priority as f64));
    }
    for (field, value) in set {
        let object = class_object(text, CLASSES, &class.name)?.context("class vanished")?;
        force_inside(text, object, field, value, field, &mut changes)?;
    }
    Ok(())
}

/// A JSON object of `fields` laid out like the entries of `array`.
fn object_literal(
    text: &str,
    array: (usize, usize),
    fields: &[(String, String)],
) -> Result<String> {
    let all = members(text, array)?;
    let item_indent = match all.last() {
        Some(last) => indent_of(text, last.start),
        None => format!("{}  ", indent_of(text, array.0)),
    };
    Ok(if item_indent.starts_with('\n') {
        let inner = format!("{item_indent}  ");
        let body = fields
            .iter()
            .map(|(key, value)| format!("{inner}\"{key}\": {value}"))
            .collect::<Vec<_>>()
            .join(",");
        format!("{{{body}{item_indent}}}")
    } else {
        let body = fields
            .iter()
            .map(|(key, value)| format!("\"{key}\": {value}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{{body}}}")
    })
}

/// The `netclass_patterns` array, created when it is missing or null.
fn patterns_array(text: &mut String) -> Result<(usize, usize)> {
    match find_value(text, PATTERNS) {
        Ok(span) if text.as_bytes()[span.0] == b'[' => return Ok(span),
        Ok(span) if &text[span.0..span.1] == "null" => text.replace_range(span.0..span.1, "[]"),
        Ok(_) => bail!("net_settings.netclass_patterns is not a list"),
        Err(_) => {
            let settings = find_value(text, &["net_settings"])
                .context("the project has no net_settings; open and save it once in KiCad")?;
            insert_key(text, settings, "netclass_patterns", "[]")?;
        }
    }
    find_value(text, PATTERNS)
}

fn add_patterns_text(text: &mut String, class: &str, patterns: &[String]) -> Result<()> {
    for pattern in patterns {
        let array = patterns_array(text)?;
        let fields = [
            ("netclass".to_string(), serde_json::to_string(class)?),
            ("pattern".to_string(), serde_json::to_string(pattern)?),
        ];
        let literal = object_literal(text, array, &fields)?;
        append_array_item(text, array, &literal)?;
    }
    Ok(())
}

/// Take the last pattern of a class out of the list, and return it.
fn remove_last_pattern(text: &mut String, class: &str) -> Result<Option<String>> {
    let Ok(patterns) = find_value(text, PATTERNS) else {
        return Ok(None);
    };
    if text.as_bytes()[patterns.0] != b'[' {
        return Ok(None);
    }
    for (index, member) in members(text, patterns)?.iter().enumerate().rev() {
        let item: Value = serde_json::from_str(&text[member.value.0..member.value.1])?;
        if item.get("netclass").and_then(Value::as_str) == Some(class) {
            let pattern = item.get("pattern").and_then(Value::as_str);
            let pattern = pattern.unwrap_or("").to_string();
            remove_member(text, patterns, index)?;
            return Ok(Some(pattern));
        }
    }
    Ok(None)
}

fn remove_text(text: &mut String, name: &str, with_references: bool) -> Result<Vec<NetClassRef>> {
    let array = classes_array(text)?;
    let index = members(text, array)?
        .iter()
        .position(|member| {
            serde_json::from_str::<Value>(&text[member.value.0..member.value.1])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(|n| n == name))
                .unwrap_or(false)
        })
        .with_context(|| format!("no net class {name}"))?;
    remove_member(text, array, index)?;

    let mut removed = Vec::new();
    if !with_references {
        return Ok(removed);
    }
    // Every removal moves the end of the list, so it is looked up again.
    while let Some(pattern) = remove_last_pattern(text, name)? {
        removed.push(NetClassRef {
            kind: RefKind::Pattern,
            text: pattern,
            class: name.into(),
        });
    }
    loop {
        let Ok(map) = find_value(text, ASSIGNMENTS) else {
            break;
        };
        if text.as_bytes()[map.0] != b'{' {
            break;
        }
        let all = members(text, map)?;
        let mut edited = false;
        for (index, member) in all.iter().enumerate() {
            let value: Value = serde_json::from_str(&text[member.value.0..member.value.1])?;
            let net = member.key.clone().unwrap_or_default();
            match &value {
                Value::String(class) if class == name => {
                    remove_member(text, map, index)?;
                }
                Value::Array(list) if list.iter().any(|v| v.as_str() == Some(name)) => {
                    let position = list.iter().position(|v| v.as_str() == Some(name)).unwrap();
                    if list.len() == 1 {
                        remove_member(text, map, index)?;
                    } else {
                        remove_member(text, member.value, position)?;
                    }
                }
                _ => continue,
            }
            removed.push(NetClassRef {
                kind: RefKind::Assignment,
                text: net,
                class: name.into(),
            });
            edited = true;
            break;
        }
        if !edited {
            break;
        }
    }
    removed.reverse();
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board_setup::fixtures::sample_pro;

    fn power() -> NetClass {
        NetClass {
            track_width: Some(0.5),
            clearance: Some(0.2),
            priority: Some(1),
            ..NetClass::named("Signal")
        }
    }

    #[test]
    fn a_new_class_is_appended_in_kicad_style_and_nothing_else_moves() {
        let before = sample_pro();
        let mut text = before.clone();
        upsert_text(&mut text, &power()).unwrap();
        let table = parse(&text).unwrap();
        assert_eq!(table.class("Signal"), Some(&power()));
        assert!(text.contains(
            "\n      {\n        \"clearance\": 0.2,\n        \"name\": \"Signal\",\n        \"priority\": 1,\n        \"track_width\": 0.5\n      }\n    ]"
        ), "{text}");
        let mut back = text.clone();
        remove_text(&mut back, "Signal", false).unwrap();
        assert_eq!(back, before);
    }

    #[test]
    fn an_update_keeps_fields_it_does_not_name() {
        let mut text = sample_pro();
        let patch = NetClass {
            clearance: Some(0.3),
            via_drill: Some(0.3),
            ..NetClass::named("Power")
        };
        upsert_text(&mut text, &patch).unwrap();
        let class = parse(&text).unwrap().class("Power").cloned().unwrap();
        assert_eq!(class.clearance, Some(0.3));
        assert_eq!(class.track_width, Some(0.5));
        assert_eq!(class.via_drill, Some(0.3));
    }

    #[test]
    fn remove_with_references_drops_patterns_and_assignments() {
        let mut text = sample_pro().replace("  }\n}\n", "  },\n  \"x\": 1\n}\n");
        text = text.replace(
            "    ]\n  }",
            "    ],\n    \"netclass_patterns\": [\n      { \"netclass\": \"Power\", \"pattern\": \"VBUS*\" },\n      { \"netclass\": \"Default\", \"pattern\": \"X\" }\n    ],\n    \"netclass_assignments\": { \"VCC\": \"Power\", \"V5\": [\"Default\", \"Power\"] }\n  }",
        );
        let table = parse(&text).unwrap();
        assert_eq!(table.references_to("Power").len(), 3);
        let removed = remove_text(&mut text, "Power", true).unwrap();
        assert_eq!(removed.len(), 3, "{removed:?}");
        let after = parse(&text).unwrap();
        assert!(after.class("Power").is_none());
        assert!(after.references_to("Power").is_empty());
        assert_eq!(after.references.len(), 2, "{text}");
    }

    #[test]
    fn a_class_goes_with_all_of_its_patterns() {
        for own in 1..=4 {
            let mut text = sample_pro();
            let patterns: Vec<String> = (0..own).map(|at| format!("NET{at}*")).collect();
            add_patterns_text(&mut text, "Power", &patterns[..1]).unwrap();
            add_patterns_text(&mut text, "Default", &["OTHER".into()]).unwrap();
            add_patterns_text(&mut text, "Power", &patterns[1..]).unwrap();
            let removed = remove_text(&mut text, "Power", true).unwrap();
            let removed: Vec<_> = removed.into_iter().map(|own| own.text).collect();
            assert_eq!(removed, patterns);
            let after = parse(&text).unwrap();
            assert!(after.class("Power").is_none());
            let left: Vec<_> = after.references.iter().map(|own| &own.text).collect();
            assert_eq!(left, ["OTHER"], "{text}");
        }
    }

    #[test]
    fn patterns_are_appended_and_the_list_is_created_when_missing() {
        let mut text = sample_pro();
        add_patterns_text(&mut text, "Power", &["VBUS*".into(), "+5V".into()]).unwrap();
        let table = parse(&text).unwrap();
        let names: Vec<_> = table
            .references_to("Power")
            .into_iter()
            .map(|r| r.text)
            .collect();
        assert_eq!(names, ["VBUS*", "+5V"]);
        assert!(text.contains("\"netclass_patterns\": [\n"), "{text}");

        let mut fixture = "{\n  \"net_settings\": {\n    \"classes\": [],\n    \"netclass_patterns\": []\n  }\n}\n".to_string();
        add_patterns_text(&mut fixture, "Power", &["VBUS".into()]).unwrap();
        assert!(fixture.contains("    \"netclass_patterns\": [\n      {\n        \"netclass\": \"Power\",\n        \"pattern\": \"VBUS\"\n      }\n    ]"), "{fixture}");
        let mut null =
            "{\"net_settings\": {\"classes\": [], \"netclass_patterns\": null}}".to_string();
        add_patterns_text(&mut null, "A", &["X".into()]).unwrap();
        assert_eq!(parse(&null).unwrap().references.len(), 1);
    }

    #[test]
    fn a_project_without_classes_is_refused() {
        let mut text = "{\"board\": {}}".to_string();
        let err = upsert_text(&mut text, &power()).unwrap_err();
        assert!(err.to_string().contains("net_settings.classes"));
    }
}
