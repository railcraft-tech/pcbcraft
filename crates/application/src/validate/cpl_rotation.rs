//! The parts that JLCPCB places come to lie on their pads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use pcbcraft_domain::cpl::{fit, Correction, Fit, Placement, Reason};
use pcbcraft_domain::easyeda::{self, LibraryFootprint, PinNames};
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::names::natural;
use pcbcraft_domain::net::NetGraph;
use pcbcraft_domain::parts::{fallback_numbers, lcsc_number, FallbackChoice};
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, some, spec_schema, Job, Line, ValidatorInterface};
use crate::export::{correct_position, corrections_of, jlcpcb_bom, unused_corrections_note};
use crate::ports::{CadDocument, EasyedaCad, Finding, PlacementFiles, Repair, TestStatus};

pub struct CplRotation;

/// Findings printed for one number: a group of parts that lie alike has one.
const CAP: usize = 20;
/// Parts named in one finding, and pins.
const NAMED_PARTS: usize = 6;
const NAMED_PINS: usize = 3;

#[derive(Deserialize)]
struct Spec {
    project: String,
    /// The corrections of the project, as `export cpl --local` takes them. Without
    /// it, those that `pcbcraft.yaml` names.
    local: Option<PathBuf>,
}

/// A part of the board, and the number that is ordered for it.
struct Part {
    footprint: usize,
    placement: Placement,
    pin_names: PinNames,
    /// Whether the number is only a spare part.
    is_spare: bool,
}

impl ValidatorInterface for CplRotation {
    fn type_name(&self) -> &'static str {
        "CplRotation"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["supplier"]
    }

    fn knows_variants(&self) -> bool {
        true
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "local": { "type": "string", "minLength": 1 }
            }),
            &["project"],
        )
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec CplRotation")?;
        let project = Path::new(&spec.project);
        let corrections = spec.local.as_deref().or(ctx.corrections);
        let files = ctx
            .placements
            .placement_files(project, ctx.variant, corrections)?;
        let unused = files.unused_corrections.as_deref().map(unused_line);
        let board = ctx.boards.footprints(project)?;
        let graph = ctx.graph.load(project)?;
        let numbers = by_number(parts(&files, &board, &graph)?);
        let numbers = numbers.into_iter().map(|(number, parts)| {
            let board = Arc::clone(&board);
            Job {
                label: number.clone(),
                subtest: true,
                run: Box::new(move |ctx| {
                    let findings = findings(&number, &parts, &board, ctx.drawings);
                    Ok(Line::from_findings(&number, findings, CAP))
                }),
            }
        });
        let mut jobs = ready_jobs(file_name, unused.into_iter().collect());
        jobs.extend(numbers);
        Ok(jobs)
    }
}

fn unused_line(file: &Path) -> Line {
    let finding = Finding::new(TestStatus::Warning, unused_corrections_note(file));
    Line::from_findings("corrections", vec![finding], CAP)
}

/// The placed parts that have a number, and the same ones once more with each
/// of their spare parts.
fn parts(files: &PlacementFiles, board: &[Footprint], graph: &NetGraph) -> Result<Vec<Part>> {
    let ordered = placed(files, &[])?;
    let is_ordered = |reference: &str| ordered.iter().any(|own| own.designator == reference);
    let symbols = graph.components.iter();
    let spares: Vec<(&str, Vec<String>)> = symbols
        .filter(|own| is_ordered(&own.reference))
        .filter_map(|own| {
            let (number, field) = (own.lcsc.as_deref()?, own.lcsc_fallback.as_deref()?);
            // PartAvailability says what is wrong with a field.
            let numbers = fallback_numbers(&own.reference, number, field).ok()?;
            Some((own.reference.as_str(), numbers))
        })
        .collect();
    let mut placements: Vec<(Placement, bool)> = Vec::new();
    for nth in 0.. {
        let choices = spares.iter().filter_map(|(reference, numbers)| {
            Some(FallbackChoice {
                reference: reference.to_string(),
                number: Some(numbers.get(nth)?.clone()),
            })
        });
        let choices: Vec<FallbackChoice> = choices.collect();
        if choices.is_empty() {
            break;
        }
        let mut changed = placed(files, &choices)?;
        changed.retain(|own| {
            choices
                .iter()
                .any(|choice| choice.reference == own.designator)
        });
        placements.extend(changed.into_iter().map(|own| (own, true)));
    }
    placements.extend(ordered.into_iter().map(|own| (own, false)));
    let names = pin_names(graph);
    let parts = placements.into_iter().filter_map(|(placement, is_spare)| {
        let mut board = board.iter();
        Some(Part {
            footprint: board.position(|own| own.reference == placement.designator)?,
            pin_names: names
                .get(placement.designator.as_str())
                .cloned()
                .unwrap_or_default(),
            placement,
            is_spare,
        })
    });
    Ok(parts.collect())
}

