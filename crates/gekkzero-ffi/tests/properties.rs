//! Properties of the C ABI on seeded random input. CONTRIBUTING.md says how to repeat a failing seed.

use core::mem::{MaybeUninit, align_of, size_of};

use gekkzero_core::rng::ChaCha8Rng;
use gekkzero_core::types::{
    BaroSample, CoarseAnchor, ImuSample, IntegrityState, NavMode, SpeedSample,
};
use gekkzero_ffi::*;

/// `0..n`, or the range in `GEKKZERO_SEEDS`.
fn seeds(n: u64) -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("GEKKZERO_SEEDS") else {
        return 0..n;
    };
    let (from, to) = range.split_once("..").expect("a range such as 17..18");
    from.parse().unwrap()..to.parse().unwrap()
}

struct Gen(ChaCha8Rng);

impl Gen {
    /// Prints the seed, which the output of a failing test ends with.
    fn new(seed: u64) -> Self {
        println!("seed {seed}");
        Self(ChaCha8Rng::from_seed_u64(seed))
    }

    fn bits(&mut self) -> u64 {
        (u64::from(self.0.next_u32()) << 32) | u64::from(self.0.next_u32())
    }

    fn below(&mut self, n: usize) -> usize {
        self.0.next_u32() as usize % n
    }

    fn odd(&mut self) -> bool {
        self.below(40) == 0
    }

    /// `v`, or now and then a number with any bits.
    fn f64(&mut self, v: f64) -> f64 {
        if self.odd() {
            f64::from_bits(self.bits())
        } else {
            v
        }
    }

    fn f32(&mut self, v: f32) -> f32 {
        if self.odd() {
            f32::from_bits(self.0.next_u32())
        } else {
            v
        }
    }

    /// `0..n`, or now and then any byte.
    fn byte(&mut self, n: usize) -> u8 {
        if self.odd() {
            self.bits() as u8
        } else {
            self.below(n) as u8
        }
    }
}

/// Calls `f` with a pointer to `v` that is not aligned, as a packed C buffer may hold it.
fn unaligned<T>(v: T, f: impl FnOnce(*const T) -> i32) -> i32 {
    let mut buffer = vec![MaybeUninit::<u8>::uninit(); size_of::<T>() + 1];
    let start = usize::from(buffer.as_ptr().align_offset(align_of::<T>()) == 0);
    let p = buffer[start..].as_mut_ptr().cast::<T>();
    unsafe { p.write_unaligned(v) };
    f(p)
}

fn check(sol: &FfiPositionSolution) {
    let doubles = [sol.lat_deg, sol.lon_deg, sol.alt_ellipsoid_m, sol.alt_msl_m];
    let floats = [
        sol.yaw_enu_rad,
        sol.bearing_true_deg,
        sol.yaw_std_rad,
        sol.hpl_m,
        sol.vpl_m,
        sol.integrity_confidence,
        sol.spoof_score,
        sol.edge_progress_m,
    ];
    let finite = doubles.iter().chain(&sol.cov_enu_m2).all(|v| v.is_finite())
        && floats.iter().chain(&sol.vel_enu_mps).all(|v| v.is_finite());
    assert!(finite, "{sol:?}");
    assert!(sol.lat_deg.abs() <= 90.0, "{sol:?}");
    assert!(
        sol.integrity <= IntegrityState::RecoveryAcquisition as u8
            && sol.nav_mode <= NavMode::StationaryZupt as u8
            && sol.hpl_is_overbound <= 1
            && sol.continuity_break <= 1,
        "{sol:?}"
    );
}

