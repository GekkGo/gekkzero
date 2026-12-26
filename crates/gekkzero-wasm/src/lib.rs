//! Compact zero-dependency `wasm32-unknown-unknown` `cdylib` exposing GekkZero's
//! pure `#![no_std]` engine via a flat C ABI.
//!
//! Fixed Systems Audit #3, #4, #16:
//! - `#[panic_handler]` traps cleanly via `core::arch::wasm32::unreachable()` (no 100% CPU hang!).
//! - Compile-time error if `+atomics` is enabled (single-threaded cell only).
//! - Replaces `static mut` + misleading `AtomicBool` with `UnsafeCell` + re-entrancy guard.
//! - Uses `i64::try_from(mono_ns)` (no silent wraparound).

#![no_std]
#![deny(clippy::all)]

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
compile_error!("gekkzero-wasm single-threaded static cell cannot be compiled with +atomics");

use core::cell::UnsafeCell;
#[cfg(not(test))]
use core::panic::PanicInfo;

use gekkzero_core::types::{
    BaroSample, CapabilityTier, GnssFix, ImuSample, IntegrityState, NavMode, PositionSolution,
    RawGnssSummary, SensorEvent,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::unreachable()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        loop {}
    }
}

struct SingleThreadCell {
    engine: UnsafeCell<Option<GekkZeroEngine>>,
    last_sol: UnsafeCell<PositionSolution>,
    in_use: UnsafeCell<bool>,
}

// SAFETY: Compiled exclusively for single-threaded targets (guarded by compile_error! above).
unsafe impl Sync for SingleThreadCell {}

const DEFAULT_SOL: PositionSolution = PositionSolution {
    mono_ns: 0,
    utc_ns: 0,
    lat_deg: 0.0,
    lon_deg: 0.0,
    alt_ellipsoid_m: 0.0,
    alt_msl_m: 0.0,
    cov_enu_m2: [0.0; 9],
    vel_enu_mps: [0.0; 3],
    yaw_enu_rad: 0.0,
    bearing_true_deg: 0.0,
    yaw_std_rad: core::f32::consts::PI,
    hpl_m: 1_000.0,
    vpl_m: 1_000.0,
    hpl_is_overbound: false,
    integrity_confidence: 0.0,
    spoof_score: 0.0,
    matched_tile_id: 0,
    matched_edge_id: 0,
    edge_progress_m: 0.0,
    deck_layer: 0,
    integrity: IntegrityState::Uninit,
    nav_mode: NavMode::Initializing,
    capability_tier: CapabilityTier::RawGnss,
    continuity_break: false,
    context_flags: 0,
    observability_mask: 0,
    active_fault_reasons: 0,
};

static STATE: SingleThreadCell = SingleThreadCell {
    engine: UnsafeCell::new(None),
    last_sol: UnsafeCell::new(DEFAULT_SOL),
    in_use: UnsafeCell::new(false),
};

fn with_engine<R>(f: impl FnOnce(&mut GekkZeroEngine) -> R) -> Option<R> {
    // SAFETY: Single-threaded execution with dynamic re-entrancy guard.
    unsafe {
        if *STATE.in_use.get() {
            return None;
        }
        *STATE.in_use.get() = true;
        let slot = &mut *STATE.engine.get();
        if slot.is_none() {
            *slot = Some(GekkZeroEngine::new(EngineConfig::default()));
        }
        let res = slot.as_mut().map(f);
        *STATE.in_use.get() = false;
        res
    }
}

fn read_last<R>(f: impl FnOnce(&PositionSolution) -> R) -> R {
    // SAFETY: Single-threaded; no aliasing mutable borrow exists outside `gekkzero_step`.
    unsafe { f(&*STATE.last_sol.get()) }
}

