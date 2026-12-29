use std::str::FromStr;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::fab;
use pcbcraft_domain::stackup::{Line, Offer, Side, Stackup, Track};
use serde_json::{json, Value};

use super::millimetres;
use crate::ports::{FoundWidth, ImpedanceCalculator, LineQuestion};

/// Tracks are drawn in steps of this.
const STEP_MM: f64 = 0.01;

/// Somebody who calculates, and what users call them.
#[derive(Clone, Copy)]
pub struct Calculator<'a> {
    pub name: &'a str,
    pub own: &'a dyn ImpedanceCalculator,
    /// The names of those who could be asked in place of this one.
    pub others: &'a [&'a str],
}

/// What is known, and what is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// Which width has them?
    Ohms(f64),
    /// How many ohms has it?
    Width(f64),
}

/// The permittivity of the insulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Epsilon {
    /// Of each sheet, as the stackup has it.
    Material,
    /// The same for all.
    Number(f64),
}

impl FromStr for Epsilon {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if text == "material" {
            return Ok(Self::Material);
        }
        let own = text.parse().ok().filter(|own| (1.0..=20.0).contains(own));
        own.map(Self::Number)
            .ok_or_else(|| format!("epsilon is \"material\" or a number from 1 to 20, not {text}"))
    }
}

/// The line, without the stackup under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub target: Target,
    /// Between the tracks of a pair.
    pub gap: Option<f64>,
    /// To the ground beside the line.
    pub ground_gap: Option<f64>,
    pub layer: String,
    /// The planes, when they are not the next layers.
    pub above: Option<String>,
    pub below: Option<String>,
    pub epsilon: Option<Epsilon>,
}

/// Whose stackup it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    /// That in the board file, and what was assumed about it.
    Board(Vec<String>),
    /// A factory's, by its name.
    Factory(String, Offer),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub stackup: Stackup,
    pub origin: Origin,
}

impl Candidate {
    pub fn offered(factory: &str, offer: Offer) -> Self {
        Self {
            stackup: offer.stackup.clone(),
            origin: Origin::Factory(factory.into(), offer),
        }
    }
}

/// The board that the line is for.
pub struct OnBoard<'a> {
    pub layers: usize,
    /// The narrowest track that its rules allow.
    pub narrowest_mm: f64,
    /// The nets of the zones on a layer.
    pub zones: &'a dyn Fn(&str) -> Vec<String>,
}

/// One answer for each stackup. A width is rounded to what is drawn, and then
/// calculated again, so the ohms are those of the track on the board.
pub fn calculate(
    calculator: Calculator,
    asked: &Asked,
    candidates: &[Candidate],
    board: Option<&OnBoard>,
) -> Result<Value> {
    ensure!(!candidates.is_empty(), "there is no stackup to calculate");
    let by_hand = [
        ("gap", asked.gap),
        ("ground_gap", asked.ground_gap),
        match asked.target {
            Target::Ohms(own) => ("ohms", Some(own)),
            Target::Width(own) => ("width", Some(own)),
        },
    ];
    for (name, own) in by_hand {
        ensure!(
            own.is_none_or(|own| own.is_finite() && own > 0.0),
            "{name} has to be more than 0"
        );
    }
    let mut rows: Vec<Result<Line>> = Vec::new();
    for own in candidates {
        rows.push(line(calculator, asked, &own.stackup));
    }
    let ohms = match asked.target {
        Target::Ohms(own) => Some(own),
        Target::Width(_) => None,
    };
    let first = solve(calculator, &mut rows, ohms)?;
    // Tracks as they are drawn, for those that got a width.
    let mut drawn: Vec<Result<Line>> = Vec::new();
    for (row, own) in rows.iter().zip(&first) {
        drawn.push(match (row, own) {
            (Ok(line), Some(own)) => Ok(line.with_width(rounded(own.width_mm))),
            _ => Err(anyhow::anyhow!("")),
        });
    }
    let last = match asked.target {
        Target::Ohms(_) => solve(calculator, &mut drawn, None)?,
        Target::Width(_) => first.clone(),
    };
    let mut answers = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    let mut solved = 0;
    for (index, own) in candidates.iter().enumerate() {
        let mut row = json!({"stackup": own.stackup.name, "from": from(own)});
        if let Origin::Factory(_, offer) = &own.origin {
            row["default"] = json!(offer.is_default);
            row["extraFee"] = json!(offer.has_extra_fee);
            if let Some(note) = &offer.note {
                row["note"] = json!(note);
            }
        }
        let line = match (&rows[index], &drawn[index]) {
            (Err(err), _) | (_, Err(err)) => {
                row["error"] = json!(format!("{err:#}"));
                answers.push(row);
                continue;
            }
            (Ok(line), Ok(drawn)) => match asked.target {
                Target::Ohms(_) => drawn,
                Target::Width(_) => line,
            },
        };
        let Some(found) = last[index] else { continue };
        solved += 1;
        if let (Some(exact), Target::Ohms(_)) = (first[index], asked.target) {
            row["exactWidthMm"] = json!(millimetres(exact.width_mm));
        }
        fill(&mut row, line, found, &own.stackup, asked, board);
        let warnings = warnings(own, line, board);
        if !warnings.is_empty() {
            row["warnings"] = json!(warnings);
        }
        answers.push(row);
        note(&mut left_out, calculator, asked, own, line);
    }
    if solved == 0 {
        let why = answers[0]["error"].as_str().unwrap_or("no answer");
        bail!("{why}{}", others(calculator));
    }
    left_out.push(
        "bends, vias, and copper near the line that was not named; b.impedance(net) of a script calculates the tracks that are on the board"
            .into(),
    );
    Ok(json!({
        "provider": calculator.name,
        "kind": if asked.gap.is_some() { "differential" } else { "single" },
        "layer": asked.layer,
        "stackups": answers,
        "leftOut": left_out,
    }))
}

