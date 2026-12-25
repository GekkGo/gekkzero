//! Stable C ABI v1 for `GekkZero` (Swift XCFramework, Android NDK/JNI, C/C++, Python).
//!
//! Safety & Audit fixes applied (Systems Audit #1, #2, #9, #10):
//! - Uses `u8` (`0`/`1`) DTO fields instead of raw C `bool` to prevent UB on invalid bytes.
//! - Uses `ptr::read_unaligned` / `ptr::write_unaligned` so unaligned C buffers cannot UB.
//! - Marks `GekkZeroHandle` `!Send + !Sync` (`PhantomData<*mut ()>`) matching single-owner rule.
//! - Tracks `faulted: bool` poison flag if `catch_unwind` catches a panic in unwind builds.
//!   **IMPORTANT:** Workspace `[profile.release]` uses `panic = "abort"`; host callers needing
//!   unwind containment must compile `gekkzero-ffi` with a `panic = "unwind"` profile.
//! - Rejects invalid `capability_tier`, `thermal_state`, `osnma_status > 2`, and `band_id > 3`.
//! - Exposes `gekkzero_engine_flush` and `gekkzero_engine_set_transit_ambiguity`.

#![deny(clippy::all)]

use core::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};

use gekkzero_core::types::{
    BaroSample, CapabilityTier, CoarseAnchor, GnssFix, ImuSample, PositionSolution, RawGnssSummary,
    SensorEvent, SpeedSample, ThermalState,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

pub const GEKKZERO_ABI_VERSION: u32 = 1;

pub const GEKKZERO_OK: i32 = 0;
pub const GEKKZERO_ERR_INVALID_ARG: i32 = -1;
pub const GEKKZERO_ERR_POISONED: i32 = -2;
pub const GEKKZERO_ERR_PANIC: i32 = -3;
pub const GEKKZERO_ERR_SAMPLE_REFUSED: i32 = -4;

/// C-ABI safe `GnssFix` DTO using `u8` booleans (`0` or `1` strictly validated!).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiGnssFix {
    pub mono_ns: u64,
    pub utc_ns: u64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_ellipsoid_m: f64,
    pub h_acc_m: f32,
    pub v_acc_m: f32,
    pub vel_enu_mps: [f32; 3],
    pub speed_acc_mps: f32,
    pub has_velocity: u8,
    pub is_mock_or_simulated: u8,
    pub is_accessory_gnss: u8,
    pub ext_time_delta_s: f32,
}

/// C-ABI safe `RawGnssSummary` DTO using `u8` boolean (`0` or `1`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiRawGnssSummary {
    pub mono_ns: u64,
    pub time_nanos: i64,
    pub full_bias_nanos: i64,
    pub bias_nanos: f64,
    pub bias_unc_nanos: f64,
    pub drift_ns_per_s: f64,
    pub hw_clock_discontinuity_count: u32,
    pub band_id: u8,
    pub has_agc: u8,
    pub agc_level_db: f32,
    pub median_cn0_resid_dbhz: f32,
    pub cn0_mad_dbhz: f32,
    pub cross_sv_fading_corr: f32,
    pub raim_t_stat: f32,
    pub raim_dof: u16,
    pub sol_sep_d2: f32,
    pub sol_sep_dof: u16,
    pub osnma_status: u8,
    pub sv_count: u16,
}

/// C-ABI safe `PositionSolution` DTO (uses `u8` flags; exact 200-byte layout verified vs `gekkzero.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiPositionSolution {
    pub mono_ns: u64,
    pub utc_ns: u64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_ellipsoid_m: f64,
    pub alt_msl_m: f64,
    pub cov_enu_m2: [f64; 9],
    pub vel_enu_mps: [f32; 3],
    pub yaw_enu_rad: f32,
    pub bearing_true_deg: f32,
    pub yaw_std_rad: f32,
    pub hpl_m: f32,
    pub vpl_m: f32,
    pub hpl_is_overbound: u8,
    pub integrity_confidence: f32,
    pub spoof_score: f32,
    pub matched_tile_id: u32,
    pub matched_edge_id: u32,
    pub edge_progress_m: f32,
    pub deck_layer: i8,
    pub integrity: u8,
    pub nav_mode: u8,
    pub capability_tier: u8,
    pub continuity_break: u8,
    pub context_flags: u16,
    pub observability_mask: u32,
    pub active_fault_reasons: u64,
}

