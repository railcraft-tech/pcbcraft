//! What a board file says beyond its shapes: the stackup, and zones without copper.

/// What KiCad and the fabs take when nobody says how thick a board is.
pub const USUAL_THICKNESS_MM: f64 = 1.6;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardFacts {
    /// Insulation between each copper layer and the next, front to back.
    /// Empty when the board has no stackup.
    pub dielectrics: Vec<Dielectric>,
    /// Copper zones of a net with no copper in the file: never filled, or filled
    /// to nothing.
    pub empty_zones: Vec<EmptyZone>,
    /// Of the finished board, if the file says so.
    pub thickness_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmptyZone {
    pub net: String,
    pub layers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dielectric {
    pub thickness_mm: f64,
    pub epsilon_r: Option<f64>,
}

impl BoardFacts {
    pub fn thickness(&self) -> f64 {
        self.thickness_mm.unwrap_or(USUAL_THICKNESS_MM)
    }

    /// Insulation between an outer copper layer and its neighbour.
    /// `None` for an inner layer, and without a stackup.
    pub fn under_outer(&self, layer: &str) -> Option<f64> {
        let found = match layer {
            "F.Cu" => self.dielectrics.first(),
            "B.Cu" => self.dielectrics.last(),
            _ => None,
        };
        found
            .map(|dielectric| dielectric.thickness_mm)
            .filter(|mm| *mm > 0.0)
    }
}
