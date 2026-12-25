//! Temperature- and humidity-aware barometer tracker with low-pass pre-filtering
//! and HVAC / window-open / tunnel-piston artifact blanking.
//!
//! Fixed (Positioning Audit #1):
//! - Filters raw 10 Hz barometer noise via a 5-sample median before step detection
//!   (prevents `2.0 Pa` white noise from triggering `99.9%` false blanking!).
//! - Never mutates `ref_pressure_pa` during transient spikes (eliminates tunnel DR yank!).
//! - Resets `last_rel_h_m` on recovery from blanking to avoid 30× `vert_rate` spikes.

use gekkzero_core::math::{baro_scale_height_m, somigliana_gravity};
use gekkzero_core::types::BaroSample;

#[derive(Clone, Copy, Debug)]
pub struct BaroTracker {
    has_sample: bool,
    has_ref: bool,
    ref_pressure_pa: f64,
    ref_z_m: f64,
    median_buf: [f64; 5],
    median_len: usize,
    median_idx: usize,
    last_filt_pa: f64,
    last_unblanked_pa: f64,
    has_unblanked: bool,
    last_mono_ns: u64,
    last_rel_h_m: f64,
    has_prev_rel_h: bool,
    blank_until_ns: u64,
    pub lat_deg: f64,
}

impl Default for BaroTracker {
    fn default() -> Self {
        Self::new(25.2)
    }
}

impl BaroTracker {
    pub const fn new(lat_deg: f64) -> Self {
        Self {
            has_sample: false,
            has_ref: false,
            ref_pressure_pa: 101_325.0,
            ref_z_m: 0.0,
            median_buf: [101_325.0; 5],
            median_len: 0,
            median_idx: 0,
            last_filt_pa: 101_325.0,
            last_unblanked_pa: 101_325.0,
            has_unblanked: false,
            last_mono_ns: 0,
            last_rel_h_m: 0.0,
            has_prev_rel_h: false,
            blank_until_ns: 0,
            lat_deg,
        }
    }

    pub fn has_sample(&self) -> bool {
        self.has_sample
    }

    /// Re-anchor relative altitude baseline (call ONLY when GNSS/elevation is trusted
    /// and `has_sample()` is true!).
    pub fn anchor(&mut self, pressure_pa: f64, z_m: f64) {
        if !(pressure_pa > 30_000.0 && pressure_pa < 120_000.0) {
            return;
        }
        self.has_ref = true;
        self.ref_pressure_pa = pressure_pa;
        self.ref_z_m = z_m;
        self.last_rel_h_m = 0.0;
        self.has_prev_rel_h = false;
    }

    /// Push raw barometer sample and return 5-sample median-filtered pressure.
    fn push_median(&mut self, p: f64) -> f64 {
        self.median_buf[self.median_idx] = p;
        self.median_idx = (self.median_idx + 1) % 5;
        if self.median_len < 5 {
            self.median_len += 1;
        }
        let mut tmp = self.median_buf;
        let n = self.median_len;
        // Insertion sort small fixed slice (zero alloc)
        for i in 1..n {
            let key = tmp[i];
            let mut j = i;
            while j > 0 && tmp[j - 1] > key {
                tmp[j] = tmp[j - 1];
                j -= 1;
            }
            tmp[j] = key;
        }
        tmp[n / 2]
    }

    /// Process raw barometer sample. Returns `Some((rel_h_m, z_ref_m, vert_rate_mps))`
    /// when unblanked; `None` during window-open / HVAC / tunnel-piston step artifacts.
    pub fn update(&mut self, s: &BaroSample) -> Option<(f64, f64, f64)> {
        if !(s.pressure_pa.is_finite() && s.pressure_pa > 30_000.0 && s.pressure_pa < 120_000.0) {
            return None;
        }
        let filt_pa = self.push_median(s.pressure_pa);
        self.has_sample = true;

        if !self.has_ref {
            self.anchor(filt_pa, 0.0);
            self.last_filt_pa = filt_pa;
            self.last_mono_ns = s.mono_ns;
            return None;
        }

        let dt_s = (s.mono_ns.saturating_sub(self.last_mono_ns)) as f64 * 1e-9;
        let dp = filt_pa - self.last_filt_pa;
        self.last_filt_pa = filt_pa;
        self.last_mono_ns = s.mono_ns;

        // Physical step gate on median-filtered pressure (> 60 Pa/s ≈ > 5.5 m/s sustained step)
        // Does NOT mutate `ref_pressure_pa` — freezes updates cleanly until transient passes!
        if self.median_len >= 5 && dt_s > 0.02 && dt_s < 2.0 && (dp / dt_s).abs() > 60.0 {
            self.blank_until_ns = s.mono_ns.saturating_add(3_000_000_000);
            self.has_prev_rel_h = false;
            return None;
        }
        if s.mono_ns < self.blank_until_ns {
            self.has_prev_rel_h = false;
            return None;
        }

        let g = somigliana_gravity(self.lat_deg, self.ref_z_m);
        let h_scale =
            baro_scale_height_m(s.ambient_temp_c as f64, s.relative_humidity_pct as f64, g);
        // Hypsometric equation: Δh = -H(T_v) * ln(P / P_ref)
        let rel_h = -h_scale * libm::log(filt_pa / self.ref_pressure_pa);
        let vert_rate = if self.has_prev_rel_h && dt_s > 0.02 && dt_s < 2.0 {
            (rel_h - self.last_rel_h_m) / dt_s
        } else {
            0.0
        };
        self.last_rel_h_m = rel_h;
        self.has_prev_rel_h = true;
        self.last_unblanked_pa = filt_pa;
        self.has_unblanked = true;
        Some((rel_h, self.ref_z_m, vert_rate))
    }

    pub fn is_blanked(&self, mono_ns: u64) -> bool {
        mono_ns < self.blank_until_ns
    }

    pub fn last_pressure_pa(&self) -> f64 {
        if self.has_unblanked {
            self.last_unblanked_pa
        } else {
            self.last_filt_pa
        }
    }
}
