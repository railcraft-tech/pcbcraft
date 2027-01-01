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
    /// A fact is missing that somebody can write down, and the text of the finding
    /// says which.
    NoData,
    /// Something else went wrong, and the text of the finding says what.
    Error,
}

impl NoResult {
    pub fn missing(&self) -> Option<&ProgramMissing> {
        match self {
            Self::Missing(program) => Some(program),
            Self::NoData | Self::Error => None,
        }
    }

    /// Whether the next run has no result either, as long as nobody changes the
    /// project. Another program or a supplier may be there by then.
    pub fn is_lasting(&self) -> bool {
        matches!(self, Self::NoData)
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
