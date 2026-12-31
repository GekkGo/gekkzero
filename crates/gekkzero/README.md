# gekkzero

A positioning engine that does not take GNSS at its word. It fuses motion sensors with satellite fixes,
goes on by dead reckoning when the signal is gone, and reports with every position how far it may be
wrong and whether the signal is trusted.

It is meant for navigation apps, vehicles, robots and research. It has no map and no user interface: you
push sensor samples in and read positions out.

> GekkZero is spoof resistant, not spoof proof. It cannot guarantee that it detects a false signal, false
> alarms happen, and it is not certified for safety-of-life use. See [Limits](#limits).

## Example

```sh
cargo add gekkzero
```

A car drives east at 20 m/s and loses GNSS after 10 s. The samples are synthetic and have no noise.

```rust
use gekkzero::{
    CapabilityTier, EngineConfig, GekkZeroEngine, GnssFix, ImuSample, IntegrityState, SensorEvent,
};

let mut engine = GekkZeroEngine::new(EngineConfig {
    // Fixes only. Keep the default, `RawGnss`, if you also push a `RawGnssSummary` with each fix.
    capability_tier: CapabilityTier::PvtOnly,
    has_raw_baro: false,
    has_die_temp: false,
    ..EngineConfig::default()
});

const MS: u64 = 1_000_000; // in ns
let mut solution = *engine.last_solution();
for tick in 0..2_000_u64 {
    // One monotonic clock for all sensors, in nanoseconds.
    let mono_ns = 1_000 * MS + tick * 10 * MS;
    if tick % 100 == 0 && tick <= 1_000 {
        let accepted = engine.push_event(SensorEvent::Gnss(GnssFix {
            mono_ns,
            utc_ns: 0, // unknown
            lat_deg: 25.2,
            lon_deg: 55.27 + 0.2 * tick as f64 / 100_800.0, // 0.2 m per tick
            alt_ellipsoid_m: -17.2,
            h_acc_m: 3.0,
            v_acc_m: 5.0,
            vel_enu_mps: [20.0, 0.0, 0.0],
            speed_acc_mps: 0.4,
            has_velocity: true,
            is_mock_or_simulated: false,
            is_accessory_gnss: false,
            ext_time_delta_s: f32::NAN, // not checked
        }));
        assert!(accepted, "impossible values are refused");
    }
    engine.push_event(SensorEvent::Imu(ImuSample {
        mono_ns,
        accel_mps2: [0.0, 0.0, 9.79], // with gravity: a phone lying flat at constant speed
        gyro_rad_s: [0.0; 3],
        die_temp_c: f32::NAN,
    }));
    solution = engine.step(mono_ns);
    if tick == 1_000 {
        assert_eq!(solution.integrity, IntegrityState::Nominal);
    }
}

// 10 s after the last fix the position goes on, with a wider radius.
assert_eq!(solution.integrity, IntegrityState::JammedDenied);
let travelled_m = (solution.lon_deg - 55.27) * 100_800.0;
assert!((travelled_m - 400.0).abs() < f64::from(solution.hpl_m));
```

[`examples/drive.rs`](https://github.com/GekkGo/gekkzero/blob/main/crates/gekkzero/examples/drive.rs)
prints such a drive second by second.

## What to push

| `SensorEvent` | Needed | Units and frame |
| --- | --- | --- |
| `Imu` | yes, usually at 100 Hz | m/s² with gravity and rad/s, in the axes of the device. At rest the axis pointing up reads +9.8 (iOS reports g with the opposite sign) |
| `Gnss` | yes | degrees, height above the WGS84 **ellipsoid**, velocity east/north/up in m/s, 1σ accuracies. An accuracy of 0 or NaN counts as unknown |
| `RawGnss` | for the tier `RawGnss` | signal statistics that the host computes, before the fix of the same epoch |
| `Baro` | no | station pressure in **Pa**, not hPa |
| `Speed` | no | m/s, negative in reverse |
| `CoarseAnchor` | no | a cell or Wi-Fi position. It only checks GNSS |

- **Clock.** Every `mono_ns` comes from one monotonic clock that keeps running during sleep, such as
  `CLOCK_BOOTTIME` or Android's `elapsedRealtimeNanos`. Stamp samples when they were measured.
- **Order.** Samples may arrive up to 60 ms out of order. `step` works on samples that are at least that old.
- **Refused samples.** `push_event` returns `false` for impossible values and ignores the sample.

## What to read

- `nav_mode`: there is no position before it leaves `Initializing`.
- `integrity`: how far GNSS is trusted now. `Nominal` means that no check objects. It does not prove that
  the signal is genuine.
- `hpl_m`, `vpl_m`: a radius and a height that should hold the true position. They rest on the accuracy that
  the receiver states and have been exceeded on recorded drives.
- `hpl_is_overbound`: the engine's own claim that the radius is meant as a bound. It is only made in
  `Nominal`, and never for the tier `PvtOnly`. It is not a certified protection level.
- `active_fault_reasons`: bits of `fault_reasons` that say which checks object.

## Features

| Feature | Default | Adds |
| --- | --- | --- |
| `runtime` | off | `gekkzero::runtime`: lock-free ring buffers for hosts whose sensor callbacks run on other threads. Needs `std` |

Without features the crate is `no_std`, does not allocate and has no `unsafe` code of its own. CI builds it
for `thumbv7em-none-eabihf` and `wasm32-unknown-unknown`. The engine calculates in `f64` and takes about
50 kB of RAM, so on a microcontroller keep it in a `static` instead of on a small stack. Its speed has not
been measured on one.

The engine has one owner. It can move to another thread, and every method that changes it takes `&mut self`.

## Other crates

This crate only re-exports the types that a host needs. The rest is in the crates it is made of:

| Crate | For |
| --- | --- |
| [`gekkzero-fusion`](https://crates.io/crates/gekkzero-fusion) | the engine and its parts |
| [`gekkzero-anti-spoof`](https://crates.io/crates/gekkzero-anti-spoof) | the GNSS checks and the trust state |
| [`gekkzero-core`](https://crates.io/crates/gekkzero-core) | the filter and the maths |
| [`gekkzero-graph`](https://crates.io/crates/gekkzero-graph) | road tiles and the road matcher |
| [`gekkzero-runtime`](https://crates.io/crates/gekkzero-runtime) | the ring buffers |
| [`gekkzero-replay`](https://crates.io/crates/gekkzero-replay) | recording, replaying and scoring traces |
| [`gekkzero-graphc`](https://crates.io/crates/gekkzero-graphc) | writing road tiles |
| [`gekkzero-cli`](https://crates.io/crates/gekkzero-cli) | the command `gekkzero` |

C and C++ hosts use the header and the library of the
[GitHub releases](https://github.com/GekkGo/gekkzero/releases).

## Limits

- Interfaces may change before 1.0. A minor version may break them, a patch version does not.
- Results on simulated and on recorded drives, including the failures, are in the
  [repository](https://github.com/GekkGo/gekkzero#benchmarks). With some receivers the engine does worse than
  the receiver alone.
- No attack on a moving car has been tested, and pulls that begin gently are mostly missed.
- After a GNSS outage, a signal that returns at a wrong position can be reported as `Nominal` with a radius
  that does not reach the true position. Do not rely on `Nominal` alone right after an outage.
- A `ConfirmedSpoof` alarm can last for minutes while GNSS keeps giving fixes (264 s in one recording of a
  phone in a car). Do not treat it on its own as proof of interference.
- The defaults suit a phone in a car: a 1.8 m lever arm to the rear axle, and a vehicle that moves the way it
  points. Call `set_transit_ambiguity(true)` on a ferry or a car train.

## License

[Apache-2.0](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-APACHE) or
[MIT](https://github.com/GekkGo/gekkzero/blob/main/LICENSE-MIT), at your option. To cite GekkZero, use
[CITATION.cff](https://github.com/GekkGo/gekkzero/blob/main/CITATION.cff).
