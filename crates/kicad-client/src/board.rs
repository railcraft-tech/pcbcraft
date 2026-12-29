//! One board that is open in KiCad.

use std::path::PathBuf;

use anyhow::{bail, Result};
use pcbcraft_application::ports::{Copper, Edit, Form, OpenBoard, Original, Part};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::bridge::Bridge;

/// Holds one bridge, because a commit belongs to the client that began it.
pub(crate) struct LiveBoard {
    pub bridge: Bridge,
}

#[derive(Deserialize)]
struct BridgeCopper {
    id: String,
    net: String,
    form: BridgeForm,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum BridgeForm {
    Track {
        layer: String,
        width: i64,
        ends: [[i64; 2]; 2],
    },
    Via {
        at: [i64; 2],
        diameter: i64,
        drill: i64,
    },
}

#[derive(Deserialize)]
struct BridgePart {
    id: String,
    reference: String,
    locked: bool,
    back: bool,
}

#[derive(Deserialize)]
struct BridgeOriginal {
    id: String,
    data: String,
}

impl OpenBoard for LiveBoard {
    fn cli(&mut self) -> Option<PathBuf> {
        self.bridge.ask(&json!({"do": "cli"})).ok()?
    }

    fn text(&mut self) -> Result<String> {
        self.bridge.ask(&json!({"do": "text"}))
    }

    fn nets(&mut self) -> Result<Vec<String>> {
        self.bridge.ask(&json!({"do": "nets"}))
    }

    fn copper(&mut self) -> Result<Vec<Copper>> {
        let copper: Vec<BridgeCopper> = self.bridge.ask(&json!({"do": "copper"}))?;
        Ok(copper.into_iter().map(Copper::from).collect())
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        let parts: Vec<BridgePart> = self.bridge.ask(&json!({"do": "parts"}))?;
        let parts = parts.into_iter().map(|part| Part {
            id: part.id,
            reference: part.reference,
            locked: part.locked,
            back: part.back,
        });
        Ok(parts.collect())
    }

    fn originals(&mut self, ids: &[String]) -> Result<Vec<Original>> {
        let request = json!({"do": "originals", "ids": ids});
        let originals: Vec<BridgeOriginal> = self.bridge.ask(&request)?;
        let originals = originals.into_iter().map(|one| Original {
            id: one.id,
            data: one.data,
        });
        Ok(originals.collect())
    }

    fn altered(&mut self, originals: &[Original]) -> Result<Vec<String>> {
        let originals: Vec<Value> = originals.iter().map(original_json).collect();
        self.bridge
            .ask(&json!({"do": "altered", "originals": originals}))
    }

    fn change(&mut self, name: &str, edits: &[Edit]) -> Result<()> {
        let edits = edits.iter().map(edit_json).collect::<Result<Vec<_>>>()?;
        self.bridge
            .ask(&json!({"do": "change", "name": name, "edits": edits}))
    }

    fn undo(&mut self) -> Result<()> {
        self.bridge.ask(&json!({"do": "undo"}))
    }

    fn refill_zones(&mut self) -> Result<()> {
        self.bridge.ask(&json!({"do": "refill_zones"}))
    }

    fn save(&mut self) -> Result<()> {
        self.bridge.ask(&json!({"do": "save"}))
    }
}

impl From<BridgeCopper> for Copper {
    fn from(copper: BridgeCopper) -> Self {
        Self {
            id: copper.id,
            net: copper.net,
            form: match copper.form {
                BridgeForm::Track { layer, width, ends } => Form::Track { layer, width, ends },
                BridgeForm::Via {
                    at,
                    diameter,
                    drill,
                } => Form::Via {
                    at,
                    diameter,
                    drill,
                },
            },
        }
    }
}

fn edit_json(edit: &Edit) -> Result<Value> {
    Ok(match edit {
        Edit::Add { copper, free } => {
            json!({"add": {"copper": copper_json(copper), "free": free}})
        }
        // What takes a zone back exactly was never tried with KiCad.
        Edit::AddZone { .. } => bail!("zones are only added to a board file"),
        Edit::AddPrint { .. } | Edit::Restyle { .. } => {
            bail!("texts and lines are only changed in a board file")
        }
        Edit::Delete(id) => json!({"delete": id}),
        Edit::Move(motion) => json!({"move": {
            "id": motion.id,
            "at": motion.at,
            "rotation": motion.rotation,
            "flip": motion.flip,
        }}),
        Edit::Restore(original) => json!({"restore": original_json(original)}),
    })
}

fn copper_json(copper: &Copper) -> Value {
    let form = match &copper.form {
        Form::Track { layer, width, ends } => {
            json!({"track": {"layer": layer, "width": width, "ends": ends}})
        }
        Form::Via {
            at,
            diameter,
            drill,
        } => json!({"via": {"at": at, "diameter": diameter, "drill": drill}}),
    };
    json!({"id": copper.id, "net": copper.net, "form": form})
}

fn original_json(original: &Original) -> Value {
    json!({"id": original.id, "data": original.data})
}

#[cfg(all(test, unix))]
mod tests {
    use pcbcraft_application::ports::Motion;
    use pcbcraft_domain::geometry::{IslandRule, Outline, PadLink, Point, Pour};

