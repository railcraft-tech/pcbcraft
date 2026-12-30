use std::path::Path;
use std::time::Duration;

use pcbcraft_domain::field::openems::{Signal, Waves};
use pcbcraft_domain::field::Diffusion;

/// Where something flows from high to low: a current, heat, or the flux of an
/// electric field.
pub trait FieldSolver: Sync {
    /// The height at each node of the bricks.
    fn solve(&self, question: &Diffusion, limit: Duration) -> anyhow::Result<Vec<f64>>;
}

/// Waves along the copper of a board.
pub trait WaveSolver {
    /// The voltage and the current at each port. While it runs, `is_enough` gets
    /// what there is of them about once a second. When it says yes, the run ends
    /// there.
    fn run(
        &self,
        question: &Waves,
        limit: Duration,
        is_enough: &mut dyn FnMut(&[[Signal; 2]]) -> bool,
    ) -> anyhow::Result<WaveRun>;
}

#[derive(Debug, Clone, Default)]
pub struct WaveRun {
    pub signals: Vec<[Signal; 2]>,
    /// The energy has left the board. Otherwise somebody ended the run before,
    /// or it was over after the most steps.
    pub is_quiet: bool,
}

/// Files for a program that somebody else wrote.
#[derive(Debug, Clone, Default)]
pub struct RawCase {
    /// The input: a path, or the name of one of `files`.
    pub main: String,
    /// Name and text of files to write first.
    pub files: Vec<(String, String)>,
    /// More options of the program.
    pub options: Vec<String>,
}

/// What a program printed and left behind.
#[derive(Debug, Clone, Default)]
pub struct RawFiles {
    pub log: String,
    /// It ended without an error, as far as the program says.
    pub is_success: bool,
    /// What it wrote, without its input.
    pub files: Vec<RawFile>,
}

#[derive(Debug, Clone, Default)]
pub struct RawFile {
    /// Relative to the folder of the run.
    pub name: String,
    pub bytes: u64,
    /// All of a file that is text, not too long, and of a kind that is read here.
    pub text: Option<String>,
}

/// A program that takes its own input format.
pub trait RawProgram {
    /// Runs in `dir`, where it leaves its results.
    fn run_case(&self, case: &RawCase, dir: &Path, limit: Duration) -> anyhow::Result<RawFiles>;
}