fn rounded(mm: f64) -> f64 {
    millimetres((mm / STEP_MM).round().max(1.0) * STEP_MM)
}

/// Which other providers there are. None of them is asked by itself.
fn others(calculator: Calculator) -> String {
    match calculator.others {
        [] => String::new(),
        own => format!(". Other providers that calculate: {}", own.join(", ")),
    }
}

fn from(own: &Candidate) -> &str {
    match &own.origin {
        Origin::Board(_) => "board",
        Origin::Factory(name, _) => name,
    }
}

fn line(calculator: Calculator, asked: &Asked, stackup: &Stackup) -> Result<Line> {
    let plane = |name: &Option<String>| name.as_deref().map(|own| stackup.layer(own)).transpose();
    let track = Track {
        width: match asked.target {
            Target::Width(own) => own,
            Target::Ohms(_) => 0.0,
        },
        gap: asked.gap,
        ground_gap: asked.ground_gap,
    };
    let layer = stackup.layer(&asked.layer)?;
    let own = stackup.line(layer, plane(&asked.above)?, plane(&asked.below)?, track)?;
    let usual = calculator.own.epsilon().map(Epsilon::Number);
    Ok(match asked.epsilon.or(usual) {
        Some(Epsilon::Number(epsilon)) => own.with_epsilon(epsilon),
        Some(Epsilon::Material) | None => own,
    })
}

/// Asks about all lines at once. A line that got no answer becomes the reason.
fn solve(
    calculator: Calculator,
    rows: &mut [Result<Line>],
    ohms: Option<f64>,
) -> Result<Vec<Option<FoundWidth>>> {
    let mut questions = Vec::new();
    let mut places = Vec::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let Ok(line) = row else { continue };
        let question = LineQuestion { line: *line, ohms };
        match calculator.own.check(&question) {
            Ok(()) => {
                questions.push(question);
                places.push(index);
            }
            Err(err) => *row = Err(err),
        }
    }
    let mut own = vec![None; rows.len()];
    if questions.is_empty() {
        return Ok(own);
    }
    let found = calculator.own.solve(&questions);
    let found = found.map_err(|err| anyhow::anyhow!("{err:#}{}", others(calculator)))?;
    for (index, found) in places.into_iter().zip(found) {
        match found {
            Ok(found) => own[index] = Some(found),
            Err(err) => rows[index] = Err(err),
        }
    }
    Ok(own)
}

fn fill(
    row: &mut Value,
    line: &Line,
    found: FoundWidth,
    stackup: &Stackup,
    asked: &Asked,
    board: Option<&OnBoard>,
) {
    let track = line.track;
    row["ohms"] = json!((found.ohms * 100.0).round() / 100.0);
    row["widthMm"] = json!(millimetres(track.width));
    if let Some(gap) = track.gap {
        row["gapMm"] = json!(gap);
    }
    if let Some(gap) = track.ground_gap {
        row["groundGapMm"] = json!(gap);
    }
    let board = board.filter(|own| own.layers == stackup.layers());
    let planes = line.planes().into_iter().map(|side: Side| {
        let layer = stackup.layer_name(side.plane);
        let mut own = json!({
            "layer": layer,
            "mm": millimetres(side.mm),
            "epsilon": (side.epsilon * 1000.0).round() / 1000.0,
        });
        if let Some(board) = board {
            own["nets"] = json!((board.zones)(&layer));
        }
        own
    });
    row["planes"] = json!(planes.collect::<Vec<_>>());
    if let Some(own) = found.epsilon_eff {
        row["epsilonEff"] = json!((own * 1000.0).round() / 1000.0);
    }
    if let Target::Ohms(_) = asked.target {
        let text = |mm: f64| millimetres(mm).to_string();
        row["netClass"] = match track.gap {
            Some(gap) => {
                json!({"diff_pair_width": text(track.width), "diff_pair_gap": text(gap)})
            }
            None => json!({"track_width": text(track.width)}),
        };
    }
}

