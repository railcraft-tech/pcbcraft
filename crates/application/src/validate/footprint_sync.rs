//! The footprints on the board are still those of the library.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::footprint::{differences, Differences, Footprint};
use pcbcraft_domain::names::{natural, unknown};
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::ports::{Finding, InLibrary, TestStatus};

pub struct FootprintSync;

/// Findings printed for each of the two lines.
const CAP: usize = 20;
/// Pads named in one finding, and parts.
const NAMED_PADS: usize = 3;
const NAMED_PARTS: usize = 6;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// Parts whose footprint was changed on the board on purpose.
    #[serde(default)]
    ignore: BTreeSet<String>,
}

impl ValidatorInterface for FootprintSync {
    fn type_name(&self) -> &'static str {
        "FootprintSync"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "ignore": { "type": "array", "items": { "type": "string", "minLength": 1 } }
            }),
            &["project"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "ignore": [] })
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec FootprintSync")?;
        let project = Path::new(&spec.project);
        let board = ctx.boards.footprints(project)?;
        let ids: BTreeSet<&str> = compared(&board, &spec)
            .map(|part| part.id.as_str())
            .collect();
        let ids: Vec<&str> = ids.into_iter().collect();
        let folder = project.parent().unwrap_or(Path::new("."));
        let drawn = ctx.footprints.drawn(folder, &ids)?;
        let library = ids.into_iter().zip(drawn).collect();
        Ok(ready_jobs(file_name, lines(&board, &library, &spec)))
    }
}

/// The parts with a footprint that came from a library.
fn compared<'a>(board: &'a [Footprint], spec: &'a Spec) -> impl Iterator<Item = &'a Footprint> {
    let parts = board.iter().filter(|part| part.id.contains(':'));
    parts.filter(|part| !spec.ignore.contains(&part.reference))
}

fn lines(board: &[Footprint], library: &BTreeMap<&str, InLibrary>, spec: &Spec) -> Vec<Line> {
    let mut parts: Vec<&Footprint> = compared(board, spec).collect();
    parts.sort_by_cached_key(|part| natural(&part.reference));
    let mut groups: Vec<Group> = Vec::new();
    let mut not_installed: BTreeMap<&str, usize> = BTreeMap::new();
    let mut missing: Vec<(&str, Vec<&Footprint>)> = Vec::new();
    let mut pads = unknown_parts(board, spec);
    for part in parts {
        match library.get(part.id.as_str()) {
            Some(InLibrary::Drawn(drawn)) => add(&mut groups, part, differences(part, drawn)),
            Some(InLibrary::Missing(message)) => {
                match missing.iter_mut().find(|(own, _)| own == message) {
                    Some((_, parts)) => parts.push(part),
                    None => missing.push((message, vec![part])),
                }
            }
            Some(InLibrary::NotInstalled) | None => {
                let library = part.id.split(':').next().unwrap_or_default();
                *not_installed.entry(library).or_default() += 1;
            }
        }
    }
    pads.extend(missing.iter().map(|(why, parts)| not_there(why, parts)));
    let others = groups.iter().filter(|group| !group.found.is_empty());
    pads.extend(others.clone().filter_map(Group::pads));
    let looks = others.filter_map(Group::looks).collect();
    let mut lines = vec![
        Line::from_findings("pads", pads, CAP),
        Line::from_findings("drawings", looks, CAP),
    ];
    if groups.is_empty() && !not_installed.is_empty() {
        for line in lines.iter_mut().filter(|line| line.details.is_empty()) {
            line.status = TestStatus::Skipped;
        }
    }
    lines[0].notes.extend(not_compared(&not_installed));
    lines
}

/// Parts with one footprint that differ in the same way. A board can have a
/// hundred of them, which is one thing to repair.
struct Group<'a> {
    parts: Vec<&'a Footprint>,
    found: Differences,
}

fn add<'a>(groups: &mut Vec<Group<'a>>, part: &'a Footprint, found: Differences) {
    let mut same = groups.iter_mut();
    let same = same.find(|group| group.parts[0].id == part.id && group.found == found);
    match same {
        Some(group) => group.parts.push(part),
        None => groups.push(Group {
            parts: vec![part],
            found,
        }),
    }
}

