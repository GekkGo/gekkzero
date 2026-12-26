//! Seeded random and hostile event streams against the engine's output invariants.

use gekkzero_core::rng::ChaCha8Rng;
use gekkzero_core::types::{
    BaroSample, CapabilityTier, CoarseAnchor, GnssFix, ImuSample, IntegrityState, MagSample,
    PositionSolution, RawGnssSummary, SensorEvent, SpeedSample, ThermalState,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

const TICK_NS: u64 = 10_000_000;
const TICKS: u64 = 600;

/// Boot, one hour of uptime, and both ends of the integer ranges a timestamp passes through.
const START_NS: [u64; 5] = [
    0,
    1,
    3_600_000_000_000,
    i64::MAX as u64 - 3_000_000_000,
    u64::MAX - 3_000_000_000,
];

struct Gen {
    rng: ChaCha8Rng,
    /// Mostly an ordinary drive, so that the filter gets past its first alarm.
    calm: bool,
}

impl Gen {
    fn below(&mut self, n: u64) -> u64 {
        u64::from(self.rng.next_u32()) % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.rng.next_f64()
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }

    fn odd(&mut self) -> bool {
        self.one_in(if self.calm { 200 } else { 6 })
    }

    /// `v`, or now and then one of the ways hosts say "not available", or an absurd number.
    fn optional(&mut self, v: f32) -> f32 {
        if self.odd() {
            self.pick(&[
                f32::NAN,
                f32::INFINITY,
                f32::NEG_INFINITY,
                0.0,
                -1.0,
                f32::MAX,
                f32::MIN_POSITIVE,
            ])
        } else {
            v
        }
    }

    fn optional64(&mut self, v: f64) -> f64 {
        if self.odd() {
            self.pick(&[f64::NAN, f64::INFINITY, 0.0, -1.0, f64::MAX])
        } else {
            v
        }
    }

    fn flag(&mut self) -> bool {
        self.one_in(2)
    }
}

/// How rough one session is; every session draws its own mix.
struct Session {
    start_ns: u64,
    east_mps: f64,
    lat_deg: f64,
    lon_deg: f64,
    extreme_motion: bool,
    invalid_one_in: u64,
}

impl Session {
    fn new(g: &mut Gen, seed: u64) -> Self {
        Self {
            start_ns: START_NS[seed as usize % START_NS.len()],
            east_mps: g.pick(&[0.0, 1.0, 20.0, 60.0, 250.0]),
            lat_deg: g.pick(&[25.2, 0.0, -33.9, 60.2, 89.9, 90.0, -90.0]),
            lon_deg: g.pick(&[55.27, 0.0, 179.999_9, -180.0, 360.0]),
            extreme_motion: g.one_in(4),
            invalid_one_in: g.pick(&[5, 50, u64::MAX]),
        }
    }

    fn imu(&self, g: &mut Gen, mono_ns: u64) -> ImuSample {
        let (a, w) = if self.extreme_motion && g.one_in(5) {
            (2_000.0, 200.0)
        } else {
            (0.5, 0.05)
        };
        ImuSample {
            mono_ns,
            accel_mps2: [
                g.range(-a, a),
                g.range(-a, a),
                (9.8 + g.range(-a, a)).min(2_000.0),
            ],
            gyro_rad_s: [g.range(-w, w), g.range(-w, w), g.range(-w, w)],
            die_temp_c: g.optional(35.0),
        }
    }

    fn gnss(&self, g: &mut Gen, mono_ns: u64) -> GnssFix {
        let east_deg = (mono_ns.saturating_sub(self.start_ns)) as f64 * 1e-9 * self.east_mps / 1e5;
        let spoof_deg = if g.odd() { g.range(-90.0, 90.0) } else { 0.0 };
        GnssFix {
            mono_ns,
            utc_ns: g.pick(&[0, 1_790_000_000_000_000_000, u64::MAX]),
            lat_deg: (self.lat_deg + spoof_deg).clamp(-90.0, 90.0),
            lon_deg: (self.lon_deg + east_deg).clamp(-360.0, 360.0),
            alt_ellipsoid_m: if g.odd() {
                g.pick(&[11_000.0, -100_000.0, 100_000.0])
            } else {
                -17.2
            },
            // A negative horizontal accuracy marks the fix invalid, so it is not merely "optional".
            h_acc_m: g.pick(&[
                3.0,
                3.0,
                3.0,
                0.0,
                1e-3,
                1_500.0,
                f32::MAX,
                f32::INFINITY,
                f32::NAN,
            ]),
            v_acc_m: g.pick(&[5.0, 5.0, 5.0, 0.0, -1.0, f32::MAX, f32::INFINITY, f32::NAN]),
            vel_enu_mps: [
                if g.odd() {
                    g.pick(&[f32::NAN, f32::INFINITY, f32::MAX])
                } else {
                    self.east_mps as f32
                },
                0.0,
                if g.odd() { f32::MIN } else { 0.0 },
            ],
            speed_acc_mps: g.optional(0.4),
            has_velocity: !g.one_in(4),
            is_mock_or_simulated: g.one_in(40),
            is_accessory_gnss: g.one_in(10),
            ext_time_delta_s: g.optional(f32::NAN),
        }
    }

    fn raw(&self, g: &mut Gen, mono_ns: u64) -> RawGnssSummary {
        RawGnssSummary {
            mono_ns,
            time_nanos: g.pick(&[mono_ns as i64, 0, i64::MIN, i64::MAX]),
            full_bias_nanos: g.pick(&[-1_400_000_000_000_000_000, 0, i64::MIN, i64::MAX]),
            bias_nanos: g.optional64(0.0),
            bias_unc_nanos: g.optional64(15.0),
            drift_ns_per_s: g.optional64(120.0),
            hw_clock_discontinuity_count: g.pick(&[1, 1, 1, 0, u32::MAX]),
            band_id: g.below(4) as u8,
            has_agc: g.flag(),
            agc_level_db: g.optional(-2.0),
            median_cn0_resid_dbhz: g.optional(0.0),
            cn0_mad_dbhz: g.optional(4.5),
            cross_sv_fading_corr: g.optional(0.15),
            raim_t_stat: g.pick(&[4.5, 4.5, 4.5, 60.0, f32::NAN]),
            raim_dof: g.pick(&[6, 0, 1, u16::MAX]),
            sol_sep_d2: g.optional(1.2),
            sol_sep_dof: g.pick(&[2, 0, u16::MAX]),
            osnma_status: g.pick(&[0, 0, 1, 2, u8::MAX]),
            sv_count: g.pick(&[11, 11, 0, u16::MAX]),
        }
    }

    /// Any event a host may send, valid in every mandatory field.
    fn event(&self, g: &mut Gen, mono_ns: u64) -> SensorEvent {
        match g.below(12) {
            0 | 1 => SensorEvent::Gnss(self.gnss(g, mono_ns)),
            2 => SensorEvent::RawGnss(self.raw(g, mono_ns)),
            3 => SensorEvent::Baro(BaroSample {
                mono_ns,
                pressure_pa: g.pick(&[101_325.0, 101_300.0, 101_325.0, 30_000.0, 120_000.0]),
                ambient_temp_c: g.optional(30.0),
                relative_humidity_pct: g.optional(50.0),
            }),
            4 => SensorEvent::Speed(SpeedSample {
                mono_ns,
                speed_mps: g.pick(&[self.east_mps, 0.0, -10.0, 1_000.0]),
                std_mps: g.optional64(0.3),
            }),
            5 => SensorEvent::CoarseAnchor(CoarseAnchor {
                mono_ns,
                lat_deg: self.lat_deg,
                lon_deg: g.pick(&[self.lon_deg, 0.0]),
                radius_m: g.optional(800.0),
            }),
            6 => SensorEvent::Mag(MagSample {
                mono_ns,
                field_ut: [g.optional(20.0), g.optional(0.0), g.optional(-40.0)],
            }),
            _ => SensorEvent::Imu(self.imu(g, mono_ns)),
        }
    }

    /// An event the engine has to refuse.
    fn invalid(&self, g: &mut Gen, mono_ns: u64) -> SensorEvent {
        let bad = g.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300]);
        let axis = g.below(3) as usize;
        let mut imu = self.imu(g, mono_ns);
        let mut fix = self.gnss(g, mono_ns);
        match g.below(8) {
            0 => imu.accel_mps2[axis] = bad,
            1 => imu.gyro_rad_s[axis] = bad,
            2 => fix.lat_deg = bad,
            3 => fix.lon_deg = bad,
            4 => fix.alt_ellipsoid_m = bad,
            5 => fix.h_acc_m = -1.0,
            6 => {
                return SensorEvent::Baro(BaroSample {
                    mono_ns,
                    pressure_pa: g.pick(&[bad, 0.0, -5.0, 1e-300, 1_013.25, 120_001.0]),
                    ambient_temp_c: 30.0,
                    relative_humidity_pct: 50.0,
                });
            }
            _ => {
                return SensorEvent::Speed(SpeedSample {
                    mono_ns,
                    speed_mps: bad,
                    std_mps: 0.3,
                });
            }
        }
        let imu = SensorEvent::Imu(imu);
        if imu.is_plausible() {
            SensorEvent::Gnss(fix)
        } else {
            imu
        }
    }
}

