//! What a C caller sees: return codes and the solution before a first fix.

use gekkzero_core::types::{BaroSample, ImuSample, IntegrityState, NavMode};
use gekkzero_ffi::*;

const T0: u64 = 1_000_000_000;

struct Engine(*mut GekkZeroHandle);

impl Engine {
    fn new() -> Self {
        let handle = gekkzero_engine_create(1);
        assert!(!handle.is_null());
        Self(handle)
    }

    fn imu(&self, s: ImuSample) -> i32 {
        unsafe { gekkzero_engine_push_imu(self.0, &s) }
    }

    fn gnss(&self, f: FfiGnssFix) -> i32 {
        unsafe { gekkzero_engine_push_gnss(self.0, &f) }
    }

    fn step(&self, now: u64) -> FfiPositionSolution {
        let mut sol = core::mem::MaybeUninit::uninit();
        unsafe {
            assert_eq!(gekkzero_engine_step(self.0, now, sol.as_mut_ptr()), 0);
            sol.assume_init()
        }
    }

    fn flush(&self, now: u64) -> FfiPositionSolution {
        let mut sol = core::mem::MaybeUninit::uninit();
        unsafe {
            assert_eq!(gekkzero_engine_flush(self.0, now, sol.as_mut_ptr()), 0);
            sol.assume_init()
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { gekkzero_engine_destroy(self.0) };
    }
}

fn imu(mono_ns: u64) -> ImuSample {
    ImuSample {
        mono_ns,
        accel_mps2: [0.0, 0.0, 9.7897],
        gyro_rad_s: [0.0; 3],
        die_temp_c: f32::NAN,
    }
}

fn fix(mono_ns: u64) -> FfiGnssFix {
    FfiGnssFix {
        mono_ns,
        utc_ns: 0,
        lat_deg: 25.2,
        lon_deg: 55.27,
        alt_ellipsoid_m: -17.2,
        h_acc_m: 3.0,
        v_acc_m: 5.0,
        vel_enu_mps: [20.0, 0.0, 0.0],
        speed_acc_mps: 0.4,
        has_velocity: 1,
        is_mock_or_simulated: 0,
        is_accessory_gnss: 0,
        ext_time_delta_s: f32::NAN,
    }
}

#[test]
fn impossible_samples_return_a_documented_code_and_leave_the_handle_usable() {
    let eng = Engine::new();
    assert_eq!(eng.gnss(fix(T0)), GEKKZERO_OK);

    let mut bad_imu = imu(T0);
    bad_imu.gyro_rad_s[1] = f64::NAN;
    assert_eq!(eng.imu(bad_imu), GEKKZERO_ERR_SAMPLE_REFUSED);
    let mut bad_fix = fix(T0);
    bad_fix.lat_deg = f64::INFINITY;
    assert_eq!(eng.gnss(bad_fix), GEKKZERO_ERR_SAMPLE_REFUSED);
    let mut ios_invalid = fix(T0);
    ios_invalid.h_acc_m = -1.0;
    assert_eq!(eng.gnss(ios_invalid), GEKKZERO_ERR_SAMPLE_REFUSED);
    let bad_baro = BaroSample {
        mono_ns: T0,
        pressure_pa: f64::NAN,
        ambient_temp_c: f32::NAN,
        relative_humidity_pct: f32::NAN,
    };
    let rc = unsafe { gekkzero_engine_push_baro(eng.0, &bad_baro) };
    assert_eq!(rc, GEKKZERO_ERR_SAMPLE_REFUSED);

    // A flag that is neither 0 nor 1 is a caller bug, not a bad measurement.
    let mut bad_flag = fix(T0);
    bad_flag.has_velocity = 2;
    assert_eq!(eng.gnss(bad_flag), GEKKZERO_ERR_INVALID_ARG);

    assert_eq!(eng.imu(imu(T0 + 10_000_000)), GEKKZERO_OK);
    let sol = eng.flush(T0 + 10_000_000);
    assert_eq!(sol.integrity, IntegrityState::Nominal as u8);
    assert!((sol.lat_deg - 25.2).abs() < 1e-6 && sol.hpl_m > 1.0);
}

#[test]
fn there_is_no_position_until_nav_mode_leaves_initializing() {
    let eng = Engine::new();
    let empty = |sol: FfiPositionSolution| {
        assert_eq!(sol.nav_mode, NavMode::Initializing as u8);
        assert_eq!((sol.lat_deg, sol.lon_deg), (0.0, 0.0));
        assert_eq!((sol.hpl_m, sol.vpl_m), (1_000.0, 1_000.0));
        assert_eq!(sol.hpl_is_overbound, 0);
        sol.integrity
    };
    assert_eq!(empty(eng.step(T0)), IntegrityState::Uninit as u8);

    let mut mock = fix(T0);
    mock.is_mock_or_simulated = 1;
    assert_eq!(eng.gnss(mock), GEKKZERO_OK);
    assert_eq!(empty(eng.flush(T0)), IntegrityState::ConfirmedSpoof as u8);

    assert_eq!(eng.gnss(fix(T0 + 1)), GEKKZERO_OK);
    assert_ne!(eng.flush(T0 + 1).nav_mode, NavMode::Initializing as u8);
}

#[test]
fn step_without_new_samples_keeps_the_position_and_reports_the_outage() {
    let eng = Engine::new();
    eng.gnss(fix(T0));
    eng.flush(T0);
    let sol = eng.step(T0 + 1_900_000_000);
    assert_eq!(sol.integrity, IntegrityState::Nominal as u8);
    let sol = eng.step(T0 + 2_100_000_000);
    assert_eq!(sol.integrity, IntegrityState::JammedDenied as u8);
    assert_eq!(sol.mono_ns, T0 + 2_100_000_000);
    assert!((sol.lat_deg - 25.2).abs() < 1e-3);
}
