//! What in a footprint keeps KiCad's API from moving it.
//!
//! KiCad takes a moved footprint as a whole, and what its messages have no
//! place for is gone then. `apply` compares the board afterwards and undoes
//! that. This list says it before, so that nobody plans with such a part. It
//! was made by moving parts with every kind of content in KiCad 10.0.8 and
//! 11.0.0-rc1.

use pcbcraft_domain::geometry::Snag;

use crate::board_text::TRANSFORMS;
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, child_atom, child_number, is_locked};

/// `format` is that of the board file.
pub(super) fn of(footprint: &SExpr, format: f64) -> Vec<Snag> {
    // The messages of KiCad 11 have a place for them.
    let is_old = format < TRANSFORMS;
    let mut snags = Vec::new();
    let mut add = |found: bool, snag: Snag| {
        if found && !snags.contains(&snag) {
            snags.push(snag);
        }
    };
    for item in children(footprint) {
        match head(item) {
            Some("group") => add(true, Snag::Group),
            Some("dimension") => add(true, Snag::Dimension),
            Some("table") => add(true, Snag::Table),
            Some("component_classes") => add(true, Snag::ComponentClasses),
            Some("stackup") => add(true, Snag::Stackup),
            Some("image") => add(true, Snag::Picture),
            Some("zone") => {
                add(is_locked(item), Snag::LockedZone);
                let is_keepout = child(item, "keepout").is_some();
                add(is_keepout && has_own_fill(item), Snag::KeepoutFill);
            }
            Some("fp_text_box") => {
                add(true, Snag::TextBox);
                add(is_old && has_own_border(item), Snag::BoxBorder);
            }
            Some(kind) if kind.starts_with("fp_") => {
                let radius = child_number(item, "radius").unwrap_or(0.0);
                add(kind == "fp_rect" && radius > 0.0, Snag::RoundRectangle);
                let fill = child_atom(item, "fill").unwrap_or("no");
                let is_plain = matches!(fill, "no" | "yes" | "none" | "solid");
                add(is_old && !is_plain, Snag::HatchedDrawing);
            }
            _ => {}
        }
    }
    snags
}

/// Whether the settings for filling a zone are others than those of a new one.
/// What the file does not say is as in a new one.
fn has_own_fill(zone: &SExpr) -> bool {
    let differs =
        |item: &SExpr, name, usual| child_number(item, name).is_some_and(|own| own != usual);
    differs(zone, "min_thickness", 0.25)
        || child(zone, "connect_pads").is_some_and(|pads| atom_at(pads, 1).is_some())
        || child(zone, "fill").is_some_and(|fill| {
            differs(fill, "thermal_gap", 0.5)
                || differs(fill, "thermal_bridge_width", 0.5)
                || differs(fill, "island_removal_mode", 0.0)
                || child(fill, "mode").is_some()
        })
}

fn has_own_border(text_box: &SExpr) -> bool {
    child(text_box, "stroke").is_some_and(|line| {
        child_number(line, "width") != Some(0.1) || child_atom(line, "type") != Some("default")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::parse_sexp;

    const KICAD_10: f64 = 20_260_206.0;

    fn found(content: &str, format: f64) -> Vec<Snag> {
        let text = format!(r#"(footprint "R" (layer "F.Cu") (at 1 2) {content})"#);
        of(&parse_sexp(&text).unwrap(), format)
    }

    #[test]
    fn only_what_gets_lost_is_in_the_way() {
        let keepout =
            |more: &str| format!(r#"(zone (layer "F.Cu") (keepout (tracks not_allowed)) {more})"#);
        let usual = keepout(
            "(connect_pads (clearance 0)) (min_thickness 0.25) (fill (thermal_gap 0.5) \
             (thermal_bridge_width 0.5) (island_removal_mode 0))",
        );
        let text_box = |line: &str| format!(r#"(fp_text_box "a" (stroke {line}))"#);
        for (content, expected) in [
            (r#"(group "" (members "a"))"#, vec![Snag::Group]),
            (
                r#"(component_classes (class "a"))"#,
                vec![Snag::ComponentClasses],
            ),
            (&usual, vec![]),
            (&keepout("(min_thickness 0.254)"), vec![Snag::KeepoutFill]),
            (
                &keepout("(fill (thermal_gap 0.508))"),
                vec![Snag::KeepoutFill],
            ),
            (
                &keepout("(connect_pads yes (clearance 0))"),
                vec![Snag::KeepoutFill],
            ),
            (&keepout("(locked yes)"), vec![Snag::LockedZone]),
            // KiCad brings all of this back.
            (
                r#"(zone (net "A") (min_thickness 0.1) (fill yes (mode hatch)))"#,
                vec![],
            ),
            (r#"(net_tie_pad_groups "1,2")"#, vec![]),
            (&text_box("(width 0.1) (type default)"), vec![Snag::TextBox]),
            (
                &text_box("(width 0.15) (type solid)"),
                vec![Snag::TextBox, Snag::BoxBorder],
            ),
            (
                "(fp_rect (radius 0.2) (fill no))",
                vec![Snag::RoundRectangle],
            ),
            (
                "(fp_poly (fill hatch)) (fp_rect (fill hatch))",
                vec![Snag::HatchedDrawing],
            ),
            ("(fp_circle (fill yes)) (fp_line (start 0 0))", vec![]),
        ] {
            assert_eq!(found(content, KICAD_10), expected, "{content}");
        }
        assert_eq!(found("(fp_poly (fill hatch))", TRANSFORMS), []);
        let bordered = text_box("(width 0.15) (type solid)");
        assert_eq!(found(&bordered, TRANSFORMS), [Snag::TextBox]);
    }
}
