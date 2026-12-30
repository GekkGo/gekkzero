//! [`PositionSolution`] as seen from Python, one at a time and as columns.

use std::sync::Arc;

use gekkzero_core::types::{CapabilityTier, NavMode, PositionSolution};
use pyo3::exceptions::{PyIndexError, PyKeyError, PyOverflowError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBytes, PyDict, PySlice, PyTuple};

/// Members of the enums in `gekkzero._enums`, looked up once.
struct Enums {
    integrity: Vec<Py<PyAny>>,
    nav_mode: Vec<Py<PyAny>>,
    tier: Vec<Py<PyAny>>,
    faults: Py<PyAny>,
    context: Py<PyAny>,
}

fn enums(py: Python<'_>) -> PyResult<&'static Enums> {
    static ENUMS: PyOnceLock<Enums> = PyOnceLock::new();
    ENUMS.get_or_try_init(py, || {
        let module = py.import("gekkzero._enums")?;
        let members = |name: &str, count: u8| -> PyResult<Vec<Py<PyAny>>> {
            let class = module.getattr(name)?;
            (0..count)
                .map(|i| Ok(class.call1((i,))?.unbind()))
                .collect()
        };
        Ok(Enums {
            integrity: members("IntegrityState", 7)?,
            nav_mode: members("NavMode", 6)?,
            tier: members("CapabilityTier", 3)?,
            faults: module.getattr("FaultReason")?.unbind(),
            context: module.getattr("ContextFlag")?.unbind(),
        })
    })
}

pub fn tier_member(py: Python<'_>, tier: CapabilityTier) -> PyResult<Py<PyAny>> {
    Ok(enums(py)?.tier[tier as usize].clone_ref(py))
}

pub fn has_position(s: &PositionSolution) -> bool {
    s.nav_mode != NavMode::Initializing
}

/// The engine reports 0 where it has no position. In Python that would pass for a place in the Atlantic.
fn located(s: &PositionSolution, value: f64) -> f64 {
    if has_position(s) { value } else { f64::NAN }
}

/// Columns of plain numbers: name, type code of the `struct` module, and value.
macro_rules! columns {
    ($($name:literal, $code:literal, |$s:ident| $value:expr;)*) => {
        const COLUMNS: &[(&str, &str)] = &[$(($name, $code)),*];

        fn column_bytes(solutions: &[PositionSolution], name: &str) -> Option<Vec<u8>> {
            match name {
                $($name => {
                    let mut out = Vec::new();
                    for $s in solutions {
                        let value = $value;
                        if out.is_empty() {
                            out.reserve_exact(size_of_val(&value) * solutions.len());
                        }
                        out.extend_from_slice(&value.to_ne_bytes());
                    }
                    Some(out)
                })*
                _ => None,
            }
        }
    };
}

columns! {
    "mono_ns", "Q", |s| s.mono_ns;
    "utc_ns", "Q", |s| s.utc_ns;
    "has_position", "?", |s| u8::from(has_position(s));
    "lat_deg", "d", |s| located(s, s.lat_deg);
    "lon_deg", "d", |s| located(s, s.lon_deg);
    "alt_ellipsoid_m", "d", |s| located(s, s.alt_ellipsoid_m);
    "alt_msl_m", "d", |s| located(s, s.alt_msl_m);
    "vel_east_mps", "f", |s| s.vel_enu_mps[0];
    "vel_north_mps", "f", |s| s.vel_enu_mps[1];
    "vel_up_mps", "f", |s| s.vel_enu_mps[2];
    "yaw_enu_rad", "f", |s| s.yaw_enu_rad;
    "bearing_true_deg", "f", |s| s.bearing_true_deg;
    "yaw_std_rad", "f", |s| s.yaw_std_rad;
    "var_east_m2", "d", |s| s.cov_enu_m2[0];
    "var_north_m2", "d", |s| s.cov_enu_m2[4];
    "var_up_m2", "d", |s| s.cov_enu_m2[8];
    "cov_east_north_m2", "d", |s| s.cov_enu_m2[1];
    "cov_east_up_m2", "d", |s| s.cov_enu_m2[2];
    "cov_north_up_m2", "d", |s| s.cov_enu_m2[5];
    "hpl_m", "f", |s| s.hpl_m;
    "vpl_m", "f", |s| s.vpl_m;
    "hpl_is_overbound", "?", |s| u8::from(s.hpl_is_overbound);
    "integrity", "B", |s| s.integrity as u8;
    "nav_mode", "B", |s| s.nav_mode as u8;
    "integrity_confidence", "f", |s| s.integrity_confidence;
    "spoof_score", "f", |s| s.spoof_score;
    "continuity_break", "?", |s| u8::from(s.continuity_break);
    "fault_reasons", "Q", |s| s.active_fault_reasons;
    "context_flags", "H", |s| s.context_flags;
    "observability_mask", "I", |s| s.observability_mask;
}

/// What the engine knows at one instant. Immutable.
#[pyclass(frozen, module = "gekkzero")]
pub struct Solution(pub PositionSolution);

#[pymethods]
impl Solution {
    /// The time passed to `step` or `flush`, in nanoseconds of the monotonic clock.
    #[getter]
    fn mono_ns(&self) -> u64 {
        self.0.mono_ns
    }
    /// Unix time in nanoseconds, counted from the last trusted fix. None if unknown. Not a secure clock.
    #[getter]
    fn utc_ns(&self) -> Option<u64> {
        (self.0.utc_ns != 0).then_some(self.0.utc_ns)
    }
    /// False until the engine has a position. The coordinates are NaN until then.
    #[getter]
    fn has_position(&self) -> bool {
        has_position(&self.0)
    }
    /// WGS84 latitude in degrees, NaN without a position.
    #[getter]
    fn lat_deg(&self) -> f64 {
        located(&self.0, self.0.lat_deg)
    }
    /// WGS84 longitude in degrees, NaN without a position.
    #[getter]
    fn lon_deg(&self) -> f64 {
        located(&self.0, self.0.lon_deg)
    }
    /// Height above the WGS84 ellipsoid in metres, NaN without a position.
    #[getter]
    fn alt_ellipsoid_m(&self) -> f64 {
        located(&self.0, self.0.alt_ellipsoid_m)
    }
    /// Height above mean sea level in metres, from an approximate geoid. NaN without a position.
    #[getter]
    fn alt_msl_m(&self) -> f64 {
        located(&self.0, self.0.alt_msl_m)
    }
    /// Covariance of the position in m², three rows for east, north and up.
    #[getter]
    fn cov_enu_m2(&self) -> [(f64, f64, f64); 3] {
        let c = &self.0.cov_enu_m2;
        [(c[0], c[1], c[2]), (c[3], c[4], c[5]), (c[6], c[7], c[8])]
    }
    /// Velocity east, north and up in m/s.
    #[getter]
    fn vel_enu_mps(&self) -> (f32, f32, f32) {
        self.0.vel_enu_mps.into()
    }
    /// Yaw of the vehicle in radians, counterclockwise from east. Its course while the mounting is unknown.
    #[getter]
    fn yaw_enu_rad(&self) -> f32 {
        self.0.yaw_enu_rad
    }
    /// The same as a compass bearing: degrees clockwise from true north, 0 to 360.
    #[getter]
    fn bearing_true_deg(&self) -> f32 {
        self.0.bearing_true_deg
    }
    /// Standard deviation of the yaw in radians, up to pi while the heading is unknown.
    #[getter]
    fn yaw_std_rad(&self) -> f32 {
        self.0.yaw_std_rad
    }
    /// Horizontal protection level: a radius in metres that should hold the true position. It rests on
    /// the accuracy that the receiver states. Not a measured error and not a certified bound.
    #[getter]
    fn hpl_m(&self) -> f32 {
        self.0.hpl_m
    }
    /// The same for the height.
    #[getter]
    fn vpl_m(&self) -> f32 {
        self.0.vpl_m
    }
    /// Whether the engine means `hpl_m` as a bound. Never true for `CapabilityTier.PVT_ONLY`.
    #[getter]
    fn hpl_is_overbound(&self) -> bool {
        self.0.hpl_is_overbound
    }
    /// How far GNSS is trusted.
    #[getter]
    fn integrity(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(enums(py)?.integrity[self.0.integrity as usize].clone_ref(py))
    }
    /// How the position is produced.
    #[getter]
    fn nav_mode(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(enums(py)?.nav_mode[self.0.nav_mode as usize].clone_ref(py))
    }
    /// The tier that the engine was configured with.
    #[getter]
    fn capability_tier(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        tier_member(py, self.0.capability_tier)
    }
    /// 0 to 1, a rating of the trust state. Not a probability.
    #[getter]
    fn integrity_confidence(&self) -> f32 {
        self.0.integrity_confidence
    }
    /// 0 to 1, the evidence for a false signal. Not a probability.
    #[getter]
    fn spoof_score(&self) -> f32 {
        self.0.spoof_score
    }
    /// The position jumped by more than 200 m, or the engine started afresh.
    #[getter]
    fn continuity_break(&self) -> bool {
        self.0.continuity_break
    }
    /// The checks that object to GNSS. Bits that this version does not know are kept.
    #[getter]
    fn fault_reasons<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let class = enums(py)?.faults.bind(py);
        class.call1((self.0.active_fault_reasons,))
    }
    /// Circumstances that the host reported or the engine noticed.
    #[getter]
    fn context_flags<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let class = enums(py)?.context.bind(py);
        class.call1((self.0.context_flags,))
    }
    /// Which kinds of measurement the engine was configured for, as the bits of the Rust module
    /// `gekkzero_core::types::observability`.
    #[getter]
    fn observability_mask(&self) -> u32 {
        self.0.observability_mask
    }

    /// The solution as a dict of plain Python values, with the names of the columns.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let s = &self.0;
        let c = &s.cov_enu_m2;
        let out = PyDict::new(py);
        out.set_item("mono_ns", s.mono_ns)?;
        out.set_item("utc_ns", self.utc_ns())?;
        out.set_item("has_position", self.has_position())?;
        out.set_item("lat_deg", self.lat_deg())?;
        out.set_item("lon_deg", self.lon_deg())?;
        out.set_item("alt_ellipsoid_m", self.alt_ellipsoid_m())?;
        out.set_item("alt_msl_m", self.alt_msl_m())?;
        out.set_item("vel_east_mps", s.vel_enu_mps[0])?;
        out.set_item("vel_north_mps", s.vel_enu_mps[1])?;
        out.set_item("vel_up_mps", s.vel_enu_mps[2])?;
        out.set_item("yaw_enu_rad", s.yaw_enu_rad)?;
        out.set_item("bearing_true_deg", s.bearing_true_deg)?;
        out.set_item("yaw_std_rad", s.yaw_std_rad)?;
        out.set_item("var_east_m2", c[0])?;
        out.set_item("var_north_m2", c[4])?;
        out.set_item("var_up_m2", c[8])?;
        out.set_item("cov_east_north_m2", c[1])?;
        out.set_item("cov_east_up_m2", c[2])?;
        out.set_item("cov_north_up_m2", c[5])?;
        out.set_item("hpl_m", s.hpl_m)?;
        out.set_item("vpl_m", s.vpl_m)?;
        out.set_item("hpl_is_overbound", s.hpl_is_overbound)?;
        out.set_item(
            "integrity",
            self.name(py, &enums(py)?.integrity[s.integrity as usize])?,
        )?;
        out.set_item(
            "nav_mode",
            self.name(py, &enums(py)?.nav_mode[s.nav_mode as usize])?,
        )?;
        out.set_item("integrity_confidence", s.integrity_confidence)?;
        out.set_item("spoof_score", s.spoof_score)?;
        out.set_item("continuity_break", s.continuity_break)?;
        out.set_item("fault_reasons", s.active_fault_reasons)?;
        out.set_item("context_flags", s.context_flags)?;
        out.set_item("observability_mask", s.observability_mask)?;
        Ok(out)
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let s = &self.0;
        let integrity = self.name(py, &enums(py)?.integrity[s.integrity as usize])?;
        let mode = self.name(py, &enums(py)?.nav_mode[s.nav_mode as usize])?;
        Ok(if has_position(s) {
            format!(
                "<Solution mono_ns={} lat_deg={:.7} lon_deg={:.7} hpl_m={:.1} integrity={integrity} nav_mode={mode}>",
                s.mono_ns, s.lat_deg, s.lon_deg, s.hpl_m
            )
        } else {
            format!(
                "<Solution mono_ns={} no position yet, integrity={integrity} nav_mode={mode}>",
                s.mono_ns
            )
        })
    }
}

