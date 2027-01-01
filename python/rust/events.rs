//! The sensor events as Python classes, and lists of them.
//!
//! The constructors check types, lengths and ranges of integers. Whether a measurement is possible is
//! left to the engine, which refuses and counts what is not.

use std::sync::Arc;

use gekkzero_core::types::{
    BaroSample, CoarseAnchor, GnssFix, ImuSample, MagSample, RawGnssSummary, SensorEvent,
    SpeedSample,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PySlice;

use crate::solution::{position, take_slice};

/// Three numbers from any iterable: a list, a tuple or a NumPy array.
pub struct Vector([f64; 3]);

impl<'py> FromPyObject<'_, 'py> for Vector {
    type Error = PyErr;

    fn extract(ob: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
        let mut out = [0.0; 3];
        let mut len = 0;
        for item in ob.try_iter()? {
            let value = item?.extract()?;
            *out.get_mut(len).ok_or_else(wrong_length)? = value;
            len += 1;
        }
        if len == 3 {
            Ok(Self(out))
        } else {
            Err(wrong_length())
        }
    }
}

fn wrong_length() -> PyErr {
    PyValueError::new_err("expected three numbers")
}

impl Vector {
    fn f32(&self) -> [f32; 3] {
        self.0.map(|v| v as f32)
    }
}

/// `None` in Python is NaN in the engine: a value that the host does not have.
fn or_nan(value: Option<f64>) -> f64 {
    value.unwrap_or(f64::NAN)
}

fn or_nan_f32(value: Option<f64>) -> f32 {
    or_nan(value) as f32
}

fn known(value: f32) -> Option<f32> {
    (!value.is_nan()).then_some(value)
}

/// A Python literal, for `__repr__`.
fn text(value: impl Into<f64>) -> String {
    let value = value.into();
    if value.is_nan() {
        "None".into()
    } else {
        format!("{value:?}")
    }
}

fn texts<T: Into<f64>>(values: [T; 3]) -> String {
    let [x, y, z] = values.map(|v| format!("{:?}", v.into()));
    format!("({x}, {y}, {z})")
}