/// Where `export cpl` puts the parts that have a number, when these spare parts
/// are ordered.
fn placed(files: &PlacementFiles, choices: &[FallbackChoice]) -> Result<Vec<Placement>> {
    let bom = jlcpcb_bom(&files.bom, choices)?;
    let cpl = correct_position(
        &files.positions,
        Some(&bom.csv),
        &files.corrections,
        corrections_of(files.own_corrections.as_deref())?,
        &[],
    )?;
    let mut placements = cpl.report.placements;
    placements.retain(|own| lcsc_number(&own.lcsc).is_some());
    Ok(placements)
}

/// By the reference of the part.
fn pin_names(graph: &NetGraph) -> BTreeMap<&str, PinNames> {
    let mut names: BTreeMap<&str, PinNames> = BTreeMap::new();
    for pin in graph.nets.iter().flat_map(|net| &net.pins) {
        // KiCad writes `K_1` for the pin `K` with the number 1. It wrote `K` before.
        let name = pin.name.strip_suffix(&format!("_{}", pin.number));
        let name = name.unwrap_or(&pin.name);
        let names = names.entry(&pin.reference).or_default();
        names.insert(pin.number.clone(), name.to_string());
    }
    names
}

fn by_number(parts: Vec<Part>) -> BTreeMap<String, Vec<Part>> {
    let mut numbers: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    for part in parts {
        let number = lcsc_number(&part.placement.lcsc).unwrap_or_default();
        numbers.entry(number).or_default().push(part);
    }
    for parts in numbers.values_mut() {
        parts.sort_by_cached_key(|part| natural(&part.placement.designator));
    }
    numbers
}

/// Parts of one number that lie alike.
struct Group<'a> {
    fit: Fit,
    correction: Option<Correction>,
    parts: Vec<&'a Part>,
}

fn findings(
    number: &str,
    parts: &[Part],
    board: &[Footprint],
    drawings: &dyn EasyedaCad,
) -> Vec<Finding> {
    let drawing = match drawing(number, drawings) {
        Ok(drawing) => drawing,
        Err(finding) => return vec![finding.part(&parts[0].placement.designator)],
    };
    let mut groups: Vec<Group> = Vec::new();
    for part in parts {
        let laid = part.placement.laid();
        let fit = fit(&board[part.footprint], &part.pin_names, &drawing, laid);
        let correction = part.placement.correction(&fit);
        let mut same = groups.iter_mut();
        match same.find(|own| own.fit == fit && own.correction == correction) {
            Some(group) => group.parts.push(part),
            None => groups.push(Group {
                fit,
                correction,
                parts: vec![part],
            }),
        }
    }
    let is_one = groups.len() == 1;
    let findings = groups.iter().filter_map(|group| {
        let (status, what) = told(&group.fit)?;
        let text = format!("{}: {what}", group.names());
        let finding = Finding::new(status, text).part(&group.parts[0].placement.designator);
        Some(finding.repair(group.repair(number, is_one)))
    });
    findings.collect()
}

fn drawing(number: &str, drawings: &dyn EasyedaCad) -> Result<LibraryFootprint, Box<Finding>> {
    let unchecked = |why: &str| {
        let text = format!("{why}, so nobody has compared the pads");
        Box::new(Finding::new(TestStatus::Warning, text))
    };
    match drawings.component(number) {
        Ok(CadDocument::Found(found)) => {
            easyeda::convert(number, &found).map_err(|err| unchecked(&err.to_string()))
        }
        Ok(CadDocument::Missing) => Err(unchecked("EasyEDA has no drawing of it")),
        Err(err) => {
            let refused = Finding::new(TestStatus::Failed, format!("{err:#}"));
            Err(Box::new(refused.no_result(&err)))
        }
    }
}

