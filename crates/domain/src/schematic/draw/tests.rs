use std::collections::BTreeSet;
use std::sync::Arc;

use super::super::test_sheet::*;
use super::super::*;
use super::*;

/// Numbers that look random and are the same in every run.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, limit: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as i64
    }
}

fn wish(name: &str, sign: Sign, ends: &[(usize, usize)]) -> Wish {
    Wish {
        name: name.to_string(),
        is_shown: !matches!(sign, Sign::Local),
        sign,
        parts: ends
            .iter()
            .map(|(symbol, pin)| linked(&[(*symbol, *pin)]))
            .collect(),
        sources: Vec::new(),
        loose: Vec::new(),
        apart: Vec::new(),
        lined: Vec::new(),
    }
}

fn linked(ends: &[(usize, usize)]) -> Linked {
    let ends = ends.iter().map(|(symbol, pin)| Item::Pin(*symbol, *pin));
    Linked {
        ends: ends.collect(),
        is_named: false,
    }
}

/// A ground symbol: a line down from its pin, a triangle, and its name below.
pub fn ground_symbol(name: &str) -> Sign {
    let mut lib = supply(Power::Global);
    lib.shows_names = false;
    lib.shows_numbers = false;
    lib.pins[0].out = Way::Up;
    lib.pins[0].length = 0;
    lib.strokes[0].area = Area::between(at(0, 0), at(0, 1)).with(Area::between(
        Spot::new(-GRID, GRID),
        Spot::new(GRID, 2 * GRID),
    ));
    lib.fields = vec![field("Reference", "#PWR")];
    let mut symbol = symbol("#PWR", name, &lib, Spot::default());
    symbol.fields[0].hidden = true;
    symbol.fields[1].at = Spot::new(0, 3 * GRID);
    Sign::Supply(Box::new(symbol))
}

/// Draws, and looks at the result: everything that belongs together is joined
/// or reported, nothing else is joined, and what was drawn breaks no rule.
fn checked(sheet: Sheet, wishes: &[Wish]) -> (Sheet, Vec<Outcome>) {
    let fresh: Vec<usize> = (0..sheet.symbols.len()).collect();
    let symbols = sheet.symbols.len();
    let old_wires = sheet.wires.len();
    let canvas = Canvas {
        sheet,
        path: "/main".to_string(),
        fresh,
        prefix: "new-".to_string(),
        ..Canvas::default()
    };
    let (drawn, outcomes) = draw(canvas, wishes);
    let nets = Nets::of(&project(drawn.clone(), Vec::new()));
    let mut owner: HashMap<usize, usize> = HashMap::new();
    for (index, (wish, outcome)) in wishes.iter().zip(&outcomes).enumerate() {
        let ends = wish.parts.iter().flat_map(|part| &part.ends);
        let ends = ends.filter(|end| !outcome.missed.contains(end));
        let found: BTreeSet<usize> = ends.filter_map(|end| nets.net_of(0, *end)).collect();
        assert!(found.len() < 2, "{} is in pieces: {outcome:?}", wish.name);
        for net in found {
            assert_eq!(
                owner.insert(net, index),
                None,
                "{} is joined to another",
                wish.name
            );
        }
    }
    let is_drawn = |owner: Owner| match owner {
        Owner::Symbol(index) | Owner::Field(index, _) => index >= symbols,
        Owner::Wire(index) => index >= old_wires,
        _ => true,
    };
    let flaws = flaws(&drawn, "/main").into_iter().filter(|flaw| {
        flaw.kind != FlawKind::Outside && (is_drawn(flaw.owner) || flaw.other.is_some_and(is_drawn))
    });
    assert_eq!(flaws.collect::<Vec<_>>(), []);
    (drawn, outcomes)
}

fn sheet(symbols: Vec<Symbol>) -> Sheet {
    Sheet {
        symbols,
        ..Sheet::default()
    }
}

fn resistor(reference: &str, spot: Spot) -> Symbol {
    symbol(reference, "10k", &part("Device:R", &["1"], &["2"]), spot)
}

