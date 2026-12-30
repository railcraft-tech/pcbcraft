use std::collections::BTreeMap;

use super::*;
use crate::footprint::Placed;

/// A header with two rows, numbered from side to side as KiCad does it, or with
/// one. `at` is its first pin, and one on the back is drawn as seen from the front.
fn header(at: (f64, f64), turn: f64, on_back: bool, rows: usize, nets: &[&str]) -> Connector {
    let place = Placed {
        at: Point::new(at.0, at.1),
        turn,
        on_back,
    };
    let contacts = nets.iter().enumerate().map(|(index, net)| {
        let own = Point::new((index % rows) as f64 * 2.54, (index / rows) as f64 * 2.54);
        Contact {
            number: (index + 1).to_string(),
            net: net.to_string(),
            at: place.on_board(own),
        }
    });
    Connector {
        reference: "J1".into(),
        turn,
        on_back,
        is_smd: false,
        contacts: contacts.collect(),
    }
}

fn fit(mates: &[Mate], turned_over: Option<bool>) -> Result<Fit, Doubt> {
    with_holes(mates, turned_over, &[], &[])
}

fn with_holes(
    mates: &[Mate],
    turned_over: Option<bool>,
    own: &[Point],
    other: &[Point],
) -> Result<Fit, Doubt> {
    let boards = Boards {
        mates,
        own_holes: own,
        other_holes: other,
        agree: &|own, other| own == other,
    };
    boards.fit(turned_over)
}

/// The numbers of the pins that meet, of the first mate.
fn numbers(fit: &Fit, mates: &[Mate]) -> Vec<String> {
    let pairs = fit.mates[0].pairs.iter();
    let pairs = pairs.map(|(own, other)| {
        let number = |of: &Connector, contact: usize| of.contacts[contact].number.clone();
        format!(
            "{}-{}",
            number(&mates[0].own, *own),
            number(&mates[0].other, *other)
        )
    });
    pairs.collect()
}

const SIX: [&str; 6] = ["GND", "5V", "SDA", "SCL", "INT", "RST"];

#[test]
fn a_board_on_another_one_lies_where_their_connectors_do() {
    let mates = [Mate {
        own: header((10.0, 10.0), 0.0, false, 2, &SIX),
        other: header((50.0, 80.0), 90.0, true, 2, &SIX),
    }];
    let found = fit(&mates, Some(false)).unwrap();
    // A header on the back is drawn with its rows the other way round.
    assert_eq!(
        numbers(&found, &mates),
        ["1-2", "2-1", "3-4", "4-3", "5-6", "6-5"]
    );
    let way = found.mates[0].numbering(&mates[0], &found.place);
    assert_eq!(way, Numbering::Mirrored);

    let mates = [Mate {
        own: header((10.0, 10.0), 0.0, false, 2, &SIX),
        other: header((50.0, 80.0), 90.0, false, 2, &SIX),
    }];
    let found = fit(&mates, Some(false)).unwrap();
    assert_eq!(
        numbers(&found, &mates),
        ["1-1", "2-2", "3-3", "4-4", "5-5", "6-6"]
    );
    assert_eq!(found.place.turn, 270.0);
    assert!(found.mates[0].beside_mm() < 1e-9);
    assert!(!found.is_backed());
}

#[test]
fn the_side_that_nobody_says_comes_from_the_connectors() {
    let mate = |own_back, other_back, is_smd| {
        let mut mate = Mate {
            own: header((10.0, 10.0), 0.0, own_back, 2, &SIX),
            other: header((10.0, 10.0), 0.0, other_back, 2, &SIX),
        };
        mate.own.is_smd = is_smd;
        mate.other.is_smd = is_smd;
        [mate]
    };
    // An SMD connector is on one side. Two on the front face each other, and then
    // the numbers of these two are mirrored.
    let mates = mate(false, false, true);
    let found = fit(&mates, None).unwrap();
    assert!(found.place.on_back);
    assert_eq!(numbers(&found, &mates)[0], "1-2");
    // Pins through the board can be soldered from both sides, so a person decides.
    assert_eq!(fit(&mate(false, false, false), None), Err(Doubt::Sides));
    // One row fits both ways, and nothing speaks against the sides.
    let row = [Mate {
        own: header((10.0, 10.0), 0.0, false, 1, &SIX),
        other: header((10.0, 10.0), 180.0, true, 1, &SIX),
    }];
    let found = fit(&row, None).unwrap();
    assert!(!found.place.on_back);
    assert_eq!(numbers(&found, &row)[5], "6-6");
}

