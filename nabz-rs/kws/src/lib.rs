//! Keyword spotting of the Nabaztag: a closed list of words recognised on
//! the rabbit itself (Pi Zero, ARMv6), by a small convolutional network run
//! by tract (pure Rust).
//!
//! The features are computed by this crate both for training (`nabz-kws
//! dataset`, on the server) and for recognition (`nabz-kws listen`, on the
//! rabbit), so that the model always sees the same numbers.
//!
//! `micro` measures the microphone (the "Micro" page of nabweb-rs). The
//! model (`model`, `listen`) needs the `model` feature (default), which
//! brings tract.

pub mod audio;
pub mod dataset;
pub mod features;
#[cfg(feature = "model")]
pub mod listen;
pub mod micro;
#[cfg(feature = "model")]
pub mod model;
