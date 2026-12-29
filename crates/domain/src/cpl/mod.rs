//! Correction of the KiCad position file for JLCPCB assembly.
//!
//! The rules come from the same table the kicad-jlcpcb-tools plugin
//! downloads: [`CORRECTIONS_URL`]. The bottom-side angle is mirrored, and the
//! offset is rotated in the footprint frame, the same way the plugin's
//! `fabrication.py` writes the CPL.

#![forbid(unsafe_code)]

mod correct;
mod db;
mod fit;
mod local;
mod placement;
mod table;

pub use correct::{correct, Placement, Report};
pub use db::{Database, Hit, MatchField, CORRECTIONS_URL};
pub use fit::{fit, Correction, Fit, Laid, Reason};
pub use local::LocalDb;
pub use table::{parse_bom, Cpl, PosFile};

/// CSV header folded for comparison: lowercase, with `_` and `-` read as a space.
pub(crate) fn header_key(name: &str) -> String {
    let mut out = String::new();
    let mut spaced = false;
    for c in name.trim().chars() {
        if c.is_whitespace() || c == '_' || c == '-' {
            spaced = !out.is_empty();
            continue;
        }
        if c == '#' {
            continue;
        }
        if spaced {
            out.push(' ');
            spaced = false;
        }
        for lower in c.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

pub(crate) fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Delimiter of the first non-empty line. A semicolon wins when there are more
/// of them than commas (a sheet saved by a European Excel).
pub(crate) fn delimiter(text: &str) -> u8 {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    if line.matches(';').count() > line.matches(',').count() {
        b';'
    } else {
        b','
    }
}

#[cfg(test)]
mod tests {
    use super::header_key;

    #[test]
    fn header_keys_match_the_plugin_aliases() {
        assert_eq!(header_key("Offset X"), "offset x");
        assert_eq!(header_key("offset_x"), "offset x");
        assert_eq!(header_key("LCSC Part #"), "lcsc part");
        assert_eq!(header_key("PosX"), "posx");
        assert_eq!(header_key("Mid X"), "mid x");
        assert_eq!(header_key("Footprint pattern"), "footprint pattern");
        assert_eq!(header_key("  Rotation "), "rotation");
    }
}