/// What speaks against drawing it like this.
fn warnings(own: &Candidate, line: &Line, board: Option<&OnBoard>) -> Vec<String> {
    let mut warnings = Vec::new();
    let track = line.track;
    if let Origin::Factory(name, offer) = &own.origin {
        let profile = fab::built_in().into_iter().find(|own| own.name == *name);
        let stackup = &offer.stackup;
        let inner = (stackup.layers() > 2).then(|| stackup.copper_mm(1));
        let limits = profile.and_then(|own| {
            let layers = stackup.layers() as u32;
            fab::limits_with_inner(&own, layers, stackup.copper_mm(0), inner, "green").ok()
        });
        if let Some(limits) = limits {
            let (width, space) = match line.is_outer() {
                true => (limits.track_width_mm, limits.track_space_mm),
                false => (limits.inner_track_width_mm, limits.inner_track_space_mm),
            };
            if track.width < width - 1e-9 {
                warnings.push(format!(
                    "{} mm is narrower than the {width} mm that {name} makes",
                    track.width
                ));
            }
            for gap in [track.gap, track.ground_gap].into_iter().flatten() {
                if gap < space - 1e-9 {
                    warnings.push(format!(
                        "a gap of {gap} mm is less than the {space} mm that {name} makes"
                    ));
                }
            }
        }
    }
    let Some(board) = board else { return warnings };
    if track.width < board.narrowest_mm - 1e-9 {
        warnings.push(format!(
            "{} mm is narrower than the {} mm that the rules of the board allow",
            track.width, board.narrowest_mm
        ));
    }
    if board.layers == own.stackup.layers() {
        for side in line.planes() {
            let layer = own.stackup.layer_name(side.plane);
            if (board.zones)(&layer).is_empty() {
                warnings.push(format!(
                    "{layer} has no zone on the board, so there is no plane for the line yet"
                ));
            }
        }
    }
    warnings
}

