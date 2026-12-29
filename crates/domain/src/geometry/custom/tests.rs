//! What KiCad 10.0.9 answered for boards with one rule each.

use super::*;
use crate::geometry::{NetClass, NetPattern};

fn limit(what: Quantity, least: f64) -> Limit {
    let least = Some(least);
    Limit::Length(
        what,
        Lengths {
            least,
            ..Lengths::default()
        },
    )
}

fn rule(name: &str, limit: Limit, condition: &str) -> CustomRule {
    CustomRule {
        name: name.into(),
        limit,
        layers: Layers::All,
        is_ignored: false,
        condition: parse_condition(condition).unwrap(),
        problem: None,
    }
}

fn no_tracks(condition: &str) -> CustomRule {
    let bans = Bans {
        tracks: true,
        ..Bans::default()
    };
    rule("no tracks", Limit::Disallow(bans), condition)
}

fn clearance(least: f64, condition: &str) -> CustomRule {
    rule(
        &format!("gap {least}"),
        limit(Quantity::Clearance, least),
        condition,
    )
}

/// SIG is in the classes X and Y, all other nets only in `Default`.
fn rules(custom: Vec<CustomRule>) -> ClearanceRules {
    let class = |name: &str, priority| NetClass {
        name: name.into(),
        priority,
        clearance: Some(0.2),
        ..NetClass::default()
    };
    ClearanceRules {
        min_clearance: 0.1,
        classes: vec![class("Default", 99), class("X", 0), class("Y", 1)],
        patterns: vec![NetPattern::new("X", "SI*")],
        assignments: vec![("SIG".into(), "Y".into())],
        custom: CustomRules {
            rules: custom,
            ..CustomRules::default()
        },
        ..ClearanceRules::default()
    }
}

/// Whether a condition holds for a track of SIG, 0.2 wide, on F.Cu.
fn holds(condition: &str) -> bool {
    let rules = rules(vec![no_tracks(condition)]);
    let track = Item::track("SIG", "F.Cu", Some(0.2));
    rules.demands(&track).ban(&Nowhere).is_some()
}

fn gap(rules: &ClearanceRules, own: Item, other: &Item, here: &str) -> Option<f64> {
    let demands = rules.demands(&own);
    let asked = demands.gap(Quantity::Clearance, rules, (other, Some(here)), &Nowhere);
    asked.map(|asked| asked.mm)
}

#[test]
fn or_binds_tighter_than_and() {
    let (yes, no) = ("A.NetName == 'SIG'", "A.NetName == 'GND'");
    for (condition, expected) in [
        (format!("{yes} || {no} && {no}"), false),
        (format!("{no} && {no} || {yes}"), false),
        (format!("{yes} || ({no} && {no})"), true),
        (format!("{yes} && {yes} || {no} && {no}"), false),
        (format!("{no} || {yes} && {yes}"), true),
        (format!("!({no}) && {yes}"), true),
        (format!(" ( {yes} )&&!!({yes}) "), true),
        (String::new(), true),
    ] {
        assert_eq!(holds(&condition), expected, "{condition}");
    }
}

#[test]
fn properties_are_compared_as_kicad_does() {
    for (condition, expected) in [
        ("A.NetName == 'sig'", true),
        ("A.NetName == 'S?G'", true),
        ("A.NetName != 'S*'", false),
        ("A.netname == 'SIG' && A.Net_Class == 'x'", true),
        ("A.NetClass != 'x'", false),
        ("A.NetClass == 'x,y'", false),
        ("A.NetClass == 'X' && A.NetClass == 'Y'", true),
        ("A.NetClass == 'Default'", true),
        ("A.NetClass != 'Y'", false),
        ("A.NetClass != 'Z'", true),
        ("A.NetClass == 'x,y,default'", true),
        ("A.hasNetclass('Y')", true),
        ("A.hasNetclass('?')", true),
        ("A.hasNetclass('y')", false),
        ("A.hasExactNetclass('X')", false),
        ("A.hasExactNetclass('X,Y,Default')", true),
        ("A.Type == 'track'", true),
        ("A.Layer == 'F.*'", true),
        ("A.Layer == 'f.cu'", false),
        ("A.Layer != 'B.Cu'", true),
        ("A.Width < 0.3mm && A.Width == 0.2mm", true),
        ("A.Width > 10mil", false),
        ("A.existsOnLayer('F.Cu')", true),
        ("A.memberOfFootprint('R1')", false),
        // A track has no type of a pad, so neither can be said about it.
        ("A.Pad_Type == 'SMD'", false),
        ("A.Pad_Type != 'SMD'", false),
        ("!(A.Pad_Type == 'SMD')", true),
        // There is no B, and no layer that the rule is checked on.
        ("B.Type != 'Track'", false),
        ("!(B.Type == 'Track')", true),
        ("L == 'F.Cu'", false),
        ("L != 'F.Cu'", true),
    ] {
        assert_eq!(holds(condition), expected, "{condition}");
    }
}