#[test]
fn several_connectors_say_how_the_boards_lie_whatever_their_sides_say() {
    // A row on the back that is turned by half goes down like one on the front.
    let turn = |on_back| if on_back { 180.0 } else { 0.0 };
    let mate = |x: f64, y: f64, own_back, by: f64| Mate {
        own: header((x, y), turn(own_back), own_back, 1, &SIX),
        other: header((x + 30.0 + by, y - 5.0), turn(true), true, 1, &SIX),
    };
    let mates = [
        mate(0.0, 0.0, false, 0.0),
        mate(20.0, 3.0, true, 0.0),
        mate(31.0, 9.0, true, 1.0),
    ];
    let found = fit(&mates, None).unwrap();
    assert!(!found.place.on_back && found.is_backed());
    let beside: Vec<f64> = found.mates.iter().map(|met| met.beside.x).collect();
    assert_eq!(
        beside
            .iter()
            .map(|own| (own * 100.0).round() / 100.0)
            .collect::<Vec<f64>>(),
        [0.0, 0.0, 1.0]
    );
}

#[test]
fn the_nets_decide_between_the_two_ends_of_a_row() {
    let turned: Vec<&str> = SIX.iter().rev().copied().collect();
    let mates = [Mate {
        own: header((0.0, 0.0), 0.0, false, 1, &SIX),
        other: header((0.0, 0.0), 180.0, true, 1, &turned),
    }];
    let found = fit(&mates, None).unwrap();
    assert_eq!(numbers(&found, &mates)[0], "1-6");
    let way = found.mates[0].numbering(&mates[0], &found.place);
    assert_eq!(way, Numbering::Turned(180.0));
    // Holes that lie on each other say that it is meant.
    let own = [Point::new(20.0, 0.0)];
    let other = [Point::new(-20.0, 5.0 * 2.54)];
    let found = with_holes(&mates, None, &own, &other).unwrap();
    assert!(found.is_backed());
}

#[test]
fn an_smd_header_stands_beside_the_pins_that_it_takes() {
    let mut other = header((0.0, 0.0), 180.0, true, 1, &SIX[..5]);
    for (index, pad) in other.contacts.iter_mut().enumerate() {
        pad.at.x += if index % 2 == 0 { -1.65 } else { 1.65 };
    }
    let mates = [Mate {
        own: header((7.0, 7.0), 0.0, false, 1, &SIX),
        other,
    }];
    let found = fit(&mates, None).unwrap();
    assert_eq!(numbers(&found, &mates), ["1-1", "2-2", "3-3", "4-4", "5-5"]);
    assert!(found.mates[0].is_in_place());
}

fn judged(known: &[(&str, &str)], are_functions: bool, pairs: &[(&str, &str)]) -> Vec<Verdict> {
    let known = known.iter();
    let known = known.map(|(own, other)| (own.to_string(), vec![other.to_string()]));
    let nets = Nets {
        pairs: pairs.to_vec(),
        known: &known.collect::<BTreeMap<_, _>>(),
        are_functions,
    };
    nets.judged()
}

fn one(own: &str, other: &str) -> Verdict {
    judged(&[], false, &[(own, other)]).remove(0)
}

#[test]
fn names_that_mean_the_same_belong_together() {
    for (own, other) in [
        ("GND", "/GND"),
        ("GND", "AGND"),
        ("/bus/SDA", "I2C_SDA"),
        ("/ENC_A", "ENCA"),
        ("USB_D+", "/USB_DP"),
        ("USB_D-", "/usb/D_M"),
        ("nRESET", "~{RESET}"),
        ("UART_TX", "RX"),
        ("UART1_TXD", "UART1_RXD"),
        ("UART_TX", "UART_TX"),
        ("+3V3", "3.3V"),
        ("+3V3", "3V3_SYS"),
        ("-12V", "/-12V"),
    ] {
        assert_eq!(one(own, other), Verdict::Right, "{own} {other}");
    }
    assert_eq!(one("GND", ""), Verdict::Open);
    assert_eq!(one("unconnected-(J1-Pin_3)", "SDA"), Verdict::Open);
}

#[test]
fn a_supply_never_meets_a_ground_or_another_voltage() {
    assert_eq!(one("+5V", "GND"), Verdict::Wrong(Reason::Short));
    let known = judged(&[("+5V", "GND")], false, &[("+5V", "GND")]);
    assert_eq!(known, [Verdict::Wrong(Reason::Short)]);
    assert_eq!(one("+5V", "3V3"), Verdict::Wrong(Reason::Volts(5.0, 3.3)));
    assert_eq!(
        one("-12V", "+12V"),
        Verdict::Wrong(Reason::Volts(-12.0, 12.0))
    );
    // Nobody knows how high VCC is, and the minus of a battery is a ground here.
    assert_eq!(one("+5V", "VCC"), Verdict::Doubtful(Reason::Names));
    assert_eq!(one("VBAT-", "GND"), Verdict::Doubtful(Reason::Rail));
    let known = judged(&[("VBAT-", "GND")], false, &[("VBAT-", "GND")]);
    assert_eq!(known, [Verdict::Right]);
}

