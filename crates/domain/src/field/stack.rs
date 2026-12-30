//! The layers of a board as heights.

use thiserror::Error;

use crate::geometry::{BoardFacts, BoardGeometry, USUAL_THICKNESS_MM};
use crate::stackup::{Line, Sheet, SheetKind, Stackup, StackupError};

/// The relative permittivity of air.
pub const AIR: f64 = 1.0;
/// Solder mask on flat copper.
pub const MASK_MM: f64 = 0.0152;
/// On the insulation beside the copper, where it flows together.
pub const MASK_BESIDE_MM: f64 = 0.0254;
const MASK_EPSILON: f64 = 3.8;
/// FR4, when the stackup does not say.
const FR4_EPSILON: f64 = 4.4;
const OUTER_MM: f64 = 0.035;
const INNER_MM: f64 = 0.0175;

#[derive(Debug, Clone, PartialEq)]
pub struct CopperLayer {
    pub name: String,
    pub bottom: f64,
    pub top: f64,
}

impl CopperLayer {
    pub fn thickness(&self) -> f64 {
        self.top - self.bottom
    }
}

/// What is between two copper layers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slab {
    pub bottom: f64,
    pub top: f64,
    pub epsilon: f64,
}

/// Front to back, so that the first layer is the highest.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub copper: Vec<CopperLayer>,
    pub slabs: Vec<Slab>,
    /// What the board file does not say.
    pub assumed: Vec<String>,
    /// The file says how far the layers are apart.
    pub has_heights: bool,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum StackError {
    #[error("the board has no copper layers")]
    NoCopper,
    #[error("the board file has no stackup, so nothing says how far the layers are apart. Set it with stackup_apply, or in KiCad's Board Setup under Physical Stackup, and save the board")]
    NoStackup,
}

impl Stack {
    pub fn of(board: &BoardGeometry, facts: &BoardFacts) -> Result<Self, StackError> {
        let count = board.copper_layers.len();
        if count == 0 {
            return Err(StackError::NoCopper);
        }
        let mut assumed = Vec::new();
        let outer = board.outer_copper_mm.unwrap_or_else(|| {
            assumed.push(format!("outer copper of {OUTER_MM} mm"));
            OUTER_MM
        });
        let inner = board.inner_copper_mm.unwrap_or(INNER_MM);
        if count > 2 && board.inner_copper_mm.is_none() {
            assumed.push(format!("inner copper of {INNER_MM} mm"));
        }
        let gaps = count - 1;
        let is_known = facts.dielectrics.len() == gaps
            && facts.dielectrics.iter().all(|own| own.thickness_mm > 0.0);
        let copper_mm = 2.0 * outer + count.saturating_sub(2) as f64 * inner;
        let slabs: Vec<(f64, f64)> = if is_known {
            let unknown = facts.dielectrics.iter().any(|own| own.epsilon_r.is_none());
            if unknown {
                assumed.push(format!("insulation with a permittivity of {FR4_EPSILON}"));
            }
            let own = facts.dielectrics.iter();
            own.map(|own| (own.thickness_mm, own.epsilon_r.unwrap_or(FR4_EPSILON)))
                .collect()
        } else {
            assumed.push(format!(
                "a board of {USUAL_THICKNESS_MM} mm FR4 with a permittivity of {FR4_EPSILON}, because the file has no stackup"
            ));
            let each = (USUAL_THICKNESS_MM - copper_mm) / gaps.max(1) as f64;
            vec![(each, FR4_EPSILON); gaps]
        };
        let mut z = copper_mm + slabs.iter().map(|own| own.0).sum::<f64>();
        let mut own = Self {
            copper: Vec::new(),
            slabs: Vec::new(),
            assumed,
            has_heights: is_known,
        };
        for (index, name) in board.copper_layers.iter().enumerate() {
            let is_outer = index == 0 || index + 1 == count;
            let bottom = z - if is_outer { outer } else { inner };
            own.copper.push(CopperLayer {
                name: name.clone(),
                bottom,
                top: z,
            });
            z = bottom;
            if let Some((thickness, epsilon)) = slabs.get(index) {
                own.slabs.push(Slab {
                    bottom: z - thickness,
                    top: z,
                    epsilon: *epsilon,
                });
                z -= thickness;
            }
        }
        Ok(own)
    }

    /// The layers that a line sees, and which one it is on.
    pub(super) fn of_line(line: &Line) -> (Self, usize) {
        // From the front to the back: cover, line, base.
        let sides = [line.cover, Some(line.base)];
        let mut own = Self {
            copper: Vec::new(),
            slabs: Vec::new(),
            assumed: Vec::new(),
            has_heights: true,
        };
        let heights = sides.iter().flatten().map(|side| side.mm);
        let count = heights.clone().count() + 1;
        let mut z = heights.sum::<f64>() + count as f64 * line.copper_mm;
        for index in 0..count {
            let bottom = z - line.copper_mm;
            own.copper.push(CopperLayer {
                name: String::new(),
                bottom,
                top: z,
            });
            z = bottom;
            if let Some(side) = sides.iter().flatten().nth(index) {
                own.slabs.push(Slab {
                    bottom: z - side.mm,
                    top: z,
                    epsilon: side.epsilon,
                });
                z -= side.mm;
            }
        }
        (own, count - 2)
    }