fn check(sol: &PositionSolution, cfg: &EngineConfig, what: &dyn Fn() -> String) {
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
    assert!(finite, "non-finite output, {}: {sol:?}", what());
    assert!(
        sol.hpl_m > 0.1 && sol.vpl_m > 0.1,
        "protection level, {}: {sol:?}",
        what()
    );
    assert!(sol.lat_deg.abs() <= 90.0, "latitude, {}: {sol:?}", what());
    assert!(
        (0.0..360.0).contains(&sol.bearing_true_deg),
        "bearing, {}: {sol:?}",
        what()
    );
    assert!(
        (0.0..=1.0).contains(&sol.integrity_confidence),
        "confidence, {}: {sol:?}",
        what()
    );
    if sol.hpl_is_overbound {
        assert_eq!(sol.integrity, IntegrityState::Nominal, "{}", what());
        assert_ne!(cfg.capability_tier, CapabilityTier::PvtOnly, "{}", what());
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Push(SensorEvent),
    PushInvalid(SensorEvent),
    TransitAmbiguity(bool),
    Thermal(ThermalState),
    Step(u64),
    Flush(u64),
}

fn session(seed: u64) -> (EngineConfig, Vec<Op>) {
    let mut g = Gen {
        rng: ChaCha8Rng::from_seed_u64(seed),
        calm: false,
    };
    g.calm = g.one_in(3);
    let s = Session::new(&mut g, seed);
    let cfg = EngineConfig {
        capability_tier: g.pick(&[
            CapabilityTier::PvtOnly,
            CapabilityTier::RawGnss,
            CapabilityTier::MultiAntOrOsnma,
        ]),
        ..EngineConfig::default()
    };
    let mut ops = Vec::new();
    let mut now = s.start_ns;
    let mut outage_until = 0;
    for tick in 0..TICKS {
        now = now.saturating_add(TICK_NS);
        if g.one_in(300) {
            now = now.saturating_add(g.pick(&[600_000_000, 30_000_000_000, 7_200_000_000_000]));
        }
        if g.one_in(200) {
            outage_until = tick + g.below(200);
        }
        if g.calm && tick >= outage_until {
            ops.push(Op::Push(SensorEvent::Imu(s.imu(&mut g, now))));
            if tick % 50 == 0 {
                ops.push(Op::Push(SensorEvent::RawGnss(s.raw(&mut g, now))));
                ops.push(Op::Push(SensorEvent::Gnss(s.gnss(&mut g, now))));
            }
        }
        if tick >= outage_until && (!g.calm || g.one_in(20)) {
            // Late, duplicated and early samples around `now`.
            let jitter = g.pick(&[0, 0, 0, 3_000_000, 90_000_000, 2_000_000_000]);
            let mut stamps = [now, now.saturating_sub(jitter), now.saturating_add(jitter)];
            if g.one_in(100) {
                stamps[2] = g.pick(&[0, 1, u64::MAX]);
            }
            for _ in 0..1 + g.below(3) {
                let ts = g.pick(&stamps);
                let ev = s.event(&mut g, ts);
                ops.push(Op::Push(ev));
                if g.one_in(20) {
                    ops.push(Op::Push(ev));
                }
            }
            if g.one_in(s.invalid_one_in) {
                ops.push(Op::PushInvalid(s.invalid(&mut g, now)));
            }
        }
        if g.one_in(100) {
            ops.push(Op::TransitAmbiguity(g.flag()));
            ops.push(Op::Thermal(
                g.pick(&[ThermalState::Nominal, ThermalState::Critical]),
            ));
        }
        ops.push(if g.one_in(150) {
            Op::Flush(now)
        } else {
            Op::Step(now)
        });
    }
    ops.push(Op::Flush(now));
    (cfg, ops)
}

/// Returns a bitmask of the integrity states the session went through.
fn replay(cfg: EngineConfig, ops: &[Op], what: &dyn Fn(usize) -> String) -> u8 {
    let mut eng = GekkZeroEngine::new(cfg);
    let mut refused = 0;
    let mut states = 0;
    for (i, op) in ops.iter().enumerate() {
        match *op {
            Op::Push(ev) => assert!(eng.push_event(ev), "refused {ev:?}, {}", what(i)),
            Op::PushInvalid(ev) => {
                let queued = eng.reorder.len();
                assert!(!eng.push_event(ev), "accepted {ev:?}, {}", what(i));
                assert_eq!(eng.reorder.len(), queued);
                refused += 1;
            }
            Op::TransitAmbiguity(on) => eng.set_transit_ambiguity(on),
            Op::Thermal(state) => eng.set_thermal_state(state),
            Op::Step(now) | Op::Flush(now) => {
                let sol = if matches!(op, Op::Step(_)) {
                    eng.step(now)
                } else {
                    eng.flush(now)
                };
                check(&sol, &cfg, &|| what(i));
                assert_eq!(sol.mono_ns, now);
                states |= 1 << sol.integrity as u8;
            }
        }
        assert_eq!(eng.rejected_count, refused, "{}", what(i));
    }
    states
}

#[test]
fn hostile_event_streams_keep_the_output_sane() {
    let mut states = 0;
    for seed in 0..15 {
        let (cfg, ops) = session(seed);
        states |= replay(cfg, &ops, &|i| format!("seed {seed} op {i}"));
    }
    let expected = [
        IntegrityState::Nominal,
        IntegrityState::JammedDenied,
        IntegrityState::ConfirmedSpoof,
        IntegrityState::RecoveryAcquisition,
    ];
    for state in expected {
        assert!(states & (1 << state as u8) != 0, "never reached {state:?}");
    }
}
