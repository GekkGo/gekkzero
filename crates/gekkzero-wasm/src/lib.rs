//! Compact zero-dependency `wasm32-unknown-unknown` `cdylib` exposing GekkZero's
//! pure `#![no_std]` engine via a minimal flat C ABI (zero JS bundler required!).

#![no_std]
#![deny(clippy::all)]

#[cfg(not(test))]
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use gekkzero_core::types::{
    BaroSample, CapabilityTier, GnssFix, ImuSample, PositionSolution, RawGnssSummary, SensorEvent,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}

// Single-threaded WASM linear-memory static instance (zero heap allocator linked!).
static mut ENGINE: Option<GekkZeroEngine> = None;
static mut LAST_SOL: PositionSolution = PositionSolution {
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
    integrity: gekkzero_core::types::IntegrityState::Uninit,
    nav_mode: gekkzero_core::types::NavMode::Initializing,
    capability_tier: CapabilityTier::PvtOnly,
    continuity_break: false,
    context_flags: 0,
    observability_mask: 0,
    active_fault_reasons: 0,
};
static INITIALIZED: AtomicBool = AtomicBool::new(false);

fn get_engine() -> &'static mut GekkZeroEngine {
    // SAFETY: wasm32-unknown-unknown target without atomics/threads is single-threaded.
    unsafe {
        if !INITIALIZED.load(Ordering::Relaxed) {
            ENGINE = Some(GekkZeroEngine::new(EngineConfig::default()));
            INITIALIZED.store(true, Ordering::Relaxed);
        }
        (*core::ptr::addr_of_mut!(ENGINE)).as_mut().unwrap()
    }
}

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
        ENGINE = Some(GekkZeroEngine::new(cfg));
        INITIALIZED.store(true, Ordering::Relaxed);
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
    get_engine().push_event(SensorEvent::Imu(ImuSample {
        mono_ns,
        accel_mps2: [ax, ay, az],
        gyro_rad_s: [gx, gy, gz],
        die_temp_c,
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_push_baro(mono_ns: u64, pressure_pa: f64, ambient_c: f32, rh_pct: f32) {
    get_engine().push_event(SensorEvent::Baro(BaroSample {
        mono_ns,
        pressure_pa,
        ambient_temp_c: ambient_c,
        relative_humidity_pct: rh_pct,
    }));
}

#[unsafe(no_mangle)]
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
    get_engine().push_event(SensorEvent::RawGnss(RawGnssSummary {
        mono_ns,
        time_nanos: mono_ns as i64,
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
}

#[unsafe(no_mangle)]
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
    get_engine().push_event(SensorEvent::Gnss(GnssFix {
        mono_ns,
        utc_ns: mono_ns,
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
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_step(now_mono_ns: u64) -> *const PositionSolution {
    let sol = get_engine().flush(now_mono_ns);
    unsafe {
        LAST_SOL = sol;
        core::ptr::addr_of!(LAST_SOL)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_lat() -> f64 {
    unsafe { LAST_SOL.lat_deg }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_lon() -> f64 {
    unsafe { LAST_SOL.lon_deg }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_hpl() -> f32 {
    unsafe { LAST_SOL.hpl_m }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_integrity() -> u8 {
    unsafe { LAST_SOL.integrity as u8 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_spoof_score() -> f32 {
    unsafe { LAST_SOL.spoof_score }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_nav_mode() -> u8 {
    unsafe { LAST_SOL.nav_mode as u8 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_alt_msl() -> f64 {
    unsafe { LAST_SOL.alt_msl_m }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_bearing_deg() -> f32 {
    unsafe { LAST_SOL.bearing_true_deg }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_confidence() -> f32 {
    unsafe { LAST_SOL.integrity_confidence }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_fault_lo() -> u32 {
    unsafe { LAST_SOL.active_fault_reasons as u32 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_fault_hi() -> u32 {
    unsafe { (LAST_SOL.active_fault_reasons >> 32) as u32 }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_vx() -> f32 {
    unsafe { LAST_SOL.vel_enu_mps[0] }
}

#[unsafe(no_mangle)]
pub extern "C" fn gekkzero_last_vy() -> f32 {
    unsafe { LAST_SOL.vel_enu_mps[1] }
}