#[test]
fn a_condition_that_cannot_be_read_says_where() {
    for (condition, message) in [
        ("A.NetName == 'SIG' ||", "missing at the end"),
        ("A.NetName == 'SIG' )", "')' is not expected here"),
        ("(A.NetName == 'SIG'", "')' is missing at the end"),
        ("A.NetName = 'SIG'", "'=' has no meaning"),
        ("A.NetName == \"SIG\"", "'\"' has no meaning"),
        ("A.NetName == 'SIG' and A.Locked", "'and' is not expected"),
        ("A.NetName == 'SIG", "no closing '"),
    ] {
        let error = parse_condition(condition).unwrap_err();
        assert!(error.contains(message), "{condition}: {error}");
    }
}

#[test]
fn the_last_rule_that_fits_wins_over_the_classes_and_the_minimum() {
    let (sig, gnd) = (
        Item::track("SIG", "F.Cu", Some(0.2)),
        Item::track("GND", "F.Cu", Some(0.2)),
    );
    let vcc = Item::track("VCC", "F.Cu", None);
    let small = || clearance(0.05, "A.NetName == 'SIG'");
    let large = || clearance(0.4, "A.NetName == 'SIG' && B.NetName == 'GND'");
    let late = rules(vec![small(), large()]);
    // Whichever of the two is A.
    assert_eq!(gap(&late, sig, &gnd, "F.Cu"), Some(0.4));
    assert_eq!(gap(&late, gnd, &sig, "F.Cu"), Some(0.4));
    assert_eq!(gap(&late, sig, &vcc, "F.Cu"), Some(0.05));
    assert_eq!(gap(&late, gnd, &vcc, "F.Cu"), None);
    let early = rules(vec![large(), small()]);
    assert_eq!(gap(&early, sig, &gnd, "F.Cu"), Some(0.05));
    assert!(late.demands(&vcc).listed().count() < 3);
}

#[test]
fn a_rule_about_layers_holds_on_those() {
    let mut inner = clearance(0.5, "A.Type == 'Via'");
    inner.layers = Layers::Inner;
    let on_layer = clearance(0.6, "A.Type == 'Via' && L == 'In2.Cu'");
    let rules = rules(vec![inner, on_layer]);
    let via = Item::via("SIG");
    let track = |layer| Item::track("GND", layer, None);
    assert_eq!(gap(&rules, via, &track("F.Cu"), "F.Cu"), None);
    assert_eq!(gap(&rules, via, &track("In1.Cu"), "In1.Cu"), Some(0.5));
    assert_eq!(gap(&rules, via, &track("In2.Cu"), "In2.Cu"), Some(0.6));
    assert_eq!(gap(&rules, track("In1.Cu"), &via, "In1.Cu"), Some(0.5));
}

#[test]
fn each_bound_comes_from_the_last_rule_that_sets_it() {
    let width = |least, best| {
        let lengths = Lengths {
            least,
            best,
            most: None,
        };
        rule("width", Limit::Length(Quantity::TrackWidth, lengths), "")
    };
    let rules = rules(vec![width(Some(0.3), Some(0.35)), width(None, Some(0.4))]);
    let demands = rules.demands(&Item::track("SIG", "F.Cu", None));
    let range = demands.range(Quantity::TrackWidth, &Nowhere);
    assert_eq!(range.least.unwrap().mm, 0.3);
    assert_eq!(range.best.unwrap().mm, 0.4);
    assert_eq!(range.most, None);
    let via = rules.demands(&Item::via("SIG"));
    assert!(via.is_empty());
}

#[test]
fn a_rule_with_the_severity_ignore_lifts_the_one_before() {
    let mut lifted = no_tracks("A.NetName == 'SIG'");
    lifted.is_ignored = true;
    let mut gap_off = clearance(0.4, "A.NetName == 'SIG'");
    gap_off.is_ignored = true;
    let rules = rules(vec![no_tracks(""), lifted, gap_off]);
    let ban = |net| {
        let track = Item::track(net, "F.Cu", None);
        rules.demands(&track).ban(&Nowhere).is_some()
    };
    assert!(ban("GND") && !ban("SIG"));
    let gnd = Item::track("GND", "F.Cu", None);
    let sig = Item::track("SIG", "F.Cu", None);
    assert_eq!(gap(&rules, sig, &gnd, "F.Cu"), Some(0.0));
}