/// Start over with a new engine. An unknown tier falls back to `PvtOnly`, the one that never claims
/// an overbound.
#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_init(capability_tier: u8) {
    let tier = match capability_tier {
        1 => CapabilityTier::RawGnss,
        2 => CapabilityTier::MultiAntOrOsnma,
        _ => CapabilityTier::PvtOnly,
    };
    let cfg = EngineConfig {
        capability_tier: tier,
        ..EngineConfig::default()
    };
    unsafe {
        if *STATE.in_use.get() {
            return;
        }
        *STATE.engine.get() = Some(GekkZeroEngine::new(cfg));
        let mut sol = DEFAULT_SOL;
        sol.capability_tier = tier;
        *STATE.last_sol.get() = sol;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_push_imu(
    mono_ns: u64,
    ax: f64,
    ay: f64,
    az: f64,
    gx: f64,
    gy: f64,
    gz: f64,
    die_temp_c: f32,
) {
    with_engine(|e| {
        e.push_event(SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [ax, ay, az],
            gyro_rad_s: [gx, gy, gz],
            die_temp_c,
        }));
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_push_baro(mono_ns: u64, pressure_pa: f64, ambient_c: f32, rh_pct: f32) {
    with_engine(|e| {
        e.push_event(SensorEvent::Baro(BaroSample {
            mono_ns,
            pressure_pa,
            ambient_temp_c: ambient_c,
            relative_humidity_pct: rh_pct,
        }));
    });
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn gekkzero_push_raw_gnss(
    mono_ns: u64,
    agc_db: f32,
    has_agc: u8,
    cn0_resid: f32,
    cn0_mad: f32,
    corr: f32,
    raim_t: f32,
    raim_dof: u16,
    sol_sep_d2: f32,
    sv_count: u16,
) {
    let time_nanos = i64::try_from(mono_ns).unwrap_or(i64::MAX);
    with_engine(|e| {
        e.push_event(SensorEvent::RawGnss(RawGnssSummary {
            mono_ns,
            time_nanos,
            band_id: 0,
            has_agc: has_agc != 0,
            agc_level_db: agc_db,
            median_cn0_resid_dbhz: cn0_resid,
            cn0_mad_dbhz: cn0_mad,
            cross_sv_fading_corr: corr,
            raim_t_stat: raim_t,
            raim_dof,
            sol_sep_d2,
            sol_sep_dof: if sol_sep_d2.is_finite() { 2 } else { 0 },
            sv_count,
            ..RawGnssSummary::default()
        }));
    });
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn gekkzero_push_gnss(
    mono_ns: u64,
    lat_deg: f64,
    lon_deg: f64,
    alt_ell_m: f64,
    h_acc_m: f32,
    vx: f32,
    vy: f32,
    vz: f32,
    has_vel: u8,
    is_mock: u8,
    ext_time_delta_s: f32,
) {
    with_engine(|e| {
        e.push_event(SensorEvent::Gnss(GnssFix {
            mono_ns,
            utc_ns: 0,
            lat_deg,
            lon_deg,
            alt_ellipsoid_m: alt_ell_m,
            h_acc_m,
            v_acc_m: 5.0,
            vel_enu_mps: [vx, vy, vz],
            speed_acc_mps: 0.4,
            has_velocity: has_vel != 0,
            is_mock_or_simulated: is_mock != 0,
            is_accessory_gnss: false,
            ext_time_delta_s,
        }));
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_step(now_mono_ns: u64) -> *const PositionSolution {
    if let Some(sol) = with_engine(|e| e.flush(now_mono_ns)) {
        unsafe {
            *STATE.last_sol.get() = sol;
        }
    }
    STATE.last_sol.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_lat() -> f64 {
    read_last(|s| s.lat_deg)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_lon() -> f64 {
    read_last(|s| s.lon_deg)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_hpl() -> f32 {
    read_last(|s| s.hpl_m)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_hpl_overbound() -> u8 {
    read_last(|s| s.hpl_is_overbound as u8)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_integrity() -> u8 {
    read_last(|s| s.integrity as u8)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_spoof_score() -> f32 {
    read_last(|s| s.spoof_score)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_nav_mode() -> u8 {
    read_last(|s| s.nav_mode as u8)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_alt_msl() -> f64 {
    read_last(|s| s.alt_msl_m)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_bearing_deg() -> f32 {
    read_last(|s| s.bearing_true_deg)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_confidence() -> f32 {
    read_last(|s| s.integrity_confidence)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_fault_lo() -> u32 {
    read_last(|s| s.active_fault_reasons as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_fault_hi() -> u32 {
    read_last(|s| (s.active_fault_reasons >> 32) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_vx() -> f32 {
    read_last(|s| s.vel_enu_mps[0])
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_vy() -> f32 {
    read_last(|s| s.vel_enu_mps[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tier_is_the_conservative_one_and_monotonic_time_is_not_utc() {
        gekkzero_init(9);
        gekkzero_push_gnss(
            1_000_000_000,
            25.2,
            55.27,
            -17.2,
            3.0,
            20.0,
            0.0,
            0.0,
            1,
            0,
            f32::NAN,
        );
        let sol = unsafe { &*gekkzero_step(1_000_000_000) };
        assert_eq!(sol.capability_tier, CapabilityTier::PvtOnly);
        assert_eq!(sol.integrity, IntegrityState::Nominal);
        assert!(!sol.hpl_is_overbound);
        assert_eq!(sol.utc_ns, 0);
    }
}