impl Solution {
    fn name<'py>(&self, py: Python<'py>, member: &Py<PyAny>) -> PyResult<Bound<'py, PyAny>> {
        member.bind(py).getattr("name")
    }
}

/// Solutions in the order of time. Behaves like a tuple of `Solution`, but creates them on demand.
#[pyclass(frozen, sequence, module = "gekkzero")]
pub struct Solutions(pub Arc<Vec<PositionSolution>>);

#[pymethods]
impl Solutions {
    fn __len__(&self) -> usize {
        self.0.len()
    }

    fn __getitem__<'py>(&self, index: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = index.py();
        if let Ok(slice) = index.cast::<PySlice>() {
            let part = take_slice(&self.0, slice)?;
            return Ok(Bound::new(py, Self(Arc::new(part)))?.into_any());
        }
        let i = position(index, self.0.len(), "solution")?;
        Ok(Bound::new(py, Solution(self.0[i]))?.into_any())
    }

    fn __iter__(&self) -> SolutionIterator {
        SolutionIterator {
            all: self.0.clone(),
            next: 0,
        }
    }

    fn __repr__(&self) -> String {
        format!("<Solutions: {}>", self.0.len())
    }

    /// Names and `struct` type codes of the columns.
    #[staticmethod]
    fn _columns<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, COLUMNS)
    }

    /// One column as bytes in the byte order of the machine.
    fn _column_bytes<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = py.detach(|| column_bytes(&self.0, name));
        let bytes = bytes.ok_or_else(|| PyKeyError::new_err(name.to_owned()))?;
        Ok(PyBytes::new(py, &bytes))
    }
}