#[test]
fn a_net_whose_classes_set_every_length_is_not_in_default() {
    let mut rules = rules(vec![no_tracks("A.NetClass == 'Default'")]);
    let split = |range: std::ops::Range<usize>| {
        let own = FILLED_LENGTHS[range].iter();
        own.map(|name| name.to_string()).collect()
    };
    rules.custom.filled = vec![("X".into(), split(0..6)), ("Y".into(), split(6..10))];
    assert_eq!(rules.classes_of(Some("SIG"))[..], ["X", "Y"]);
    assert_eq!(rules.classes_of(Some("SIDE"))[..], ["X", "Default"]);
}

#[test]
fn a_rule_that_is_not_understood_is_named_for_those_it_may_be_about() {
    let physical = Limit::Other("physical_clearance".into());
    let mut broken = clearance(1.0, "A.NetName == 'VCC'");
    broken.problem = Some("the length 1 has no unit".into());
    let rules = rules(vec![
        clearance(0.5, "A.NetName == 'SIG' && B.memberOfGroup('RF')"),
        rule("apart", physical, "A.NetClass == 'X'"),
        clearance(0.3, "A.inDiffPair('*') && B.NetName == 'GND'"),
        rule("silk", Limit::Other("silk_clearance".into()), ""),
        no_tracks("A.Layer == 'Top'"),
        broken,
    ]);
    let named = |net| -> Vec<String> {
        let track = Item::track(net, "F.Cu", None);
        let unread = rules.unread([track]).into_iter();
        unread
            .map(|own| format!("{} {}: {}", own.rule, own.constraint, own.why))
            .collect()
    };
    assert_eq!(
        named("SIG"),
        [
            "apart physical_clearance: only KiCad's DRC checks physical_clearance",
            "gap 0.5 clearance: pcbcraft cannot tell B.memberOfGroup('RF')",
            // It may be measured against VCC.
            "gap 1 clearance: the length 1 has no unit",
            "no tracks disallow: pcbcraft cannot tell A.Layer == 'Top'",
        ]
    );
    // It may be measured against SIG, or against a pair.
    let gnd = named("GND");
    assert!(gnd[1].contains("B.inDiffPair('*')"), "{gnd:?}");
    assert!(gnd[2].contains("B.memberOfGroup('RF')"), "{gnd:?}");
    // What cannot be told asks for nothing.
    let (sig, gnd) = (
        Item::track("SIG", "F.Cu", None),
        Item::track("GND", "F.Cu", None),
    );
    assert_eq!(gap(&rules, sig, &gnd, "F.Cu"), None);
    assert!(rules.demands(&sig).ban(&Nowhere).is_none());
}

#[test]
fn the_nets_of_a_pair_are_partners() {
    let rules = rules(vec![clearance(0.12, "AB.isCoupledDiffPair()")]);
    let gap = |one: &'static str, other: &'static str| {
        let other = Item::track(other, "F.Cu", None);
        gap(&rules, Item::track(one, "F.Cu", None), &other, "F.Cu")
    };
    assert_eq!(gap("USB_D+", "USB_D-"), Some(0.12));
    assert_eq!(gap("CLK_N1", "CLK_P1"), Some(0.12));
    assert_eq!(gap("CLK_N1", "CLK_P2"), None);
    assert_eq!(gap("GND", "USB_D-"), None);
}

/// Everything that is placed is in the courtyard of U4 and in the area RF on the
/// front, and nothing else.
struct InU4;

impl Places for InU4 {
    fn in_courtyard(&self, side: Side, yard: &Yard) -> Option<bool> {
        Some(side == Side::A && yard.part == "U4")
    }

    fn in_area(&self, side: Side, area: &AreaAsk, here: Option<&str>) -> Option<bool> {
        Some(side == Side::A && area.name == "RF" && here.is_none_or(|layer| layer == "F.Cu"))
    }
}

#[test]
fn a_courtyard_is_asked_for_at_the_place() {
    let near = "A.Type == 'Track' && A.intersectsCourtyard('U4')";
    let rules = rules(vec![clearance(0.1, near), no_tracks(near)]);
    let demands = rules.demands(&Item::track("SIG", "F.Cu", None));
    assert!(demands.ban(&InU4).is_some() && demands.ban(&Nowhere).is_none());
    let pad = Item::track("GND", "F.Cu", None);
    let gap = |places: &dyn Places| {
        demands.gap(Quantity::Clearance, &rules, (&pad, Some("F.Cu")), places)
    };
    assert_eq!(gap(&InU4).unwrap().mm, 0.1);
    assert_eq!(gap(&Nowhere), None);
    assert!(rules.unread([Item::via("SIG")]).is_empty());
}

