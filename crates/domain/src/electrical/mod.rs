//! Local checks on two-terminal parts. No board geometry and no process.

mod network;
mod pole;
mod value;

pub use network::{
    divider_span, parallel_resistance, series_capacitance, series_resistance, tau_span,
    worst_delta, worst_power, Span,
};
pub use pole::{is_called_diode, is_diode, Pole};
pub use value::{
    band, format_si, is_bead_value, is_ceramic_capacitor, is_small_case, passive_kind,
    value_within, Kind, Tolerance,
};