fn truth(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// One sample of the accelerometer and the gyroscope, in the axes of the device.
///
/// Acceleration is in m/s² and includes gravity: the axis that points up reads +9.8 at rest, as on
/// Android. iOS reports g with the opposite sign. Angular rates are in rad/s.
#[pyclass(frozen, name = "ImuSample", module = "gekkzero")]
pub struct Imu(ImuSample);

#[pymethods]
impl Imu {
    #[new]
    #[pyo3(signature = (mono_ns, accel_mps2, gyro_rad_s, *, die_temp_c=None))]
    pub fn new(
        mono_ns: u64,
        accel_mps2: Vector,
        gyro_rad_s: Vector,
        die_temp_c: Option<f64>,
    ) -> Self {
        Self(ImuSample {
            mono_ns,
            accel_mps2: accel_mps2.0,
            gyro_rad_s: gyro_rad_s.0,
            die_temp_c: or_nan_f32(die_temp_c),
        })
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Acceleration in m/s² in the axes of the device, with gravity.
    #[getter]
    fn accel_mps2(&self) -> (f64, f64, f64) {
        self.0.accel_mps2.into()
    }
    /// Angular rate in rad/s in the axes of the device.
    #[getter]
    fn gyro_rad_s(&self) -> (f64, f64, f64) {
        self.0.gyro_rad_s.into()
    }
    /// Temperature of the sensor in °C, None if it does not report one.
    #[getter]
    fn die_temp_c(&self) -> Option<f32> {
        known(self.0.die_temp_c)
    }
    fn __repr__(&self) -> String {
        format!(
            "ImuSample(mono_ns={}, accel_mps2={}, gyro_rad_s={}, die_temp_c={})",
            self.0.mono_ns,
            texts(self.0.accel_mps2),
            texts(self.0.gyro_rad_s),
            text(self.0.die_temp_c)
        )
    }
}

/// A position and, if the receiver has one, a velocity.
///
/// The height is above the WGS84 ellipsoid, not above sea level. Accuracies are standard deviations.
/// With `h_acc_m=None` the engine assumes 50 m. Without `vel_enu_mps` several checks cannot run.
/// A negative `h_acc_m` is how iOS marks an invalid position: the engine refuses the fix.
#[pyclass(frozen, name = "GnssFix", module = "gekkzero")]
pub struct Gnss(GnssFix);

#[pymethods]
impl Gnss {
    #[new]
    #[pyo3(signature = (mono_ns, lat_deg, lon_deg, alt_ellipsoid_m, *, h_acc_m, v_acc_m=None,
        vel_enu_mps=None, speed_acc_mps=None, utc_ns=None, is_mock_or_simulated=false,
        is_accessory_gnss=false, ext_time_delta_s=None))]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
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
    ) -> PyResult<Self> {
        if vel_enu_mps.is_none() && speed_acc_mps.is_some() {
            return Err(PyValueError::new_err("speed_acc_mps needs vel_enu_mps"));
        }
        Ok(Self(GnssFix {
            mono_ns,
            utc_ns: utc_ns.unwrap_or(0),
            lat_deg,
            lon_deg,
            alt_ellipsoid_m,
            h_acc_m: or_nan_f32(h_acc_m),
            v_acc_m: or_nan_f32(v_acc_m),
            has_velocity: vel_enu_mps.is_some(),
            vel_enu_mps: vel_enu_mps.map_or([0.0; 3], |v| v.f32()),
            speed_acc_mps: or_nan_f32(speed_acc_mps),
            is_mock_or_simulated,
            is_accessory_gnss,
            ext_time_delta_s: or_nan_f32(ext_time_delta_s),
        }))
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Unix time of the fix in nanoseconds, None if unknown.
    #[getter]
    fn utc_ns(&self) -> Option<u64> {
        (self.0.utc_ns != 0).then_some(self.0.utc_ns)
    }
    /// WGS84 latitude in degrees.
    #[getter]
    fn lat_deg(&self) -> f64 {
        self.0.lat_deg
    }
    /// WGS84 longitude in degrees.
    #[getter]
    fn lon_deg(&self) -> f64 {
        self.0.lon_deg
    }
    /// Height above the WGS84 ellipsoid in metres.
    #[getter]
    fn alt_ellipsoid_m(&self) -> f64 {
        self.0.alt_ellipsoid_m
    }
    /// Standard deviation of the horizontal position in metres, None if not reported.
    #[getter]
    fn h_acc_m(&self) -> Option<f32> {
        known(self.0.h_acc_m)
    }
    /// Standard deviation of the height in metres, None if not reported.
    #[getter]
    fn v_acc_m(&self) -> Option<f32> {
        known(self.0.v_acc_m)
    }
    /// Velocity east, north and up in m/s, None if the receiver reported none.
    #[getter]
    fn vel_enu_mps(&self) -> Option<(f32, f32, f32)> {
        self.0.has_velocity.then(|| self.0.vel_enu_mps.into())
    }
    /// Standard deviation of the speed in m/s, None if not reported.
    #[getter]
    fn speed_acc_mps(&self) -> Option<f32> {
        known(self.0.speed_acc_mps)
    }
    /// The operating system says that the position comes from a mock provider.
    #[getter]
    fn is_mock_or_simulated(&self) -> bool {
        self.0.is_mock_or_simulated
    }
    /// The position comes from an accessory such as CarPlay.
    #[getter]
    fn is_accessory_gnss(&self) -> bool {
        self.0.is_accessory_gnss
    }
    /// Time of GNSS minus that of an authenticated reference in seconds, None if unchecked.
    #[getter]
    fn ext_time_delta_s(&self) -> Option<f32> {
        known(self.0.ext_time_delta_s)
    }
    fn __repr__(&self) -> String {
        let g = &self.0;
        let velocity = if g.has_velocity {
            texts(g.vel_enu_mps)
        } else {
            "None".into()
        };
        let utc = self.utc_ns().map_or("None".into(), |t| t.to_string());
        format!(
            "GnssFix(mono_ns={}, lat_deg={:?}, lon_deg={:?}, alt_ellipsoid_m={:?}, h_acc_m={}, v_acc_m={}, \
             vel_enu_mps={velocity}, speed_acc_mps={}, utc_ns={utc}, is_mock_or_simulated={}, \
             is_accessory_gnss={}, ext_time_delta_s={})",
            g.mono_ns,
            g.lat_deg,
            g.lon_deg,
            g.alt_ellipsoid_m,
            text(g.h_acc_m),
            text(g.v_acc_m),
            text(g.speed_acc_mps),
            truth(g.is_mock_or_simulated),
            truth(g.is_accessory_gnss),
            text(g.ext_time_delta_s)
        )
    }
}

