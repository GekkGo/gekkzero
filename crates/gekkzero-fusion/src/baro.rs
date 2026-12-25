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

/// No road climbs or falls faster (~5.5 m/s): a window, the fan or a tunnel portal.
const STEP_GATE_PA_PER_S: f64 = 60.0;
/// Shortest time over which the rate is judged. Between two samples of a 25 Hz stream, the sensor's
/// noise alone looks faster than the gate.
const STEP_GATE_BASE_S: f64 = 0.5;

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
    /// Reference sample of the step gate.
    gate_ns: u64,
    gate_pa: f64,
    /// A step was blanked: the reference no longer belongs to the height it was taken at.
    needs_anchor: bool,
    m_per_pa: f64,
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
            gate_ns: 0,
            gate_pa: 101_325.0,
            needs_anchor: false,
            m_per_pa: 0.083,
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
        self.needs_anchor = false;
    }

    /// `true` once an artifact has passed, until the next [`BaroTracker::anchor`].
    pub fn needs_anchor(&self) -> bool {
        self.needs_anchor
    }

    /// Height per pressure at the last sample (m/Pa).
    pub fn m_per_pa(&self) -> f64 {
        self.m_per_pa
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

        let g = somigliana_gravity(self.lat_deg, self.ref_z_m);
        let h_scale =
            baro_scale_height_m(s.ambient_temp_c as f64, s.relative_humidity_pct as f64, g);
        self.m_per_pa = h_scale / filt_pa;

        if !self.has_ref {
            self.anchor(filt_pa, 0.0);
            self.last_filt_pa = filt_pa;
            self.last_mono_ns = s.mono_ns;
            self.gate_ns = s.mono_ns;
            self.gate_pa = filt_pa;
            return None;
        }

        let dt_s = (s.mono_ns.saturating_sub(self.last_mono_ns)) as f64 * 1e-9;
        self.last_filt_pa = filt_pa;
        self.last_mono_ns = s.mono_ns;

        // Physical step gate on median-filtered pressure.
        // Does NOT mutate `ref_pressure_pa` — freezes updates cleanly until transient passes!
        let gate_dt_s = (s.mono_ns.saturating_sub(self.gate_ns)) as f64 * 1e-9;
        let stepped = self.median_len >= 5
            && gate_dt_s < 2.0
            && (filt_pa - self.gate_pa).abs()
                > STEP_GATE_PA_PER_S * gate_dt_s.max(STEP_GATE_BASE_S);
        if stepped || gate_dt_s >= STEP_GATE_BASE_S || self.median_len < 5 {
            self.gate_ns = s.mono_ns;
            self.gate_pa = filt_pa;
        }
        if stepped {
            self.blank_until_ns = s.mono_ns.saturating_add(3_000_000_000);
            self.has_prev_rel_h = false;
            self.needs_anchor = true;
            return None;
        }
        if s.mono_ns < self.blank_until_ns {
            self.has_prev_rel_h = false;
            return None;
        }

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

#[cfg(test)]
mod tests {
    use super::*;
    use gekkzero_core::rng::ChaCha8Rng;

    fn sample(t_s: f64, pressure_pa: f64) -> BaroSample {
        BaroSample {
            mono_ns: (t_s * 1e9) as u64,
            pressure_pa,
            ambient_temp_c: 30.0,
            relative_humidity_pct: 50.0,
        }
    }

    /// The step gate must see the pressure, not the sample rate.
    #[test]
    fn step_gate_does_not_depend_on_the_sample_rate() {
        for hz in [1.0, 5.0, 10.0, 25.0, 50.0] {
            let mut rng = ChaCha8Rng::from_seed_u64(7);
            let mut baro = BaroTracker::default();
            let (mut blanked, mut blanked_after_step) = (0, 0);
            for k in 0..(60.0 * hz) as u32 {
                let t = f64::from(k) / hz;
                // Climbing at 2 m/s, and a window that opens after 40 s.
                let step = if t > 40.0 { -200.0 } else { 0.0 };
                let pa = 101_000.0 - 23.0 * t + step + 2.0 * rng.next_normal();
                let none = baro.update(&sample(t, pa)).is_none();
                if (1.0..=40.0).contains(&t) {
                    blanked += u32::from(none);
                } else if t > 40.0 {
                    blanked_after_step += u32::from(none);
                }
            }
            assert_eq!(blanked, 0, "{hz} Hz");
            let blanked_s = f64::from(blanked_after_step) / hz;
            assert!((2.0..6.0).contains(&blanked_s), "{hz} Hz: {blanked_s} s");
            assert!(baro.needs_anchor());
        }
    }
}
