//! Add, list, and remove net classes. Every write is read back and checked.

use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::net_class::{
    differences, merge, next_priority, validate, NetClass, NetClassRef, NetClassTable, RefKind,
    DEFAULT_CLASS, LENGTH_FIELDS,
};

use crate::ports::NetClassStore;

#[derive(Debug, Clone, PartialEq)]
pub enum AddReport {
    /// A new class, and the patterns that now put nets in it.
    Added {
        class: NetClass,
        patterns: Vec<String>,
    },
    /// An existing class: the fields that changed and the patterns added.
    Updated {
        name: String,
        changes: Vec<(&'static str, Option<String>, Option<String>)>,
        patterns: Vec<String>,
    },
    Unchanged(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoveReport {
    pub name: String,
    pub references: Vec<NetClassRef>,
}

pub fn list(store: &dyn NetClassStore, project: &Path) -> Result<NetClassTable> {
    store.read(project)
}

/// Adds `class`, or changes it with `replace`, and adds each of `patterns`
/// that does not already point at it to `netclass_patterns`.
pub fn add(
    store: &dyn NetClassStore,
    project: &Path,
    class: &NetClass,
    patterns: &[String],
    replace: bool,
) -> Result<AddReport> {
    validate(class)?;
    let table = store.read(project)?;
    let (target, existing) = match table.class(&class.name) {
        Some(existing) => {
            if !replace {
                bail!(
                    "net class {} already exists; pass --replace to change it",
                    class.name
                );
            }
            (merge(existing, class), Some(existing.clone()))
        }
        None => {
            let mut fresh = class.clone();
            if fresh.priority.is_none() {
                fresh.priority = Some(next_priority(&table));
            }
            (fresh, None)
        }
    };
    validate(&target)?;
    let new_patterns = new_patterns(&table, &target.name, patterns)?;
    let changes = existing
        .as_ref()
        .map(|existing| differences(existing, &target));
    if changes.as_ref().is_some_and(Vec::is_empty) && new_patterns.is_empty() {
        return Ok(AddReport::Unchanged(target.name));
    }
    if changes.as_ref().is_none_or(|changes| !changes.is_empty()) {
        store.upsert(project, &target)?;
    }
    if !new_patterns.is_empty() {
        store.add_patterns(project, &target.name, &new_patterns)?;
    }
    check_written(store, project, &target, &new_patterns)?;
    Ok(match changes {
        Some(changes) => AddReport::Updated {
            name: target.name,
            changes,
            patterns: new_patterns,
        },
        None => AddReport::Added {
            class: target,
            patterns: new_patterns,
        },
    })
}

/// `patterns` trimmed, without repeats and without those already on `class`.
fn new_patterns(table: &NetClassTable, class: &str, patterns: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for pattern in patterns {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            bail!("a net pattern cannot be empty");
        }
        let known = table
            .references
            .iter()
            .any(|r| r.kind == RefKind::Pattern && r.class == class && r.text == pattern);
        if !known && !out.iter().any(|p| p == pattern) {
            out.push(pattern.to_string());
        }
    }
    Ok(out)
}

pub fn remove(
    store: &dyn NetClassStore,
    project: &Path,
    name: &str,
    force: bool,
) -> Result<RemoveReport> {
    if name == DEFAULT_CLASS {
        bail!("the {DEFAULT_CLASS} net class cannot be removed");
    }
    let table = store.read(project)?;
    if table.class(name).is_none() {
        bail!("no net class {name}");
    }
    let refs = table.references_to(name);
    if !refs.is_empty() && !force {
        let listed = refs
            .iter()
            .map(|r| format!("  {} {}", kind_name(r), r.text))
            .collect::<Vec<_>>()
            .join("\n");
        bail!("net class {name} is still used; pass --force to remove these too\n{listed}");
    }
    let references = store.remove(project, name, force)?;
    let after = store.read(project).context("read the project back")?;
    if after.class(name).is_some() {
        bail!("net class {name} is still in the project after the write");
    }
    Ok(RemoveReport {
        name: name.to_string(),
        references,
    })
}

pub fn kind_name(reference: &NetClassRef) -> &'static str {
    match reference.kind {
        RefKind::Pattern => "pattern",
        RefKind::Assignment => "assignment",
    }
}

fn check_written(
    store: &dyn NetClassStore,
    project: &Path,
    expected: &NetClass,
    patterns: &[String],
) -> Result<()> {
    let table = store.read(project).context("read the project back")?;
    for pattern in patterns {
        let found = table
            .references
            .iter()
            .any(|r| r.kind == RefKind::Pattern && r.class == expected.name && &r.text == pattern);
        if !found {
            bail!(
                "pattern {pattern} for {} is missing after the write",
                expected.name
            );
        }
    }
    let Some(found) = table.class(&expected.name) else {
        bail!("net class {} is missing after the write", expected.name);
    };
    for field in LENGTH_FIELDS {
        if let Some(want) = expected.length(field) {
            match found.length(field) {
                Some(got) if (got - want).abs() < 1e-9 => {}
                got => bail!(
                    "net class {} {field} reads back as {got:?}, expected {want}",
                    expected.name
                ),
            }
        }
    }
    if expected.priority.is_some() && found.priority != expected.priority {
        bail!("net class {} priority did not stick", expected.name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Memory(RefCell<NetClassTable>);

    impl NetClassStore for Memory {
        fn read(&self, _: &Path) -> Result<NetClassTable> {
            Ok(self.0.borrow().clone())
        }
        fn upsert(&self, _: &Path, class: &NetClass) -> Result<()> {
            let mut table = self.0.borrow_mut();
            match table.classes.iter_mut().find(|c| c.name == class.name) {
                Some(slot) => *slot = merge(slot, class),
                None => table.classes.push(class.clone()),
            }
            Ok(())
        }
        fn add_patterns(&self, _: &Path, class: &str, patterns: &[String]) -> Result<()> {
            let mut table = self.0.borrow_mut();
            for pattern in patterns {
                table.references.push(NetClassRef {
                    kind: RefKind::Pattern,
                    text: pattern.clone(),
                    class: class.into(),
                });
            }
            Ok(())
        }
        fn remove(&self, _: &Path, name: &str, refs: bool) -> Result<Vec<NetClassRef>> {
            let mut table = self.0.borrow_mut();
            table.classes.retain(|c| c.name != name);
            let removed = table.references_to(name);
            if refs {
                table.references.retain(|r| r.class != name);
            }
            Ok(removed)
        }
    }

    fn store() -> Memory {
        Memory(RefCell::new(NetClassTable {
            classes: vec![NetClass {
                priority: Some(i64::from(i32::MAX)),
                clearance: Some(0.15),
                ..NetClass::named("Default")
            }],
            references: vec![],
        }))
    }

    fn power(width: f64) -> NetClass {
        NetClass {
            track_width: Some(width),
            ..NetClass::named("Power")
        }
    }

    #[test]
    fn add_refuses_a_duplicate_unless_replace() {
        let store = store();
        let path = Path::new("p.kicad_pro");
        let added = add(&store, path, &power(0.5), &[], false).unwrap();
        assert!(matches!(added, AddReport::Added { ref class, .. } if class.priority == Some(0)));
        let err = add(&store, path, &power(0.6), &[], false).unwrap_err();
        assert!(err.to_string().contains("--replace"), "{err}");
        let updated = add(&store, path, &power(0.6), &[], true).unwrap();
        assert!(matches!(updated, AddReport::Updated { ref changes, .. } if changes.len() == 1));
        let same = add(&store, path, &power(0.6), &[], true).unwrap();
        assert_eq!(same, AddReport::Unchanged("Power".into()));
    }

    #[test]
    fn patterns_are_added_once_and_checked_after_the_write() {
        let store = store();
        let path = Path::new("p.kicad_pro");
        let pats = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let added = add(
            &store,
            path,
            &power(0.5),
            &pats(&["VBUS*", "VBUS*", "+5V"]),
            false,
        )
        .unwrap();
        assert!(matches!(added, AddReport::Added { ref patterns, .. } if patterns.len() == 2));
        let again = add(&store, path, &power(0.5), &pats(&["+5V", "VIN"]), true).unwrap();
        assert!(
            matches!(again, AddReport::Updated { ref changes, ref patterns, .. } if changes.is_empty() && patterns == &["VIN"]),
            "{again:?}"
        );
        let same = add(&store, path, &power(0.5), &pats(&["VIN"]), true).unwrap();
        assert_eq!(same, AddReport::Unchanged("Power".into()));
        assert!(add(&store, path, &power(0.5), &pats(&[" "]), true).is_err());
    }

    #[test]
    fn remove_guards_default_missing_and_referenced_classes() {
        let store = store();
        let path = Path::new("p.kicad_pro");
        assert!(remove(&store, path, "Default", true).is_err());
        assert!(remove(&store, path, "Power", true).is_err());
        add(&store, path, &power(0.5), &[], false).unwrap();
        store.0.borrow_mut().references.push(NetClassRef {
            kind: RefKind::Pattern,
            text: "VBUS*".into(),
            class: "Power".into(),
        });
        let err = remove(&store, path, "Power", false).unwrap_err();
        assert!(err.to_string().contains("VBUS*"), "{err}");
        let report = remove(&store, path, "Power", true).unwrap();
        assert_eq!(report.references.len(), 1);
        assert!(store.0.borrow().class("Power").is_none());
    }

    #[test]
    fn a_write_that_does_not_stick_is_an_error() {
        struct Deaf(Memory);
        impl NetClassStore for Deaf {
            fn read(&self, p: &Path) -> Result<NetClassTable> {
                self.0.read(p)
            }
            fn upsert(&self, _: &Path, _: &NetClass) -> Result<()> {
                Ok(())
            }
            fn add_patterns(&self, _: &Path, _: &str, _: &[String]) -> Result<()> {
                Ok(())
            }
            fn remove(&self, _: &Path, _: &str, _: bool) -> Result<Vec<NetClassRef>> {
                Ok(vec![])
            }
        }
        let store = Deaf(store());
        let err = add(&store, Path::new("p"), &power(0.5), &[], false).unwrap_err();
        assert!(err.to_string().contains("missing after the write"), "{err}");
    }
}
