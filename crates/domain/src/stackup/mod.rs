//! The sheets that a board is pressed from, and the cross-section of a line on
//! them. Lengths are in millimetres.

mod line;
mod offer;

pub use line::{Line, Side, Track};
pub use offer::{Build, Offer, OUNCE_MM};

use thiserror::Error;

/// How a sheet comes to the press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    /// Hard already, with copper on both sides.
    Core,
    /// Flows in the press and glues the cores and foils together.
    Prepreg,
}

impl SheetKind {
    /// As KiCad writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Prepreg => "prepreg",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub kind: SheetKind,
    pub material: String,
    pub mm: f64,
    /// The relative permittivity.
    pub epsilon: f64,
}

/// Copper layers and what is between them, front to back.
#[derive(Debug, Clone, PartialEq)]
pub struct Stackup {
    pub name: String,
    copper_mm: Vec<f64>,
    /// One entry less than copper layers, each with at least one sheet.
    gaps: Vec<Vec<Sheet>>,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum StackupError {
    #[error("{0} has {1} copper layers and insulation in {2} places")]
    Layers(String, usize, usize),
    #[error("{0} has a sheet or a copper layer without a thickness or a permittivity")]
    Unknown(String),
    #[error("{name} has no layer {layer}, only {}", all.join(", "))]
    NoLayer {
        name: String,
        layer: String,
        all: Vec<String>,
    },
    #[error("{plane} is not {side} {layer}")]
    WrongSide {
        plane: String,
        side: &'static str,
        layer: String,
    },
    #[error("{0} is an outer layer, with nothing but air {1} it")]
    OnlyAir(String, &'static str),
}

/// KiCad's name of a copper layer, counted from the front.
pub fn layer_name(index: usize, count: usize) -> String {
    match index {
        0 => "F.Cu".into(),
        own if own + 1 == count => "B.Cu".into(),
        own => format!("In{own}.Cu"),
    }
}

impl Stackup {
    pub fn new(
        name: impl Into<String>,
        copper_mm: Vec<f64>,
        gaps: Vec<Vec<Sheet>>,
    ) -> Result<Self, StackupError> {
        let name = name.into();
        let filled = gaps.iter().filter(|sheets| !sheets.is_empty()).count();
        if copper_mm.len() < 2 || filled + 1 != copper_mm.len() || filled != gaps.len() {
            return Err(StackupError::Layers(name, copper_mm.len(), filled));
        }
        let is_length = |mm: f64| mm.is_finite() && mm > 0.0;
        let is_known = |own: &Sheet| is_length(own.mm) && own.epsilon >= 1.0;
        if !copper_mm.iter().all(|mm| is_length(*mm)) || !gaps.iter().flatten().all(is_known) {
            return Err(StackupError::Unknown(name));
        }
        Ok(Self {
            name,
            copper_mm,
            gaps,
        })
    }

    /// Of copper.
    pub fn layers(&self) -> usize {
        self.copper_mm.len()
    }

    pub fn layer_name(&self, index: usize) -> String {
        layer_name(index, self.layers())
    }

    pub fn layer(&self, name: &str) -> Result<usize, StackupError> {
        let all: Vec<String> = (0..self.layers()).map(|own| self.layer_name(own)).collect();
        let found = all.iter().position(|own| own.eq_ignore_ascii_case(name));
        found.ok_or_else(|| StackupError::NoLayer {
            name: self.name.clone(),
            layer: name.into(),
            all,
        })
    }

    pub fn copper_mm(&self, layer: usize) -> f64 {
        self.copper_mm[layer]
    }

    /// The sheets below a copper layer.
    pub fn sheets(&self, gap: usize) -> &[Sheet] {
        &self.gaps[gap]
    }

    /// Without solder mask.
    pub fn thickness_mm(&self) -> f64 {
        let sheets = self.gaps.iter().flatten().map(|own| own.mm);
        self.copper_mm.iter().sum::<f64>() + sheets.sum::<f64>()
    }

    /// Whether the copper on both sides was there before the press. A core
    /// between prepregs came without copper.
    fn is_core(&self, gap: usize) -> bool {
        matches!(&self.gaps[gap][..], [only] if only.kind == SheetKind::Core)
    }

    /// The way from a layer to another one. Copper layers on the way have no
    /// copper there, and resin in its place.
    fn between(&self, from: usize, to: usize, plane: usize) -> Side {
        let (upper, lower) = (from.min(to), from.max(to));
        let sheets = || self.gaps[upper..lower].iter().flatten();
        let mm: f64 = sheets().map(|own| own.mm).sum();
        // Sheets on top of each other are capacitors in series.
        let series: f64 = sheets().map(|own| own.mm / own.epsilon).sum();
        let copper: f64 = self.copper_mm[upper + 1..lower].iter().sum();
        Side {
            mm: mm + copper,
            epsilon: mm / series,
            plane,
        }
    }

    /// The cross-section of a line on a layer. Without `above` and `below` the
    /// planes are the next layers.
    pub fn line(
        &self,
        layer: usize,
        above: Option<usize>,
        below: Option<usize>,
        track: Track,
    ) -> Result<Line, StackupError> {
        let last = self.layers() - 1;
        let wrong = |plane, side| StackupError::WrongSide {
            plane: self.layer_name(plane),
            side,
            layer: self.layer_name(layer),
        };
        if let Some(plane) = above {
            if layer == 0 {
                return Err(StackupError::OnlyAir(self.layer_name(layer), "above"));
            }
            if plane >= layer {
                return Err(wrong(plane, "above"));
            }
        }
        if let Some(plane) = below {
            if layer == last {
                return Err(StackupError::OnlyAir(self.layer_name(layer), "below"));
            }
            if plane <= layer {
                return Err(wrong(plane, "below"));
            }
        }
        let up = (layer > 0).then(|| {
            let plane = above.unwrap_or(layer - 1);
            self.between(plane, layer, plane)
        });
        let down = (layer < last).then(|| {
            let plane = below.unwrap_or(layer + 1);
            self.between(layer, plane, plane)
        });
        let (base, cover) = match (up, down) {
            (Some(up), Some(down)) => {
                let is_on_core_below = match (self.is_core(layer - 1), self.is_core(layer)) {
                    (above, below) if above != below => below,
                    // A foil between two prepregs lies on the side of the middle.
                    _ => 2 * layer < last,
                };
                match is_on_core_below {
                    true => (down, Some(up)),
                    false => (up, Some(down)),
                }
            }
            (Some(own), None) | (None, Some(own)) => (own, None),
            (None, None) => unreachable!("a stackup has two copper layers at least"),
        };
        Ok(Line {
            layer,
            track,
            copper_mm: self.copper_mm[layer],
            base,
            cover,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sheet(kind: SheetKind, material: &str, mm: f64, epsilon: f64) -> Sheet {
        Sheet {
            kind,
            material: material.into(),
            mm,
            epsilon,
        }
    }

    fn six() -> Stackup {
        let prepreg = |mm, epsilon| vec![sheet(SheetKind::Prepreg, "p", mm, epsilon)];
        let core = || vec![sheet(SheetKind::Core, "c", 0.55, 4.41)];
        Stackup::new(
            "six",
            vec![0.035, 0.0152, 0.0152, 0.0152, 0.0152, 0.035],
            vec![
                prepreg(0.0994, 4.1),
                core(),
                prepreg(0.1088, 4.16),
                core(),
                prepreg(0.0994, 4.1),
            ],
        )
        .unwrap()
    }

    const TRACK: Track = Track {
        width: 0.1,
        gap: None,
        ground_gap: None,
    };

    #[test]
    fn a_line_lies_on_its_core_and_has_a_cover_inside() {
        let own = six();
        let at = |layer: &str| {
            let line = own.line(own.layer(layer).unwrap(), None, None, TRACK);
            let line = line.unwrap();
            let cover = line.cover.map(|side| (side.mm, side.plane));
            (line.base.mm, line.base.plane, cover)
        };
        assert_eq!(at("F.Cu"), (0.0994, 1, None));
        assert_eq!(at("In1.Cu"), (0.55, 2, Some((0.0994, 0))));
        assert_eq!(at("In2.Cu"), (0.55, 1, Some((0.1088, 3))));
        assert_eq!(at("In3.Cu"), (0.55, 4, Some((0.1088, 2))));
        assert_eq!(at("B.Cu"), (0.0994, 4, None));
        assert!((own.thickness_mm() - 1.5384).abs() < 1e-9);
    }

    #[test]
    fn a_plane_further_away_counts_all_on_the_way() {
        let own = six();
        let line = own.line(0, None, Some(2), TRACK).unwrap();
        assert!((line.base.mm - (0.0994 + 0.0152 + 0.55)).abs() < 1e-9);
        let series = (0.0994 + 0.55) / (0.0994 / 4.1 + 0.55 / 4.41);
        assert!((line.base.epsilon - series).abs() < 1e-9);
        assert_eq!(line.base.plane, 2);
    }

    #[test]
    fn planes_have_to_be_on_their_side() {
        let own = six();
        let told = |layer, above, below| {
            let line = own.line(layer, above, below, TRACK);
            line.unwrap_err().to_string()
        };
        assert_eq!(told(2, Some(3), None), "In3.Cu is not above In2.Cu");
        assert_eq!(told(2, None, Some(2)), "In2.Cu is not below In2.Cu");
        assert!(told(0, Some(1), None).contains("nothing but air above"));
        let missing = own.layer("In9.Cu").unwrap_err().to_string();
        assert!(missing.contains("only F.Cu, In1.Cu"), "{missing}");
        assert_eq!(own.layer("in2.cu"), Ok(2));
    }

    #[test]
    fn a_stackup_without_all_of_its_sheets_is_none() {
        let core = |mm, epsilon| vec![sheet(SheetKind::Core, "c", mm, epsilon)];
        let new = |copper, gaps| Stackup::new("x", copper, gaps);
        assert!(new(vec![0.035, 0.035], vec![core(1.5, 4.4)]).is_ok());
        assert!(new(vec![0.035, 0.035], vec![core(1.5, 0.0)]).is_err());
        assert!(new(vec![0.035, 0.0, 0.035], vec![core(1.5, 4.0); 2]).is_err());
        assert!(new(vec![0.035, 0.035], vec![Vec::new()]).is_err());
        assert!(new(vec![0.035], Vec::new()).is_err());
    }
}