    /// The same as sheets. The file of a board does not always say which of
    /// them are cores, so they are where most factories have them: below every
    /// second copper layer.
    pub fn sheets(&self, name: &str) -> Result<Stackup, StackupError> {
        let copper = self.copper.iter().map(CopperLayer::thickness).collect();
        let is_core = |gap: usize| self.slabs.len() == 1 || gap % 2 == 1;
        let gaps = self.slabs.iter().enumerate().map(|(gap, slab)| {
            vec![Sheet {
                kind: match is_core(gap) {
                    true => SheetKind::Core,
                    false => SheetKind::Prepreg,
                },
                material: "FR4".into(),
                mm: slab.top - slab.bottom,
                epsilon: slab.epsilon,
            }]
        });
        Stackup::new(name, copper, gaps.collect())
    }

    /// Fails for a stack that is only a guess where the heights decide. With two
    /// layers there is only one height, and most boards have the same.
    pub fn known(self) -> Result<Self, StackError> {
        match self.has_heights || self.copper.len() <= 2 {
            true => Ok(self),
            false => Err(StackError::NoStackup),
        }
    }

    pub fn layer(&self, name: &str) -> Option<usize> {
        self.copper.iter().position(|own| own.name == name)
    }

    /// The height of the front of the board.
    pub fn top(&self) -> f64 {
        self.copper[0].top
    }

    /// What is beside the copper of an inner layer: resin of both neighbours.
    pub fn beside(&self, layer: usize) -> f64 {
        let above = layer.checked_sub(1).and_then(|own| self.slabs.get(own));
        match (above, self.slabs.get(layer)) {
            (Some(above), Some(below)) => (above.epsilon + below.epsilon) / 2.0,
            _ => MASK_EPSILON,
        }
    }

    /// The same insulation with copper that has no thickness.
    pub fn flat(&self) -> Self {
        let mut own = self.clone();
        let mut z: f64 = self.slabs.iter().map(|slab| slab.top - slab.bottom).sum();
        for (index, layer) in own.copper.iter_mut().enumerate() {
            (layer.bottom, layer.top) = (z, z);
            if let Some(slab) = own.slabs.get_mut(index) {
                let thickness = slab.top - slab.bottom;
                (slab.bottom, slab.top) = (z - thickness, z);
                z -= thickness;
            }
        }
        own
    }

    /// Of the solder mask.
    pub fn mask(&self) -> f64 {
        MASK_EPSILON
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Dielectric;

    fn board(layers: &[&str]) -> BoardGeometry {
        BoardGeometry {
            copper_layers: layers.iter().map(|own| own.to_string()).collect(),
            outer_copper_mm: Some(0.035),
            inner_copper_mm: Some(0.015),
            ..BoardGeometry::default()
        }
    }

    fn insulation(thickness_mm: f64, epsilon_r: Option<f64>) -> Dielectric {
        Dielectric {
            thickness_mm,
            epsilon_r,
        }
    }

    #[test]
    fn heights_add_up_from_the_back() {
        let facts = BoardFacts {
            dielectrics: vec![
                insulation(0.1, Some(4.1)),
                insulation(1.2, None),
                insulation(0.1, Some(4.1)),
            ],
            ..BoardFacts::default()
        };
        let own = Stack::of(&board(&["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"]), &facts).unwrap();
        assert!((own.top() - 1.5).abs() < 1e-9, "{own:?}");
        assert!(own.copper[3].bottom.abs() < 1e-9);
        assert!((own.copper[1].thickness() - 0.015).abs() < 1e-9);
        assert!((own.slabs[0].top - own.copper[0].bottom).abs() < 1e-9);
        assert!((own.beside(1) - 4.25).abs() < 1e-9);
        let flat = own.flat();
        assert!((flat.top() - 1.4).abs() < 1e-9, "{flat:?}");
        assert!(flat.copper[3].top.abs() < 1e-9);
        assert_eq!(own.assumed.len(), 1, "{:?}", own.assumed);
        assert!(own.known().is_ok());
    }

    #[test]
    fn without_a_stackup_only_two_layers_are_known() {
        let none = BoardFacts::default();
        let two = Stack::of(&board(&["F.Cu", "B.Cu"]), &none).unwrap();
        assert!((two.top() - 1.6).abs() < 1e-9);
        assert!(two.known().is_ok());
        let four = Stack::of(&board(&["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"]), &none).unwrap();
        assert_eq!(four.known().unwrap_err(), StackError::NoStackup);
        assert_eq!(Stack::of(&board(&[]), &none), Err(StackError::NoCopper));
    }
}
