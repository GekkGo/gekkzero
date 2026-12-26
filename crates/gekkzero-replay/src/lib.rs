//! `gekkzero-replay` — Deterministic synthetic benchmark scenarios, MCAP I/O, and scorecard metrics.

#![deny(clippy::all)]

mod city;
pub mod mcap_io;
pub mod metrics;
pub mod replay;
pub mod scenarios;
mod wire;

pub use mcap_io::{read_events_jsonl, read_scenario_mcap, write_events_mcap, write_scenario_mcap};
pub use metrics::{ScenarioScore, evaluate_scenario};
pub use replay::{Replay, replay_events};
pub use scenarios::{GroundTruthPoint, Scenario, ScenarioKind, generate_scenario};
