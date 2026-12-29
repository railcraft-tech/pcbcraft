use std::time::SystemTime;

use anyhow::Result;
use pcbcraft_domain::stackup::{Build, Line, Offer};

/// The stackups that a factory makes.
pub trait StackupCatalog {
    /// Thicknesses of finished boards for each number of copper layers.
    fn thicknesses(&self) -> Result<Vec<(usize, Vec<f64>)>>;

    /// Those for an order. Empty when the factory does not make such a board.
    fn list(&self, build: &Build) -> Result<Offers>;

    /// One by the name that `list` gives it.
    fn find(&self, name: &str) -> Result<Option<Offer>>;
}

#[derive(Debug, Clone)]
pub struct Offers {
    /// The one to propose first comes first.
    pub all: Vec<Offer>,
    /// When the factory said so. It may be some days ago.
    pub asked: SystemTime,
}

/// One cross-section. Without `ohms` the question is what its width gives, and
/// with them which width gives them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineQuestion {
    pub line: Line,
    pub ohms: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoundWidth {
    pub width_mm: f64,
    /// Of this width. Of a pair, between its tracks.
    pub ohms: f64,
    /// What the wave sees of the insulation and the air together.
    pub epsilon_eff: Option<f64>,
}

/// Says how wide a track has to be, or what a width gives.
pub trait ImpedanceCalculator {
    /// The permittivity that it takes for all insulation when nobody says
    /// otherwise. `None`: that of each sheet.
    fn epsilon(&self) -> Option<f64>;

    /// Why it cannot answer, before anything is asked.
    fn check(&self, question: &LineQuestion) -> Result<()>;

    /// An answer to each question, in their order. A question without an answer
    /// does not take the others with it. The outer error is for all of them.
    fn solve(&self, questions: &[LineQuestion]) -> Result<Vec<Result<FoundWidth>>>;

    /// What its model takes for granted.
    fn assumes(&self, line: &Line) -> Vec<String>;
}
