//! The engine for live measurements.

use gekkzero_core::math::Quat;
use gekkzero_core::types::{CapabilityTier, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use crate::events::{Baro, Gnss, Imu, Mag, Speed, Vector, from_python};
use crate::solution::{Solution, tier_member};

pub fn tier(value: u8) -> PyResult<CapabilityTier> {
    match value {
        0 => Ok(CapabilityTier::PvtOnly),
        1 => Ok(CapabilityTier::RawGnss),
        2 => Ok(CapabilityTier::MultiAntOrOsnma),
        _ => Err(PyValueError::new_err(format!(
            "unknown capability tier {value}"
        ))),
    }
}

/// `gekkzero.Engine` adds the configuration to this class.
#[pyclass(subclass, module = "gekkzero._native")]
pub struct EngineBase {
    // On the heap: the engine takes about 50 kB.
    engine: Box<GekkZeroEngine>,
    stepped: bool,
    /// Set while the engine runs. A panic leaves it set, and the state cannot be relied on any more.
    running: bool,
}

impl EngineBase {
    fn run<T>(&mut self, f: impl FnOnce(&mut GekkZeroEngine) -> T) -> PyResult<T> {
        if self.running {
            return Err(PyRuntimeError::new_err(
                "the engine failed during an earlier call, call reset() to start afresh",
            ));
        }
        self.running = true;
        let result = f(&mut self.engine);
        self.running = false;
        Ok(result)
    }

    fn push_event(&mut self, event: SensorEvent) -> PyResult<bool> {
        self.run(|engine| engine.push_event(event))
    }
}

#[pymethods]
impl EngineBase {
    #[new]
    fn new(
        capability_tier: u8,
        mount: Option<(f64, f64, f64, f64)>,
        reorder_window_ns: Option<u64>,
    ) -> PyResult<Self> {
        let mut cfg = EngineConfig {
            capability_tier: tier(capability_tier)?,
            ..EngineConfig::default()
        };
        if let Some((w, x, y, z)) = mount {
            let norm = (w * w + x * x + y * y + z * z).sqrt();
            // False for NaN too.
            let is_unit = (norm - 1.0).abs() < 1e-3;
            if !is_unit {
                return Err(PyValueError::new_err(
                    "mount must be a unit quaternion (w, x, y, z)",
                ));
            }
            cfg.mount = Some(Quat::new(w, x, y, z).normalize());
        }
        if let Some(window) = reorder_window_ns {
            cfg.reorder_window_ns = window;
        }
        Ok(Self {
            engine: Box::new(GekkZeroEngine::new(cfg)),
            stepped: false,
            running: false,
        })
    }

    /// Hand over one sensor event. False if the engine refused it because of impossible values.
    fn push(&mut self, event: &Bound<'_, PyAny>) -> PyResult<bool> {
        self.push_event(from_python(event)?)
    }

    /// Hand over one sample of the accelerometer and gyroscope.
    ///
    /// :param mono_ns: time of measurement, nanoseconds of the monotonic clock.
    /// :param accel_mps2: acceleration in m/s² with gravity, three axes of the device.
    /// :param gyro_rad_s: angular rate in rad/s, three axes of the device.
    /// :param die_temp_c: temperature of the sensor in °C.
    /// :returns: False if the engine refused the sample.
    #[pyo3(signature = (mono_ns, accel_mps2, gyro_rad_s, *, die_temp_c=None))]
    fn push_imu(
        &mut self,
        mono_ns: u64,
        accel_mps2: Vector,
        gyro_rad_s: Vector,
        die_temp_c: Option<f64>,
    ) -> PyResult<bool> {
        self.push_event(Imu::new(mono_ns, accel_mps2, gyro_rad_s, die_temp_c).event())
    }

    /// Hand over one position fix of the receiver.
    ///
    /// :param mono_ns: time of measurement, nanoseconds of the monotonic clock.
    /// :param lat_deg: WGS84 latitude in degrees.
    /// :param lon_deg: WGS84 longitude in degrees.
    /// :param alt_ellipsoid_m: height above the WGS84 ellipsoid in metres.
    /// :param h_acc_m: standard deviation of the horizontal position in metres, or None.
    /// :param v_acc_m: standard deviation of the height in metres, or None.
    /// :param vel_enu_mps: velocity east, north, up in m/s, or None.
    /// :param speed_acc_mps: standard deviation of the speed in m/s, or None.
    /// :param utc_ns: Unix time of the fix in nanoseconds, or None.
    /// :param is_mock_or_simulated: the operating system marks the position as mocked.
    /// :param is_accessory_gnss: the position comes from an accessory such as CarPlay.
    /// :param ext_time_delta_s: GNSS time minus an authenticated reference, in seconds, or None.
    /// :returns: False if the engine refused the fix.
    #[pyo3(signature = (mono_ns, lat_deg, lon_deg, alt_ellipsoid_m, *, h_acc_m, v_acc_m=None,
        vel_enu_mps=None, speed_acc_mps=None, utc_ns=None, is_mock_or_simulated=false,
        is_accessory_gnss=false, ext_time_delta_s=None))]
    #[allow(clippy::too_many_arguments)]
    fn push_gnss(
        &mut self,
        mono_ns: u64,
        lat_deg: f64,
        lon_deg: f64,
        alt_ellipsoid_m: f64,
        h_acc_m: Option<f64>,
        v_acc_m: Option<f64>,
        vel_enu_mps: Option<Vector>,
        speed_acc_mps: Option<f64>,
        utc_ns: Option<u64>,
        is_mock_or_simulated: bool,
        is_accessory_gnss: bool,
        ext_time_delta_s: Option<f64>,
    ) -> PyResult<bool> {
        let fix = Gnss::new(
            mono_ns,
            lat_deg,
            lon_deg,
            alt_ellipsoid_m,
            h_acc_m,
            v_acc_m,
            vel_enu_mps,
            speed_acc_mps,
            utc_ns,
            is_mock_or_simulated,
            is_accessory_gnss,
            ext_time_delta_s,
        )?;
        self.push_event(fix.event())
    }

    /// Hand over one barometer sample.
    ///
    /// :param mono_ns: time of measurement, nanoseconds of the monotonic clock.
    /// :param pressure_pa: station pressure in pascals.
    /// :param ambient_temp_c: temperature of the air outside in °C, or None.
    /// :param relative_humidity_pct: relative humidity of the air outside, or None.
    /// :returns: False if the engine refused the sample.
    #[pyo3(signature = (mono_ns, pressure_pa, *, ambient_temp_c=None, relative_humidity_pct=None))]
    fn push_baro(
        &mut self,
        mono_ns: u64,
        pressure_pa: f64,
        ambient_temp_c: Option<f64>,
        relative_humidity_pct: Option<f64>,
    ) -> PyResult<bool> {
        self.push_event(
            Baro::new(mono_ns, pressure_pa, ambient_temp_c, relative_humidity_pct).event(),
        )
    }

    /// Hand over one magnetometer sample. The engine accepts it, but does not use it yet.
    ///
    /// :param mono_ns: time of measurement, nanoseconds of the monotonic clock.
    /// :param field_ut: magnetic field in µT, three axes of the device.
    /// :returns: False if the engine refused the sample.
    fn push_mag(&mut self, mono_ns: u64, field_ut: Vector) -> PyResult<bool> {
        self.push_event(Mag::new(mono_ns, field_ut).event())
    }

    /// Hand over the speed of the vehicle, for example from its wheels.
    ///
    /// :param mono_ns: time of measurement, nanoseconds of the monotonic clock.
    /// :param speed_mps: speed in m/s, negative in reverse.
    /// :param std_mps: its standard deviation in m/s, or None.
    /// :returns: False if the engine refused the sample.
    #[pyo3(signature = (mono_ns, speed_mps, *, std_mps))]
    fn push_speed(&mut self, mono_ns: u64, speed_mps: f64, std_mps: Option<f64>) -> PyResult<bool> {
        self.push_event(Speed::new(mono_ns, speed_mps, std_mps).event())
    }

    /// Process the events that are old enough and return the solution at `now_mono_ns`.
    fn step(&mut self, now_mono_ns: u64) -> PyResult<Solution> {
        let solution = self.run(|engine| engine.step(now_mono_ns))?;
        self.stepped = true;
        Ok(Solution(solution))
    }

    /// Process every waiting event and return the solution at `now_mono_ns`.
    fn flush(&mut self, now_mono_ns: u64) -> PyResult<Solution> {
        let solution = self.run(|engine| engine.flush(now_mono_ns))?;
        self.stepped = true;
        Ok(Solution(solution))
    }

    /// Forget everything and start afresh with the same configuration.
    fn reset(&mut self) {
        *self.engine = GekkZeroEngine::new(self.engine.cfg);
        self.stepped = false;
        self.running = false;
    }

    /// Say whether the vehicle itself is being carried by a ferry, a train or a tow truck.
    fn set_transit_ambiguity(&mut self, active: bool) -> PyResult<()> {
        self.run(|engine| engine.set_transit_ambiguity(active))
    }

    /// What the engine was told about the receiver.
    #[getter]
    fn capability_tier(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        tier_member(py, self.engine.cfg.capability_tier)
    }
    /// The last solution, None before the first `step` or `flush`.
    #[getter]
    fn last_solution(&self) -> Option<Solution> {
        self.stepped.then(|| Solution(*self.engine.last_solution()))
    }
    /// Events refused because of impossible values.
    #[getter]
    fn refused(&self) -> u64 {
        self.engine.rejected_count
    }
    /// Events never processed: stamped more than 1 s ahead of `step`, or more than 256 were waiting.
    #[getter]
    fn dropped(&self) -> u64 {
        self.engine.reorder.dropped_count
    }
    /// Events that wait for a later `step`.
    #[getter]
    fn waiting(&self) -> usize {
        self.engine.reorder.len()
    }
}
