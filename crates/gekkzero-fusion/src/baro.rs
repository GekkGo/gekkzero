//! Temperature- and humidity-aware barometer tracker with HVAC/window/piston artifact blanking.

use gekkzero_core::math::{baro_scale_height_m, somigliana_gravity};
use gekkzero_core::types::BaroSample;

#[derive(Clone, Copy, Debug)]
pub struct BaroTracker {
    has_ref: bool,
    ref_pressure_pa: f64,
    ref_z_m: f64,
    last_pressure_pa: f64,
    last_mono_ns: u64,
    last_rel_h_m: f64,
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
            has_ref: false,
            ref_pressure_pa: 101_325.0,
            ref_z_m: 0.0,
            last_pressure_pa: 101_325.0,
            last_mono_ns: 0,
            last_rel_h_m: 0.0,
            blank_until_ns: 0,
            lat_deg,
        }
    }

    /// Re-anchor relative altitude baseline (call ONLY when GNSS/elevation is trusted).
    pub fn anchor(&mut self, pressure_pa: f64, z_m: f64) {
        self.has_ref = true;
        self.ref_pressure_pa = pressure_pa;
        self.ref_z_m = z_m;
        self.last_rel_h_m = 0.0;
    }

    /// Process raw barometer sample. Returns `Some((rel_h_m, z_ref_m, vert_rate_mps))`
    /// when unblanked; `None` during window-open / HVAC / tunnel-piston step artifacts.
    pub fn update(&mut self, s: &BaroSample) -> Option<(f64, f64, f64)> {
        if !(s.pressure_pa > 30_000.0 && s.pressure_pa < 120_000.0) {
            return None;
        }
        if !self.has_ref {
            self.anchor(s.pressure_pa, 0.0);
            self.last_pressure_pa = s.pressure_pa;
            self.last_mono_ns = s.mono_ns;
            return None;
        }
        let dt_s = (s.mono_ns.saturating_sub(self.last_mono_ns)) as f64 * 1e-9;
        let dp = s.pressure_pa - self.last_pressure_pa;
        self.last_pressure_pa = s.pressure_pa;
        self.last_mono_ns = s.mono_ns;

        // Artifact blanking: instant window suction / door slam / HVAC flap step (>25 Pa/s)
        if dt_s > 0.0 && dt_s < 2.0 && (dp / dt_s).abs() > 25.0 {
            self.blank_until_ns = s.mono_ns.saturating_add(3_000_000_000); // freeze 3 s
            // Re-baseline pressure after transient step settles
            self.ref_pressure_pa += dp;
            return None;
        }
        if s.mono_ns < self.blank_until_ns {
            return None;
        }

        let g = somigliana_gravity(self.lat_deg, self.ref_z_m);
        let h_scale = baro_scale_height_m(
            s.ambient_temp_c as f64,
            s.relative_humidity_pct as f64,
            g,
        );
        // Hypsometric equation: Δh = -H(T_v) * ln(P / P_ref)
        let rel_h = -h_scale * libm::log(s.pressure_pa / self.ref_pressure_pa);
        let vert_rate = if dt_s > 0.01 && dt_s < 2.0 {
            (rel_h - self.last_rel_h_m) / dt_s
        } else {
            0.0
        };
        self.last_rel_h_m = rel_h;
        Some((rel_h, self.ref_z_m, vert_rate))
    }

    pub fn last_pressure_pa(&self) -> f64 {
        self.last_pressure_pa
    }
}
