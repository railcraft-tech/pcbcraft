//! The impedance of fast pairs, calculated from the copper around them.
//!
//! What a pair should have is known from the test, which can name any pair, or
//! guessed where a name or a connector leaves no doubt: USB, HDMI, and Ethernet.
//! A guess only warns, because no name says whether USB runs with 480 Mbit/s or
//! with 12, where the impedance does not matter.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use pcbcraft_domain::field::Stack;
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::link_of_connector;
use super::model::Model;
use super::nets::{is_ground, is_power, is_slow_pair, pair_names, Link};
use super::{object_schema, pass, string_list_schema, Answer, Solver, DETAIL_CAP};
use crate::field::{Depth, NoAnswer, PairFields, Plate, Routed, Stretch};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::{some, Line};

pub(super) const NAME: &str = "pair-impedance";
/// For all pairs of a board together. A cut takes about a second.
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    tolerance_percent: f64,
    pairs: Vec<Wanted>,
    /// Nets of pairs that are not to be guessed about, such as USB with 12 Mbit/s.
    ignore: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Wanted {
    nets: [String; 2],
    ohms: f64,
    tolerance_percent: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tolerance_percent: 10.0,
            pairs: Vec::new(),
            ignore: Vec::new(),
        }
    }
}

pub(super) fn schema() -> Value {
    let positive = json!({ "type": "number", "exclusiveMinimum": 0 });
    object_schema(json!({
        "tolerancePercent": positive,
        "pairs": {
            "type": "array",
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["nets", "ohms"],
                "properties": {
                    "nets": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 2,
                        "maxItems": 2,
                        "uniqueItems": true
                    },
                    "ohms": positive,
                    "tolerancePercent": positive
                }
            }
        },
        "ignore": string_list_schema()
    }))
}

/// Nets in the settings that the board does not have.
pub(super) fn unknown_nets(settings: &Settings, board: &BoardGeometry) -> Vec<String> {
    let pairs = settings.pairs.iter().flat_map(|pair| &pair.nets);
    let nets = pairs.chain(&settings.ignore);
    nets.filter_map(|net| Some(format!("{NAME}: {}", board.known_net(net).err()?)))
        .collect()
}

/// A pair and what it should have.
#[derive(Debug, Clone, PartialEq)]
struct Question {
    nets: [String; 2],
    ohms: f64,
    percent: f64,
    /// A stretch of this length matters by itself.
    from_mm: f64,
    /// By the test, not by us.
    is_named: bool,
}

impl Question {
    fn nets(&self) -> [&str; 2] {
        [&self.nets[0], &self.nets[1]]
    }

    /// The least and the most that it may have.
    fn limits(&self) -> [f64; 2] {
        let by = self.ohms * self.percent / 100.0;
        [self.ohms - by, self.ohms + by]
    }

    fn accepts(&self, ohms: f64) -> bool {
        let [low, high] = self.limits();
        (low..=high).contains(&ohms)
    }

    /// The longest stretch that is off, when it is long enough to matter or could
    /// be with `more` of the line.
    fn stretch(&self, own: &Routed, more: f64) -> Option<Stretch> {
        let longest = own.longest_outside(self.limits())?;
        (longest.length + more + 1e-6 >= self.from_mm).then_some(longest)
    }

    fn wanted(&self) -> String {
        format!("wanted {} Ω ± {} %", self.ohms, self.percent)
    }
}

impl std::fmt::Display for Question {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} and {}", self.nets[0], self.nets[1])
    }
}

/// The impedance that a link is made for.
fn target(link: Link) -> Option<f64> {
    match link {
        Link::Usb | Link::SuperSpeed => Some(90.0),
        Link::Hdmi | Link::Ethernet => Some(100.0),
        Link::Pcie => None,
    }
}

