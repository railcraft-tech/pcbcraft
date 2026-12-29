//! A schematic that is open in KiCad 11 or later.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use anyhow::Result;
use pcbcraft_application::ports::{ChangedPage, SchematicEditor};
use serde_json::{json, Value};

use crate::bridge::Bridge;

/// The editor keeps the schematic open while pcbcraft writes the sheets, and
/// reads them again afterwards.
pub struct LiveSchematic {
    bridge: RefCell<Bridge>,
}

impl LiveSchematic {
    pub(crate) fn new(bridge: Bridge) -> Self {
        Self {
            bridge: RefCell::new(bridge),
        }
    }

    /// The `kicad-cli` that belongs to this KiCad, when it is on this computer.
    pub fn cli(&self) -> Option<PathBuf> {
        let mut bridge = self.bridge.borrow_mut();
        bridge.ask(&json!({"do": "cli"})).ok()?
    }
}

impl SchematicEditor for LiveSchematic {
    fn is_live(&self) -> bool {
        true
    }

    fn problem(&self, _: &Path, _: &[&str]) -> Option<String> {
        let mut bridge = self.bridge.borrow_mut();
        bridge
            .ask(&json!({"do": "problem"}))
            .unwrap_or_else(|err| Some(format!("{err:#}")))
    }

    fn reload(&self, changed: &[ChangedPage]) -> Result<()> {
        let changed: Vec<Value> = changed
            .iter()
            .map(|page| json!({"path": page.path, "items": page.items}))
            .collect();
        let mut bridge = self.bridge.borrow_mut();
        bridge.ask(&json!({"do": "reload", "changed": changed}))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{program, requests, Folder};

    #[test]
    fn the_editor_says_what_is_in_the_way_and_reads_the_sheets_again() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        let answers = [
            (r#""do":"problem""#, r#"{"ok":"Save or undo them"}"#),
            (r#""do":"cli""#, r#"{"ok":"/usr/bin/kicad-cli"}"#),
            (r#""do":"reload""#, r#"{"ok":null}"#),
        ];
        program(&path, &answers);
        let live = LiveSchematic::new(Bridge::start(&path).unwrap());
        assert!(live.is_live());
        assert_eq!(live.cli(), Some("/usr/bin/kicad-cli".into()));
        let main = Path::new("/b.kicad_sch");
        assert_eq!(live.problem(main, &[]).unwrap(), "Save or undo them");
        let page = ChangedPage {
            path: "/main/power".into(),
            items: vec!["u".into()],
        };
        live.reload(&[page]).unwrap();
        assert_eq!(
            requests(&path).last().unwrap(),
            &json!({"do": "reload", "changed": [{"path": "/main/power", "items": ["u"]}]})
        );
    }

    #[test]
    fn a_bridge_that_is_gone_is_a_problem_and_not_a_free_schematic() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        program(&path, &[]);
        let live = LiveSchematic::new(Bridge::start(&path).unwrap());
        let problem = live.problem(Path::new("/b.kicad_sch"), &[]).unwrap();
        assert!(problem.contains("was lost"), "{problem}");
    }
}