impl Group<'_> {
    fn references(&self) -> Vec<String> {
        let parts = self.parts.iter();
        parts
            .map(|part| part.placement.designator.clone())
            .collect()
    }

    fn names(&self) -> String {
        let names = some(&self.references(), NAMED_PARTS);
        match self.parts.iter().all(|part| part.is_spare) {
            true => format!("spare part of {names}"),
            false => names,
        }
    }

    /// The rule that puts them right. One for the number is enough when all of its
    /// parts are `is_one` group.
    fn repair(&self, number: &str, is_one: bool) -> Option<Repair> {
        let whom = match is_one {
            true => format!("lcsc: {number}"),
            // It would turn the part that is ordered instead of the spare one.
            false if self.parts.iter().any(|part| part.is_spare) => return None,
            false => format!("ref: [{}]", self.references().join(", ")),
        };
        let correction = self.correction?;
        Some(Repair {
            text: format!("rule for corrections.yaml: {{{whom}, {correction}}}"),
            at: None,
        })
    }
}

/// What there is to say about a part that lies like this, or nothing when all is
/// well.
fn told(fit: &Fit) -> Option<(TestStatus, String)> {
    use TestStatus::{Failed, Warning};
    let compare = "compare them with the datasheet";
    Some(match fit {
        Fit::Good => return None,
        Fit::Turned { by, reason, .. } => {
            let why = match reason {
                Reason::Pads => "the pins miss the pads",
                Reason::Numbers => "the pins lie on pads with other numbers",
                Reason::Mark => "the end that the silkscreen marks lies at the other pad",
            };
            (Failed, format!("{why}, until the part is turned by {by}° more"))
        }
        Fit::Moved { shift, misses } => {
            let far = shift.x.hypot(shift.y);
            match misses {
                true => (Failed, format!("the pins miss the pads by {far:.2} mm")),
                false => (
                    Warning,
                    format!("the pins lie on the pads, but {far:.2} mm beside the middle"),
                ),
            }
        }
        Fit::Mirrored => (
            Failed,
            "the footprint is a mirror image of the part. pcbcraft saved such footprints from EasyEDA before 2026-12-22: download it again".to_string(),
        ),
        Fit::Renumbered(pin, pad) => (
            Warning,
            format!("the pins lie on the pads, but pin {pin} on pad {pad}: {compare}"),
        ),
        Fit::Ambiguous => (
            Warning,
            format!("the part fits in more than one way, and its pins have other names than the pads: {compare}"),
        ),
        Fit::MarkedOnce { on_board } => {
            let (one, other) = match on_board {
                true => ("footprint", "drawing of EasyEDA"),
                false => ("drawing of EasyEDA", "footprint"),
            };
            (
                Warning,
                format!("the {one} marks one of the two pads, and the {other} has no such mark: {compare}"),
            )
        }
        Fit::No(pins) => (
            Warning,
            format!(
                "the pins {} lie on no pad, however the part is turned: it may have another package",
                some(pins, NAMED_PINS)
            ),
        ),
    })
}

#[cfg(test)]
mod tests {
    use anyhow::bail;
    use pcbcraft_domain::footprint::{Pad, PadKind};
    use pcbcraft_domain::geometry::Point;
    use pcbcraft_domain::net::Component;

    use super::*;

    const PINS: [(&str, f64, f64); 3] = [("1", -0.95, -0.95), ("2", -0.95, 0.95), ("3", 0.95, 0.0)];

    /// Drawings with the pins of `PINS`, for `C2` the other way round, for `C3`
    /// none, and `C4` comes after EasyEDA has had enough.
    struct Drawings;

    impl EasyedaCad for Drawings {
        fn component(&self, number: &str) -> Result<CadDocument> {
            let side = match number {
                "C1" => 1.0,
                "C2" => -1.0,
                "C3" => return Ok(CadDocument::Missing),
                _ => bail!("HTTP 403"),
            };
            let pads = PINS.map(|(name, x, y)| {
                let (x, y) = (4000.0 + side * x / 0.254, 3000.0 + side * y / 0.254);
                format!("PAD~RECT~{x}~{y}~4~2.4~1~~{name}~0~~0~id~0~~Y~0")
            });
            let head = json!({"x": 4000, "y": 3000});
            Ok(CadDocument::Found(json!({
                "packageDetail": {"title": "own", "dataStr": {"head": head, "shape": pads}}
            })))
        }

        fn step(&self, _: &str) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }

        fn obj(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
    }