impl From<PositionSolution> for FfiPositionSolution {
    fn from(s: PositionSolution) -> Self {
        Self {
            mono_ns: s.mono_ns,
            utc_ns: s.utc_ns,
            lat_deg: s.lat_deg,
            lon_deg: s.lon_deg,
            alt_ellipsoid_m: s.alt_ellipsoid_m,
            alt_msl_m: s.alt_msl_m,
            cov_enu_m2: s.cov_enu_m2,
            vel_enu_mps: s.vel_enu_mps,
            yaw_enu_rad: s.yaw_enu_rad,
            bearing_true_deg: s.bearing_true_deg,
            yaw_std_rad: s.yaw_std_rad,
            hpl_m: s.hpl_m,
            vpl_m: s.vpl_m,
            hpl_is_overbound: s.hpl_is_overbound as u8,
            integrity_confidence: s.integrity_confidence,
            spoof_score: s.spoof_score,
            matched_tile_id: s.matched_tile_id,
            matched_edge_id: s.matched_edge_id,
            edge_progress_m: s.edge_progress_m,
            deck_layer: s.deck_layer,
            integrity: s.integrity as u8,
            nav_mode: s.nav_mode as u8,
            capability_tier: s.capability_tier as u8,
            continuity_break: s.continuity_break as u8,
            context_flags: s.context_flags,
            observability_mask: s.observability_mask,
            active_fault_reasons: s.active_fault_reasons,
        }
    }
}