#[test]
fn an_area_is_asked_for_at_the_place_and_on_the_layer() {
    for (function, whole) in [("intersectsArea", false), ("enclosedbyarea", true)] {
        let near = format!("A.{function}('RF') && A.NetName != 'VCC'");
        let rules = rules(vec![clearance(0.5, &near), no_tracks(&near)]);
        let demands = |net| rules.demands(&Item::track(net, "F.Cu", None));
        assert!(demands("SIG").ban(&InU4).is_some());
        assert!(demands("SIG").ban(&Nowhere).is_none());
        assert!(demands("SIG").has_local_bans() && !demands("VCC").has_local_bans());
        assert!(!demands("SIG").goes_as(&demands("VCC")));
        let gap = |layer| {
            let demands = rules.demands(&Item::via("SIG"));
            let other = Item::track("GND", layer, None);
            demands.gap(Quantity::Clearance, &rules, (&other, Some(layer)), &InU4)
        };
        assert_eq!(gap("F.Cu").unwrap().mm, 0.5);
        assert_eq!(gap("B.Cu"), None);
        assert!(rules.unread([Item::via("SIG")]).is_empty());
        let Expr::InArea(Side::B, area) = parse_condition(&format!("B.{function}('RF')")).unwrap()
        else {
            panic!("{function}")
        };
        assert_eq!(area.whole, whole);
    }
    // These name no area: the other thing, and a zone by its id.
    for name in ["A", "8d3e8f1c-6a3f-4f0e-9c55-0b8d2c7e1f42"] {
        let read = parse_condition(&format!("A.intersectsArea('{name}')")).unwrap();
        assert!(read.unknown().is_some(), "{name}");
    }
    let shown = "!(A.enclosedByArea('RF*'))";
    assert_eq!(parse_condition(shown).unwrap().shown(), shown);
}

#[test]
fn a_connection_width_is_between_two_things_of_a_net() {
    let least = |mm: f64, condition: &str| CustomRule {
        limit: Limit::Length(
            Quantity::ConnectionWidth,
            Lengths {
                least: Some(mm),
                ..Lengths::default()
            },
        ),
        ..clearance(0.0, condition)
    };
    let rules = rules(vec![least(0.5, "A.NetName == 'VCC' && B.Type == 'Pad'")]);
    let asked = |net: &'static str, other: Item<'static>| {
        let demands = rules.demands(&Item::track(net, "F.Cu", None));
        let other = (&other, Some("F.Cu"));
        let asked = demands.gap(Quantity::ConnectionWidth, &rules, other, &Nowhere);
        asked.map(|asked| asked.mm)
    };
    let pad = Item {
        kind: ItemKind::Pad,
        ..Item::track("VCC", "F.Cu", None)
    };
    assert_eq!(asked("VCC", pad), Some(0.5));
    assert_eq!(asked("VCC", Item::track("VCC", "F.Cu", None)), None);
    assert!(rules.unread([Item::via("VCC")]).is_empty());
    // It is no distance to other copper.
    assert_eq!(rules.custom_reach(), 0.0);
}

#[test]
fn a_contact_is_no_smd_pad() {
    let rules = rules(vec![clearance(0.1, "B.Pad_Type == 'SMD'")]);
    let asked = |form| {
        let pad = Item {
            kind: ItemKind::Pad,
            form: Some(form),
            ..Item::track("VCC", "F.Cu", None)
        };
        let demands = rules.demands(&Item::track("GND", "F.Cu", None));
        let asked = demands.gap(Quantity::Clearance, &rules, (&pad, Some("F.Cu")), &Nowhere);
        asked.map(|asked| asked.mm)
    };
    assert_eq!(asked(PadForm::Smd), Some(0.1));
    // KiCad calls it an edge connector.
    assert_eq!(asked(PadForm::Contact), None);
}

#[test]
fn nets_with_the_same_rules_share_their_gaps() {
    let rules = rules(vec![
        clearance(0.4, "A.NetName == 'RF' && B.Type != 'Zone'"),
        no_tracks("A.NetName == 'VCC'"),
    ]);
    let of = |net| rules.demands(&Item::track(net, "F.Cu", None));
    assert!(of("GND").goes_as(&of("VCC")));
    assert!(!of("GND").goes_as(&of("RF")));
}
