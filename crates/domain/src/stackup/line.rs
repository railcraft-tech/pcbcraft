//! What a calculator has to know of a line: the track, and the way to its planes.

/// The tracks, as they are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub width: f64,
    /// Between the two tracks of a pair.
    pub gap: Option<f64>,
    /// To the ground beside the line, on both sides.
    pub ground_gap: Option<f64>,
}

/// Insulation, and the plane behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    pub mm: f64,
    pub epsilon: f64,
    /// Which copper layer, counted from the front.
    pub plane: usize,
}

/// The cross-section of a line that is the same all along.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub layer: usize,
    pub track: Track,
    pub copper_mm: f64,
    /// What the copper was made on. Its wide side lies there.
    pub base: Side,
    /// What was pressed over it. An outer layer has solder mask and air there.
    pub cover: Option<Side>,
}

impl Line {
    pub fn is_outer(&self) -> bool {
        self.cover.is_none()
    }

    pub fn is_pair(&self) -> bool {
        self.track.gap.is_some()
    }

    pub fn with_width(mut self, width: f64) -> Self {
        self.track.width = width;
        self
    }

    /// The same insulation on both sides.
    pub fn with_epsilon(mut self, epsilon: f64) -> Self {
        self.base.epsilon = epsilon;
        if let Some(cover) = &mut self.cover {
            cover.epsilon = epsilon;
        }
        self
    }

    /// The planes, the nearest first.
    pub fn planes(&self) -> Vec<Side> {
        let mut own: Vec<Side> = [Some(self.base), self.cover]
            .into_iter()
            .flatten()
            .collect();
        own.sort_by(|a, b| a.mm.total_cmp(&b.mm));
        own
    }
}