#[test]
fn whatever_is_asked_for_is_drawn_by_the_rules() {
    let mut lines = 0;
    let mut missed = 0;
    for seed in 1..=16 {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ (seed << 20));
        let mut symbols = vec![symbol(
            "U1",
            "CHIP",
            &part(
                "Lib:CHIP",
                &["1:A", "2:B", "3:C", "4:D"],
                &["5:E", "6:F", "7:G", "8:H"],
            ),
            at(20, 20),
        )];
        while symbols.len() < 7 {
            let spot = Spot::new(dice.below(70), dice.below(60)).times(GRID);
            let mut own = resistor(&format!("R{}", symbols.len()), spot);
            own.turn = Turn::new(dice.below(4) as f64 * 90.0, None);
            // Pins that touch are connected already.
            let is_taken = |spot: Spot| {
                symbols
                    .iter()
                    .any(|other| other.pins().any(|pin| pin.at == spot))
            };
            if !own.pins().any(|pin| is_taken(pin.at)) {
                symbols.push(own);
            }
        }
        let mut pins: Vec<(usize, usize)> = (0..8).map(|pin| (0, pin)).collect();
        pins.extend((1..7).flat_map(|part| [(part, 0), (part, 1)]));
        let mut wishes = Vec::new();
        while pins.len() > 4 {
            let count = 1 + dice.below(4) as usize;
            let own: Vec<(usize, usize)> = (0..count.min(pins.len()))
                .map(|_| pins.remove(dice.below(pins.len() as i64) as usize))
                .collect();
            let name = format!("NET_{}", wishes.len());
            let sign = match dice.below(5) {
                0 => ground_symbol(&name),
                1 => Sign::Sheet(LabelShape::Input),
                2 => Sign::Global(LabelShape::Output),
                _ => Sign::Local,
            };
            let mut wish = wish(&name, sign, &own);
            if let (0, Sign::Supply(mut flag)) = (dice.below(2), ground_symbol("PWR_FLAG")) {
                // It gives power and no name.
                Arc::make_mut(&mut flag.lib).pins[0].kind = PinKind::PowerOut;
                wish.sources.push((Item::Pin(own[0].0, own[0].1), flag));
            }
            wishes.push(wish);
        }
        let (_, outcomes) = checked(sheet(symbols), &wishes);
        lines += outcomes.iter().map(|outcome| outcome.lines).sum::<usize>();
        missed += outcomes
            .iter()
            .map(|outcome| outcome.missed.len())
            .sum::<usize>();
    }
    assert!(lines > 60 && missed < 20, "{lines} lines, {missed} missed");
}

#[test]
fn pins_that_face_each_other_get_a_straight_line() {
    let symbols = vec![resistor("R1", at(10, 10)), resistor("R2", at(20, 10))];
    let (drawn, outcomes) = checked(
        sheet(symbols),
        &[wish("MID", Sign::Local, &[(0, 1), (1, 0)])],
    );
    assert_eq!((outcomes[0].lines, outcomes[0].signs), (1, 0));
    let ends: Vec<[Spot; 2]> = drawn.wires.iter().map(|wire| wire.ends).collect();
    assert_eq!(ends, [[at(12, 10), at(18, 10)]]);
}

#[test]
fn a_third_pin_joins_the_line_with_a_junction() {
    let mut down = resistor("R3", at(15, 14));
    down.turn = Turn::new(90.0, None);
    let symbols = vec![resistor("R1", at(10, 10)), resistor("R2", at(20, 10)), down];
    let ends = [(0, 1), (1, 0), (2, 1)];
    let (drawn, outcomes) = checked(sheet(symbols), &[wish("MID", Sign::Local, &ends)]);
    assert_eq!((outcomes[0].lines, outcomes[0].signs), (2, 0));
    assert_eq!(drawn.junctions.len(), 1);
    assert_eq!(drawn.junctions[0].at, at(15, 10));
}