/// From which length the impedance matters: as long as a signal goes in a sixth
/// of the time that its edge takes. That is 500 ps for USB with 480 Mbit/s, and
/// less than 100 ps for the faster ones. The edges of Ethernet are slower, but
/// the makers of its chips ask for 100 Ω from an inch on. A pair that only the
/// test knows gets the same, because nothing says how fast it is.
fn matters_from(link: Option<Link>) -> f64 {
    match link {
        Some(Link::Usb) => 15.0,
        Some(Link::SuperSpeed | Link::Hdmi | Link::Pcie) => 3.0,
        Some(Link::Ethernet) | None => 25.0,
    }
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Answer {
    let (questions, short) = questions(model, settings);
    let notes = match short.is_empty() {
        true => Vec::new(),
        false => vec![format!(
            "too short for the impedance to matter: {}",
            some(&short, 4)
        )],
    };
    if questions.is_empty() {
        return Line {
            notes,
            ..pass(NAME, "no pair of USB, HDMI, or Ethernet")
        }
        .into();
    }
    Answer::Later(Box::new(move |board, facts, solver| {
        judge(&questions, notes, board, facts, solver)
    }))
}

/// The pairs to calculate, and those that are too short for it.
fn questions(model: &Model<'_>, settings: &Settings) -> (Vec<Question>, Vec<String>) {
    let mut lengths: BTreeMap<&str, f64> = BTreeMap::new();
    for track in &model.tracks {
        *lengths.entry(track.net.as_str()).or_default() += track.length;
    }
    let named = settings.pairs.iter().map(|pair| Question {
        nets: pair.nets.clone(),
        ohms: pair.ohms,
        percent: pair.tolerance_percent.unwrap_or(settings.tolerance_percent),
        from_mm: matters_from(Link::of_net(&pair.nets[0])),
        is_named: true,
    });
    let mut questions: Vec<Question> = named.collect();
    let mut short = Vec::new();

    let by_name = model.pairs().into_iter();
    let by_name = by_name.filter_map(|pair| Some((pair, Link::of_net(pair[0])?)));
    let mut guessed: Vec<([&str; 2], Link)> = by_name.collect();
    for (pair, link) in connector_pairs(model) {
        // The pins of a connector may have the two the other way around.
        if !guessed.iter().any(|(own, _)| own.contains(&pair[0])) {
            guessed.push((pair, link));
        }
    }
    for (pair, link) in guessed {
        let is_told = |net: &&str| {
            let nets = settings.pairs.iter().flat_map(|own| &own.nets);
            nets.chain(&settings.ignore).any(|own| own == net)
        };
        let (Some(ohms), false) = (target(link), pair.iter().any(is_told)) else {
            continue;
        };
        let from_mm = matters_from(Some(link));
        let length = |net: &str| lengths.get(net).copied().unwrap_or(0.0);
        let length = length(pair[0]).max(length(pair[1]));
        let question = Question {
            nets: pair.map(String::from),
            ohms,
            percent: settings.tolerance_percent,
            from_mm,
            is_named: false,
        };
        if length < from_mm {
            short.push(format!("{question} ({length:.1} mm)"));
        } else {
            questions.push(question);
        }
    }
    (questions, short)
}

/// The pairs on the pins of USB, HDMI, and Ethernet connectors, told by the
/// names of the pins or of the nets.
fn connector_pairs<'m>(model: &'m Model<'_>) -> Vec<([&'m str; 2], Link)> {
    let mut own = Vec::new();
    for part in &model.parts {
        let Some(link) = link_of_connector(part) else {
            continue;
        };
        let pins = part.pins();
        let pins = pins.filter_map(|pad| Some((model.pin_name(part, pad)?, pad.net.as_str())));
        let pins: Vec<(&str, &str)> = pins.collect();
        for (name, net) in &pins {
            let partner = |name: &str| pair_names(name).filter(|(_, is_positive, _)| !is_positive);
            let by_pin =
                partner(name).and_then(|(_, _, own)| pins.iter().find(|(name, _)| *name == own));
            let by_net = || {
                let (_, _, own) = partner(net)?;
                pins.iter().find(|(_, net)| *net == own)
            };
            let partner = by_pin.or_else(by_net);
            // The pairs of the fast lanes of USB are those that send or receive.
            let is_lane = name.starts_with("TX") || name.starts_with("RX");
            let link = match (link, is_lane) {
                (Link::Usb, true) => Link::SuperSpeed,
                _ => link,
            };
            // A bus such as RS-485 also goes over the sockets of Ethernet.
            let partner = partner.filter(|(_, partner)| partner != net && !is_slow_pair(net));
            if let Some((_, partner)) = partner {
                own.push(([*partner, *net], link));
            }
        }
    }
    own
}

