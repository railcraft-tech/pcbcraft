use std::fs;

use pcbcraft_application::footprint;
use pcbcraft_domain::board_update::{compare, parts_without_symbol, PlacedPart, Wishes};
use pcbcraft_domain::schematic::Stamp;
use serde_json::json;

use super::pads::SETTINGS;
use super::*;
use crate::draft::mm;
use crate::geometry::hidden;
use crate::net::children;

const BOARD: &str = "(kicad_pcb
\t(version 20260206)
\t(layers
\t\t(0 \"F.Cu\" signal)
\t\t(2 \"B.Cu\" signal)
\t)
\t(footprint \"own:R\"
\t\t(layer \"B.Cu\")
\t\t(uuid \"p1\")
\t\t(at 10 20 90)
\t\t(property \"Reference\" \"R1\"
\t\t\t(at 3 3 90)
\t\t\t(layer \"B.SilkS\")
\t\t\t(uuid \"p1r\")
\t\t)
\t\t(property \"Value\" \"10k\"
\t\t\t(at 0 2 90)
\t\t\t(layer \"B.Fab\")
\t\t\t(uuid \"p1v\")
\t\t)
\t\t(property \"Note\" \"mine\"
\t\t\t(at 0 0 90)
\t\t\t(layer \"B.Fab\")
\t\t\t(uuid \"p1n\")
\t\t)
\t\t(path \"/r1\")
\t\t(sheetname \"/\")
\t\t(sheetfile \"a.kicad_sch\")
\t\t(attr smd)
\t\t(pad \"1\" smd rect
\t\t\t(at -1 0 90)
\t\t\t(size 1 1)
\t\t\t(layers \"B.Cu\" \"B.Mask\")
\t\t\t(net \"A\")
\t\t\t(pintype \"passive\")
\t\t\t(uuid \"p1a\")
\t\t)
\t\t(pad \"2\" smd rect
\t\t\t(at 1 0 90)
\t\t\t(size 1 1)
\t\t\t(layers \"B.Cu\" \"B.Mask\")
\t\t\t(uuid \"p1b\")
\t\t)
\t)
\t(segment
\t\t(start 1 2)
\t\t(end 3 2)
\t\t(width 0.2)
\t\t(layer \"F.Cu\")
\t\t(net \"A\")
\t\t(uuid \"t1\")
\t)
)
";

/// Of a library, with a group and a text that looks like a form.
const LIBRARY: &str = r#"(footprint "R2" (version 20260206) (generator "pcbnew") (layer "F.Cu")
  (descr "a (uuid \"x\") b")
  (property "Reference" "REF**" (at 0 -2 0) (layer "F.SilkS") (uuid "l1") (effects (font (size 1 1))))
  (property "Value" "R2" (at 0 2 0) (layer "F.Fab") (uuid "l2") (effects (font (size 1 1))))
  (attr smd exclude_from_bom)
  (fp_line (start -2 -1) (end 2 -1) (stroke (width 0.1) (type solid)) (layer "F.CrtYd") (uuid "l3"))
  (fp_line (start 2 -1) (end 2 1) (stroke (width 0.1) (type solid)) (layer "F.CrtYd") (uuid "l4"))
  (fp_line (start 2 1) (end -2 1) (stroke (width 0.1) (type solid)) (layer "F.CrtYd") (uuid "l5"))
  (fp_line (start -2 1) (end -2 -1) (stroke (width 0.1) (type solid)) (layer "F.CrtYd") (uuid "l6"))
  (pad "1" smd rect (at -1.5 0) (size 1 1) (layers "F.Cu" "F.Mask" "F.Paste") (uuid "l7"))
  (pad "2" smd rect (at 1.5 0) (size 1 1) (layers "F.Cu" "F.Mask" "F.Paste") (uuid "l8"))
  (group "" (uuid "l9") (members "l7" "l8"))
  (embedded_fonts no))"#;

fn wanted(reference: &str, footprint: &str, nets: [&str; 2]) -> WantedPart {
    use pcbcraft_domain::board_update::PadNet;
    let pad = |(number, net): (&str, &str)| {
        let net = PadNet {
            net: net.into(),
            function: String::new(),
            kind: "passive".into(),
        };
        (number.to_string(), net)
    };
    WantedPart {
        paths: vec![format!("/{}", reference.to_lowercase())],
        reference: reference.into(),
        value: "10k".into(),
        footprint: footprint.into(),
        sheet: "/".into(),
        sheet_file: "a.kicad_sch".into(),
        filters: Some("R_*".into()),
        units: vec![("A".into(), vec!["1".into(), "2".into()])],
        pads: ["1", "2"].into_iter().zip(nets).map(pad).collect(),
        ..WantedPart::default()
    }
}

fn library() -> BTreeMap<String, FoundFootprint> {
    let own = FoundFootprint::Library(definition(LIBRARY.into()).unwrap());
    ["own:R2", "own:R"]
        .map(|id| (id.to_string(), own.clone()))
        .into()
}

fn updated(wanted: &[WantedPart], wishes: &Wishes) -> UpdatedBoard {
    let placed = placed_board(BOARD).unwrap();
    let update = compare(wanted, &placed, wishes);
    let kicad = KiCad::from_env();
    let made = kicad.updated(BOARD, wanted, &placed, &update, &library());
    made.unwrap()
}

/// What an update should lead to: nothing is left to do.
fn follows(wanted: &[WantedPart], text: &str) {
    let left = compare(wanted, &placed_board(text).unwrap(), &Wishes::default());
    assert!(left.is_empty(), "{left:?}\n{text}");
}

#[test]
fn a_part_takes_over_what_changed_and_nothing_else() {
    let mut part = wanted("R1", "own:R", ["B", "GND"]);
    part.value = "4k7 \"1%\"".into();
    part.fields = vec![("LCSC".into(), "C1".into())];
    part.marks.is_unfitted = true;
    let parts = [part];
    let made = updated(&parts, &Wishes::default());
    follows(&parts, &made.text);
    let field = made
        .text
        .find("\n\t\t(property \"LCSC\" \"C1\"\n\t\t\t(at 0 0 90)");
    assert!(field.is_some(), "{}", made.text);
    let expected = BOARD
        .replace("\"10k\"", "\"4k7 \\\"1%\\\"\"")
        .replace("(attr smd)", "(attr smd dnp)")
        .replacen("\t\t\t(net \"A\")", "\t\t\t(net \"B\")", 1)
        // The copper of the net goes with its only pad.
        .replacen("\t\t(net \"A\")", "\t\t(net \"B\")", 1)
        .replace(
            "\"B.Mask\")\n\t\t\t(uuid \"p1b\")",
            "\"B.Mask\")\n\t\t\t(net \"GND\")\n\t\t\t(pintype \"passive\")\n\t\t\t(uuid \"p1b\")",
        );
    let start = field.unwrap();
    let end = made.text.find("\n\t\t(path").unwrap();
    let without = format!("{}{}", &made.text[..start], &made.text[end..]);
    assert_eq!(without, expected);
}

/// What one variant changes about a part.
fn varied(name: &str, change: impl FnOnce(&mut Variation)) -> (String, Variation) {
    let mut own = Variation::new(name);
    change(&mut own);
    (name.to_string(), own)
}

#[test]
fn a_part_takes_over_its_variants_and_keeps_those_of_the_board() {
    let of_board = "\n\t\t(variant\n\t\t\t(name \"Mine\")\n\t\t\t(dnp yes)\n\t\t)";
    let end = "\t\t\t(uuid \"p1b\")\n\t\t)";
    let old = "\n\t\t(variant (name \"Full\") (dnp yes))";
    let board = BOARD.replace(end, &format!("{end}{old}{of_board}"));
    let mut part = wanted("R1", "own:R", ["A", ""]);
    part.pads.remove("2");
    let lite = varied("Lite", |own| {
        own.dnp = Some(false);
        own.in_bom = Some(false);
        own.fields.insert("Value".into(), "2\"k".into());
    });
    part.variants = [varied("Full", |_| {}), lite].into();
    let parts = [part];
    for footprint in ["own:R", "own:R2"] {
        let mut parts = parts.clone();
        parts[0].footprint = footprint.into();
        let placed = placed_board(&board).unwrap();
        let mut update = compare(&parts, &placed, &Wishes::default());
        let variant = Variant {
            name: "Lite".into(),
            description: "cheap".into(),
        };
        update.variants = placed.new_variants(std::slice::from_ref(&variant));
        let made = KiCad::from_env().updated(&board, &parts, &placed, &update, &library());
        let made = made.unwrap().text;
        follows(&parts, &made);
        let new = "\n\t\t(variant\n\t\t\t(name \"Lite\")\n\t\t\t(dnp no)\n\t\t\t(exclude_from_bom \
                   yes)\n\t\t\t(field\n\t\t\t\t(name \"Value\")\n\t\t\t\t(value \"2\\\"k\")\n\t\t\t)\n\t\t)";
        assert!(made.contains(&format!("{new}{of_board}")), "{made}");
        assert!(!made.contains("\"Full\""), "{made}");
        let list = "\n\t(variants\n\t\t(variant\n\t\t\t(name \"Lite\")\n\t\t\t(description \
                    \"cheap\")\n\t\t)\n\t)\n\t(footprint";
        assert!(made.contains(list), "{made}");
        assert_eq!(placed_board(&made).unwrap().variants, [variant]);
    }
}

#[test]
fn a_new_part_comes_from_the_library_and_waits_below_the_board() {
    let mut new = wanted("R2", "own:R2", ["A", "GND"]);
    new.paths = vec!["/s/r2".into()];
    new.fields = vec![
        ("LCSC".into(), "C7".into()),
        ("Datasheet".into(), String::new()),
    ];
    let parts = [wanted("R1", "own:R", ["A", ""]), new];
    let made = updated(&parts, &Wishes::default());
    follows(&parts, &made.text);
    let placed = placed_board(&made.text).unwrap();
    let part = &placed.parts[1];
    assert_eq!(
        (part.path.as_deref(), part.footprint.as_str()),
        (Some("/s/r2"), "own:R2")
    );
    let fields = [("LCSC", "C7"), ("Datasheet", "")];
    let fields = fields.map(|(name, value)| (name.to_string(), value.to_string()));
    assert_eq!(part.fields, fields);
    assert!(
        !part.marks.is_not_in_bom,
        "the symbol says it, not the library"
    );
    let board = parse_board(&made.text).unwrap();
    let own = board
        .footprints
        .iter()
        .find(|own| own.reference == "R2")
        .unwrap();
    assert_eq!([own.at.x, own.at.y], made.added_at[0]);
    assert!(own.at.y > 25.0, "{own:?}");
    // Its ids are its own, and the group still names its pads.
    for id in 1..10 {
        assert!(!made.text.contains(&format!("\"l{id}\"")), "{}", made.text);
    }
    let group = made.text.split("(members ").nth(1).unwrap();
    let id = group.split('"').nth(1).unwrap();
    assert_eq!(made.text.matches(id).count(), 2);
    assert!(made.text.contains(r#"(descr "a (uuid \"x\") b")"#));
    assert!(made.text.contains("(property ki_fp_filters \"R_*\")"));
}

#[test]
fn another_footprint_takes_the_place_of_the_old_one() {
    let parts = [wanted("R1", "own:R2", ["A", ""])];
    let made = updated(&parts, &Wishes::default());
    follows(&parts, &made.text);
    let board = parse_board(&made.text).unwrap();
    let own = &board.footprints[0];
    assert!(
        own.back && own.rotation == 90.0 && own.at == Point::new(10.0, 20.0),
        "{own:?}"
    );
    assert!(
        made.text.contains("(uuid \"p1\")"),
        "the part is the same one"
    );
    assert!(made.text.contains("\"Note\" \"mine\""), "{}", made.text);
    assert!(
        !made.text.contains("(at 3 3 90)"),
        "the texts are those of the library"
    );

    let wishes = Wishes {
        refresh: ["R1".to_string()].into(),
        ..Wishes::default()
    };
    let parts = [wanted("R1", "own:R", ["A", ""])];
    let made = updated(&parts, &wishes);
    follows(&parts, &made.text);
    assert!(
        made.text.contains("\"R1\"\n\t\t\t(at 3 3 90)"),
        "{}",
        made.text
    );
    assert!(made.text.contains("(at -1.5 0 90)"), "{}", made.text);
}

#[test]
fn a_hole_without_a_symbol_gets_another_footprint_in_its_place() {
    let board = BOARD
        .replacen(
            "\t\t(path \"/r1\")\n\t\t(sheetname \"/\")\n\t\t(sheetfile \"a.kicad_sch\")\n",
            "",
            1,
        )
        .replacen("(attr smd)", "(attr board_only exclude_from_pos_files)", 1);
    let placed = placed_board(&board).unwrap();
    let wishes = Wishes {
        footprints: [("R1".to_string(), "own:R2".to_string())].into(),
        ..Wishes::default()
    };
    let (parts, problems) = parts_without_symbol(&[], &placed, &wishes);
    assert!(problems.is_empty(), "{problems:?}");
    let update = compare(&parts, &placed, &wishes);
    let made = KiCad::from_env().updated(&board, &parts, &placed, &update, &library());
    let made = made.unwrap().text;
    let after = placed_board(&made).unwrap();
    let (before, after) = (&placed.parts[0], &after.parts[0]);
    assert_eq!(after.footprint, "own:R2");
    let kept = |part: &PlacedPart| PlacedPart {
        footprint: String::new(),
        ..part.clone()
    };
    assert_eq!(kept(after), kept(before));
    assert!(made.contains("(attr smd board_only exclude_from_pos_files)"));
    let board = parse_board(&made).unwrap();
    let own = &board.footprints[0];
    assert!(
        own.back && own.rotation == 90.0 && own.at == Point::new(10.0, 20.0),
        "{own:?}"
    );
}

/// Most libraries of KiCad have none, and so had what is made from them. Without
/// an id KiCad's DRC cannot say which thing it means.
#[test]
fn a_part_gets_the_ids_that_its_library_does_not_have() {
    let without: String = LIBRARY
        .split(" (uuid \"l")
        .enumerate()
        .map(|(index, piece)| match index {
            0 => piece.to_string(),
            _ => piece.split_once(')').unwrap().1.to_string(),
        })
        .collect();
    let without = without.replace("(group \"\" (members \"l7\" \"l8\"))", "");
    let own = FoundFootprint::Library(definition(without).unwrap());
    let footprints = [("own:R2".to_string(), own)].into();
    let parts = [wanted("R1", "own:R2", ["A", ""])];
    let placed = placed_board(BOARD).unwrap();
    let update = compare(&parts, &placed, &Wishes::default());
    let made = KiCad::from_env().updated(BOARD, &parts, &placed, &update, &footprints);
    let made = board_sexp(&made.unwrap().text).unwrap();
    let part = crate::sexp_util::child(&made, "footprint").unwrap();
    let things = children(part).iter().filter(|item| {
        let kind = crate::net::head(item).unwrap_or_default();
        let is_filter = crate::net::atom_at(item, 1) == Some("ki_fp_filters");
        kind == "pad" || kind == "fp_line" || (kind == "property" && !is_filter)
    });
    let ids: Vec<_> = things.map(crate::sexp_util::item_id).collect();
    assert_eq!(ids.len(), 9);
    let ids: BTreeSet<&str> = ids.into_iter().flatten().collect();
    assert_eq!(ids.len(), 9, "{ids:?}");
}

/// [`BOARD`] with more in its first pad, after R1 got the footprint `id` of
/// `libraries`.
fn refreshed(
    board: &str,
    id: &str,
    libraries: &[(&str, &str)],
    reset_pads: bool,
) -> (String, NewPart) {
    let libraries = libraries.iter().map(|(id, text)| {
        let own = FoundFootprint::Library(definition(text.to_string()).unwrap());
        (id.to_string(), own)
    });
    let wishes = Wishes {
        refresh: ["R1".to_string()].into(),
        reset_pads,
        ..Wishes::default()
    };
    let parts = [wanted("R1", id, ["A", ""])];
    let placed = placed_board(board).unwrap();
    let update = compare(&parts, &placed, &wishes);
    let made = KiCad::from_env().updated(board, &parts, &placed, &update, &libraries.collect());
    let mut made = made.unwrap();
    follows(&parts, &made.text);
    (made.text, made.made_anew.remove(0))
}

/// `pad name value library kept` of what was set on a part, in short.
fn told(part: &NewPart) -> Vec<String> {
    let settings = part.settings.iter().map(|own| {
        let pad = own.pad.as_deref().unwrap_or("part");
        let library = own.library.as_deref().unwrap_or("-");
        format!("{pad} {} {} {library} {}", own.name, own.value, own.is_kept)
    });
    settings.collect()
}

/// What is set on a part of a board and on its pads.
fn set_on(board: &str) -> Vec<Vec<String>> {
    let form = footprints_of(board).unwrap()[0];
    let all = settings_of(form.text(board)).unwrap().into_iter();
    all.map(|own| {
        let values = own.values.into_iter();
        values
            .map(|(name, value)| format!("{name} {value}"))
            .collect()
    })
    .collect()
}

#[test]
fn what_was_set_on_a_pad_stays_when_its_part_gets_its_footprint_anew() {
    let pad = "(layers \"B.Cu\" \"B.Mask\")\n\t\t\t(net \"A\")";
    let own = "(layers \"B.Cu\" \"B.Mask\")\n\t\t\t(thermal_gap 0.40)\n\t\t\t(zone_connect 2)\n\t\t\t(teardrops\n\t\t\t\t(max_width 2)\n\t\t\t\t(enabled yes)\n\t\t\t)\n\t\t\t(net \"A\")";
    let board =
        BOARD
            .replacen(pad, own, 1)
            .replacen("(attr smd)", "(clearance 0.3)\n\t\t(attr smd)", 1);
    let teardrops = "teardrops (max_width 2) (enabled yes)";
    let all = [
        vec!["clearance 0.3"],
        vec![teardrops, "thermal_gap 0.4", "zone_connect 2"],
        vec![],
    ];
    assert_eq!(set_on(&board), all);

    let (made, part) = refreshed(&board, "own:R", &[("own:R", LIBRARY)], false);
    assert_eq!(set_on(&made), all, "{made}");
    let kept = [
        "part clearance 0.3 - true".to_string(),
        format!("1 {teardrops} - true"),
        "1 thermal_gap 0.4 - true".into(),
        "1 zone_connect solid - true".into(),
    ];
    assert_eq!(told(&part), kept);
    // As KiCad writes it: what is set comes before the id of the pad.
    assert!(
        made.contains("\n\t\t\t(zone_connect 2)\n\t\t\t(uuid "),
        "{made}"
    );
    assert!(
        made.contains("\n\t\t(clearance 0.3)\n\t\t(attr smd)"),
        "{made}"
    );

    // What the library says counts, and is told.
    let corrected = LIBRARY.replacen("(uuid \"l7\")", "(zone_connect 0) (uuid \"l7\")", 1);
    let (made, part) = refreshed(&board, "own:R", &[("own:R", &corrected)], false);
    assert!(
        set_on(&made)[1].contains(&"zone_connect 0".to_string()),
        "{made}"
    );
    assert_eq!(told(&part)[3], "1 zone_connect solid none false");

    // And whoever asks for it gets the pads of the library.
    let (made, part) = refreshed(&board, "own:R", &[("own:R", LIBRARY)], true);
    assert_eq!(set_on(&made), [[""; 0]; 3], "{made}");
    let lost = kept.map(|own| own.replace("true", "false"));
    assert_eq!(told(&part), lost);
}

/// One form that KiCad does not know makes it refuse the whole board.
#[test]
#[ignore = "runs the installed kicad-cli"]
fn the_installed_kicad_reads_what_a_part_took_over() {
    let teardrops = "(teardrops (best_length_ratio 0.5) (max_length 1) (best_width_ratio 1) \
         (max_width 2) (curved_edges no) (filter_ratio 0.9) (enabled yes) \
         (allow_two_segments yes) (prefer_zone_connections yes))";
    let on_both = "(clearance 0.21) (solder_mask_margin 0.03) (solder_paste_margin -0.02) \
         (solder_paste_margin_ratio -0.1) (zone_connect 2)";
    let on_pad = format!(
        "{on_both} (thermal_gap 0.4) (thermal_bridge_width 0.3) (thermal_bridge_angle 45) \
         (die_length 0.7) (die_delay 0.1) {teardrops}"
    );
    let board = BOARD
        .replacen("(attr smd)", &format!("{on_both} (attr smd)"), 1)
        .replacen("(net \"A\")", &format!("{on_pad} (net \"A\")"), 1);
    let (made, part) = refreshed(&board, "own:R", &[("own:R", LIBRARY)], false);
    assert!(part.settings.iter().all(|own| own.is_kept), "{part:?}");
    assert_eq!(part.settings.len(), 5 + SETTINGS.len());

    let folder = ScratchDir::new("update-settings");
    let path = folder.join("a.kicad_pcb");
    fs::write(&path, &made).unwrap();
    let words = ["pcb", "upgrade", "--force"].map(String::from);
    let file = [path.display().to_string()];
    let kicad = KiCad::from_env();
    kicad.cli.run(&[&words[..], &file[..]].concat()).unwrap();
    let read = fs::read_to_string(&path).unwrap();
    assert_eq!(set_on(&read), set_on(&board), "{read}");
}

#[test]
fn another_footprint_drops_what_was_set_on_the_pads_of_the_old_one_and_tells_it() {
    let pad = "(net \"A\")\n\t\t\t(pintype";
    let own = "(net \"A\")\n\t\t\t(clearance 0.2)\n\t\t\t(zone_connect 2)\n\t\t\t(pintype";
    let board = BOARD.replacen(pad, own, 1);
    // The clearance is from the library, so nobody set it.
    let old = LIBRARY.replacen("(uuid \"l7\")", "(clearance 0.2) (uuid \"l7\")", 1);
    let libraries = [("own:R", old.as_str()), ("own:R2", LIBRARY)];
    let (made, part) = refreshed(&board, "own:R2", &libraries, false);
    assert_eq!(set_on(&made), [[""; 0]; 3], "{made}");
    assert_eq!(told(&part), ["1 zone_connect solid - false"]);
    // Nobody knows that when the old library is not there.
    let (_, part) = refreshed(&board, "own:R2", &libraries[1..], false);
    let both = ["1 clearance 0.2 - false", "1 zone_connect solid - false"];
    assert_eq!(told(&part), both);
}

/// Footprints are often drawn alike and differ in what is set on their pads.
#[test]
fn a_footprint_drawn_as_the_old_one_does_not_take_over_what_its_library_said() {
    let old = LIBRARY.replacen("(uuid \"l7\")", "(clearance 0.2) (uuid \"l7\")", 1);
    let libraries = [("own:R", old.as_str()), ("own:R2", LIBRARY)];
    let (board, _) = refreshed(BOARD, "own:R", &libraries, false);
    assert_eq!(set_on(&board)[1], ["clearance 0.2"]);
    let (made, part) = refreshed(&board, "own:R2", &libraries, false);
    assert_eq!(set_on(&made), [[""; 0]; 3], "{made}");
    assert!(part.settings.is_empty(), "{part:?}");
    // What somebody set there goes along, because the pads are the same.
    let own = board.replacen("(clearance 0.2)", "(clearance 0.2) (zone_connect 2)", 1);
    let (made, part) = refreshed(&own, "own:R2", &libraries, false);
    assert_eq!(set_on(&made)[1], ["zone_connect 2"], "{made}");
    assert_eq!(told(&part), ["1 zone_connect solid - true"]);
}

#[test]
fn what_somebody_drew_on_a_part_is_named_when_its_footprint_goes() {
    let pin = "\t\t(path \"/r1\")";
    // One line of the library, turned with the part on the back, and one more.
    let line = |from: &str, to: &str, layer: &str| {
        format!(
            "\t\t(fp_line (start {from}) (end {to}) (stroke (width 0.1) (type solid)) \
             (layer \"{layer}\") (uuid \"{from}\"))\n"
        )
    };
    let own = line("-1 2", "1 2", "B.SilkS");
    let board = BOARD.replacen(pin, &format!("{own}{pin}"), 1);
    let old = LIBRARY;
    let libraries = [("own:R", old), ("own:R2", LIBRARY)];
    let lost = |libraries: &[(&str, &str)]| refreshed(&board, "own:R2", libraries, false).1;
    let expected: BTreeMap<String, usize> = [("B.SilkS".to_string(), 1)].into();
    assert_eq!(lost(&libraries).lost_drawings, expected);
    // Nobody knows who drew it when the old library is not there.
    assert!(lost(&libraries[1..]).lost_drawings.is_empty());
}

#[test]
fn a_board_gets_the_title_block_of_the_main_sheet_where_kicad_has_it() {
    let title = |revision: &str, comment: &str| TitleBlock {
        title: "Own \"x\"".into(),
        stamp: Stamp {
            revision: revision.into(),
            comments: vec![String::new(), comment.into()],
            ..Stamp::default()
        },
    };
    let written = |board: &str, title: &TitleBlock| {
        let placed = placed_board(board).unwrap();
        let update = BoardUpdate {
            title: placed.new_title(title),
            ..BoardUpdate::default()
        };
        let made = KiCad::from_env().updated(board, &[], &placed, &update, &BTreeMap::new());
        made.unwrap().text
    };
    let board = BOARD.replacen("\t(layers", "\t(paper \"A4\")\n\t(layers", 1);
    let first = written(&board, &title("3", "by hand"));
    let block =
        "\t(paper \"A4\")\n\t(title_block\n\t\t(title \"Own \\\"x\\\"\")\n\t\t(rev \"3\")\n\
                 \t\t(comment 2 \"by hand\")\n\t)\n\t(layers";
    assert!(first.contains(block), "{first}");
    assert_eq!(placed_board(&first).unwrap().title, title("3", "by hand"));
    let second = written(&first, &title("4", ""));
    assert_eq!(second, first.replacen("(rev \"3\")", "(rev \"4\")", 1));
}

#[test]
fn a_text_that_somebody_moved_stays_with_another_footprint_of_the_same_size() {
    // R1 as its library draws it. Its value is where the library has it, and its
    // reference is not.
    let (board, _) = refreshed(BOARD, "own:R", &[("own:R", LIBRARY)], false);
    let board = board.replacen("(at 0 2 90)", "(at 0 -2 270)", 1);
    let other = |by: f64| {
        let text = LIBRARY.replace("(at 0 2 0)", "(at 0 2.5 0)");
        let text = text.replace("(at -1.5 0)", "(at -1.4 0)");
        let left = mm(-2.0 - by);
        let text = text.replace("(start -2 ", &format!("(start {left} "));
        text.replace("(end -2 ", &format!("(end {left} "))
    };
    let (same, large) = (other(0.4), other(0.8));
    let place = |text: &str, field: &str| {
        let prints = parse_board(text).unwrap().prints;
        let is_it = |text: &pcbcraft_domain::geometry::Text| text.field.as_deref() == Some(field);
        let mut texts = prints.into_iter().filter_map(|print| print.text);
        let at = texts.find(is_it).unwrap().at;
        [at.x, at.y].map(|own| (own * 1e3).round() / 1e3)
    };
    let before = place(&board, "Reference");
    let libraries = [("own:R", LIBRARY), ("own:R2", &same), ("own:R3", &large)];

    let (made, part) = refreshed(&board, "own:R2", &libraries, false);
    assert_eq!(place(&made, "Reference"), before, "{made}");
    assert!(part.reset_texts.is_empty(), "{part:?}");
    // Nobody had moved the value, so it is where the new footprint has it.
    assert_eq!(place(&made, "Value"), [7.5, 20.0], "{made}");

    let (made, part) = refreshed(&board, "own:R3", &libraries, false);
    assert_eq!(place(&made, "Reference"), [12.0, 20.0], "{made}");
    assert_eq!(part.reset_texts, ["Reference"]);
    // Nobody misses a text that was hidden.
    let unseen = board.replacen("(layer \"B.SilkS\")", "(layer \"B.SilkS\") (hide yes)", 1);
    let (_, part) = refreshed(&unseen, "own:R3", &libraries, false);
    assert!(part.reset_texts.is_empty(), "{part:?}");
}

/// KiCad turns a text that would stand on its head by half a turn. Then it begins at
/// its other end, and lies where it was.
#[test]
fn a_text_that_kicad_turned_was_not_moved_by_anybody() {
    let usual = "(at 0 2 0) (layer \"F.Fab\") (uuid \"l2\") (effects (font (size 1 1))";
    let left = format!("{usual} (justify left)");
    let library = LIBRARY.replacen(usual, &left, 1);
    let other = library.replace("(at 0 2 0)", "(at 0 2.5 0)");
    let other = other.replace("(at -1.5 0)", "(at -1.4 0)");
    let libraries = [("own:R", library.as_str()), ("own:R2", &other)];
    // R1 is on the back and turned by 90 degrees. This is how its value lies there.
    let placed = |turn: &str, side: &str| {
        let (board, _) = refreshed(BOARD, "own:R", &[("own:R", LIBRARY)], false);
        let usual = "(at 0 2 90)\n\t\t\t(layer \"B.Fab\")";
        assert!(board.contains(usual), "{board}");
        let own = format!(
            "(at 0 -2 {turn}) (layer \"B.Fab\") (effects (font (size 1 1)) (justify {side} mirror))"
        );
        board.replacen(usual, &own, 1)
    };
    let value = |board: &str| {
        let (made, part) = refreshed(board, "own:R2", &libraries, false);
        assert!(part.reset_texts.is_empty(), "{part:?}");
        let prints = parse_board(&made).unwrap().prints.into_iter();
        let mut texts = prints.filter_map(|print| print.text);
        let value = texts.find(|text| text.field.as_deref() == Some("Value"));
        let at = value.unwrap().at;
        [at.x, at.y].map(|own| (own * 1e3).round() / 1e3)
    };
    // Where the new footprint has it.
    assert_eq!(value(&placed("270", "left")), [7.5, 20.0]);
    assert_eq!(value(&placed("90", "right")), [7.5, 20.0]);
    // With its old beginning it reaches to the other side, so somebody turned it.
    assert_eq!(value(&placed("90", "left")), [8.0, 20.0]);
}

/// Older versions of pcbcraft copied parts from libraries without ids as they
/// were.
#[test]
fn a_refreshed_part_gets_the_ids_that_its_texts_never_had() {
    let board = ["r", "v", "n"].iter().fold(BOARD.to_string(), |text, own| {
        text.replacen(&format!("\t\t\t(uuid \"p1{own}\")\n"), "", 1)
    });
    let ids = |text: &str| -> Vec<Option<String>> {
        let prints = parse_board(text).unwrap().prints.into_iter();
        prints.map(|print| print.id).collect()
    };
    assert_eq!(ids(&board), [None, None, None]);
    let wishes = Wishes {
        refresh: ["R1".to_string()].into(),
        ..Wishes::default()
    };
    let parts = [wanted("R1", "own:R", ["A", ""])];
    let placed = placed_board(&board).unwrap();
    let update = compare(&parts, &placed, &wishes);
    let made = KiCad::from_env().updated(&board, &parts, &placed, &update, &library());
    let made = made.unwrap().text;
    let ids: BTreeSet<String> = ids(&made).into_iter().flatten().collect();
    assert_eq!(ids.len(), 3, "{made}");
    assert!(made.contains("(at 3 3 90)"), "{made}");
}

/// Whether a part can be moved depends on what its footprint has, so many kinds
/// of them are tried.
#[test]
#[ignore = "reads the footprints of the installed KiCad"]
fn parts_from_the_libraries_of_the_installed_kicad_can_be_moved() {
    use pcbcraft_application::ports::{Edit, Motion, SavedBoard};

    let folders = fs::read_dir("/usr/share/kicad/footprints").expect("KiCad's footprints");
    let files = folders.flat_map(|folder| fs::read_dir(folder.unwrap().path()).unwrap());
    let mut files: Vec<PathBuf> = files.map(|file| file.unwrap().path()).collect();
    files.sort();
    let kicad = KiCad::from_env();
    let (mut moved, mut wrong) = (0, Vec::new());
    for file in files.iter().step_by(40) {
        let own = definition(fs::read_to_string(file).unwrap()).unwrap();
        let footprints = [("own:R2".to_string(), FoundFootprint::Library(own))].into();
        let mut new = wanted("R2", "own:R2", ["A", "GND"]);
        new.paths = vec!["/r2".into()];
        let parts = [new];
        let placed = placed_board(BOARD).unwrap();
        let update = compare(&parts, &placed, &Wishes::default());
        let made = kicad.updated(BOARD, &parts, &placed, &update, &footprints);
        let UpdatedBoard { text: made, .. } = made.unwrap();
        let id = placed_board(&made).unwrap().parts[1].id.clone();
        for (rotation, flip) in [(90.0, false), (33.3, false), (-90.0, true), (0.0, true)] {
            let edits = [Edit::Move(Motion {
                id: id.clone(),
                at: [30_000_000, 5_000_000],
                rotation,
                flip,
            })];
            let after = closed_board::changed(&made, &edits).unwrap();
            let found = kicad.side_effects(&made, &after, &edits).unwrap();
            if !found.is_empty() {
                wrong.push(format!("{} {rotation} {flip}: {found:?}", file.display()));
            }
            moved += 1;
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(moved > 1000, "{moved}");
}

/// A board on which R1 gets a footprint with a keepout, in the place where it is,
/// and R2 with the same one is new.
fn with_keepouts(board: &str) -> UpdatedBoard {
    const KEEPOUT: &str = r#"(zone (net "") (layers "F.Cu") (uuid "k1") (hatch edge 0.5)
      (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
      (polygon (pts (xy 1 -2) (xy 3 -2) (xy 3 1) (xy 1 1))))"#;
    let own = LIBRARY.replacen("(group", &format!("{KEEPOUT} (group"), 1);
    let own = FoundFootprint::Library(definition(own).unwrap());
    let footprints = [("own:R2".to_string(), own)].into();
    let mut new = wanted("R2", "own:R2", ["A", "GND"]);
    new.paths = vec!["/r2".into()];
    let parts = [wanted("R1", "own:R2", ["A", ""]), new];
    let placed = placed_board(board).unwrap();
    let update = compare(&parts, &placed, &Wishes::default());
    let made = KiCad::from_env().updated(board, &parts, &placed, &update, &footprints);
    made.unwrap()
}

/// In a library its corners count from the middle of the part. On a board of
/// KiCad 10 they count from the corner of the sheet, and since KiCad 11 from
/// the part.
#[test]
fn a_keepout_of_a_footprint_is_where_its_part_is() {
    let newer = BOARD.replace("20260206", "20261031").replace(
        "(at 10 20 90)",
        "(transform (translate 10 20) (rotate 90) (scale 1 1))",
    );
    for board in [BOARD, &newer] {
        let made = with_keepouts(board);
        let geometry = parse_board(&made.text).unwrap();
        let keepout = |reference: &str| {
            let mut shapes = geometry.shapes.iter();
            let own = shapes.find(|shape| {
                shape.source == Source::Keepout && shape.reference.as_deref() == Some(reference)
            });
            let own = own.expect("the part has a keepout");
            let window = outline_window(&own.occupied);
            let sides = [window.x_min, window.x_max, window.y_min, window.y_max];
            (
                own.layer.clone(),
                sides.map(|side| (side * 1e6).round() / 1e6),
            )
        };
        // R1 is on the back and turned by 90 degrees.
        assert_eq!(keepout("R1"), ("B.Cu".into(), [9.0, 12.0, 17.0, 19.0]));
        let [x, y] = made.added_at[0];
        let sides = [x + 1.0, x + 3.0, y - 2.0, y + 1.0];
        assert_eq!(keepout("R2"), ("F.Cu".into(), sides));
    }
}

/// A project with [`BOARD`], on which both parts have a footprint with a keepout.
fn project_with_keepouts(name: &str) -> (ScratchDir, PathBuf) {
    let folder = ScratchDir::new(name);
    let board = folder.join("a.kicad_pcb");
    fs::write(&board, with_keepouts(BOARD).text).unwrap();
    (folder, board)
}

#[test]
fn a_footprint_of_a_board_lies_in_the_library_as_the_one_it_was_made_from() {
    let (folder, board) = project_with_keepouts("export-footprints");
    let kicad = KiCad::from_env();
    let answer = footprint::export(&kicad, &folder, &board, "mine").unwrap();
    // R1 is on the back and turned, R2 is not.
    let expected = json!([{"footprint": "mine:R2", "parts": ["R1", "R2"], "written": true}]);
    assert_eq!(answer["footprints"], expected, "{answer}");
    assert_eq!(answer["notes"], json!([]));

    let libraries = Libraries::of(&folder, Table::Footprints).unwrap();
    let (_, text) = libraries.footprint_text("mine:R2").unwrap().unwrap();
    let drawn = |text: &str| library_footprint(text, "").unwrap();
    assert!(changes(&drawn(&text), &drawn(LIBRARY)).is_empty(), "{text}");
    assert!(text.starts_with("(footprint \"R2\"\n\t(version 20260206)\n\t(generator \"pcbcraft\")"));
    assert!(text.contains("\"Reference\" \"REF**\"") && text.contains("\"Value\" \"R2\""));
    let corners = ["1 -2", "3 -2", "3 1", "1 1"];
    assert!(
        corners
            .iter()
            .all(|xy| text.contains(&format!("(xy {xy})"))),
        "{text}"
    );
    let of_board = [
        "\t(at ",
        "(net ",
        "(path ",
        "sheet",
        "ki_fp_filters",
        "\"Note\"",
        "p1",
        "units",
    ];
    let left = of_board.iter().filter(|word| text.contains(*word));
    // The places of pads and texts are deeper.
    let left: Vec<_> = left
        .filter(|word| **word != "\t(at " || text.contains("\n\t(at "))
        .collect();
    assert!(left.is_empty(), "{left:?} in {text}");
    let group = text.split("(members ").nth(1).unwrap();
    let id = group.split('"').nth(1).unwrap();
    assert_eq!(text.matches(id).count(), 2, "the group names its pad");

    // Once more there is nothing to write.
    let again = footprint::export(&kicad, &folder, &board, "mine").unwrap();
    assert_eq!(again["footprints"][0]["written"], false, "{again}");
    assert_eq!(again["registered"], false);
}

#[test]
#[ignore = "runs the installed kicad-cli"]
fn the_installed_kicad_reads_an_exported_library() {
    let (folder, board) = project_with_keepouts("export-kicad");
    let kicad = KiCad::from_env();
    footprint::export(&kicad, &folder, &board, "mine").unwrap();
    let words = ["fp", "upgrade", "--force", "--output"].map(String::from);
    let files = ["read.pretty", "mine.pretty"].map(|name| folder.join(name).display().to_string());
    kicad.cli.run(&[&words[..], &files[..]].concat()).unwrap();
    let read = fs::read_to_string(folder.join("read.pretty/R2.kicad_mod")).unwrap();
    let drawn = |text: &str| library_footprint(text, "").unwrap();
    assert!(changes(&drawn(&read), &drawn(LIBRARY)).is_empty(), "{read}");
    assert!(
        read.contains("(tracks not_allowed)") && read.contains("(xy 3 -2)"),
        "{read}"
    );
}

#[test]
fn a_library_has_a_name_that_can_be_a_file_and_is_of_the_project() {
    let (folder, board) = project_with_keepouts("export-names");
    let row = r#"(lib (name "far")(type "KiCad")(uri "/nowhere/far.pretty"))"#;
    fs::write(folder.join("fp-lib-table"), format!("(fp_lib_table {row})")).unwrap();
    let refused = |name: &str| {
        let answer = footprint::export(&KiCad::from_env(), &folder, &board, name);
        answer.unwrap_err().to_string()
    };
    for name in ["", "../up", "a:b", ".hidden"] {
        assert!(refused(name).contains("no name for a library"), "{name}");
    }
    assert!(refused("far").contains("not one of the project"));
    // Nor does a board write outside of the library.
    let text = fs::read_to_string(&board).unwrap();
    fs::write(&board, text.replace("\"own:R2\"", "\"own:../R2\"")).unwrap();
    let answer = footprint::export(&KiCad::from_env(), &folder, &board, "mine").unwrap();
    assert_eq!(answer["footprints"], json!([]));
    assert_eq!(
        answer["notes"][0],
        "R1, ../R2: a file cannot have this name"
    );
}

/// The footprints of a board got another name when they went into a library.
#[test]
fn texts_stay_where_they_are_when_only_the_name_of_the_footprint_is_new() {
    let own = in_library_of(BOARD);
    let footprints = [("mine:R".to_string(), FoundFootprint::Library(own))].into();
    let parts = [wanted("R1", "mine:R", ["A", ""])];
    let placed = placed_board(BOARD).unwrap();
    let update = compare(&parts, &placed, &Wishes::default());
    let made = KiCad::from_env().updated(BOARD, &parts, &placed, &update, &footprints);
    let made = made.unwrap().text;
    follows(&parts, &made);
    assert!(made.contains("\"R1\"\n\t\t\t(at 3 3 90)"), "{made}");
}

/// The only footprint of a board, whose reference somebody then moved in the
/// library.
fn in_library_of(board: &str) -> Definition {
    let folder = ScratchDir::new("export-one");
    let path = folder.join("a.kicad_pcb");
    fs::write(&path, board).unwrap();
    footprint::export(&KiCad::from_env(), &folder, &path, "mine").unwrap();
    let file = folder.join("mine.pretty/R.kicad_mod");
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("(at 3 -3 180)"), "{text}");
    definition(text.replace("(at 3 -3 180)", "(at 9 9 180)")).unwrap()
}

#[test]
#[ignore = "runs the installed kicad-cli"]
fn the_installed_kicad_finds_a_track_in_the_keepout_of_an_updated_part() {
    let layers = "(25 \"Edge.Cuts\" user)\n\t\t(29 \"B.CrtYd\" user)\n\t\t(31 \"F.CrtYd\" user)";
    let track = r#"(segment (start 11 17.5) (end 11 18.5) (width 0.2) (layer "B.Cu") (net "A")
        (uuid "aaaaaaaa-0000-4000-8000-000000000001"))"#;
    let board = BOARD
        .replacen(
            "(2 \"B.Cu\" signal)",
            &format!("(2 \"B.Cu\" signal)\n\t\t{layers}"),
            1,
        )
        .replacen("\t(segment", &format!("\t{track}\n\t(segment"), 1);
    let folder = ScratchDir::new("update-keepout");
    let path = folder.join("a.kicad_pcb");
    fs::write(&path, with_keepouts(&board).text).unwrap();
    let found = KiCad::from_env().run_drc(&path, Zones::AsFilled, true);
    let found = found.unwrap().into_iter();
    let found: Vec<_> = found
        .filter(|one| one.kind == "items_not_allowed")
        .collect();
    let [found] = &found[..] else {
        panic!("{found:?}");
    };
    let id = found.items[0].uuid.as_deref();
    assert_eq!(id, Some("aaaaaaaa-0000-4000-8000-000000000001"));
}

#[test]
fn a_text_that_nobody_sees_stays_so_with_another_footprint() {
    let seen = |board: &str, footprint: &str| -> Vec<(String, bool)> {
        let own = definition(footprint.to_string()).unwrap();
        let footprints = [("own:R2".to_string(), FoundFootprint::Library(own))].into();
        let parts = [wanted("R1", "own:R2", ["A", ""])];
        let placed = placed_board(board).unwrap();
        let update = compare(&parts, &placed, &Wishes::default());
        let made = KiCad::from_env().updated(board, &parts, &placed, &update, &footprints);
        let made = board_sexp(&made.unwrap().text).unwrap();
        let part = crate::sexp_util::child(&made, "footprint").unwrap();
        let texts = children(part).iter();
        let texts = texts.filter(|item| crate::net::head(item) == Some("property"));
        let texts = texts.map(|text| {
            let name = crate::net::atom_at(text, 1).unwrap().to_string();
            (name, !hidden(text))
        });
        texts.take(2).collect()
    };
    let expected = |reference, value| {
        let texts = [("Reference", reference), ("Value", value)];
        texts.map(|(name, is_seen)| (name.to_string(), is_seen))
    };
    assert_eq!(seen(BOARD, LIBRARY), expected(true, true));
    let unseen = BOARD.replacen(
        "(layer \"B.SilkS\")",
        "(layer \"B.SilkS\")\n\t\t\t(hide yes)",
        1,
    );
    assert_eq!(seen(&unseen, LIBRARY), expected(false, true));
    // What somebody shows on the board is still seen.
    let library = LIBRARY
        .replacen("(layer \"F.Fab\")", "(layer \"F.Fab\") (hide yes)", 1)
        .replacen("(font (size 1 1))", "(font (size 1 1)) (hide yes)", 1);
    assert_eq!(seen(BOARD, &library), expected(true, true));
    assert_eq!(seen(&unseen, &library), expected(false, true));
}

/// The part of [`BOARD`] once more, at another place and with other texts.
fn another(reference: &str, at: &str, reference_at: &str, is_hidden: bool) -> String {
    let start = BOARD.find("\t(footprint").unwrap();
    let end = BOARD.find("\t(segment").unwrap();
    let hide = if is_hidden { "\n\t\t\t(hide yes)" } else { "" };
    BOARD[start..end]
        .replace("(at 10 20 90)", at)
        .replace("\"R1\"", &format!("\"{reference}\""))
        .replace("\"/r1\"", &format!("\"/{}\"", reference.to_lowercase()))
        .replace("\"p1", &format!("\"{reference}"))
        .replace(
            "(at 3 3 90)\n\t\t\t(layer \"B.SilkS\")",
            &format!("{reference_at}\n\t\t\t(layer \"B.SilkS\"){hide}"),
        )
}

#[test]
fn a_new_part_has_its_texts_as_most_parts_with_its_footprint() {
    let folder = ScratchDir::new("update-texts");
    fs::create_dir(folder.join("own.pretty")).unwrap();
    let library = LIBRARY.replace("\"R2\"", "\"R\"");
    fs::write(folder.join("own.pretty/R.kicad_mod"), library).unwrap();
    let table = r#"(fp_lib_table (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/own.pretty")))"#;
    fs::write(folder.join("fp-lib-table"), table).unwrap();
    // Where the reference of the new part is, and whether it is seen.
    let new = |others: &[String]| {
        let text = BOARD.replacen("\t(segment", &(others.concat() + "\t(segment"), 1);
        let kicad = KiCad::from_env();
        let board = folder.join("a.kicad_pcb");
        let footprints = kicad.footprints(&board, &text, &["own:R"].into()).unwrap();
        let parts = [wanted("R9", "own:R", ["A", ""])];
        let placed = placed_board(&text).unwrap();
        let update = compare(&parts, &placed, &Wishes::default());
        let made = kicad.updated(&text, &parts, &placed, &update, &footprints);
        let made = board_sexp(&made.unwrap().text).unwrap();
        let part = children(&made)
            .iter()
            .rfind(|item| crate::net::head(item) == Some("footprint"));
        let texts = children(part.unwrap()).iter();
        let mut texts = texts.filter(|item| crate::net::atom_at(item, 1) == Some("Reference"));
        let own = texts.next().unwrap();
        assert_eq!(crate::net::atom_at(own, 2), Some("R9"));
        let at = crate::sexp_util::child(own, "at").unwrap();
        let place = [1, 2].map(|index| crate::net::atom_at(at, index).unwrap().to_string());
        (place.join(" "), !hidden(own))
    };
    let is = |place: &str, is_seen| (place.to_string(), is_seen);
    // On the front and not turned, `3 3` of the back is `3 -3`.
    assert_eq!(new(&[]), is("3 -3", true));
    let far = another("R2", "(at 30 20)", "(at 7 7 0)", true);
    let near = another("R3", "(at 40 20 45)", "(at 3 2.999999 45)", true);
    // Most hide it, and most have it at the same place, but not the same ones.
    assert_eq!(new(&[far.clone(), near]), is("3 -3", false));
    // One of two is not most.
    assert_eq!(new(&[far]), is("0 -2", true));
}

#[test]
fn an_empty_field_of_the_symbol_wins_over_the_library_and_the_old_part() {
    let field = |value: &str| {
        format!("(property \"Description\" \"{value}\" (at 0 0) (layer \"F.Fab\") (uuid \"d\"))")
    };
    let with =
        |text: &str, value: &str| text.replacen("(attr", &format!("{} (attr", field(value)), 1);
    let own = definition(with(LIBRARY, "of the library")).unwrap();
    let footprints = [("own:R".to_string(), FoundFootprint::Library(own))].into();
    let wishes = Wishes {
        refresh: ["R1".to_string()].into(),
        ..Wishes::default()
    };
    let mut part = wanted("R1", "own:R", ["A", ""]);
    part.fields = vec![("Description".into(), String::new())];
    let parts = [part];
    let board = with(BOARD, "of an old sheet");
    let placed = placed_board(&board).unwrap();
    let update = compare(&parts, &placed, &wishes);
    for footprints in [footprints, library()] {
        let made = KiCad::from_env().updated(&board, &parts, &placed, &update, &footprints);
        let made = made.unwrap();
        follows(&parts, &made.text);
        assert!(!made.text.contains("of the library"), "{}", made.text);
    }
}

#[test]
fn copper_of_a_net_that_is_gone_goes_when_it_is_asked_for() {
    let old =
        "\t(segment\n\t\t(start 5 5)\n\t\t(end 6 5)\n\t\t(net \"OLD\")\n\t\t(uuid \"o1\")\n\t)\n";
    let locked =
        "\t(via\n\t\t(at 6 5)\n\t\t(locked yes)\n\t\t(net \"OLD\")\n\t\t(uuid \"o2\")\n\t)\n";
    let zone = "\t(zone\n\t\t(net \"OLD\")\n\t\t(uuid \"o3\")\n\t)\n";
    let grouped = "\t(via\n\t\t(at 7 5)\n\t\t(net \"OLD\")\n\t\t(uuid \"o4\")\n\t)\n";
    let group = "\t(group \"\"\n\t\t(uuid \"g\")\n\t\t(members \"o4\")\n\t)\n";
    let board =
        |things: &[&str]| BOARD.replacen("\t(segment", &(things.concat() + "\t(segment"), 1);
    let text = board(&[old, locked, zone, grouped, group]);
    let placed = placed_board(&text).unwrap();
    let own = &placed.copper["OLD"];
    assert_eq!((own.free.join(" "), own.held), ("o1 o3".to_string(), 2));
    let parts = [wanted("R1", "own:R", ["A", ""])];
    let made = |wishes: Wishes| {
        let update = compare(&parts, &placed, &wishes);
        let made = KiCad::from_env().updated(&text, &parts, &placed, &update, &library());
        made.unwrap().text
    };
    assert_eq!(made(Wishes::default()), text);
    let wishes = Wishes {
        delete_copper: true,
        ..Wishes::default()
    };
    assert_eq!(made(wishes), board(&[locked, grouped, group]));
}

#[test]
fn an_extra_part_goes_when_it_is_asked_for() {
    let wishes = Wishes {
        delete_extra: true,
        ..Wishes::default()
    };
    let text = updated(&[], &wishes).text;
    let (from, to) = (
        BOARD.find("\n\t(footprint").unwrap(),
        BOARD.find("\n\t(segment").unwrap(),
    );
    assert_eq!(text, format!("{}{}", &BOARD[..from], &BOARD[to..]));
}

#[test]
fn a_footprint_is_found_in_a_library_or_on_the_board() {
    let folder = ScratchDir::new("update-libraries");
    fs::create_dir(folder.join("own.pretty")).unwrap();
    fs::write(folder.join("own.pretty/R2.kicad_mod"), LIBRARY).unwrap();
    let newer = LIBRARY.replace("20260206", "20990101");
    fs::write(folder.join("own.pretty/R3.kicad_mod"), newer).unwrap();
    let table = r#"(fp_lib_table (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/own.pretty")))"#;
    fs::write(folder.join("fp-lib-table"), table).unwrap();
    let ids = ["own:R", "own:R2", "own:R3", "gone:X"].into();
    let board = folder.join("a.kicad_pcb");
    let wiring = "(property \"Wiring\" \"to J1\" (at 0 0) (layer \"F.Fab\"))";
    let text = BOARD.replacen("(pad \"1\"", &format!("{wiring}\n\t\t(pad \"1\""), 1);
    let found = KiCad::from_env().footprints(&board, &text, &ids).unwrap();
    let pads = |own: &Definition| own.pads.iter().cloned().collect::<String>();
    let FoundFootprint::Library(own) = &found["own:R2"] else {
        panic!("{found:?}");
    };
    assert_eq!(pads(own), "12");
    let FoundFootprint::Board(own) = &found["own:R"] else {
        panic!("{found:?}");
    };
    // It was turned and on the back.
    assert!(
        own.text.contains("(at -1 0 0)") && own.text.contains("\"F.Mask\""),
        "{}",
        own.text
    );
    // What its symbol says is not of the footprint.
    assert!(!own.text.contains("Wiring"), "{}", own.text);
    assert!(matches!(&found["own:R3"], FoundFootprint::Missing(why) if why.contains("older")));
    assert!(matches!(&found["gone:X"], FoundFootprint::Missing(_)));
}

#[test]
fn a_board_with_numbered_nets_is_not_changed() {
    let old = BOARD.replacen("\t(layers", "\t(net 0 \"\")\n\t(layers", 1);
    let refused = placed_board(&old).unwrap_err().to_string();
    assert!(refused.contains("KiCad 9"), "{refused}");
}

/// A sheet names the files below it from its own folder.
#[test]
fn the_file_of_a_page_is_found_in_the_folder_of_its_sheet() {
    let folder = ScratchDir::new("update-pages");
    fs::create_dir(folder.join("sub")).unwrap();
    let sheet = |id: &str, inner: &str| {
        format!("(kicad_sch (version 20260101) (generator \"eeschema\") (uuid \"{id}\") (lib_symbols) {inner})")
    };
    let entry = |name: &str, file: &str| {
        format!(
            r#"(sheet (at 10 10) (size 10 10) (uuid "box-{name}")
              (property "Sheetname" "{name}" (at 10 9 0)) (property "Sheetfile" "{file}" (at 10 21 0)))"#
        )
    };
    for (file, text) in [
        ("a.kicad_sch", sheet("a", &entry("B", "sub/b.kicad_sch"))),
        ("sub/b.kicad_sch", sheet("b", &entry("C", "c.kicad_sch"))),
        ("sub/c.kicad_sch", sheet("c", "")),
    ] {
        fs::write(folder.join(file), text).unwrap();
    }
    let files = files_by_page(&read(&folder.join("a.kicad_sch")).unwrap());
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(
        files,
        [
            ("/", "a.kicad_sch"),
            ("/B/", "sub/b.kicad_sch"),
            ("/B/C/", "sub/c.kicad_sch"),
        ]
    );
}