/// Opaque single-owner handle (`!Send + !Sync` — must be used from one owning thread).
pub struct GekkZeroHandle {
    engine: GekkZeroEngine,
    faulted: bool,
    _not_send_sync: PhantomData<*mut ()>,
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_abi_version() -> u32 {
    GEKKZERO_ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_engine_create(capability_tier: u8) -> *mut GekkZeroHandle {
    let tier = match capability_tier {
        0 => CapabilityTier::PvtOnly,
        1 => CapabilityTier::RawGnss,
        2 => CapabilityTier::MultiAntOrOsnma,
        _ => return std::ptr::null_mut(),
    };
    catch_unwind(|| {
        let cfg = EngineConfig {
            capability_tier: tier,
            ..EngineConfig::default()
        };
        Box::into_raw(Box::new(GekkZeroHandle {
            engine: GekkZeroEngine::new(cfg),
            faulted: false,
            _not_send_sync: PhantomData,
        }))
    })
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `handle` must be null or a valid unfreed pointer from `gekkzero_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_destroy(handle: *mut GekkZeroHandle) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle));
    }));
}

fn with_handle<F>(handle: *mut GekkZeroHandle, f: F) -> i32
where
    F: FnOnce(&mut GekkZeroEngine) -> i32,
{
    if handle.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    // SAFETY: Caller guarantees exclusive validity of `handle`.
    let h = unsafe { &mut *handle };
    if h.faulted {
        return GEKKZERO_ERR_POISONED;
    }
    match catch_unwind(AssertUnwindSafe(|| f(&mut h.engine))) {
        Ok(rc) => rc,
        Err(_) => {
            h.faulted = true;
            GEKKZERO_ERR_PANIC
        }
    }
}

fn push(handle: *mut GekkZeroHandle, ev: SensorEvent) -> i32 {
    with_handle(handle, |eng| {
        if eng.push_event(ev) {
            GEKKZERO_OK
        } else {
            GEKKZERO_ERR_SAMPLE_REFUSED
        }
    })
}

/// # Safety
/// `handle` and `sample` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_imu(
    handle: *mut GekkZeroHandle,
    sample: *const ImuSample,
) -> i32 {
    if sample.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let s = unsafe { core::ptr::read_unaligned(sample) };
    push(handle, SensorEvent::Imu(s))
}

/// # Safety
/// `handle` and `sample` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_baro(
    handle: *mut GekkZeroHandle,
    sample: *const BaroSample,
) -> i32 {
    if sample.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let s = unsafe { core::ptr::read_unaligned(sample) };
    push(handle, SensorEvent::Baro(s))
}

/// # Safety
/// `handle` and `fix` must be valid non-null pointers; boolean `u8` fields must be `0` or `1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_gnss(
    handle: *mut GekkZeroHandle,
    fix: *const FfiGnssFix,
) -> i32 {
    if fix.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let f = unsafe { core::ptr::read_unaligned(fix) };
    if f.has_velocity > 1 || f.is_mock_or_simulated > 1 || f.is_accessory_gnss > 1 {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let conv = GnssFix {
        mono_ns: f.mono_ns,
        utc_ns: f.utc_ns,
        lat_deg: f.lat_deg,
        lon_deg: f.lon_deg,
        alt_ellipsoid_m: f.alt_ellipsoid_m,
        h_acc_m: f.h_acc_m,
        v_acc_m: f.v_acc_m,
        vel_enu_mps: f.vel_enu_mps,
        speed_acc_mps: f.speed_acc_mps,
        has_velocity: f.has_velocity != 0,
        is_mock_or_simulated: f.is_mock_or_simulated != 0,
        is_accessory_gnss: f.is_accessory_gnss != 0,
        ext_time_delta_s: f.ext_time_delta_s,
    };
    push(handle, SensorEvent::Gnss(conv))
}

/// # Safety
/// `handle` and `summary` must be valid non-null pointers; `band_id < 4`, `has_agc <= 1`, `osnma_status <= 2`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_raw_gnss(
    handle: *mut GekkZeroHandle,
    summary: *const FfiRawGnssSummary,
) -> i32 {
    if summary.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let r = unsafe { core::ptr::read_unaligned(summary) };
    if r.has_agc > 1 || r.band_id >= 4 || r.osnma_status > 2 {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let conv = RawGnssSummary {
        mono_ns: r.mono_ns,
        time_nanos: r.time_nanos,
        full_bias_nanos: r.full_bias_nanos,
        bias_nanos: r.bias_nanos,
        bias_unc_nanos: r.bias_unc_nanos,
        drift_ns_per_s: r.drift_ns_per_s,
        hw_clock_discontinuity_count: r.hw_clock_discontinuity_count,
        band_id: r.band_id,
        has_agc: r.has_agc != 0,
        agc_level_db: r.agc_level_db,
        median_cn0_resid_dbhz: r.median_cn0_resid_dbhz,
        cn0_mad_dbhz: r.cn0_mad_dbhz,
        cross_sv_fading_corr: r.cross_sv_fading_corr,
        raim_t_stat: r.raim_t_stat,
        raim_dof: r.raim_dof,
        sol_sep_d2: r.sol_sep_d2,
        sol_sep_dof: r.sol_sep_dof,
        osnma_status: r.osnma_status,
        sv_count: r.sv_count,
    };
    push(handle, SensorEvent::RawGnss(conv))
}

/// # Safety
/// `handle` and `sample` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_speed(
    handle: *mut GekkZeroHandle,
    sample: *const SpeedSample,
) -> i32 {
    if sample.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let s = unsafe { core::ptr::read_unaligned(sample) };
    push(handle, SensorEvent::Speed(s))
}

/// # Safety
/// `handle` and `anchor` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_push_coarse_anchor(
    handle: *mut GekkZeroHandle,
    anchor: *const CoarseAnchor,
) -> i32 {
    if anchor.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    let a = unsafe { core::ptr::read_unaligned(anchor) };
    push(handle, SensorEvent::CoarseAnchor(a))
}

/// Samples refused by the push functions, and samples accepted but discarded before processing.
///
/// # Safety
/// `handle`, `out_refused` and `out_dropped` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_get_lost_samples(
    handle: *mut GekkZeroHandle,
    out_refused: *mut u64,
    out_dropped: *mut u64,
) -> i32 {
    if out_refused.is_null() || out_dropped.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    with_handle(handle, |eng| {
        unsafe {
            core::ptr::write_unaligned(out_refused, eng.rejected_count);
            core::ptr::write_unaligned(out_dropped, eng.reorder.dropped_count);
        }
        GEKKZERO_OK
    })
}

/// # Safety
/// `handle` must be a valid non-null pointer; `thermal_state` must be in `0..=3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_set_thermal(
    handle: *mut GekkZeroHandle,
    thermal_state: u8,
) -> i32 {
    let ts = match thermal_state {
        0 => ThermalState::Nominal,
        1 => ThermalState::Fair,
        2 => ThermalState::Serious,
        3 => ThermalState::Critical,
        _ => return GEKKZERO_ERR_INVALID_ARG,
    };
    with_handle(handle, |eng| {
        eng.set_thermal_state(ts);
        GEKKZERO_OK
    })
}