fn judge(
    questions: &[Question],
    mut notes: Vec<String>,
    board: &BoardGeometry,
    facts: &BoardFacts,
    solver: Solver<'_>,
) -> Line {
    let mut findings = Vec::new();
    let names: Vec<String> = questions.iter().map(Question::to_string).collect();
    let names = some(&names, 3);
    let warning = |text: String| Finding::new(TestStatus::Warning, text);
    let plate = Plate {
        board,
        facts,
        refilled: &[],
    };
    let has_heights = Stack::of(board, facts).is_ok_and(|stack| stack.has_heights);
    if !has_heights {
        let then = match board.copper_layers.len() > 2 {
            true => "nobody can say the impedance of",
            false => "a board of 1.6 mm FR4 is assumed for",
        };
        findings.push(warning(format!(
            "the board file has no stackup, so {then} {names}. Set it with stackup_apply, or in KiCad's Board Setup under Physical Stackup"
        )));
    }
    match solver {
        _ if !has_heights && board.copper_layers.len() > 2 => {}
        Err(missing) => {
            let text = format!("the impedance of {names} was not calculated: {missing}");
            findings.push(warning(text).no_result(missing));
        }
        Ok(solver) => {
            let started = Instant::now();
            let left = || LIMIT.saturating_sub(started.elapsed());
            let pairs: Vec<[&str; 2]> = questions.iter().map(Question::nets).collect();
            match PairFields::new(solver, plate, &left) {
                Ok(mut fields) => {
                    let found = fields.of(&pairs, Depth::FEW);
                    for (question, mut own) in questions.iter().zip(found) {
                        // Nobody is told off for a part of a line.
                        let is_part = |own: &Routed| {
                            let is_open = || question.stretch(own, own.skipped).is_some();
                            own.skipped > 0.0
                                && (!question.accepts(own.ohms) || !says_enough(own) || is_open())
                        };
                        if own.as_ref().is_ok_and(is_part) {
                            let all = fields.of(&[question.nets()], Depth::MOST);
                            own = all.into_iter().next().expect("one answer for a pair");
                        }
                        match told(question, own, facts) {
                            Told::Finding(own) => findings.push(*own),
                            Told::Note(own) => notes.push(own),
                        }
                    }
                }
                Err(err) => {
                    let text = format!("the impedance of {names} was not calculated: {err:#}");
                    findings.push(warning(text).no_result(&err));
                }
            }
        }
    }
    Line {
        notes,
        ..Line::from_findings(NAME, findings, DETAIL_CAP)
    }
}

/// Whether most of the line was calculated.
fn says_enough(own: &Routed) -> bool {
    own.length >= own.whole / 2.0
}

enum Told {
    Finding(Box<Finding>),
    Note(String),
}

