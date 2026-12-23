//! The papers that KiCad has names for.

use super::place::Spot;

/// Sizes in millimetres, with the long side across.
const PAPERS: [(&str, f64, f64); 14] = [
    ("A5", 210.0, 148.0),
    ("A4", 297.0, 210.0),
    ("A3", 420.0, 297.0),
    ("A2", 594.0, 420.0),
    ("A1", 841.0, 594.0),
    ("A0", 1189.0, 841.0),
    ("A", 279.4, 215.9),
    ("B", 431.8, 279.4),
    ("C", 558.8, 431.8),
    ("D", 863.6, 558.8),
    ("E", 1117.6, 863.6),
    ("USLetter", 279.4, 215.9),
    ("USLegal", 355.6, 215.9),
    ("USLedger", 431.8, 279.4),
];

/// The papers that a new sheet can get, the smallest first.
pub(super) const USUAL: [&str; 5] = ["A4", "A3", "A2", "A1", "A0"];

/// The names of all papers.
pub fn paper_names() -> Vec<&'static str> {
    PAPERS.iter().map(|(name, ..)| *name).collect()
}

/// The size of a paper, with its long side across or up.
pub fn paper_size(name: &str, is_portrait: bool) -> Option<Spot> {
    let (_, width, height) = PAPERS.into_iter().find(|(paper, ..)| *paper == name)?;
    Some(if is_portrait {
        Spot::from_mm(height, width)
    } else {
        Spot::from_mm(width, height)
    })
}

/// The name of a paper size, and whether its long side goes up.
pub fn paper_name(size: Spot) -> Option<(&'static str, bool)> {
    PAPERS.into_iter().find_map(|(name, width, height)| {
        let across = Spot::from_mm(width, height);
        let is_portrait = size == Spot::new(across.y, across.x);
        (size == across || is_portrait).then_some((name, is_portrait))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_the_name_that_it_came_from() {
        for name in USUAL {
            for is_portrait in [false, true] {
                let size = paper_size(name, is_portrait).unwrap();
                assert_eq!(paper_name(size), Some((name, is_portrait)));
            }
        }
        assert_eq!(paper_size("A7", false), None);
        assert_eq!(paper_name(Spot::from_mm(100.0, 100.0)), None);
    }
}