/// # Safety
/// `handle` must be a valid non-null pointer; `active` must be `0` or `1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_set_transit_ambiguity(
    handle: *mut GekkZeroHandle,
    active: u8,
) -> i32 {
    if active > 1 {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    with_handle(handle, |eng| {
        eng.set_transit_ambiguity(active != 0);
        GEKKZERO_OK
    })
}

/// # Safety
/// `handle` and `out_sol` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_step(
    handle: *mut GekkZeroHandle,
    now_mono_ns: u64,
    out_sol: *mut FfiPositionSolution,
) -> i32 {
    if out_sol.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    with_handle(handle, |eng| {
        let sol = FfiPositionSolution::from(eng.step(now_mono_ns));
        unsafe { core::ptr::write_unaligned(out_sol, sol) };
        GEKKZERO_OK
    })
}

/// Flush all queued events immediately (for deterministic shutdown / replay end).
///
/// # Safety
/// `handle` and `out_sol` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gekkzero_engine_flush(
    handle: *mut GekkZeroHandle,
    now_mono_ns: u64,
    out_sol: *mut FfiPositionSolution,
) -> i32 {
    if out_sol.is_null() {
        return GEKKZERO_ERR_INVALID_ARG;
    }
    with_handle(handle, |eng| {
        let sol = FfiPositionSolution::from(eng.flush(now_mono_ns));
        unsafe { core::ptr::write_unaligned(out_sol, sol) };
        GEKKZERO_OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_layout_validation_and_lifecycle() {
        assert_eq!(core::mem::size_of::<ImuSample>(), 64);
        assert_eq!(core::mem::size_of::<BaroSample>(), 24);
        assert_eq!(core::mem::size_of::<FfiGnssFix>(), 72);
        assert_eq!(core::mem::size_of::<FfiRawGnssSummary>(), 96);
        assert_eq!(core::mem::size_of::<FfiPositionSolution>(), 200);
        assert!(gekkzero_engine_create(9).is_null());

        unsafe {
            gekkzero_engine_destroy(std::ptr::null_mut());
            let h = gekkzero_engine_create(1);
            assert!(!h.is_null());
            assert_eq!(gekkzero_engine_set_thermal(h, 99), -1);
            assert_eq!(gekkzero_engine_set_transit_ambiguity(h, 2), -1);
            let bad_raw = FfiRawGnssSummary {
                mono_ns: 1,
                time_nanos: 1,
                full_bias_nanos: 0,
                bias_nanos: 0.0,
                bias_unc_nanos: 0.0,
                drift_ns_per_s: 0.0,
                hw_clock_discontinuity_count: 0,
                band_id: 9,
                has_agc: 0,
                agc_level_db: 0.0,
                median_cn0_resid_dbhz: 0.0,
                cn0_mad_dbhz: 0.0,
                cross_sv_fading_corr: 0.0,
                raim_t_stat: 0.0,
                raim_dof: 0,
                sol_sep_d2: 0.0,
                sol_sep_dof: 0,
                osnma_status: 0,
                sv_count: 0,
            };
            assert_eq!(gekkzero_engine_push_raw_gnss(h, &bad_raw), -1);
            let mut sol = core::mem::zeroed::<FfiPositionSolution>();
            assert_eq!(gekkzero_engine_flush(h, 1_100_000_000, &mut sol), 0);
            assert_eq!(sol.mono_ns, 1_100_000_000);
            gekkzero_engine_destroy(h);
        }
    }

    #[test]
    fn a_panic_is_contained_and_poisons_the_handle() {
        let h = gekkzero_engine_create(1);
        assert_eq!(
            with_handle(h, |_| panic!("expected in this test")),
            GEKKZERO_ERR_PANIC
        );
        assert_eq!(with_handle(h, |_| GEKKZERO_OK), GEKKZERO_ERR_POISONED);
        unsafe { gekkzero_engine_destroy(h) };
    }
}