fn told(question: &Question, found: Result<Routed, NoAnswer>, facts: &BoardFacts) -> Told {
    let [positive, negative] = &question.nets;
    let about = |status, text| {
        let own = Finding::new(status, text);
        own.net(positive).other_net(negative)
    };
    let warning = |text| Told::Finding(Box::new(about(TestStatus::Warning, text)));
    let own = match found {
        Ok(own) => own,
        Err(NoAnswer::NotSolved(why)) => {
            return warning(format!(
                "the impedance of {question} was not calculated: {why}"
            ));
        }
        // Two nets of a guess that go separate ways are no pair here.
        Err(NoAnswer::NoLine(why)) if !question.is_named => {
            return Told::Note(format!("{question} are not judged: {why}"));
        }
        Err(NoAnswer::NoLine(why)) => {
            return warning(format!("{question} have no impedance: {why}"));
        }
    };
    let of_all = match own.whole - own.length < 0.5 {
        true => String::new(),
        false => format!(" of {:.0}", own.whole),
    };
    let numbers = format!("{:.1} Ω over {:.0}{of_all} mm", own.ohms, own.length);
    let wanted = question.wanted();
    if question.accepts(own.ohms) && !says_enough(&own) {
        return warning(format!(
            "{question} have {numbers}, {wanted}, and nothing is known about the rest: the two are not beside each other there, or it is an arc or a pad"
        ));
    }
    let [low, high] = question.limits();
    let passed = |ohms: f64| if ohms > high { high } else { low };
    if question.accepts(own.ohms) {
        if let Some(stretch) = question.stretch(&own, 0.0) {
            let Point { x, y } = stretch.at;
            let text = format!(
                "{question} have {numbers} in the mean, {wanted}, but {:.0} mm of it in a row have {:.1} Ω, on {} near {x:.2},{y:.2}",
                stretch.length, stretch.ohms, stretch.layer
            );
            let own = about(TestStatus::Warning, text)
                .on(&stretch.layer)
                .at(stretch.at)
                .measured(stretch.ohms, passed(stretch.ohms), "Ω");
            return Told::Finding(Box::new(own));
        }
        let Routed {
            lowest, highest, ..
        } = own;
        return Told::Note(format!(
            "{question}: {numbers}, from {lowest:.0} to {highest:.0} Ω, {wanted}"
        ));
    }
    let status = match question.is_named {
        true => TestStatus::Failed,
        false => TestStatus::Warning,
    };
    let planes = match own.planes.as_slice() {
        [] => "without a plane".to_string(),
        [one] => format!("over {one}"),
        planes => format!("between {}", planes.join(" and ")),
    };
    let mut text = format!(
        "{question} have {numbers}, {wanted}; mostly {:.2} mm wide and {:.2} mm apart on {}, {planes}",
        own.width, own.gap, own.layer
    );
    let zones = facts.empty_zones.iter().map(|zone| zone.net.as_str());
    let zones = zones.filter(|net| is_ground(net) || is_power(net));
    let mut zones: Vec<&str> = zones.collect();
    zones.sort_unstable();
    zones.dedup();
    if !zones.is_empty() {
        text += &format!(
            ". Zones of {} have no copper in the file: fill them in KiCad with B and save, and the number changes",
            zones.join(", ")
        );
    }
    let own =
        about(status, text)
            .on(&own.layer)
            .at(own.at)
            .measured(own.ohms, passed(own.ohms), "Ω");
    Told::Finding(Box::new(own))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use anyhow::Result;
    use pcbcraft_domain::field::Diffusion;
    use pcbcraft_domain::geometry::{FootprintName, Point};

    use super::super::model::Design;
    use super::super::test_support::*;
    use super::*;
    use crate::ports::FieldSolver;

    /// Every pair has these ohms. It counts the fields, two for each cut.
    struct Pairs(f64, AtomicUsize);

    impl Pairs {
        fn of(ohms: f64) -> Self {
            Self(ohms, AtomicUsize::new(0))
        }

        fn cuts(&self) -> usize {
            self.1.load(Ordering::Relaxed) / 2
        }
    }

    impl FieldSolver for Pairs {
        fn solve(&self, question: &Diffusion, _: Duration) -> Result<Vec<f64>> {
            self.1.fetch_add(1, Ordering::Relaxed);
            let nodes = question.bricks.nodes();
            let mut own = vec![0.0; nodes.len()];
            for face in question.faces.iter().filter(|face| face.edge == 0) {
                for node in question.bricks.face_nodes(&nodes, face.brick, face.side) {
                    own[node as usize] = 1.0;
                }
            }
            // Twice the voltage is four times the power, and the impedance is
            // that of a vacuum over it.
            let wanted = 376.730_313_668 * 4.0 * 1e-4 / self.0;
            let scale = (wanted / question.power(&own)).sqrt();
            own.iter_mut().for_each(|own| *own *= scale);
            Ok(own)
        }
    }

    /// Two tracks beside each other over the ground of the back.
    fn with_pair(mut board: BoardGeometry, nets: [&str; 2], y: f64, length: f64) -> BoardGeometry {
        for (net, y) in nets.into_iter().zip([y, y + 0.4]) {
            let [from, to] = [20.3, 20.3 + length].map(|x| Point::new(x, y));
            let own = segment_track(net, "F.Cu", from, to, 0.2);
            board.shapes.push(own);
        }
        board
    }

    fn usb(length: f64) -> BoardGeometry {
        with_pair(bare(), ["/USB_DP", "/USB_DM"], 22.0, length)
    }

    fn ask(board: &BoardGeometry, solver: Solver<'_>, settings: Value) -> Line {
        let facts = stackup(&vec![1.5; board.copper_layers.len() - 1]);
        let spec = spec_with(NAME, settings);
        let lines = run_with(board, &facts, &Design::default(), &spec, solver);
        line(&lines, NAME).clone()
    }

    fn named(ohms: f64) -> Value {
        json!({ "pairs": [{ "nets": ["/USB_DP", "/USB_DM"], "ohms": ohms }] })
    }

    #[test]
    fn a_usb_pair_with_160_ohms_warns_and_one_that_the_test_names_fails() {
        let own = ask(&usb(30.0), Ok(&Pairs::of(160.0)), json!({}));
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        assert_eq!(
            own.texts(),
            ["/USB_DP and /USB_DM have 160.0 Ω over 30 mm, wanted 90 Ω ± 10 %; mostly 0.20 mm wide and 0.20 mm apart on F.Cu, over B.Cu"]
        );
        let found = &own.details[0];
        assert_eq!((found.value, found.limit), (Some(160.0), Some(99.0)));
        assert_eq!(found.layer.as_deref(), Some("F.Cu"));

        let own = ask(&usb(30.0), Ok(&Pairs::of(90.0)), named(120.0));
        assert_eq!(own.status, TestStatus::Failed, "{own:?}");
        assert_eq!(own.details[0].limit, Some(108.0));
    }

    #[test]
    fn a_pair_that_is_right_says_its_number() {
        let own = ask(&usb(30.0), Ok(&Pairs::of(95.0)), json!({}));
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
        assert!(own.notes[0].contains("95.0 Ω over 30 mm"), "{own:?}");
        let strict = json!({ "tolerancePercent": 5 });
        let own = ask(&usb(30.0), Ok(&Pairs::of(95.0)), strict);
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
    }

    /// Pieces of a pair one behind the other, as wide as `wide` says and each this
    /// long. The narrow ones have 130 Ω, and the wide ones 60 Ω.
    fn in_pieces(wide: &[bool], length: f64, settings: Value) -> Line {
        struct ByWidth;
        impl FieldSolver for ByWidth {
            fn solve(&self, question: &Diffusion, limit: Duration) -> Result<Vec<f64>> {
                let on_track = question.faces.iter().filter(|face| face.edge == 0);
                let left = on_track.map(|face| question.bricks.middle(face.brick)[0]);
                let is_wide = left.fold(0.0, f64::min) < -0.15;
                Pairs::of(if is_wide { 60.0 } else { 130.0 }).solve(question, limit)
            }
        }
        let mut board = bare();
        for (index, is_wide) in wide.iter().enumerate() {
            let (width, apart) = if *is_wide { (0.4, 0.6) } else { (0.2, 0.4) };
            for (net, y) in [("/USB_DP", 22.0), ("/USB_DM", 22.0 + apart)] {
                let from = 20.3 + index as f64 * length;
                let [from, to] = [from, from + length].map(|x| Point::new(x, y));
                board
                    .shapes
                    .push(segment_track(net, "F.Cu", from, to, width));
            }
        }
        ask(&board, Ok(&ByWidth), settings)
    }

    #[test]
    fn a_mean_that_is_right_does_not_hide_a_long_stretch_that_is_not() {
        let own = in_pieces(&[false, true], 17.0, json!({}));
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        let text = own.texts()[0];
        assert!(
            text.contains(" Ω over 34 mm in the mean, wanted 90 Ω ± 10 %, but 1"),
            "{text}"
        );
        assert!(text.contains(" mm of it in a row have "), "{text}");
        let found = &own.details[0];
        let limits = [(Some(130.0), Some(99.0)), (Some(60.0), Some(81.0))];
        let rounded = (found.value.map(f64::round), found.limit);
        assert!(limits.contains(&rounded), "{found:?}");
        // Also one that the test names does not fail for a stretch.
        let own = in_pieces(&[false, true], 17.0, named(95.0));
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
    }

    #[test]
    fn stretches_that_are_shorter_than_a_line_that_matters_even_out() {
        let wide = [false, true, false, true];
        let own = in_pieces(&wide, 10.0, json!({}));
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
        assert!(own.notes[0].contains("from 60 to 130 Ω"), "{own:?}");
    }

    #[test]
    fn a_pair_that_runs_apart_for_most_of_its_way_does_not_pass() {
        let mut board = usb(10.0);
        for (net, y) in [("/USB_DP", 12.0), ("/USB_DM", 32.0)] {
            let [from, to] = [30.3, 70.3].map(|x| Point::new(x, y));
            let own = segment_track(net, "F.Cu", from, to, 0.2);
            board.shapes.push(own);
        }
        let own = ask(&board, Ok(&Pairs::of(90.0)), json!({}));
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        let text = &own.texts()[0];
        assert!(text.contains("90.0 Ω over 10 of 50 mm"), "{text}");
        assert!(text.contains("nothing is known about the rest"), "{text}");
    }

    #[test]
    fn without_a_solver_nothing_passes_in_silence_and_nothing_fails() {
        for settings in [json!({}), named(120.0)] {
            let own = ask(&usb(30.0), no_solver(), settings);
            assert_eq!(own.status, TestStatus::Warning, "{own:?}");
            assert_eq!(
                own.texts(),
                ["the impedance of /USB_DP and /USB_DM was not calculated: there is no program ElmerSolver; install Elmer"]
            );
            assert!(own.details[0].no_result.is_some());
        }
        let own = ask(&bare(), no_solver(), json!({}));
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
    }

    #[test]
    fn a_solver_that_gives_up_is_a_warning() {
        struct Broken;
        impl FieldSolver for Broken {
            fn solve(&self, _: &Diffusion, _: Duration) -> Result<Vec<f64>> {
                anyhow::bail!("Elmer crashed")
            }
        }
        let own = ask(&usb(30.0), Ok(&Broken), named(90.0));
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        assert!(own.texts()[0].ends_with("not calculated: Elmer crashed"));
    }

    #[test]
    fn a_board_without_a_stackup_is_told_so_when_it_has_a_fast_pair() {
        let without = |board: &BoardGeometry, solver: &Pairs| {
            let facts = BoardFacts::default();
            let lines = run_with(board, &facts, &Design::default(), &spec_only(), Ok(solver));
            line(&lines, NAME).clone()
        };
        // Two layers have one height, so there is a number as well.
        let solver = Pairs::of(90.0);
        let own = without(&usb(30.0), &solver);
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        assert!(own.texts()[0].contains("no stackup"), "{own:?}");
        assert_eq!((own.details.len(), solver.cuts()), (1, 1));

        let mut four = usb(30.0);
        four.copper_layers = four_layers();
        let solver = Pairs::of(90.0);
        let own = without(&four, &solver);
        assert_eq!(own.status, TestStatus::Warning, "{own:?}");
        assert_eq!((own.details.len(), solver.cuts()), (1, 0));

        let own = without(&bare(), &Pairs::of(90.0));
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
    }

    #[test]
    fn a_short_pair_matters_only_to_a_test_that_names_it() {
        let solver = Pairs::of(160.0);
        let own = ask(&usb(6.0), Ok(&solver), json!({}));
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
        assert_eq!(
            own.notes,
            ["too short for the impedance to matter: /USB_DP and /USB_DM (6.0 mm)"]
        );
        assert_eq!(solver.cuts(), 0);
        let own = ask(&usb(6.0), Ok(&solver), named(90.0));
        assert_eq!(own.status, TestStatus::Failed, "{own:?}");
    }

    #[test]
    fn a_pair_can_be_left_out() {
        let ignore = json!({ "ignore": ["/USB_DM"] });
        let own = ask(&usb(30.0), Ok(&Pairs::of(160.0)), ignore);
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
    }

    #[test]
    fn a_connector_says_what_its_pairs_are() {
        let on = |footprint: &str, nets: [&str; 2], pins: [&str; 2]| {
            let mut board = with_pair(bare(), nets, 22.0, 30.0);
            board.footprints.push(FootprintName::named("J1", footprint));
            let mut design = Design::default();
            for ((net, pin), (number, y)) in nets.iter().zip(pins).zip([("2", 22.0), ("3", 22.4)]) {
                let at = Point::new(20.0, y);
                let pads = numbered_pad("J1", number, net, at, &["F.Cu"]);
                board.shapes.extend(pads);
                design
                    .pin_names
                    .insert(format!("J1.{number}"), pin.to_string());
            }
            let solver = Pairs::of(160.0);
            let facts = stackup(&[1.5]);
            let lines = run_with(&board, &facts, &design, &spec_only(), Ok(&solver));
            line(&lines, NAME).texts().join(" ")
        };
        let pins = ["D+", "D-"];
        let by_pin = on("Connector_USB:USB_A", ["DATA_A", "DATA_B"], pins);
        assert!(by_pin.contains("wanted 90 Ω"), "{by_pin}");
        let by_net = on("Connector_USB:USB_A", ["/D+", "/D-"], ["Pin_2", "Pin_3"]);
        assert!(by_net.contains("wanted 90 Ω"), "{by_net}");
        let jack = on("Connector_RJ:RJ45", ["/D+", "/D-"], pins);
        assert!(jack.contains("wanted 100 Ω"), "{jack}");
        // The pair is known by its name, and the connector has it turned over.
        let turned = on("Connector_USB:USB_A", ["/USB_D-", "/USB_D+"], pins);
        assert_eq!(turned.matches("wanted").count(), 1, "{turned}");
        // A bus over the sockets of Ethernet, and a connector of any kind.
        let bus = on("Connector_RJ:RJ45", ["/CAN_P", "/CAN_N"], pins);
        let header = on("Connector:PinHeader_1x04", ["/D+", "/D-"], pins);
        for other in [bus, header] {
            assert!(!other.contains("wanted"), "{other}");
        }
    }

    #[test]
    fn a_cut_that_two_pairs_have_is_calculated_once() {
        let board = with_pair(usb(30.0), ["/USB2_D+", "/USB2_D-"], 42.0, 30.0);
        let solver = Pairs::of(90.0);
        let own = ask(&board, Ok(&solver), json!({}));
        assert_eq!(own.notes.len(), 2, "{own:?}");
        assert_eq!(solver.cuts(), 1);
    }

    #[test]
    fn without_time_no_line_is_looked_for() {
        let (board, facts) = (usb(30.0), stackup(&[1.5]));
        let plate = Plate {
            board: &board,
            facts: &facts,
            refilled: &[],
        };
        let solver = Pairs::of(90.0);
        let ask = |left: Duration| {
            let left = || left;
            let mut fields = PairFields::new(&solver, plate, &left).unwrap();
            fields.of(&[["/USB_DP", "/USB_DM"]], Depth::FEW).remove(0)
        };
        let late = ask(Duration::ZERO).unwrap_err();
        assert!(
            matches!(&late, NoAnswer::NotSolved(why) if why.contains("no time")),
            "{late:?}"
        );
        assert_eq!(solver.cuts(), 0);
        assert!(ask(Duration::from_secs(9)).is_ok());
    }

    #[test]
    fn a_net_that_is_not_there_is_a_mistake_of_the_test() {
        let settings = json!({
            "pairs": [{ "nets": ["/USB_DP", "/USB_DN"], "ohms": 90 }],
            "ignore": ["/USB_DM"]
        });
        let settings: Settings = serde_json::from_value(settings).unwrap();
        let wrong = unknown_nets(&settings, &usb(30.0));
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert!(wrong[0].contains("/USB_DN"), "{wrong:?}");
    }
}
