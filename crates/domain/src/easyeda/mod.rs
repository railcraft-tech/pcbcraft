//! EasyEDA footprint documents, in millimetres on the axes of a KiCad footprint.

mod arc;
mod convert;
mod path;
mod place;

pub use convert::{
    convert, Arc, Circle, Drill, EasyedaError, Label, Layer, LibraryFootprint, ModelSpec, Pad,
    PadKind, PadShape, PinNames, Poly, Segment,
};
pub use place::{place_model, ModelPlacement};
