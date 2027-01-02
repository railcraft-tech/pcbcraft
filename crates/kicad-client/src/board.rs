//! One board that is open in KiCad.

use std::path::PathBuf;

use anyhow::{bail, ensure, Result};
use pcbcraft_application::ports::{Copper, Edit, Form, OpenBoard, Original, Part};
use pcbcraft_domain::geometry::{NewPrint, Point, Restyle};
use pcbcraft_domain::schematic::Align;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::bridge::Bridge;

/// The first version of the bridge that changes texts and lines.
const PRINTS_SINCE: [u32; 2] = [0, 2];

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
    fn can_print(&mut self) -> Result<()> {
        let version = self.bridge.version()?;
        let numbers: Vec<u32> = version
            .split('.')
            .map_while(|one| one.parse().ok())
            .collect();
        let [major, minor] = PRINTS_SINCE;
        ensure!(
            numbers[..] >= PRINTS_SINCE[..],
            "pcbcraft-kicad-bridge {version} does not change texts and lines, only {major}.{minor} \
             and later do. Close the board in KiCad and apply again, or do it there"
        );
        Ok(())
    }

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
        Edit::AddZone { .. } => bail!("zones are only added to a board file"),
        Edit::AddPrint { id, print } => json!({"print": print_json(id, print)}),
        Edit::Restyle { id, look } => json!({"restyle": look_json(id, look)}),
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

/// A new line has one piece, see [`NewPrint::pieces`].
fn print_json(id: &str, print: &NewPrint) -> Value {
    let form = match print {
        NewPrint::Text { text, .. } => json!({"text": {
            "words": text.words,
            "at": point(text.at),
            "rotation": text.rotation,
            "height": nm(text.height),
            "width": nm(text.width),
            "stroke": text.stroke.map(nm),
            "align": match text.across {
                Align::Start => "left",
                Align::Centre => "center",
                Align::End => "right",
            },
            "mirrored": text.is_mirrored,
        }}),
        NewPrint::Line { width, points, .. } => {
            let ends = [points.first(), points.last()];
            let ends = ends.map(|end| point(*end.expect("a line has ends")));
            json!({"line": {"width": nm(*width), "ends": ends}})
        }
    };
    json!({"id": id, "layer": print.layer(), "form": form})
}

fn look_json(id: &str, look: &Restyle) -> Value {
    json!({
        "id": id,
        "at": look.at.map(point),
        "rotation": look.rotation,
        "height": look.height.map(nm),
        "stroke": look.stroke.map(nm),
        "hidden": look.is_hidden,
    })
}

/// KiCad's nanometres.
fn nm(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn point(at: Point) -> [i64; 2] {
    [nm(at.x), nm(at.y)]
}

fn original_json(original: &Original) -> Value {
    json!({"id": original.id, "data": original.data})
}

#[cfg(all(test, unix))]
mod tests {
    use pcbcraft_application::ports::Motion;
    use pcbcraft_domain::geometry::{IslandRule, Outline, PadLink, Pour, Text};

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
    fn texts_and_lines_go_out_in_the_format_of_the_bridge() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        let ok = |version: &str| {
            let version = format!(r#"{{"ok":"{version}"}}"#);
            program(
                &path,
                &[
                    (r#""do":"version""#, &version),
                    (r#""do":"change""#, r#"{"ok":null}"#),
                ],
            );
            LiveBoard {
                bridge: Bridge::start(&path).unwrap(),
            }
        };
        let old = ok("0.1.9").can_print().unwrap_err().to_string();
        assert!(old.contains("0.1.9") && old.contains("0.2"), "{old}");
        assert!(ok("1.0.0").can_print().is_ok());
        let mut board = ok("0.2.0");
        board.can_print().unwrap();

        let print = |id: &str, print: NewPrint| Edit::AddPrint {
            id: id.into(),
            print: Box::new(print),
        };
        let text = NewPrint::Text {
            layer: "B.SilkS".into(),
            text: Text {
                words: "USB \"C\"".into(),
                field: None,
                at: Point::new(1.5, -2.0),
                rotation: 90.0,
                height: 1.0,
                width: 0.8,
                stroke: None,
                across: Align::End,
                down: Align::Centre,
                is_mirrored: true,
                is_italic: false,
                has_other_font: false,
                stays_upright: false,
                is_hidden: false,
            },
        };
        let line = NewPrint::Line {
            layer: "F.Fab".into(),
            width: 0.12,
            points: vec![Point::new(0.0, 0.0), Point::new(0.0, 3.0)],
        };
        let look = Restyle {
            at: Some(Point::new(4.0, 5.0)),
            is_hidden: Some(false),
            ..Restyle::default()
        };
        let look = Edit::Restyle {
            id: "v".into(),
            look,
        };
        let edits = [print("t", text), print("l", line), look];
        board.change("Print", &edits).unwrap();
        assert_eq!(
            requests(&path).last().unwrap()["edits"],
            json!([
                {"print": {"id": "t", "layer": "B.SilkS", "form": {"text": {
                    "words": "USB \"C\"",
                    "at": [1_500_000, -2_000_000],
                    "rotation": 90.0,
                    "height": 1_000_000,
                    "width": 800_000,
                    "stroke": null,
                    "align": "right",
                    "mirrored": true,
                }}}},
                {"print": {"id": "l", "layer": "F.Fab", "form": {"line": {
                    "width": 120_000,
                    "ends": [[0, 0], [0, 3_000_000]],
                }}}},
                {"restyle": {
                    "id": "v",
                    "at": [4_000_000, 5_000_000],
                    "rotation": null,
                    "height": null,
                    "stroke": null,
                    "hidden": false,
                }},
            ])
        );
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