    use super::*;
    use crate::testing::{program, requests, Folder};

    fn track() -> Copper {
        Copper {
            id: "a".into(),
            net: "GND".into(),
            form: Form::Track {
                layer: "F.Cu".into(),
                width: 250_000,
                ends: [[1, 2], [3, -4]],
            },
        }
    }

    fn via() -> Copper {
        Copper {
            id: "b".into(),
            net: "GND".into(),
            form: Form::Via {
                at: [5, 6],
                diameter: 600_000,
                drill: 300_000,
            },
        }
    }

    /// The format is in the README of the bridge.
    #[test]
    fn edits_go_out_and_copper_comes_back_in_the_format_of_the_bridge() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        let track_text = r#"{"form":{"track":{"ends":[[1,2],[3,-4]],"layer":"F.Cu","width":250000}},"id":"a","net":"GND"}"#;
        let via_text = r#"{"form":{"via":{"at":[5,6],"diameter":600000,"drill":300000}},"id":"b","net":"GND"}"#;
        program(
            &path,
            &[
                (
                    r#""do":"copper""#,
                    &format!(r#"{{"ok":[{track_text},{via_text}]}}"#),
                ),
                (
                    r#""do":"parts""#,
                    r#"{"ok":[{"id":"r","reference":"R1","locked":true,"back":false}]}"#,
                ),
                (
                    r#""do":"originals""#,
                    r#"{"ok":[{"id":"r","data":"AAA="}]}"#,
                ),
                (r#""do":"altered""#, r#"{"ok":["r"]}"#),
                (r#""do":"change""#, r#"{"ok":null}"#),
                (r#""do":"cli""#, r#"{"ok":null}"#),
                (r#""do":"save""#, r#"{"error":"KiCad is busy"}"#),
            ],
        );
        let mut board = LiveBoard {
            bridge: Bridge::start(&path).unwrap(),
        };
        assert_eq!(board.copper().unwrap(), [track(), via()]);
        let part = Part {
            id: "r".into(),
            reference: "R1".into(),
            locked: true,
            back: false,
        };
        assert_eq!(board.parts().unwrap(), [part]);
        let home = board.originals(&["r".to_string()]).unwrap();
        assert_eq!(board.altered(&home).unwrap(), ["r"]);
        assert_eq!(board.cli(), None);
        assert_eq!(board.save().unwrap_err().to_string(), "KiCad is busy");

        let motion = Motion {
            id: "r".into(),
            at: [7, 8],
            rotation: 0.1 + 0.2,
            flip: true,
        };
        let edits = [
            Edit::Add {
                copper: track(),
                free: false,
            },
            Edit::Add {
                copper: via(),
                free: true,
            },
            Edit::Delete("c".into()),
            Edit::Move(motion),
            Edit::Restore(home[0].clone()),
        ];
        board.change("GND: a 'name'\nof two lines", &edits).unwrap();
        let track_json: Value = serde_json::from_str(track_text).unwrap();
        let via_json: Value = serde_json::from_str(via_text).unwrap();
        let asked = requests(&path);
        assert_eq!(
            asked.last().unwrap(),
            &json!({"do": "change", "name": "GND: a 'name'\nof two lines", "edits": [
                {"add": {"copper": track_json, "free": false}},
                {"add": {"copper": via_json, "free": true}},
                {"delete": "c"},
                {"move": {"id": "r", "at": [7, 8], "rotation": 0.1 + 0.2, "flip": true}},
                {"restore": {"id": "r", "data": "AAA="}},
            ]})
        );
        let home = json!([{"id": "r", "data": "AAA="}]);
        let altered = asked.iter().find(|one| one["do"] == "altered").unwrap();
        assert_eq!(altered["originals"], home);
    }

    #[test]
    fn a_zone_is_refused_before_anything_is_changed() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        program(&path, &[]);
        let mut board = LiveBoard {
            bridge: Bridge::start(&path).unwrap(),
        };
        let zone = Box::new(Pour {
            id: "z".into(),
            name: String::new(),
            net: None,
            layers: Vec::new(),
            outline: Outline::Circle {
                center: Point { x: 0.0, y: 0.0 },
                radius: 1.0,
            },
            holes: Vec::new(),
            priority: 0,
            gap_mm: 0.2,
            min_width_mm: 0.2,
            pads: PadLink::Solid,
            thermal_gap_mm: 0.2,
            bridge_mm: 0.2,
            islands: IslandRule::Keep,
        });
        let edits = [
            Edit::Delete("a".into()),
            Edit::AddZone {
                id: "z".into(),
                zone,
            },
        ];
        let err = board.change("GND", &edits).unwrap_err();
        assert!(err.to_string().contains("only added to a board file"));
        assert!(requests(&path).is_empty());
    }
}
