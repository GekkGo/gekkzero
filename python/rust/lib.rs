//! Native module of the Python package `gekkzero`. It converts values and calls the Rust engine: no
//! positioning or integrity logic belongs here. Private: the public interface is in `src/gekkzero`.

#![deny(clippy::all)]
#![deny(unsafe_code)]

mod engine;
mod events;
mod solution;

use std::path::PathBuf;
use std::sync::Arc;

use gekkzero_core::math::{EnuOrigin, Vec3};
use gekkzero_replay::{
    ScenarioKind, evaluate_scenario, generate_scenario, read_events_jsonl, read_scenario_mcap,
    replay_events, write_events_mcap,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use events::Events;
use solution::Solutions;

/// Errors of the readers are texts. The Python side raises them as `TraceError`.
fn value_error(message: String) -> PyErr {
    PyValueError::new_err(message)
}

#[pyfunction]
fn read_mcap(py: Python<'_>, path: PathBuf) -> PyResult<Events> {
    let events = py
        .detach(|| read_scenario_mcap(&path))
        .map_err(value_error)?;
    Ok(Events(Arc::new(events)))
}

#[pyfunction]
fn read_jsonl(py: Python<'_>, path: PathBuf) -> PyResult<Events> {
    let events = py
        .detach(|| read_events_jsonl(&path))
        .map_err(value_error)?;
    Ok(Events(Arc::new(events)))
}

#[pyfunction]
fn write_mcap(
    py: Python<'_>,
    path: PathBuf,
    events: PyRef<'_, Events>,
    name: &str,
) -> PyResult<usize> {
    let events = events.0.clone();
    py.detach(|| write_events_mcap(&path, &events, name))
        .map_err(value_error)
}

/// Solutions, refused and dropped events of a fresh engine.
#[pyfunction]
fn replay(py: Python<'_>, events: PyRef<'_, Events>, tier: u8) -> PyResult<(Solutions, u64, u64)> {
    let tier = engine::tier(tier)?;
    let events = events.0.clone();
    let replay = py.detach(|| replay_events(&events, tier));
    Ok((
        Solutions(Arc::new(replay.solutions)),
        replay.refused,
        replay.dropped,
    ))
}

#[pyfunction]
fn scenario_names() -> Vec<&'static str> {
    ScenarioKind::ALL.map(ScenarioKind::name).to_vec()
}

/// Generates a scenario and scores the engine on it, as `gekkzero bench` does.
#[pyfunction]
fn simulate<'py>(py: Python<'py>, name: &str, seed: u64, tier: u8) -> PyResult<Bound<'py, PyDict>> {
    let tier = engine::tier(tier)?;
    let kind = ScenarioKind::ALL
        .into_iter()
        .find(|kind| kind.name() == name)
        .ok_or_else(|| value_error(format!("unknown scenario {name:?}")))?;
    let (scenario, score, solutions, truth) = py.detach(|| {
        let scenario = generate_scenario(kind, seed);
        let (score, solutions) = evaluate_scenario(&scenario, tier);
        let origin = EnuOrigin::new(
            scenario.origin_lat,
            scenario.origin_lon,
            scenario.origin_alt_ell,
        );
        let truth: Vec<_> = (scenario.ground_truth.iter())
            .map(|p| {
                let place = origin.enu_to_lla(Vec3::from_array(p.enu_m));
                (p.mono_ns, place, p.vel_enu_mps, p.yaw_rad)
            })
            .collect();
        (scenario, score, solutions, truth)
    });

    let values = PyDict::new(py);
    values.set_item("samples", score.samples)?;
    values.set_item("ate_2d_rmse_m", score.ate_2d_rmse_m)?;
    values.set_item("ate_2d_max_m", score.ate_2d_max_m)?;
    values.set_item("tunnel_exit_err_m", score.tunnel_exit_err_m)?;
    values.set_item("spoof_ttd_s", score.spoof_ttd_s)?;
    values.set_item("false_confirmed_spoofs", score.false_confirmed_spoofs)?;
    values.set_item("saw_jammed_denied", score.saw_jammed_denied)?;
    values.set_item("saw_multipath_degraded", score.saw_multipath_degraded)?;
    values.set_item("overbound_samples", score.overbound_samples)?;
    values.set_item("hpl_violations", score.hpl_violations)?;
    values.set_item("vpl_violations", score.vpl_violations)?;
    values.set_item("digest_hex", score.digest_hex)?;

    // The scorer compares these solutions with the true position in the same way.
    let origin = EnuOrigin::new(
        scenario.origin_lat,
        scenario.origin_lon,
        scenario.origin_alt_ell,
    );
    let mut next = 0;
    let errors: Vec<f64> = (solutions.iter())
        .map(|s| {
            while scenario
                .ground_truth
                .get(next + 1)
                .is_some_and(|p| p.mono_ns <= s.mono_ns)
            {
                next += 1;
            }
            let [x, y, _] = scenario.ground_truth[next].enu_m;
            let at = origin.lla_to_enu(s.lat_deg, s.lon_deg, s.alt_ellipsoid_m);
            f64::hypot(at.x - x, at.y - y)
        })
        .collect();

    let out = PyDict::new(py);
    out.set_item("duration_s", scenario.duration_s)?;
    out.set_item("fault_start_s", scenario.fault_start_s)?;
    out.set_item("fault_end_s", scenario.fault_end_s)?;
    out.set_item("score", values)?;
    out.set_item("ground_truth", truth)?;
    out.set_item("horizontal_errors_m", errors)?;
    out.set_item("solutions", Bound::new(py, Solutions(Arc::new(solutions)))?)?;
    out.set_item("events", Bound::new(py, Events(Arc::new(scenario.events)))?)?;
    Ok(out)
}

// The engine has not been tested without the GIL.
#[pymodule(gil_used = true)]
mod _native {
    #[pymodule_export]
    use super::engine::EngineBase;
    #[pymodule_export]
    use super::events::{Anchor, Baro, Events, Gnss, Imu, Mag, RawGnss, Speed};
    #[pymodule_export]
    use super::solution::{Solution, Solutions};
    #[pymodule_export]
    use super::{read_jsonl, read_mcap, replay, scenario_names, simulate, write_mcap};

    /// Version of the Rust engine that this module was built from, set by `build.rs`.
    #[pymodule_export]
    const ENGINE_VERSION: &str = env!("GEKKZERO_ENGINE_VERSION");
    /// Commit of the sources, if the build said so.
    #[pymodule_export]
    const ENGINE_COMMIT: Option<&str> = option_env!("GEKKZERO_COMMIT");
}