#[test]
fn a_net_that_is_at_another_pin_is_swapped() {
    let pairs = [("SDA", "SCL"), ("SCL", "SDA"), ("INT", "INT")];
    assert_eq!(
        judged(&[], false, &pairs),
        [
            Verdict::Wrong(Reason::OtherHasIt(1)),
            Verdict::Wrong(Reason::OtherHasIt(0)),
            Verdict::Right
        ]
    );
    let pairs = [("UART_TX", "UART_RX"), ("UART_RX", "UART_TX")];
    assert_eq!(judged(&[], false, &pairs), [Verdict::Right, Verdict::Right]);
    // Nothing but the names says that two signals are not one.
    assert_eq!(one("LED1", "GPIO4"), Verdict::Doubtful(Reason::Names));
    let known = [("LED1", "GPIO4")];
    assert_eq!(
        judged(&known, false, &[("/LED1", "/io/GPIO4")]),
        [Verdict::Right]
    );
    assert_eq!(
        judged(&known, false, &[("LED1", "GPIO5")]),
        [Verdict::Wrong(Reason::Known)]
    );
}

#[test]
fn one_ground_on_a_signal_can_be_a_strap_but_not_in_both_directions() {
    assert_eq!(one("GND", "BOARD_ID"), Verdict::Doubtful(Reason::Rail));
    assert_eq!(one("GND", "Net-(J1-Pin_3)"), Verdict::Strap);
    let pairs = [("GND", "LED1"), ("KEY", "GND")];
    assert_eq!(
        judged(&[], false, &pairs),
        [
            Verdict::Wrong(Reason::Grounds),
            Verdict::Wrong(Reason::Grounds)
        ]
    );
}

#[test]
fn the_pins_of_a_module_say_what_they_can_do_and_not_what_is_on_them() {
    let on = |own, pin| judged(&[], true, &[(own, pin)]).remove(0);
    assert_eq!(on("LED1", "GP4"), Verdict::Unknown);
    assert_eq!(on("+5V", "VSYS"), Verdict::Right);
    assert_eq!(on("+3V3", "3V3_EN"), Verdict::Strap);
    assert_eq!(on("GND", "GP22"), Verdict::Strap);
    assert_eq!(on("+5V", "GND"), Verdict::Wrong(Reason::Short));
    assert_eq!(
        on("+5V", "3V3(OUT)"),
        Verdict::Wrong(Reason::Volts(5.0, 3.3))
    );
    assert_eq!(on("LED1", "GND"), Verdict::Doubtful(Reason::Rail));
    // What is behind the name says something else about the pin, and VEE is the
    // ground of a display.
    assert_eq!(on("LINK", "nLED2(3.3v)"), Verdict::Unknown);
    assert_eq!(on("GND", "VEE"), Verdict::Strap);
    // Two nets that would be right the other way round are likely swapped, but a
    // signal that is on another pin than the usual one is not.
    let swapped = [("I2C.SDA", "SCL"), ("I2C.SCL", "SDA")];
    assert_eq!(
        judged(&[], true, &swapped),
        [
            Verdict::Doubtful(Reason::OtherHasIt(1)),
            Verdict::Doubtful(Reason::OtherHasIt(0))
        ]
    );
    let moved = [("I2C.SDA", "GPIO2"), ("LED", "SDA"), ("GPIO_VREF", "VREF")];
    assert_eq!(
        judged(&[], true, &moved),
        [Verdict::Unknown, Verdict::Unknown, Verdict::Right]
    );
    let on_supply = [("+5V", "D5"), ("DIG.D5", "VBUS")];
    assert_eq!(
        judged(&[], true, &on_supply),
        [
            Verdict::Wrong(Reason::OwnHasIt(1)),
            Verdict::Wrong(Reason::OtherHasIt(0))
        ]
    );
    // Seen from the wrong side, grounds and signals change places.
    let mirrored = [("GND", "GP4"), ("LED1", "GND")];
    assert_eq!(
        judged(&[], true, &mirrored),
        [
            Verdict::Wrong(Reason::Grounds),
            Verdict::Wrong(Reason::Grounds)
        ]
    );
}