#[test]
fn a_line_that_would_cross_another_becomes_two_labels() {
    // R1–R2 go across, R3–R4 up and down between them.
    let upright = |reference: &str, spot: Spot| Symbol {
        turn: Turn::new(90.0, None),
        ..resistor(reference, spot)
    };
    let symbols = vec![
        resistor("R1", at(0, 10)),
        resistor("R2", at(40, 10)),
        upright("R3", at(20, 2)),
        upright("R4", at(20, 18)),
    ];
    let wishes = [
        wish("ACROSS", Sign::Local, &[(0, 1), (1, 0)]),
        wish("DOWN", Sign::Local, &[(2, 0), (3, 1)]),
    ];
    let (drawn, outcomes) = checked(sheet(symbols), &wishes);
    let lines: Vec<usize> = outcomes.iter().map(|outcome| outcome.lines).collect();
    assert_eq!(lines, [0, 1], "the shorter one is drawn");
    assert_eq!(
        outcomes[0].reason,
        Some(Reason::Far),
        "it would be 48 steps with bends"
    );
    assert_eq!(drawn.labels.len(), 2);
}

#[test]
fn a_supply_symbol_stands_right_at_a_pin_that_faces_it() {
    let mut down = resistor("R1", at(10, 10));
    down.turn = Turn::new(90.0, None);
    let (drawn, outcomes) = checked(
        sheet(vec![down]),
        &[wish("GND", ground_symbol("GND"), &[(0, 0)])],
    );
    assert_eq!((outcomes[0].signs, drawn.wires.len()), (1, 0));
    assert_eq!(drawn.symbols[1].at, at(10, 12));
    // A pin to the side gets a short line first.
    let ends = [(0, 0)];
    let (drawn, _) = checked(
        sheet(vec![resistor("R1", at(10, 10))]),
        &[wish("GND", ground_symbol("GND"), &ends)],
    );
    assert_eq!(drawn.wires.len(), 1);
}

#[test]
fn the_text_of_a_sign_keeps_away_from_the_junction_of_its_line() {
    // The names have different lengths, so that some end beside the junction.
    for length in 1..=14 {
        let ldo = part("Lib:LDO", &["1:VI", "2:EN"], &["3:VO", "4:GND"]);
        let symbols = vec![
            symbol("U1", "LDO", &ldo, at(20, 20)),
            resistor("R1", at(13, 21)),
        ];
        let Sign::Supply(mut flag) = ground_symbol(&"N".repeat(length)) else {
            unreachable!()
        };
        Arc::make_mut(&mut flag.lib).pins[0].kind = PinKind::PowerOut;
        let mut supply = wish("+5V", ground_symbol("+5V"), &[(0, 0), (1, 0)]);
        supply.sources = vec![(Item::Pin(0, 0), flag)];
        let enable = wish("EN", Sign::Local, &[(1, 1), (0, 1)]);
        let (_, outcomes) = checked(sheet(symbols), &[enable, supply]);
        assert!(outcomes[1].without_flag.is_empty(), "{length}");
    }
}

#[test]
fn what_is_connected_already_is_left_alone() {
    // R1 and R2 have the same label. R3 joins their net.
    let symbols = vec![
        resistor("R1", at(0, 10)),
        resistor("R2", at(0, 40)),
        resistor("R3", at(12, 10)),
    ];
    let name = |spot: Spot| label(LabelKind::Local, "BUS", spot);
    let mut old = sheet(symbols);
    old.labels = vec![name(at(2, 10)), name(at(2, 40))];
    let mut wish = wish("BUS", Sign::Local, &[(2, 0)]);
    wish.parts.push(linked(&[(0, 1), (1, 1)]));
    wish.is_shown = true;
    let canvas = Canvas {
        sheet: old.clone(),
        path: "/main".to_string(),
        ..Canvas::default()
    };
    let (drawn, outcomes) = draw(canvas, &[wish]);
    // To the nearer of the two, and none of them gets another label.
    assert_eq!((outcomes[0].lines, outcomes[0].signs), (1, 0));
    assert_eq!((drawn.wires.len(), drawn.labels), (1, old.labels));
}
