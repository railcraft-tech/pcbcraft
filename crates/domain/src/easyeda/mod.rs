//! EasyEDA footprint documents, in millimetres on the axes of a KiCad footprint.

mod arc;
mod convert;
mod path;
mod place;

pub use convert::{
    convert, Arc, Circle, Drill, EasyedaError, Label, Layer, LibraryFootprint, ModelSpec, Pad,
    PadKind, PadShape, PinNames, Poly, Segment,
};
pub use place::{place_model, ModelPlacement};

/// Whether this is the name that EasyEDA gives the footprint of a package: it has the
/// size of the body, as in `DFN-3L_L1.0-W0.6-P0.65-BR`. KiCad writes sizes in another
/// way, `SOT-563_1.6x1.2mm`.
pub fn is_package_name(footprint: &str) -> bool {
    footprint.match_indices("_L").any(|(at, mark)| {
        let length = &footprint[at + mark.len()..];
        let rest = length.trim_start_matches(|own: char| own.is_ascii_digit() || own == '.');
        let width = rest.strip_prefix("-W");
        rest.len() < length.len()
            && width.is_some_and(|width| width.starts_with(|own: char| own.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::is_package_name;

    #[test]
    fn a_package_of_easyeda_is_known_by_the_sizes_in_its_name() {
        for name in [
            "DFN-3L_L1.0-W0.6-P0.65-BR",
            "SOIC-8_L4.9-W3.9-P1.27-LS6.0-BL",
            "IND-SMD_L2.5-W2.0-VLS252012CX-150M",
        ] {
            assert!(is_package_name(name), "{name}");
        }
        for name in [
            "DFN-8-1EP_3x3mm_P0.5mm",
            "C_Rect_L7.0mm_W2.0mm_P5.00mm",
            "L_1210_3225Metric",
            "Fuse_Littelfuse-LVR100",
            "X_L-W2",
        ] {
            assert!(!is_package_name(name), "{name}");
        }
    }
}
