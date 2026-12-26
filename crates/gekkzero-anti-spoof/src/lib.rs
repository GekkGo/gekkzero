//! `gekkzero-anti-spoof` — Zero-allocation, `#![no_std]` Layers 0–6 integrity monitor & Trust FSM.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod detectors;
pub mod fsm;
pub mod track;

pub use detectors::{AntiSpoofConfig, DetectorEvidence, LayerState, RfRegion, classify_rf_2d};
pub use fsm::{RecoveryConfig, TrustAction, TrustFsm};
pub use track::{AccusedTrack, TrackPoint};
