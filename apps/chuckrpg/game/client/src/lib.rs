//! The browser's end of a zone: prediction, and the wire.

pub mod predict;
mod web;

pub use predict::{Hands, Heard, Predictor, Thing};