/// Pushes one sample of a random kind. Returns its code, and whether a flag or an id is out of range.
fn push(g: &mut Gen, engine: *mut GekkZeroHandle, mono_ns: u64) -> (i32, bool) {
    match g.below(12) {
        0 => {
            let fix = FfiGnssFix {
                mono_ns,
                utc_ns: g.bits(),
                lat_deg: g.f64(25.2),
                lon_deg: g.f64(55.27),
                alt_ellipsoid_m: g.f64(-17.2),
                h_acc_m: g.f32(3.0),
                v_acc_m: g.f32(5.0),
                vel_enu_mps: [g.f32(20.0), g.f32(0.0), g.f32(0.0)],
                speed_acc_mps: g.f32(0.4),
                has_velocity: g.byte(2),
                is_mock_or_simulated: g.byte(1),
                is_accessory_gnss: g.byte(2),
                ext_time_delta_s: g.f32(f32::NAN),
            };
            let flags = [
                fix.has_velocity,
                fix.is_mock_or_simulated,
                fix.is_accessory_gnss,
            ];
            let rc = unaligned(fix, |p| unsafe { gekkzero_engine_push_gnss(engine, p) });
            (rc, flags.iter().any(|&flag| flag > 1))
        }
        1 => {
            let raw = FfiRawGnssSummary {
                mono_ns,
                time_nanos: g.bits() as i64,
                full_bias_nanos: g.bits() as i64,
                bias_nanos: g.f64(0.0),
                bias_unc_nanos: g.f64(15.0),
                drift_ns_per_s: g.f64(120.0),
                hw_clock_discontinuity_count: g.below(2) as u32,
                band_id: g.byte(4),
                has_agc: g.byte(2),
                agc_level_db: g.f32(-2.0),
                median_cn0_resid_dbhz: g.f32(0.0),
                cn0_mad_dbhz: g.f32(4.5),
                cross_sv_fading_corr: g.f32(0.15),
                raim_t_stat: g.f32(4.5),
                raim_dof: g.bits() as u16,
                sol_sep_d2: g.f32(1.2),
                sol_sep_dof: g.bits() as u16,
                osnma_status: g.byte(3),
                sv_count: g.bits() as u16,
            };
            let bad = raw.band_id > 3 || raw.has_agc > 1 || raw.osnma_status > 2;
            let rc = unaligned(raw, |p| unsafe { gekkzero_engine_push_raw_gnss(engine, p) });
            (rc, bad)
        }
        2 => {
            let baro = BaroSample {
                mono_ns,
                pressure_pa: g.f64(101_325.0),
                ambient_temp_c: g.f32(30.0),
                relative_humidity_pct: g.f32(50.0),
            };
            let rc = unaligned(baro, |p| unsafe { gekkzero_engine_push_baro(engine, p) });
            (rc, false)
        }
        3 => {
            let speed = SpeedSample {
                mono_ns,
                speed_mps: g.f64(20.0),
                std_mps: g.f64(0.3),
            };
            let rc = unaligned(speed, |p| unsafe { gekkzero_engine_push_speed(engine, p) });
            (rc, false)
        }
        4 => {
            let anchor = CoarseAnchor {
                mono_ns,
                lat_deg: g.f64(25.2),
                lon_deg: g.f64(55.27),
                radius_m: g.f32(800.0),
            };
            let rc = unaligned(anchor, |p| unsafe {
                gekkzero_engine_push_coarse_anchor(engine, p)
            });
            (rc, false)
        }
        _ => {
            let imu = ImuSample {
                mono_ns,
                accel_mps2: [g.f64(0.0), g.f64(0.0), g.f64(9.8)],
                gyro_rad_s: [g.f64(0.0), g.f64(0.0), g.f64(0.01)],
                die_temp_c: g.f32(35.0),
            };
            let rc = unaligned(imu, |p| unsafe { gekkzero_engine_push_imu(engine, p) });
            (rc, false)
        }
    }
}

#[test]
fn any_sample_gets_a_documented_code_and_leaves_a_sane_solution() {
    let (mut taken, mut refused, mut invalid) = (0, 0, 0);
    for seed in seeds(100) {
        let mut g = Gen::new(seed);
        let engine = gekkzero_engine_create(g.below(3) as u8);
        let mut now = 1_000_000_000;
        let mut refused_here = 0;
        for _ in 0..500 {
            now += 10_000_000;
            let mono_ns = if g.odd() { g.bits() } else { now };
            let (rc, bad) = push(&mut g, engine, mono_ns);
            assert_eq!(rc == GEKKZERO_ERR_INVALID_ARG, bad, "code {rc}");
            match rc {
                GEKKZERO_OK => taken += 1,
                GEKKZERO_ERR_SAMPLE_REFUSED => refused_here += 1,
                GEKKZERO_ERR_INVALID_ARG => invalid += 1,
                _ => panic!("code {rc}"),
            }
            let mut sol = MaybeUninit::uninit();
            let sol = unsafe {
                assert_eq!(gekkzero_engine_step(engine, now, sol.as_mut_ptr()), 0);
                sol.assume_init()
            };
            check(&sol);
        }
        let (mut lost, mut dropped) = (0, 0);
        unsafe {
            gekkzero_engine_get_lost_samples(engine, &mut lost, &mut dropped);
            gekkzero_engine_destroy(engine);
        }
        assert_eq!(lost, refused_here);
        refused += refused_here;
    }
    println!("{taken} taken, {refused} refused, {invalid} invalid");
    let all = taken > 0 && refused > 0 && invalid > 0;
    assert!(all || std::env::var("GEKKZERO_SEEDS").is_ok());
}