#[pyclass(module = "gekkzero._native")]
pub struct SolutionIterator {
    all: Arc<Vec<PositionSolution>>,
    next: usize,
}

#[pymethods]
impl SolutionIterator {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__(&mut self) -> Option<Solution> {
        let solution = self.all.get(self.next).copied()?;
        self.next += 1;
        Some(Solution(solution))
    }
    fn __length_hint__(&self) -> usize {
        self.all.len() - self.next
    }
}

/// The index of an item, which Python may count from the end.
pub fn position(index: &Bound<'_, PyAny>, len: usize, what: &str) -> PyResult<usize> {
    let out_of_range = || PyIndexError::new_err(format!("{what} index out of range"));
    let i: isize = index.extract().map_err(|e: PyErr| {
        if e.is_instance_of::<PyOverflowError>(index.py()) {
            out_of_range()
        } else {
            e
        }
    })?;
    let from_start = if i < 0 {
        i.checked_add_unsigned(len)
    } else {
        Some(i)
    };
    from_start
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i < len)
        .ok_or_else(out_of_range)
}

pub fn take_slice<T: Copy>(all: &[T], slice: &Bound<'_, PySlice>) -> PyResult<Vec<T>> {
    let range = slice.indices(all.len().try_into()?)?;
    let at = |n: usize| all[(range.start + n as isize * range.step) as usize];
    Ok((0..range.slicelength).map(at).collect())
}