/// Station pressure in Pa. Android reports hPa and iOS kPa.
#[pyclass(frozen, name = "BaroSample", module = "gekkzero")]
pub struct Baro(BaroSample);

#[pymethods]
impl Baro {
    #[new]
    #[pyo3(signature = (mono_ns, pressure_pa, *, ambient_temp_c=None, relative_humidity_pct=None))]
    pub fn new(
        mono_ns: u64,
        pressure_pa: f64,
        ambient_temp_c: Option<f64>,
        relative_humidity_pct: Option<f64>,
    ) -> Self {
        Self(BaroSample {
            mono_ns,
            pressure_pa,
            ambient_temp_c: or_nan_f32(ambient_temp_c),
            relative_humidity_pct: or_nan_f32(relative_humidity_pct),
        })
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Station pressure in pascals.
    #[getter]
    fn pressure_pa(&self) -> f64 {
        self.0.pressure_pa
    }
    /// Temperature of the air outside in °C, None if unknown. Never that of the device.
    #[getter]
    fn ambient_temp_c(&self) -> Option<f32> {
        known(self.0.ambient_temp_c)
    }
    /// Relative humidity of the air outside in percent, None if unknown.
    #[getter]
    fn relative_humidity_pct(&self) -> Option<f32> {
        known(self.0.relative_humidity_pct)
    }
    fn __repr__(&self) -> String {
        format!(
            "BaroSample(mono_ns={}, pressure_pa={:?}, ambient_temp_c={}, relative_humidity_pct={})",
            self.0.mono_ns,
            self.0.pressure_pa,
            text(self.0.ambient_temp_c),
            text(self.0.relative_humidity_pct)
        )
    }
}

/// Magnetic field in µT, in the axes of the device. The engine accepts it, but does not use it yet.
#[pyclass(frozen, name = "MagSample", module = "gekkzero")]
pub struct Mag(MagSample);

#[pymethods]
impl Mag {
    #[new]
    pub fn new(mono_ns: u64, field_ut: Vector) -> Self {
        Self(MagSample {
            mono_ns,
            field_ut: field_ut.f32(),
        })
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Magnetic field in µT in the axes of the device.
    #[getter]
    fn field_ut(&self) -> (f32, f32, f32) {
        self.0.field_ut.into()
    }
    fn __repr__(&self) -> String {
        format!(
            "MagSample(mono_ns={}, field_ut={})",
            self.0.mono_ns,
            texts(self.0.field_ut)
        )
    }
}

/// Speed of the vehicle in m/s, negative in reverse. Leave it out if the sign is unknown.
///
/// With `std_mps=None` the engine assumes 2 m/s.
#[pyclass(frozen, name = "SpeedSample", module = "gekkzero")]
pub struct Speed(SpeedSample);

#[pymethods]
impl Speed {
    #[new]
    #[pyo3(signature = (mono_ns, speed_mps, *, std_mps))]
    pub fn new(mono_ns: u64, speed_mps: f64, std_mps: Option<f64>) -> Self {
        Self(SpeedSample {
            mono_ns,
            speed_mps,
            std_mps: or_nan(std_mps),
        })
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Speed of the vehicle in m/s, negative in reverse.
    #[getter]
    fn speed_mps(&self) -> f64 {
        self.0.speed_mps
    }
    /// Its standard deviation in m/s, None if unknown.
    #[getter]
    fn std_mps(&self) -> Option<f64> {
        (!self.0.std_mps.is_nan()).then_some(self.0.std_mps)
    }
    fn __repr__(&self) -> String {
        let s = &self.0;
        format!(
            "SpeedSample(mono_ns={}, speed_mps={:?}, std_mps={})",
            s.mono_ns,
            s.speed_mps,
            text(s.std_mps)
        )
    }
}

/// A coarse position from cells or Wi-Fi. It only checks GNSS and is never used as a position.
#[pyclass(frozen, name = "CoarseAnchor", module = "gekkzero")]
pub struct Anchor(CoarseAnchor);

#[pymethods]
impl Anchor {
    #[new]
    pub fn new(mono_ns: u64, lat_deg: f64, lon_deg: f64, radius_m: f64) -> Self {
        Self(CoarseAnchor {
            mono_ns,
            lat_deg,
            lon_deg,
            radius_m: radius_m as f32,
        })
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// WGS84 latitude in degrees.
    #[getter]
    fn lat_deg(&self) -> f64 {
        self.0.lat_deg
    }
    /// WGS84 longitude in degrees.
    #[getter]
    fn lon_deg(&self) -> f64 {
        self.0.lon_deg
    }
    /// Radius in metres around the coarse position.
    #[getter]
    fn radius_m(&self) -> f32 {
        self.0.radius_m
    }
    fn __repr__(&self) -> String {
        let a = &self.0;
        format!(
            "CoarseAnchor(mono_ns={}, lat_deg={:?}, lon_deg={:?}, radius_m={:?})",
            a.mono_ns,
            a.lat_deg,
            a.lon_deg,
            f64::from(a.radius_m)
        )
    }
}

/// Summary of the raw GNSS measurements of one band and epoch, pushed before the fix of that epoch.
///
/// The host computes the statistics. `time_nanos` has to advance with `mono_ns`: anything else is
/// reported as a clock jump. Without clock data leave it out, it is then set to `mono_ns`.
#[pyclass(frozen, name = "RawGnssSummary", module = "gekkzero")]
pub struct RawGnss(RawGnssSummary);

#[pymethods]
impl RawGnss {
    #[new]
    #[pyo3(signature = (mono_ns, *, median_cn0_resid_dbhz, cn0_mad_dbhz, sv_count, time_nanos=None,
        full_bias_nanos=0, bias_nanos=0.0, bias_unc_nanos=0.0, drift_ns_per_s=0.0,
        hw_clock_discontinuity_count=0, band_id=0, agc_level_db=None, cross_sv_fading_corr=None,
        raim_t_stat=None, raim_dof=0, sol_sep_d2=None, sol_sep_dof=0, osnma_status=0))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        mono_ns: u64,
        median_cn0_resid_dbhz: f64,
        cn0_mad_dbhz: f64,
        sv_count: u16,
        time_nanos: Option<i64>,
        full_bias_nanos: i64,
        bias_nanos: f64,
        bias_unc_nanos: f64,
        drift_ns_per_s: f64,
        hw_clock_discontinuity_count: u32,
        band_id: u8,
        agc_level_db: Option<f64>,
        cross_sv_fading_corr: Option<f64>,
        raim_t_stat: Option<f64>,
        raim_dof: u16,
        sol_sep_d2: Option<f64>,
        sol_sep_dof: u16,
        osnma_status: u8,
    ) -> PyResult<Self> {
        // The same limits as in the C interface.
        if band_id > 3 {
            return Err(PyValueError::new_err("band_id must be 0 to 3"));
        }
        if osnma_status > 2 {
            return Err(PyValueError::new_err(
                "osnma_status must be 0 (unavailable), 1 (pass) or 2 (fail)",
            ));
        }
        let time_nanos = match time_nanos {
            Some(t) => t,
            None => i64::try_from(mono_ns).map_err(|_| {
                PyValueError::new_err("mono_ns is too large to stand in for time_nanos")
            })?,
        };
        Ok(Self(RawGnssSummary {
            mono_ns,
            time_nanos,
            full_bias_nanos,
            bias_nanos,
            bias_unc_nanos,
            drift_ns_per_s,
            hw_clock_discontinuity_count,
            band_id,
            has_agc: agc_level_db.is_some(),
            agc_level_db: or_nan_f32(agc_level_db),
            median_cn0_resid_dbhz: median_cn0_resid_dbhz as f32,
            cn0_mad_dbhz: cn0_mad_dbhz as f32,
            cross_sv_fading_corr: or_nan_f32(cross_sv_fading_corr),
            raim_t_stat: or_nan_f32(raim_t_stat),
            raim_dof,
            sol_sep_d2: or_nan_f32(sol_sep_d2),
            sol_sep_dof,
            osnma_status,
            sv_count,
        }))
    }
    /// When it was measured, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Receiver clock time in nanoseconds.
    #[getter]
    fn time_nanos(&self) -> i64 {
        self.0.time_nanos
    }
    /// Receiver clock bias in nanoseconds, as Android's FullBiasNanos.
    #[getter]
    fn full_bias_nanos(&self) -> i64 {
        self.0.full_bias_nanos
    }
    /// Sub-nanosecond part of the clock bias.
    #[getter]
    fn bias_nanos(&self) -> f64 {
        self.0.bias_nanos
    }
    /// Uncertainty of the clock bias in nanoseconds.
    #[getter]
    fn bias_unc_nanos(&self) -> f64 {
        self.0.bias_unc_nanos
    }
    /// Clock drift in nanoseconds per second.
    #[getter]
    fn drift_ns_per_s(&self) -> f64 {
        self.0.drift_ns_per_s
    }
    /// Counter of jumps of the receiver's hardware clock.
    #[getter]
    fn hw_clock_discontinuity_count(&self) -> u32 {
        self.0.hw_clock_discontinuity_count
    }
    /// Which frequency band the summary describes.
    #[getter]
    fn band_id(&self) -> u8 {
        self.0.band_id
    }
    /// Level of the automatic gain control in dB, None if the receiver does not report it.
    #[getter]
    fn agc_level_db(&self) -> Option<f32> {
        self.0.has_agc.then_some(self.0.agc_level_db)
    }
    /// Median of the C/N0 residuals in dB-Hz, with the usual value at each elevation taken off.
    #[getter]
    fn median_cn0_resid_dbhz(&self) -> f32 {
        self.0.median_cn0_resid_dbhz
    }
    /// Median absolute deviation of these residuals in dB-Hz.
    #[getter]
    fn cn0_mad_dbhz(&self) -> f32 {
        self.0.cn0_mad_dbhz
    }
    /// Mean correlation of the fading of two satellites, -1 to 1.
    #[getter]
    fn cross_sv_fading_corr(&self) -> Option<f32> {
        known(self.0.cross_sv_fading_corr)
    }
    /// Test statistic of the host's RAIM, None if not computed.
    #[getter]
    fn raim_t_stat(&self) -> Option<f32> {
        known(self.0.raim_t_stat)
    }
    /// Its degrees of freedom.
    #[getter]
    fn raim_dof(&self) -> u16 {
        self.0.raim_dof
    }
    /// Squared distance of the host's solution separation test, None if not computed.
    #[getter]
    fn sol_sep_d2(&self) -> Option<f32> {
        known(self.0.sol_sep_d2)
    }
    /// Its degrees of freedom.
    #[getter]
    fn sol_sep_dof(&self) -> u16 {
        self.0.sol_sep_dof
    }
    /// Galileo OSNMA: 0 unavailable, 1 pass, 2 fail.
    #[getter]
    fn osnma_status(&self) -> u8 {
        self.0.osnma_status
    }
    /// Number of satellites in the summary.
    #[getter]
    fn sv_count(&self) -> u16 {
        self.0.sv_count
    }
    fn __repr__(&self) -> String {
        let r = &self.0;
        format!(
            "RawGnssSummary(mono_ns={}, median_cn0_resid_dbhz={:?}, cn0_mad_dbhz={:?}, sv_count={}, \
             time_nanos={}, full_bias_nanos={}, bias_nanos={:?}, bias_unc_nanos={:?}, drift_ns_per_s={:?}, \
             hw_clock_discontinuity_count={}, band_id={}, agc_level_db={}, cross_sv_fading_corr={}, \
             raim_t_stat={}, raim_dof={}, sol_sep_d2={}, sol_sep_dof={}, osnma_status={})",
            r.mono_ns,
            f64::from(r.median_cn0_resid_dbhz),
            f64::from(r.cn0_mad_dbhz),
            r.sv_count,
            r.time_nanos,
            r.full_bias_nanos,
            r.bias_nanos,
            r.bias_unc_nanos,
            r.drift_ns_per_s,
            r.hw_clock_discontinuity_count,
            r.band_id,
            if r.has_agc {
                text(r.agc_level_db)
            } else {
                "None".into()
            },
            text(r.cross_sv_fading_corr),
            text(r.raim_t_stat),
            r.raim_dof,
            text(r.sol_sep_d2),
            r.sol_sep_dof,
            r.osnma_status
        )
    }
}

macro_rules! event_kinds {
    ($($kind:ident($class:ident, $name:literal)),*) => {
        $(impl $class {
            pub fn event(&self) -> SensorEvent {
                SensorEvent::$kind(self.0)
            }
        })*

        pub fn from_python(ob: &Bound<'_, PyAny>) -> PyResult<SensorEvent> {
            $(if let Ok(event) = ob.cast::<$class>() {
                return Ok(event.get().event());
            })*
            let class = ob.get_type().name()?;
            Err(PyTypeError::new_err(format!("expected a sensor event such as ImuSample, not {class}")))
        }

        fn to_python(py: Python<'_>, event: SensorEvent) -> PyResult<Bound<'_, PyAny>> {
            Ok(match event {
                $(SensorEvent::$kind(e) => Bound::new(py, $class(e))?.into_any(),)*
            })
        }

        fn counts(events: &[SensorEvent]) -> Vec<(&'static str, usize)> {
            let found = [$((
                $name,
                events.iter().filter(|e| matches!(e, SensorEvent::$kind(_))).count(),
            )),*];
            found.into_iter().filter(|(_, n)| *n > 0).collect()
        }
    };
}

event_kinds!(
    Imu(Imu, "ImuSample"),
    Gnss(Gnss, "GnssFix"),
    RawGnss(RawGnss, "RawGnssSummary"),
    Baro(Baro, "BaroSample"),
    Mag(Mag, "MagSample"),
    Speed(Speed, "SpeedSample"),
    CoarseAnchor(Anchor, "CoarseAnchor")
);

/// Sensor events in the order in which they arrived. Behaves like a tuple, but creates the Python objects
/// on demand. `Events(iterable)` collects your own.
#[pyclass(frozen, sequence, module = "gekkzero")]
pub struct Events(pub Arc<Vec<SensorEvent>>);

#[pymethods]
impl Events {
    #[new]
    #[pyo3(signature = (events=None, /))]
    fn new(events: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let Some(events) = events else {
            return Ok(Self(Arc::default()));
        };
        if let Ok(events) = events.cast::<Self>() {
            return Ok(Self(events.get().0.clone()));
        }
        let all: PyResult<Vec<_>> = events.try_iter()?.map(|e| from_python(&e?)).collect();
        Ok(Self(Arc::new(all?)))
    }

    fn __len__(&self) -> usize {
        self.0.len()
    }

    fn __getitem__<'py>(&self, index: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = index.py();
        if let Ok(slice) = index.cast::<PySlice>() {
            let part = take_slice(&self.0, slice)?;
            return Ok(Bound::new(py, Self(Arc::new(part)))?.into_any());
        }
        to_python(py, self.0[position(index, self.0.len(), "event")?])
    }

    fn __iter__(&self) -> EventIterator {
        EventIterator {
            all: self.0.clone(),
            next: 0,
        }
    }

    /// How many events there are of each class.
    fn counts(&self) -> std::collections::BTreeMap<&'static str, usize> {
        counts(&self.0).into_iter().collect()
    }

    fn __repr__(&self) -> String {
        let counts = counts(&self.0);
        let kinds: Vec<_> = counts
            .iter()
            .map(|(name, n)| format!(", {n} {name}"))
            .collect();
        format!("<Events: {}{}>", self.0.len(), kinds.concat())
    }
}

#[pyclass(module = "gekkzero._native")]
pub struct EventIterator {
    all: Arc<Vec<SensorEvent>>,
    next: usize,
}

#[pymethods]
impl EventIterator {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__<'py>(&mut self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let Some(&event) = self.all.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        to_python(py, event).map(Some)
    }
    fn __length_hint__(&self) -> usize {
        self.all.len() - self.next
    }
}
