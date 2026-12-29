//! Stackups as a factory offers them.

use super::Stackup;

/// What an order says before the stackup is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Build {
    /// Of copper.
    pub layers: usize,
    /// Of the finished board.
    pub thickness_mm: f64,
    /// Copper outside, in ounces per square foot.
    pub outer_oz: f64,
    /// Copper inside. Two layers have none.
    pub inner_oz: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub stackup: Stackup,
    pub build: Build,
    /// What the factory takes when the order names none.
    pub is_default: bool,
    /// It costs more than others. `None` when the factory does not say.
    pub has_extra_fee: Option<bool>,
    /// Something the factory says about it, such as that orders are refused.
    pub note: Option<String>,
}

/// An ounce of copper on a square foot.
pub const OUNCE_MM: f64 = 0.035;

impl Offer {
    /// Whether to propose it to somebody who has not asked for it by name.
    pub fn is_plain(&self) -> bool {
        self.has_extra_fee != Some(true) && self.note.is_none()
    }
}