impl Group<'_> {
    /// The pads that the part would not fit on.
    fn pads(&self) -> Option<Finding> {
        let first = self.parts[0];
        let (pad, at) = self.found.first_pad.as_ref()?;
        let found = &self.found.pads;
        let count = match found.len() {
            1 => "1 pad differs".to_string(),
            count => format!("{count} pads differ"),
        };
        let whole = self.found.whole.as_ref();
        let whole = whole.map(|way| format!(", all {way}")).unwrap_or_default();
        let mut text = format!(
            "{}: {count} from {}{whole}: {}",
            self.names(),
            first.id,
            some(found, NAMED_PADS)
        );
        text.push_str(&format!(
            "; pcbcraft kicad update-pcb --refresh {} --apply takes the footprint of the library",
            self.references().join(",")
        ));
        let finding = Finding::new(TestStatus::Failed, text).part(&first.reference);
        Some(finding.pad(Some(pad)).at(first.place.on_board(*at)))
    }

    fn looks(&self) -> Option<Finding> {
        let first = self.parts[0];
        let found = &self.found.looks;
        let text = format!(
            "{}: not as in {}: {}",
            self.names(),
            first.id,
            some(found, NAMED_PADS)
        );
        let finding = Finding::new(TestStatus::Warning, text).part(&first.reference);
        (!found.is_empty()).then(|| finding.at(first.place.at))
    }

    fn names(&self) -> String {
        some(&self.references(), NAMED_PARTS)
    }

    fn references(&self) -> Vec<String> {
        let parts = self.parts.iter();
        parts.map(|part| part.reference.clone()).collect()
    }
}

fn some(texts: &[String], count: usize) -> String {
    let more = texts.len().saturating_sub(count);
    let texts = texts[..texts.len() - more].join(", ");
    if more == 0 {
        texts
    } else {
        format!("{texts} and {more} more")
    }
}

/// The parts that have no footprint in a library for the same reason: the
/// footprint is gone, or the whole library.
fn not_there(why: &str, parts: &[&Footprint]) -> Finding {
    let first = parts[0];
    let references: Vec<String> = parts.iter().map(|part| part.reference.clone()).collect();
    let is_one = parts.iter().all(|part| part.id == first.id);
    let library = first.id.split(':').next().unwrap_or_default();
    let of = if is_one { &first.id } else { library };
    let text = format!("{} ({of}): {why}", some(&references, NAMED_PARTS));
    Finding::new(TestStatus::Warning, text).part(&first.reference)
}

/// Said once: it is no mistake of the board.
fn not_compared(libraries: &BTreeMap<&str, usize>) -> Option<String> {
    let parts: usize = libraries.values().sum();
    let names: Vec<String> = libraries.keys().map(|name| name.to_string()).collect();
    (parts > 0).then(|| {
        format!(
            "{parts} {} not compared, because these libraries are not installed here: {}",
            if parts == 1 { "part is" } else { "parts are" },
            names.join(", ")
        )
    })
}

