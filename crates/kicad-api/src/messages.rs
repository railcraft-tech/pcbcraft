//! The message types that `build.rs` generates from `proto/`, one module per file.
#![allow(clippy::all)]

include!(concat!(env!("OUT_DIR"), "/messages/mod.rs"));
