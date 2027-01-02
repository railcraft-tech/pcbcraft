use pcbcraft_domain::geometry::{Point, Window};
use serde::Serialize;

use super::{NoResult, TestStatus};
use crate::geometry::round_mm;

/// One thing a test has to say about a board: the text for a person, and the
/// same as data, as far as the test knows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// `None` is the status of the line the finding is on.
    #[serde(skip)]
    pub status: Option<TestStatus>,
    /// Set when nothing was measured.
    #[serde(skip)]
    pub no_result: Option<NoResult>,
    #[serde(rename = "message")]
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// The second net, when the finding is about two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_net: Option<String>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pad: Option<String>,
    /// The second part, when the finding is about two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_ref: Option<String>,
    /// Whether the two parts are on the same side of the board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same_side: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Millimetres on the board, as every command prints a place; on the sheet
    /// for a schematic check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    /// The rectangle of the part that was measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Area>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// The unit of `value` and `limit`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<Repair>,
}

/// How a finding can be repaired, as the board is now. It is no part of what
/// the finding is remembered by, because every edit near it changes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Repair {
    #[serde(rename = "message")]
    pub text: String,
    /// Where something can go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
}

/// A rectangle on the board in millimetres, as every command prints one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

/// A value that was held against a limit and is on its right side. What is on
/// the wrong side is a [`Finding`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Held {
    /// Such as `VIN`, or `the energy in D1`.
    pub what: String,
    pub value: f64,
    #[serde(flatten)]
    pub limit: Limit,
    /// The unit of the value and of the limit.
    pub unit: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Limit {
    Min(f64),
    Max(f64),
}

impl Finding {
    pub fn new(status: TestStatus, text: impl Into<String>) -> Self {
        Self {
            status: Some(status),
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn net(mut self, net: &str) -> Self {
        self.net = Some(net.into());
        self
    }

    pub fn other_net(mut self, net: &str) -> Self {
        self.other_net = Some(net.into());
        self
    }

    pub fn part(mut self, reference: &str) -> Self {
        self.reference = Some(reference.into());
        self
    }

    pub fn pad(mut self, number: Option<&str>) -> Self {
        self.pad = number.filter(|number| !number.is_empty()).map(Into::into);
        self
    }

    pub fn other_part(mut self, reference: &str) -> Self {
        self.other_ref = Some(reference.into());
        self
    }

    pub fn same_side(mut self, same: Option<bool>) -> Self {
        self.same_side = same;
        self
    }

    pub fn on(mut self, layer: &str) -> Self {
        self.layer = Some(layer.into());
        self
    }

    pub fn at(mut self, point: Point) -> Self {
        self.at = Some([round_mm(point.x), round_mm(point.y)]);
        self
    }

    pub fn body(mut self, window: Window) -> Self {
        self.body = Some(Area {
            x_min: round_mm(window.x_min),
            x_max: round_mm(window.x_max),
            y_min: round_mm(window.y_min),
            y_max: round_mm(window.y_max),
        });
        self
    }

    pub fn no_result(mut self, why: impl Into<NoResult>) -> Self {
        self.no_result = Some(why.into());
        self
    }

    /// Whether a baseline can know it. Nobody knows what a test would have found
    /// that had no result for a reason that passes.
    pub fn is_comparable(&self) -> bool {
        self.no_result.as_ref().is_none_or(NoResult::is_lasting)
    }

    pub fn repair(mut self, repair: Option<Repair>) -> Self {
        self.repair = repair;
        self
    }

    /// The text for a person.
    pub fn told(&self) -> String {
        match &self.repair {
            Some(repair) => format!("{}; {}", self.text, repair.text),
            None => self.text.clone(),
        }
    }

    /// What was measured and what it is measured against. A value that is no
    /// number, such as the distance to something that is not there, is left out.
    pub fn measured(mut self, value: f64, limit: f64, unit: &'static str) -> Self {
        self.value = value.is_finite().then(|| round_mm(value));
        self.limit = limit.is_finite().then(|| round_mm(limit));
        self.unit = Some(unit);
        self
    }
}

/// A finding that is only text, with the status of its line.
impl From<String> for Finding {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for Finding {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}