/// A name in `ignore` that no part has is a typo. The part that was meant is
/// compared then.
fn unknown_parts(board: &[Footprint], spec: &Spec) -> Vec<Finding> {
    let references: Vec<&str> = board.iter().map(|part| part.reference.as_str()).collect();
    let names = spec.ignore.iter();
    let wrong = names.filter(|name| !references.contains(&name.as_str()));
    let texts = wrong.map(|name| format!("ignore: {}", unknown("footprint", name, &references)));
    texts
        .map(|text| Finding::new(TestStatus::Warning, text))
        .collect()
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::footprint::{Drawing, Pad, PadKind, Placed};
    use pcbcraft_domain::geometry::Point;

    use super::*;

    fn pad(number: &str, x: f64, y: f64) -> Pad {
        Pad {
            number: number.into(),
            kind: PadKind::Smd,
            shape: "rect".into(),
            at: Point::new(x, y),
            turn: 0.0,
            size: (1.0, 1.0),
            offset: Point::new(0.0, 0.0),
            drill: None,
            corner: 0.0,
            layers: ["F.Cu", "F.Mask", "F.Paste"].map(String::from).to_vec(),
            parts: Vec::new(),
            net: None,
            pin_type: None,
            usage: None,
        }
    }

    /// Three pads, so it can be told from its mirror image.
    fn footprint(reference: &str) -> Footprint {
        Footprint {
            reference: reference.into(),
            id: "own:Joystick".into(),
            place: Placed {
                at: Point::new(100.0, 50.0),
                turn: 0.0,
                on_back: true,
            },
            pads: vec![pad("1", -3.0, 2.0), pad("2", 3.0, 2.0), pad("3", 3.0, -2.0)],
            ..Footprint::default()
        }
    }

    fn mirrored(reference: &str) -> Footprint {
        let mut part = footprint(reference);
        for pad in &mut part.pads {
            pad.at.x = -pad.at.x;
        }
        part
    }

    fn check(board: &[Footprint], ignore: &[&str]) -> Vec<Line> {
        let spec = Spec {
            project: String::new(),
            ignore: ignore.iter().map(|name| name.to_string()).collect(),
        };
        let missing = "no footprint 'Gone'; known: 'Joystick'";
        let library = BTreeMap::from([
            ("own:Joystick", InLibrary::Drawn(Box::new(footprint("")))),
            ("own:Gone", InLibrary::Missing(missing.into())),
            ("Resistor_SMD:R_0603", InLibrary::NotInstalled),
        ]);
        lines(board, &library, &spec)
    }

    #[test]
    fn an_old_mirrored_footprint_fails_and_the_text_says_how_to_take_the_new_one() {
        let lines = check(&[footprint("J5"), mirrored("J6")], &[]);
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert_eq!(
            lines[0].texts(),
            [
                "J6: 3 pads differ from own:Joystick, all mirrored: pad 1 is at 3.00,2.00 \
              instead of -3.00,2.00, pad 2 is at -3.00,2.00 instead of 3.00,2.00, pad 3 is at \
              -3.00,-2.00 instead of 3.00,-2.00; pcbcraft kicad update-pcb --refresh J6 --apply \
              takes the footprint of the library"
            ]
        );
        let finding = &lines[0].details[0];
        assert_eq!(finding.pad.as_deref(), Some("1"));
        // On the back, so y is turned around.
        assert_eq!(finding.at, Some([103.0, 48.0]));
        assert_eq!(lines[1].status, TestStatus::Passed);
    }

    #[test]
    fn other_drawings_of_many_parts_are_one_warning() {
        let mut board: Vec<Footprint> = (1..=9).map(|n| footprint(&format!("J{n}"))).collect();
        for part in &mut board {
            part.drawings.push(Drawing {
                kind: "line".into(),
                layer: "F.SilkS".into(),
                points: vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
                sizes: vec![0.12],
                is_filled: false,
                text: String::new(),
            });
        }
        let lines = check(&board, &[]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[1].status, TestStatus::Warning);
        assert_eq!(
            lines[1].texts(),
            [
                "J1, J2, J3, J4, J5, J6 and 3 more: not as in own:Joystick: B.SilkS has other \
              drawings: 1 only on the board"
            ]
        );
    }

    #[test]
    fn a_library_that_is_not_installed_is_said_once() {
        let of = |reference: &str, id: &str| Footprint {
            id: id.into(),
            ..footprint(reference)
        };
        let resistors = [
            of("R1", "Resistor_SMD:R_0603"),
            of("R2", "Resistor_SMD:R_0603"),
        ];
        let note = "2 parts are not compared, because these libraries are not installed here: \
                    Resistor_SMD";
        let lines = check(&resistors, &[]);
        assert_eq!(lines[0].notes, [note]);
        // Nothing was compared, so nothing passed.
        assert_eq!(lines[0].status, TestStatus::Skipped);
        assert_eq!(lines[1].status, TestStatus::Skipped);

        let [first, second] = resistors;
        // What was drawn on the board itself has no library.
        let own = of("H1", "MountingHole");
        let lines = check(&[footprint("J5"), first, second, own], &[]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].notes, [note]);
    }

    #[test]
    fn a_footprint_that_its_library_lacks_and_a_typo_are_warnings() {
        let gone = Footprint {
            id: "own:Gone".into(),
            ..footprint("J7")
        };
        let lines = check(&[gone, mirrored("J6")], &["J6", "J66"]);
        assert_eq!(lines[0].status, TestStatus::Warning);
        assert_eq!(
            lines[0].texts(),
            [
                "ignore: no footprint 'J66'; did you mean 'J6'?",
                "J7 (own:Gone): no footprint 'Gone'; known: 'Joystick'",
            ]
        );
    }

    #[test]
    fn a_library_that_the_project_lacks_is_one_warning_for_all_its_parts() {
        let ids = ["own:R", "own:R", "own:C"];
        let board: Vec<Footprint> = ids
            .iter()
            .zip(["R1", "R2", "C1"])
            .map(|(id, reference)| Footprint {
                id: id.to_string(),
                ..footprint(reference)
            })
            .collect();
        let why = || InLibrary::Missing("the project has no folder own.pretty".into());
        let library = ids.into_iter().map(|id| (id, why())).collect();
        let spec = serde_json::from_value(json!({ "project": "a.kicad_pro" })).unwrap();
        let lines = lines(&board, &library, &spec);
        assert_eq!(lines[0].status, TestStatus::Warning);
        assert_eq!(
            lines[0].texts(),
            ["C1, R1, R2 (own): the project has no folder own.pretty"]
        );
    }
}
