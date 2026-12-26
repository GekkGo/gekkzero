//! `gekkzero-fusion` — Zero-allocation `#![no_std]` sensor-fusion orchestrator.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod align;
pub mod baro;
pub mod calib;
pub mod engine;
pub mod history;
pub mod reorder;
pub mod rest;

pub use engine::{EngineConfig, GekkZeroEngine};
pub use reorder::ReorderQueue;
