/// A program that is not there, or that this server must not use. Whoever needs
/// it has no result then, which is something else than a fault of the board.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{what}; {hint}")]
pub struct ProgramMissing {
    pub name: &'static str,
    pub what: String,
    /// What to do about it.
    pub hint: String,
}

/// Why a test could not find out what it is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoResult {
    Missing(ProgramMissing),
    /// Something else went wrong, and the text of the finding says what.
    Error,
}

impl NoResult {
    pub fn missing(&self) -> Option<&ProgramMissing> {
        match self {
            Self::Missing(program) => Some(program),
            Self::Error => None,
        }
    }
}

impl From<&anyhow::Error> for NoResult {
    fn from(err: &anyhow::Error) -> Self {
        let missing = err.downcast_ref::<ProgramMissing>();
        missing.map_or(Self::Error, Self::from)
    }
}

impl From<&ProgramMissing> for NoResult {
    fn from(missing: &ProgramMissing) -> Self {
        Self::Missing(missing.clone())
    }
}
