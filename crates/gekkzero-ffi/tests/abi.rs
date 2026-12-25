//! What a C caller sees: return codes, the solution before a first fix, and the loss counters.

use gekkzero_core::types::{
    BaroSample, CoarseAnchor, ImuSample, IntegrityState, NavMode, SpeedSample, fault_reasons,
};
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

    fn speed(&self, s: SpeedSample) -> i32 {
        unsafe { gekkzero_engine_push_speed(self.0, &s) }
    }

    fn anchor(&self, a: CoarseAnchor) -> i32 {
        unsafe { gekkzero_engine_push_coarse_anchor(self.0, &a) }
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

    /// `(refused, dropped)`
    fn lost(&self) -> (u64, u64) {
        let (mut refused, mut dropped) = (0, 0);
        unsafe {
            let rc = gekkzero_engine_get_lost_samples(self.0, &mut refused, &mut dropped);
            assert_eq!(rc, GEKKZERO_OK);
        }
        (refused, dropped)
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

#[test]
fn lost_samples_are_counted() {
    let eng = Engine::new();
    assert_eq!(eng.lost(), (0, 0));
    let mut bad = imu(T0);
    bad.accel_mps2[0] = f64::NAN;
    eng.imu(bad);
    assert_eq!(eng.lost(), (1, 0));
    // One hour ahead: accepted, because only the next step knows the current time.
    assert_eq!(eng.imu(imu(T0 + 3_600_000_000_000)), GEKKZERO_OK);
    eng.step(T0);
    assert_eq!(eng.lost(), (1, 1));
    // 300 samples without a step do not fit into the 256-slot queue.
    for k in 0..300 {
        eng.imu(imu(T0 + k));
    }
    assert_eq!(eng.lost(), (1, 45));
    let rc = unsafe {
        gekkzero_engine_get_lost_samples(eng.0, std::ptr::null_mut(), std::ptr::null_mut())
    };
    assert_eq!(rc, GEKKZERO_ERR_INVALID_ARG);
}

#[test]
fn vehicle_speed_bounds_the_velocity_during_an_outage() {
    let speed_after_outage = |with_odometer: bool| {
        let eng = Engine::new();
        eng.gnss(fix(T0));
        for k in 0..1_000 {
            let mono_ns = T0 + k * 10_000_000;
            // An accelerometer bias of 0.3 m/s^2 along the direction of travel.
            let mut s = imu(mono_ns);
            s.accel_mps2[0] = 0.3;
            eng.imu(s);
            if with_odometer && k % 10 == 0 {
                let sample = SpeedSample {
                    mono_ns,
                    speed_mps: 20.0,
                    std_mps: 0.3,
                };
                assert_eq!(eng.speed(sample), GEKKZERO_OK);
            }
            eng.step(mono_ns);
        }
        eng.flush(T0 + 10_000_000_000).vel_enu_mps[0]
    };
    let (without, with) = (speed_after_outage(false), speed_after_outage(true));
    assert!((without - 20.0).abs() > 2.0, "{without}");
    assert!((with - 20.0).abs() < 0.5, "{with}");
}

#[test]
fn a_distant_coarse_anchor_raises_a_conflict() {
    let faults = |anchor_lat_deg: f64| {
        let eng = Engine::new();
        eng.gnss(fix(T0));
        let anchor = CoarseAnchor {
            mono_ns: T0 + 1,
            lat_deg: anchor_lat_deg,
            lon_deg: 55.27,
            radius_m: 800.0,
        };
        assert_eq!(eng.anchor(anchor), GEKKZERO_OK);
        eng.gnss(fix(T0 + 100_000_000));
        eng.flush(T0 + 100_000_000).active_fault_reasons
    };
    assert_eq!(faults(25.21) & fault_reasons::CELL_WIFI_CONFLICT, 0);
    assert_ne!(faults(25.6) & fault_reasons::CELL_WIFI_CONFLICT, 0);
}
