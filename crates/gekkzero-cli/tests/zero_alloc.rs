//! The engine must not touch the heap, on any path: first fix, fusion of every sensor, outage,
//! spoofing and recovery.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use gekkzero_core::types::{
    BaroSample, CapabilityTier, CoarseAnchor, GnssFix, ImuSample, IntegrityState, MagSample,
    RawGnssSummary, SensorEvent, SpeedSample,
};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

struct CountingAlloc;

std::thread_local! {
    /// Allocations made by this thread, so that the test harness does not count.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn allocations_during(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.get();
    f();
    ALLOCATIONS.get() - before
}

const T0_NS: u64 = 1_000_000_000;
const TICK_NS: u64 = 20_000_000;
const TICKS_PER_S: u64 = 50;

/// 20 m/s eastbound at 50 Hz: GNSS is lost from 3 s to 6 s and spoofed 5 km north from 14 s to 17 s.
fn drive(engine: &mut GekkZeroEngine, seconds: u64, mut on_state: impl FnMut(IntegrityState)) {
    for tick in 0..seconds * TICKS_PER_S {
        let mono_ns = T0_NS + tick * TICK_NS;
        let t = tick as f64 / TICKS_PER_S as f64;
        let every = |hz: u64| tick % (TICKS_PER_S / hz) == 0;

        engine.push_event(SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [0.0, 0.0, 9.7897],
            gyro_rad_s: [0.0; 3],
            die_temp_c: 38.0,
        }));
        if every(10) {
            engine.push_event(SensorEvent::Baro(BaroSample {
                mono_ns,
                pressure_pa: 101_325.0,
                ambient_temp_c: 35.0,
                relative_humidity_pct: 60.0,
            }));
            engine.push_event(SensorEvent::Speed(SpeedSample {
                mono_ns,
                speed_mps: 20.0,
                std_mps: 0.3,
            }));
            engine.push_event(SensorEvent::Mag(MagSample {
                mono_ns,
                field_ut: [30.0, 0.0, -20.0],
            }));
        }
        if every(2) && !(3.0..6.0).contains(&t) {
            engine.push_event(SensorEvent::RawGnss(RawGnssSummary {
                mono_ns,
                time_nanos: mono_ns as i64,
                has_agc: true,
                agc_level_db: -2.0,
                raim_t_stat: 4.5,
                raim_dof: 6,
                sv_count: 11,
                ..RawGnssSummary::default()
            }));
            let north_deg = if (14.0..17.0).contains(&t) {
                0.045
            } else {
                0.0
            };
            let fix = GnssFix {
                mono_ns,
                utc_ns: 0,
                lat_deg: 25.2 + north_deg,
                lon_deg: 55.27 + 20.0 * t / 100_800.0,
                alt_ellipsoid_m: -17.2,
                h_acc_m: 3.0,
                v_acc_m: 5.0,
                vel_enu_mps: [20.0, 0.0, 0.0],
                speed_acc_mps: 0.4,
                has_velocity: true,
                is_mock_or_simulated: false,
                is_accessory_gnss: false,
                ext_time_delta_s: f32::NAN,
            };
            engine.push_event(SensorEvent::Gnss(fix));
            engine.push_event(SensorEvent::CoarseAnchor(CoarseAnchor {
                mono_ns,
                lat_deg: 25.2,
                lon_deg: 55.27,
                radius_m: 800.0,
            }));
            assert!(!engine.push_event(SensorEvent::Gnss(GnssFix {
                lat_deg: f64::NAN,
                ..fix
            })));
        }
        on_state(engine.step(mono_ns).integrity);
    }
}

#[test]
fn engine_never_allocates() {
    let counted = allocations_during(|| drop(std::hint::black_box(Box::new(1_u8))));
    assert_eq!(counted, 1, "the counter does not work");

    let mut visited = [IntegrityState::Uninit; 16];
    let mut n = 0;
    let allocations = allocations_during(|| {
        let mut engine = GekkZeroEngine::new(EngineConfig {
            capability_tier: CapabilityTier::RawGnss,
            ..EngineConfig::default()
        });
        drive(&mut engine, 36, |state| {
            if visited[n] != state {
                n += 1;
                visited[n] = state;
            }
        });
        engine.flush(T0_NS + 36 * TICKS_PER_S * TICK_NS);
        assert!(engine.eskf.initialized);
    });

    // Otherwise the drive has stopped covering the paths this test is about.
    for state in [
        IntegrityState::JammedDenied,
        IntegrityState::ConfirmedSpoof,
        IntegrityState::RecoveryAcquisition,
    ] {
        assert!(visited.contains(&state), "never reached {state:?}");
    }
    assert_eq!(visited[n], IntegrityState::Nominal, "never recovered");

    assert_eq!(allocations, 0);
}