    fn footprint(reference: &str) -> Footprint {
        let pads = PINS.map(|(number, x, y)| Pad {
            number: number.into(),
            kind: PadKind::Smd,
            shape: "rect".into(),
            at: Point::new(x, y),
            turn: 0.0,
            size: (0.9, 0.6),
            offset: Point::new(0.0, 0.0),
            drill: None,
            corner: 0.0,
            layers: vec!["F.Cu".into()],
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        });
        Footprint {
            reference: reference.into(),
            pads: pads.to_vec(),
            ..Footprint::default()
        }
    }

    /// The findings of each number. A part is its reference, its number, and its
    /// spare parts.
    fn lines(
        parts: &[(&str, &str, &str)],
        own_corrections: Option<&str>,
    ) -> BTreeMap<String, Vec<Finding>> {
        let mut bom = "Designator,Comment,Footprint,LCSC,LCSC-Fallback\n".to_string();
        let mut positions = "Ref,Val,Package,PosX,PosY,Rot,Side\n".to_string();
        let mut graph = NetGraph::default();
        for (reference, number, spares) in parts {
            bom.push_str(&format!("{reference},x,SOT-23,{number},\"{spares}\"\n"));
            positions.push_str(&format!("{reference},x,SOT-23,1,2,90,top\n"));
            graph.components.push(Component {
                reference: reference.to_string(),
                symbol: String::new(),
                value: String::new(),
                footprint: String::new(),
                description: String::new(),
                lcsc: Some(number.to_string()),
                lcsc_fallback: Some(spares.to_string()),
                pcbway: None,
                dnp: false,
                in_bom: true,
                in_pos_files: true,
            });
        }
        let files = PlacementFiles {
            bom,
            positions,
            corrections: "pattern,rotation\n^none,0\n".into(),
            own_corrections: own_corrections.map(String::from),
            unused_corrections: None,
        };
        let board: Vec<Footprint> = parts.iter().map(|own| footprint(own.0)).collect();
        let numbers = by_number(super::parts(&files, &board, &graph).unwrap());
        let lines = numbers.into_iter().map(|(number, parts)| {
            let findings = findings(&number, &parts, &board, &Drawings);
            (number, findings)
        });
        lines.collect()
    }

    #[test]
    fn a_part_that_lies_wrong_comes_with_the_rule_that_puts_it_right() {
        let parts = [("Q1", "C1", ""), ("Q2", "C2", ""), ("Q3", "C2", "")];
        let told = lines(&parts, None);
        assert!(told["C1"].is_empty());
        assert_eq!(told["C2"][0].status, Some(TestStatus::Failed));
        assert_eq!(
            told["C2"][0].told(),
            "Q2, Q3: the pins miss the pads, until the part is turned by 180° more; rule for corrections.yaml: {lcsc: C2, rotation: 180}"
        );
        let rule = "transformations:\n  - {lcsc: C2, rotation: 180}\n";
        assert!(lines(&parts, Some(rule)).values().all(Vec::is_empty));
        // Only one of them is wrong now.
        let rule = "transformations:\n  - {ref: Q3, rotation: 180}\n";
        let told = lines(&parts, Some(rule))["C2"][0].told();
        assert!(told.ends_with("{ref: [Q2], rotation: 180}"), "{told}");
    }

    #[test]
    fn a_spare_part_is_held_against_the_pads_too() {
        let parts = [("Q1", "C1", "C2"), ("Q2", "C1", "")];
        let told = lines(&parts, None);
        assert!(told["C1"].is_empty());
        let text = told["C2"][0].told();
        assert!(text.starts_with("spare part of Q1: "), "{text}");
        let rule = "transformations:\n  - {lcsc: C2, rotation: 180}\n";
        assert!(text.ends_with("{lcsc: C2, rotation: 180}"), "{text}");
        assert!(lines(&parts, Some(rule)).values().all(Vec::is_empty));
    }

    #[test]
    fn a_part_that_nobody_can_compare_does_not_pass() {
        let told = lines(
            &[("Q1", "C2", ""), ("Q2", "C3", ""), ("Q3", "C4", "")],
            None,
        );
        let status = |number: &str| told[number][0].status;
        assert_eq!(status("C2"), Some(TestStatus::Failed));
        assert_eq!(status("C3"), Some(TestStatus::Warning));
        assert_eq!(status("C4"), Some(TestStatus::Failed));
        assert_eq!(told["C4"][0].text, "HTTP 403");
    }
}
