//! The text of a board as s-expressions. KiCad 11 says a few things in another
//! way than KiCad 10. They are brought to the way of KiCad 10 here, so nobody
//! else has to know both.

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::geometry::{rotate_point, Point};

use crate::net::{head, parse_sexp, SExpr};
use crate::sexp_util::{child, child_atom, child_number, number_at, property, xy_child};

/// Since this format a footprint has `(transform ...)` in place of `(at ...)`,
/// and the areas and points in it are relative to it.
pub(crate) const TRANSFORMS: f64 = 20_260_616.0;
/// Since this one a bold text has a thicker line than its file says.
const BOLD_LINES: f64 = 20_260_826.0;
const BOLDER: f64 = 1.6;

/// A board file, or the text of an open board.
pub(crate) fn board_sexp(text: &str) -> Result<SExpr> {
    let mut board = parse_sexp(text).context("board s-expression")?;
    ensure!(
        head(&board) == Some("kicad_pcb"),
        "expected a kicad_pcb file"
    );
    let format = child_number(&board, "version").unwrap_or(0.0);
    if format < TRANSFORMS {
        return Ok(board);
    }
    for item in parts(&mut board) {
        if head(item) == Some("footprint") {
            place(item)?;
        }
        if format >= BOLD_LINES {
            embolden(item);
        }
    }
    Ok(board)
}

/// `(at x y angle)` for `(transform (translate x y) (rotate angle) (scale x y))`.
fn place(footprint: &mut SExpr) -> Result<()> {
    let Some(transform) = child(footprint, "transform") else {
        return Ok(());
    };
    let name = || property(footprint, "Reference").unwrap_or_default();
    let scale = child(transform, "scale");
    let mut scale = (1..3).filter_map(|axis| number_at(scale?, axis));
    ensure!(
        scale.all(|by| by == 1.0),
        "the footprint {} is scaled, which pcbcraft cannot read yet",
        name()
    );
    let at = xy_child(transform, "translate");
    let at = at.with_context(|| format!("the footprint {} has no position", name()))?;
    let angle = child_number(transform, "rotate").unwrap_or(0.0);
    let on_board = |local| rotate_point(local, at, -angle);
    for part in parts(footprint) {
        match head(part) {
            Some("transform") => *part = form("at", &[at.x, at.y, angle]),
            Some("zone" | "point") => *part = moved(part, &on_board),
            _ => {}
        }
    }
    Ok(())
}

/// An item with every corner and point in it at another place.
pub(crate) fn moved(item: &SExpr, way: &impl Fn(Point) -> Point) -> SExpr {
    let SExpr::List(parts) = item else {
        return item.clone();
    };
    match (head(item), parts.len()) {
        (Some(name @ ("xy" | "start" | "mid" | "end" | "at")), 3) => {
            let corner = [1, 2].map(|axis| number_at(item, axis));
            let [Some(x), Some(y)] = corner else {
                return item.clone();
            };
            let place = way(Point::new(x, y));
            form(name, &[place.x, place.y])
        }
        _ => SExpr::List(parts.iter().map(|part| moved(part, way)).collect()),
    }
}

/// The line of a bold text as thick as it is drawn. Only KiCad's own font has
/// lines.
fn embolden(item: &mut SExpr) {
    match head(item) {
        Some("footprint") => parts(item).iter_mut().for_each(embolden),
        Some("gr_text" | "fp_text" | "property") => {
            let mut effects = parts(item).iter_mut();
            let effects = effects.find(|part| head(part) == Some("effects"));
            let mut font = effects.into_iter().flat_map(parts);
            let Some(font) = font.find(|part| head(part) == Some("font")) else {
                return;
            };
            if child_atom(font, "bold") != Some("yes") || child(font, "face").is_some() {
                return;
            }
            for part in parts(font) {
                if head(part) == Some("thickness") {
                    let thickness = number_at(part, 1).unwrap_or(0.0);
                    *part = form("thickness", &[thickness * BOLDER]);
                }
            }
        }
        _ => {}
    }
}

fn parts(item: &mut SExpr) -> &mut [SExpr] {
    match item {
        SExpr::List(parts) => parts,
        SExpr::Atom(_) => &mut [],
    }
}