/// What the answer does not say, once for all stackups.
fn note(
    left_out: &mut Vec<String>,
    calculator: Calculator,
    asked: &Asked,
    own: &Candidate,
    line: &Line,
) {
    let mut add = |text: String| {
        if !left_out.contains(&text) {
            left_out.push(text);
        }
    };
    for own in calculator.own.assumes(line) {
        add(own);
    }
    let used = line.base.epsilon;
    let all_same = match asked.epsilon {
        Some(own) => matches!(own, Epsilon::Number(_)),
        None => calculator.own.epsilon().is_some(),
    };
    if all_same {
        add(format!(
            "assumed: a permittivity of {used} for every sheet; with epsilon \"material\" each one has that of its stackup"
        ));
    }
    match &own.origin {
        Origin::Board(assumed) if !assumed.is_empty() => {
            add(format!("assumed: {}", assumed.join("; ")));
        }
        Origin::Board(_) => {}
        Origin::Factory(name, _) => add(format!(
            "what {name} makes of it: it keeps to the impedance only when the order asks for impedance control and names the stackup"
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use pcbcraft_domain::stackup::Build;

    use super::super::list::tests::{stackup, BUILD, MILL};
    use super::super::named;
    use super::*;

    /// Ohms are 100 times the height by the width, by the permittivity, times 4.
    /// It knows no answer for a stackup with 0.3 mm.
    #[derive(Default)]
    struct Rule {
        epsilon: Option<f64>,
        is_down: bool,
        asked: RefCell<Vec<LineQuestion>>,
    }

    impl ImpedanceCalculator for Rule {
        fn epsilon(&self) -> Option<f64> {
            self.epsilon
        }

        fn check(&self, question: &LineQuestion) -> Result<()> {
            ensure!(question.ohms.is_none_or(|own| own < 200.0), "too many ohms");
            Ok(())
        }

        fn solve(&self, questions: &[LineQuestion]) -> Result<Vec<Result<FoundWidth>>> {
            ensure!(!self.is_down, "nobody answers");
            self.asked.borrow_mut().extend(questions);
            let own = questions.iter().map(|own| {
                let side = own.line.base;
                ensure!(side.mm != 0.3, "too thick");
                let by_width = 400.0 * side.mm / side.epsilon;
                let width_mm = own.ohms.map_or(own.line.track.width, |own| by_width / own);
                Ok(FoundWidth {
                    width_mm,
                    ohms: by_width / width_mm,
                    epsilon_eff: None,
                })
            });
            Ok(own.collect())
        }

        fn assumes(&self, _: &Line) -> Vec<String> {
            vec!["assumed: a rule of thumb".into()]
        }
    }

    fn asked(target: Target) -> Asked {
        Asked {
            target,
            gap: None,
            ground_gap: None,
            layer: "F.Cu".into(),
            above: None,
            below: None,
            epsilon: None,
        }
    }

    fn offered(names: &[&str]) -> Vec<Candidate> {
        let own = names
            .iter()
            .map(|name| Candidate::offered("mill", named(MILL, name, None).unwrap()));
        own.collect()
    }

    fn run(rule: &Rule, asked: &Asked, names: &[&str]) -> Result<Value> {
        let calculator = Calculator {
            name: "rule",
            own: rule,
            others: &["abacus"],
        };
        calculate(calculator, asked, &offered(names), None)
    }

    #[test]
    fn the_ohms_are_those_of_the_width_that_is_drawn() {
        let rule = Rule::default();
        let own = run(&rule, &asked(Target::Ohms(48.0)), &["thin", "thick"]).unwrap();
        // 10 mm by 48 is 0.2083, and 0.21 mm have a little less.
        let first = &own["stackups"][0];
        assert_eq!(first["exactWidthMm"], 0.2083);
        assert_eq!(first["widthMm"], 0.21);
        assert_eq!(first["ohms"], 47.62);
        assert_eq!(first["netClass"], json!({"track_width": "0.21"}));
        assert_eq!(
            first["planes"][0],
            json!({"layer": "In1.Cu", "mm": 0.1, "epsilon": 4.0})
        );
        assert_eq!(
            (&first["from"], &first["default"]),
            (&json!("mill"), &json!(true))
        );
        assert_eq!(own["stackups"][1]["widthMm"], 0.42);
        assert_eq!(own["stackups"][1]["extraFee"], true);
        assert_eq!(rule.asked.borrow().len(), 4);
    }

    #[test]
    fn a_width_is_asked_about_once_and_as_it_is() {
        let rule = Rule::default();
        let own = run(&rule, &asked(Target::Width(0.123)), &["thin"]).unwrap();
        let first = &own["stackups"][0];
        assert_eq!(
            (&first["widthMm"], &first["ohms"]),
            (&json!(0.123), &json!(81.3))
        );
        assert!(first.get("exactWidthMm").is_none() && first.get("netClass").is_none());
        assert_eq!(rule.asked.borrow().len(), 1);
    }

    #[test]
    fn a_pair_names_its_gap_for_the_net_class() {
        let mut pair = asked(Target::Ohms(90.0));
        pair.gap = Some(0.15);
        let own = run(&Rule::default(), &pair, &["thin"]).unwrap();
        assert_eq!(own["kind"], "differential");
        let wanted = json!({"diff_pair_width": "0.11", "diff_pair_gap": "0.15"});
        assert_eq!(own["stackups"][0]["netClass"], wanted);
    }

    #[test]
    fn the_permittivity_is_that_of_the_provider_the_sheet_or_the_user() {
        let used = |usual, given| {
            let rule = Rule {
                epsilon: usual,
                ..Rule::default()
            };
            let mut asked = asked(Target::Width(0.1));
            asked.epsilon = given;
            let own = run(&rule, &asked, &["thin"]).unwrap();
            let is_told = own["leftOut"].to_string().contains("for every sheet");
            let epsilon = rule.asked.borrow()[0].line.base.epsilon;
            (epsilon, is_told)
        };
        assert_eq!(used(None, None), (4.0, false));
        assert_eq!(used(Some(4.3), None), (4.3, true));
        assert_eq!(used(Some(4.3), Some(Epsilon::Material)), (4.0, false));
        assert_eq!(used(None, Some(Epsilon::Number(3.5))), (3.5, true));
    }

    #[test]
    fn a_stackup_without_an_answer_does_not_take_the_others_with_it() {
        let own = run(
            &Rule::default(),
            &asked(Target::Ohms(50.0)),
            &["old", "thin"],
        )
        .unwrap();
        assert_eq!(own["stackups"][0]["error"], "too thick");
        assert_eq!(own["stackups"][0]["note"], "on its way out");
        assert_eq!(own["stackups"][1]["widthMm"], 0.2);
        let err = run(&Rule::default(), &asked(Target::Ohms(50.0)), &["old"]).unwrap_err();
        assert!(err.to_string().starts_with("too thick"), "{err}");
    }

    #[test]
    fn a_provider_that_fails_is_an_error_that_names_the_others() {
        let down = Rule {
            is_down: true,
            ..Rule::default()
        };
        let err = run(&down, &asked(Target::Ohms(50.0)), &["thin"]).unwrap_err();
        let wanted = "nobody answers. Other providers that calculate: abacus";
        assert_eq!(err.to_string(), wanted);
        // What it does not take is not even asked.
        let err = run(&down, &asked(Target::Ohms(300.0)), &["thin"]).unwrap_err();
        assert!(err.to_string().starts_with("too many ohms"), "{err}");
        assert!(run(&down, &asked(Target::Ohms(-1.0)), &["thin"]).is_err());
    }

    #[test]
    fn a_layer_and_its_planes_are_those_that_were_named() {
        let rule = Rule::default();
        let mut inner = asked(Target::Width(0.2));
        inner.layer = "In1.Cu".into();
        let own = run(&rule, &inner, &["thin"]).unwrap();
        // The nearest plane first, although the track lies on the core.
        assert_eq!(own["stackups"][0]["planes"][0]["layer"], "F.Cu");
        assert_eq!(own["stackups"][0]["planes"][1]["layer"], "In2.Cu");
        inner.below = Some("B.Cu".into());
        let own = run(&rule, &inner, &["thin"]).unwrap();
        assert_eq!(own["stackups"][0]["planes"][1]["layer"], "B.Cu");
        inner.layer = "In7.Cu".into();
        let err = run(&rule, &inner, &["thin"]).unwrap_err().to_string();
        assert!(err.contains("no layer In7.Cu"), "{err}");
    }

    #[test]
    fn the_board_warns_about_its_rules_and_missing_planes() {
        let zones = |layer: &str| match layer {
            "In1.Cu" => vec!["GND".to_string()],
            _ => Vec::new(),
        };
        let board = OnBoard {
            layers: BUILD.layers,
            narrowest_mm: 0.2,
            zones: &zones,
        };
        let own = Candidate {
            stackup: stackup("board", 0.1),
            origin: Origin::Board(vec!["FR4 with 4.5".into()]),
        };
        let run = |layer: &str, board: &OnBoard| {
            let mut asked = asked(Target::Ohms(100.0));
            asked.layer = layer.into();
            let calculator = Calculator {
                name: "rule",
                own: &Rule::default(),
                others: &[],
            };
            calculate(calculator, &asked, std::slice::from_ref(&own), Some(board)).unwrap()
        };
        let front = run("F.Cu", &board);
        let row = &front["stackups"][0];
        assert_eq!(row["planes"][0]["nets"], json!(["GND"]));
        assert_eq!(row["warnings"].as_array().unwrap().len(), 1);
        assert!(row["warnings"][0].as_str().unwrap().contains("the rules"));
        assert!(front["leftOut"].to_string().contains("FR4 with 4.5"));
        let back = run("B.Cu", &board);
        assert!(back["stackups"][0]["warnings"]
            .to_string()
            .contains("In2.Cu has no zone"));
        let other = OnBoard { layers: 2, ..board };
        assert!(run("B.Cu", &other)["stackups"][0]["planes"][0]
            .get("nets")
            .is_none());
    }

    #[test]
    fn a_factory_that_we_know_has_its_limits() {
        let offer = Offer {
            stackup: stackup("x", 0.1),
            build: Build { ..BUILD },
            is_default: true,
            has_extra_fee: None,
            note: None,
        };
        let line = |width, gap| {
            let track = Track {
                width,
                gap,
                ground_gap: None,
            };
            offer.stackup.line(0, None, None, track).unwrap()
        };
        let own = Candidate::offered("jlcpcb", offer.clone());
        assert!(warnings(&own, &line(0.2, Some(0.15)), None).is_empty());
        let told = warnings(&own, &line(0.05, Some(0.05)), None);
        assert_eq!(told.len(), 2, "{told:?}");
        let own = Candidate::offered("mill", offer.clone());
        assert!(warnings(&own, &line(0.05, None), None).is_empty());
    }

    #[test]
    fn epsilon_is_a_number_or_the_word_material() {
        assert_eq!("4.3".parse(), Ok(Epsilon::Number(4.3)));
        assert_eq!("material".parse(), Ok(Epsilon::Material));
        for wrong in ["FR4", "0.2", "NaN", ""] {
            assert!(wrong.parse::<Epsilon>().is_err(), "{wrong}");
        }
    }
}