/// `(name 1 2)`.
fn form(name: &str, numbers: &[f64]) -> SExpr {
    let numbers = numbers.iter().map(|number| number.to_string());
    let words = std::iter::once(name.to_string()).chain(numbers);
    SExpr::List(words.map(SExpr::Atom).collect())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use pcbcraft_domain::geometry::{outline_window, Shape};

    use super::*;
    use crate::geometry::parse_board;
    use crate::net::children;
    use crate::scratch::ScratchDir;
    use crate::KiCadCli;

    /// A part on the back that is turned, with a keepout, a point, and a bold
    /// text, as KiCad 10 and KiCad 11 write it.
    const IN_BOTH: [&str; 2] = [
        r#"(kicad_pcb (version 20260206) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (footprint "R" (layer "B.Cu") (at 10 20 90)
            (property "Reference" "R1" (at 0 -2 90) (layer "B.SilkS")
              (effects (font (size 1 1) (thickness 0.24) (bold yes))))
            (pad "1" smd rect (at -1 0 90) (size 1 2) (layers "B.Cu") (net "A"))
            (point (at 11 18) (size 1))
            (zone (layer "B.Cu") (keepout (tracks not_allowed))
              (polygon (pts (xy 10 20) (xy 10 18) (arc (start 12 18) (mid 13 19) (end 12 20))))))
          (gr_text "bold" (at 5 5) (layer "F.SilkS")
            (effects (font (face "Sans") (size 1 1) (thickness 0.2) (bold yes)))))"#,
        r#"(kicad_pcb (version 20261031) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (footprint "R" (layer "B.Cu") (transform (translate 10 20) (rotate 90) (scale 1 1))
            (property "Reference" "R1" (at 0 -2 90) (layer "B.SilkS")
              (effects (font (size 1 1) (thickness 0.15) (bold yes))))
            (pad "1" smd rect (at -1 0 90) (size 1 2) (layers "B.Cu") (net "A"))
            (point (at 2 1) (size 1))
            (zone (layer "B.Cu") (keepout (tracks not_allowed))
              (polygon (pts (xy 0 0) (xy 2 0) (arc (start 2 2) (mid 1 3) (end 0 2))))))
          (gr_text "bold" (at 5 5) (layer "F.SilkS")
            (effects (font (face "Sans") (size 1 1) (thickness 0.2) (bold yes)))))"#,
    ];

    #[test]
    fn both_ways_say_the_same() {
        let [old, new] = IN_BOTH.map(|text| board_sexp(text).unwrap());
        for (old, new) in children(&old).iter().zip(children(&new)).skip(2) {
            assert_eq!(old, new);
        }
        let [old, new] = IN_BOTH.map(|text| parse_board(text).unwrap());
        assert_eq!(old.footprints, new.footprints);
        assert_eq!(old.shapes, new.shapes);
        assert_eq!(new.footprints[0].at, Point::new(10.0, 20.0));
    }

    #[test]
    fn a_scaled_part_is_not_read_as_if_it_were_not() {
        let scaled = IN_BOTH[1].replace("(scale 1 1)", "(scale 2 2)");
        let err = board_sexp(&scaled).unwrap_err().to_string();
        assert!(err.contains("the footprint R1 is scaled"), "{err}");
    }

    fn near(one: f64, other: f64) -> bool {
        (one - other).abs() < 1e-4
    }

    fn alike(one: &Shape, other: &Shape) -> bool {
        let words = |own: &Shape| {
            let own = own.clone();
            // An older file gives a keepout the net without a name.
            let net = own.net.filter(|net| !net.is_empty());
            (own.source, own.layer, own.reference, own.pad, net)
        };
        let sizes = |own: &Shape| {
            let window = outline_window(&own.occupied);
            let sizes = [own.width, own.drill_length_mm, own.text_height_mm];
            let [a, b, c] = sizes.map(|size| size.unwrap_or(-1.0));
            [
                a,
                b,
                c,
                own.mask_expansion_mm,
                window.x_min,
                window.x_max,
                window.y_min,
                window.y_max,
            ]
        };
        let mut sizes = sizes(one).into_iter().zip(sizes(other));
        words(one) == words(other) && sizes.all(|(one, other)| near(one, other))
    }

    /// The demo boards are in the formats of several versions.
    #[test]
    #[ignore = "runs the installed kicad-cli on its demo boards, about 30 s of CPU"]
    fn the_installed_kicad_saves_boards_that_read_as_before() {
        let folders = std::fs::read_dir("/usr/share/kicad/demos").expect("KiCad's demo projects");
        let files = folders.flat_map(|folder| std::fs::read_dir(folder.unwrap().path()));
        let files = files.flatten().map(|file| file.unwrap().path());
        let is_board = |file: &PathBuf| {
            let small = file.metadata().is_ok_and(|data| data.len() < 7_000_000);
            small && file.extension().is_some_and(|end| end == "kicad_pcb")
        };
        let boards: Vec<PathBuf> = files.filter(is_board).collect();
        assert!(boards.len() > 10);
        for file in boards {
            let folder = ScratchDir::new("board-format");
            let copy = folder.join("copy.kicad_pcb");
            std::fs::copy(&file, &copy).unwrap();
            let upgrade = ["pcb", "upgrade", "--force", &copy.display().to_string()];
            let upgrade: Vec<String> = upgrade.iter().map(|word| word.to_string()).collect();
            KiCadCli::from_env().run(&upgrade).unwrap();
            let read = |file: &Path| {
                let mut board = parse_board(&std::fs::read_to_string(file).unwrap()).unwrap();
                // KiCad drops those that the board does not have.
                let is_own = |shape: &Shape| shape.layer.starts_with("User.");
                board.shapes.retain(|shape| !is_own(shape));
                board
            };
            let (old, new) = (read(&file), read(&copy));
            println!("{}: {} shapes", file.display(), old.shapes.len());
            assert_eq!(old.footprints.len(), new.footprints.len());
            for (old, new) in old.footprints.iter().zip(&new.footprints) {
                assert_eq!((&old.reference, old.back), (&new.reference, new.back));
                let turn = (old.rotation - new.rotation).rem_euclid(360.0);
                let is_there = near(old.at.x, new.at.x) && near(old.at.y, new.at.y);
                assert!(is_there && near(turn, 0.0), "{old:?} is {new:?}");
            }
            let mut left: Vec<&Shape> = new.shapes.iter().collect();
            for shape in &old.shapes {
                let place = left.iter().position(|other| alike(shape, other));
                let place = place.unwrap_or_else(|| panic!("it has not {shape:?}"));
                left.remove(place);
            }
            assert!(left.is_empty(), "it has also {:?}", left[0]);
        }
    }
}
