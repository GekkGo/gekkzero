# Changelog

All notable changes to **GekkZero** are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project intends to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) starting at `1.0.0`.

## [Unreleased]

### Added
- `gekkzero-graph`: `TileHeaderV2::verify_digest` checks BLAKE3 content digests (`digest_algo = 1`) over header metadata and length-framed sections, and `blake3_content_digest` computes them without allocation or `unsafe`.

### Changed
- `gekkzero-graphc` writes BLAKE3 archive digests (`digest_algo = 1`) instead of the dev FNV1a-256 digest (`digest_algo = 0`). `verify_digest` still checks legacy FNV1a-256 archives.

## [0.2.0] - 2026-12-26

### Added
- `gekkzero-graph` Tier 3 `#![no_std]` HMM-Graph matcher (`GraphMatcher`, `K_max = 16`, overshoot carry, U-turn filter allowing 3-node loops, `cos(grade)` scaling, edge-marginal fork entropy).
- `gekkzero-graphc` offline `.ggtile` v2 compiler, topology QA validator, and Dubai stacked-deck/Y-fork corridor generator.
- `gekkzero-ffi` flat `#[repr(C)]` C11 ABI (`include/gekkzero.h`, `_Static_assert` layout parity, `u8` flags, unaligned safe R/W, `!Send + !Sync`).
- Full OSS governance and community scaffolding (`CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `GOVERNANCE.md`, `SUPPORT.md`, issue/PR templates, Dependabot, GitHub Pages workflow).
- Security and math regression tests (`one_frame_jam_then_5km_hijack_is_rejected`, `degraded_multipath_disguised_carryoff_trips_layer4_cusum`, `two_way_road_skips_immediate_uturn_and_allows_three_node_loop`, `.ggtile` archive validation tests).
- The engine finds out how the phone is mounted and where the car points while driving, in any mounting direction. Rust hosts with a fixed device can set `EngineConfig::mount`.
- `gekkzero-ffi`: `gekkzero_engine_push_speed`, `gekkzero_engine_push_coarse_anchor`, `gekkzero_engine_get_lost_samples`, named constants for every code and bitmask, and a C sample (`examples/basic.c`). `GEKKZERO_ABI_VERSION` bumps to `2` because push functions now return `-4` for refused samples.
- `gekkzero replay FILE` shows when and why the trust state changed, and how many events the engine refused or dropped. New options: `record-mcap --scenario`, `--seed` and `--events`, `bench --seed` and `--tier`, `--help`, `--version`.
- `gekkzero-replay`: `write_events_mcap`, `read_events_jsonl` and `replay_events` for traces of real sensor events, and a guide in `CONTRIBUTING.md`.
- Benchmark scenarios `urban_stop_and_go`, `urban_portrait_mount` and `urban_app_suspended`, and columns for errors above the protection levels.
- `gekkzero-graph`: `TileHeaderV2::verify_digest`, `TileView::validate` and `fnv1a_256` detect damaged archives.
- `gekkzero-graphc inspect FILE`, `--help` and `--version`.
- `EngineHost::total_rejected`, `GekkZeroEngine::rejected_count` and `GekkZeroEngine::drain_until`.
- Demo: one sentence per scenario and state, keyboard and screen reader support, content security policy, favicon, social preview.
- CI jobs for the minimum Rust version, `cargo deny`, documentation and a bare-metal target.

### Changed
- **Breaking (C ABI):** `GEKKZERO_ABI_VERSION` is now `2`; push functions return `GEKKZERO_ERR_SAMPLE_REFUSED` (`-4`) for a refused sample instead of `0`. The handle stays usable, layouts and symbols are unchanged.
- **Breaking (Rust):** `GekkZeroEngine::push_event` now returns `bool` (`false` for impossible values, and for pressures outside `30,000–120,000 Pa`, usually hPa sent as Pa).
- **Breaking (Rust):** `DetectorEvidence` has the new field `unresolved`; `EngineConfig` has the new field `mount`; `AntiSpoofConfig` has `cusum_h_with_hint`. Struct literals need the field or `..Default::default()`.
- **Breaking (Rust):** new signatures of `FejEskf::update_nhc`, `FejEskf::update_baro_height`, `ShadowPropagator::velocity_std_mps`, `LayerState::eval_gnss_fix` and `MotionCueDetector::update`.
- **Breaking (Rust):** `ScenarioKind` has three new variants and `ScenarioScore` three new fields.
- `hpl_m`, `vpl_m` and `cov_enu_m2` include the error that successive fixes share, so they are larger under open sky.
- `SuspectSpoof` and `ConfirmedSpoof` share the same protection level floor.
- `step(now)` returns the position at `now` instead of the one at the last processed sample.
- A change of receiver gain alone no longer raises suspicion. Radio or range checks alone no longer confirm spoofing.
- Evidence counts at most once per `0.8 s`, so fast receivers neither accuse nor clear sooner. Suspicion ends after four clean epochs in a row.
- A wrong accusation ends: once the phone's own motion shows that the heading was wrong, or dead reckoning claims more than `100 m/s` on the ground, the engine starts afresh in `RecoveryAcquisition` with `continuity_break`. Patience alone does it only for a track that had been trusted for less than `30 s`, after `300 s`; `hpl_is_overbound` then stays `false` until an OSNMA pass.
- The climb by GNSS is compared with the barometer over one to two minutes instead of from fix to fix, so a steady pull in height stands out.
- `yaw_enu_rad` is the course of the car, and `yaw_std_rad` up to π, while heading or mounting are unknown.
- `validate_archive` refuses overlapping or out-of-range sections and unaligned raw tiles. `compile_single_tile` refuses detached polylines, nodes outside the tile, roads without length, `ONEWAY_REV` and base heights that do not fit the header.
- `gekkzero` CLI: wrong usage exits with 2 and a failure with 1 instead of a panic. Unknown options are errors, and `inspect-mcap` needs a file name.
- Traces store NaN and infinity as the strings `"NaN"`, `"Infinity"` and `"-Infinity"`. Existing traces can still be read, but earlier versions cannot read new ones.
- All benchmark digests have changed. In the tunnel scenario the phone now pitches with the road, like the car it is mounted in.
- The browser demo is built for size. Its simulated car drives for a minute before the timeline starts, so that the engine can find the mounting.
- Path dependencies carry versions, so the crates can be published. `gekkzero-wasm` is marked as not published.

### Fixed
- Full-matrix 24×24 attitude reset Jacobian (`P ← G P Gᵀ`) preserving PSD covariance across `q_np` and `q_vp`.
- Outage-aware tunnel-exit recovery snapshotting `recovery_prev_pair` after `update_gnss_vel` (fixing `P_pv`-shift false `NIS_POS_GATE`), plus covariance-bounded `fix1_plausible` and cumulative displacement guards.
- `DegradedMultipath` HPL scaling (`3.5×`, `24 m` floor) and shadow-window hold (`vel_cusum > 2.5`) preventing disguised 2 m/s carry-offs.
- `baro.rs` 5-sample median pre-filter, non-mutating `ref_pressure_pa`, blanking guards, and `dt_s`-scaled `baro_z_score` uncertainty.
- `detectors.rs` exact `i128` Android `GnssClock` delta, closed `classify_rf_2d` gaps, `layers_mask` bitmask, and non-vetoed `prev_fix_enu`.
- `gekkzero-wasm` `unreachable()` panic trap, `+atomics` compile error, `SingleThreadCell` re-entrancy guard, and `demo/index.html` zero-phase-skew `BigInt` timestamps.
- GitHub-native math rendering (`$`...`$` and fenced ```` ```math ````) in `README.md` and `docs/RFC-0001.md`.
- CI workflow linking `target/release/libgekkzero_ffi.a` and executing the C11 ABI smoke test.
- False spoofing alarms in everyday driving: pulling away gently, stops in city traffic, drives of 8 km and more, portrait and tilted mounts, starting the app while driving, fans and opened windows, and receivers that smooth their velocity or send ten fixes a second. On ferries and car trains, hosts can call `set_transit_ambiguity`.
- NaN, infinite or impossible samples no longer spoil the filter for good. Missing accuracies count as poor instead of as the best.
- GNSS fixes that arrive late count for their own time. A last known location older than 10 s is ignored.
- Shocks at the end of the sensor range no longer leave the filter diverged: the engine gives up the state and starts anew at the next fix.
- After a gap in the IMU data the position moves on and its uncertainty grows. After the monotonic clock went back, the engine starts a new session instead of freezing.
- The height no longer keeps the step of an opened window, a fan or a tunnel portal, and `vpl_m` covers the error of the barometer reference.
- `alt_msl_m` is right worldwide (2 m 1σ, 0.3 m in the UAE). It was 7 m wrong in Dubai, and further off outside the Gulf.
- `utc_ns` follows the last trusted fix, and `has_wheel_odo` is reported once a vehicle speed arrives.
- `bearing_true_deg` stays below 360, and heights at the poles are right.
- `gekkzero-runtime`: `flush` processes queued events. `tick` merges the streams by timestamp, so a stalled host no longer raises false faults.
- `gekkzero.h` compiles for 32-bit x86.
- Traces replay bit for bit, NaN and infinities survive, and damaged files are refused instead of returning altered data.
- The benchmark counts false alarms in every scenario, and its jammer scenario no longer simulates a stopped receiver clock.
- `record-mcap` never overwrites the log that it reads, and reports a full disk as such.
- Map matching no longer depends on the call rate and recovers from a wrong road, a U-turn or a lasting position bias.
- S2 cells on cube edges match Google's S2, and road heights are exact for any base height.
- Demo: scrubbing or injecting no longer rewrites past seconds, the HPL ring is to scale, the page fits phones, and it says why the engine cannot run.
- `demo/build.sh` works with `CARGO_TARGET_DIR` set.

### Security
- A fix that contradicts dead reckoning when the signal returns after an outage is now suspected instead of trusted after `6 s`.
- After a short outage the first fix may differ from dead reckoning by `2 m` plus `1.5 m` per second beyond the uncertainty (capped at `40 m`), instead of a flat `40 m`, so that repeated short jams cannot shift the position step by step.
- `ConfirmedSpoof` lasts while the signal goes on with the accused track (or until jump, unfelt acceleration, shared stop, 3+ `OSNMA`-verified epochs, or `30 min`). Vetoed fixes never clear the accused track, `AccusedTrack` uses linear+capped jump slack instead of `dt²`, and `way` is omitted while heading is unknown.
- `TELEPORT_VELOCITY` now also catches impossible average speeds (`> max(max_physical_speed_mps, 350 m/s)`) after outages of `5 s` or more.
- `AIRBORNE_CABIN` (and landing `anchor_baro`) now only updates on clean/accepted fixes so spoofed velocities cannot disable barometric checks or wipe `height_pairs`.
- `gekkzero-replay` enforces regular-file checks, a `4 MiB` per-record MCAP limit, `512 MiB` decompressed payload cap, `64 KiB` JSONL line cap, and `5M` event cap.
- `demo/index.html` guards `drawMap` against zero/negative drawable height on very short viewports.

### Removed
- **Breaking (Rust):** `MotionCueDetector::is_stationary` (use `RestDetector`) and `ScenarioKind::is_clean_for_fpr`.

## [0.1.0] - 2026-12-25

### Added
- Pure `#![no_std]` zero-alloc core workspace: `gekkzero-core` (26-nom / 24-err FEJ-ESKF, Savage coning/sculling, virtual-temp baro physics, UAE EGM2008 geoid helper, corrected `P_B - P_A` solution separation, `ChaCha8Rng`), `gekkzero-anti-spoof` (Layers 0–6, outage-aware `TrustFsm`), `gekkzero-fusion` (`GekkZeroEngine`, `ReorderQueue`, `ThermalBiasSpline`, `MotionCueDetector`), `gekkzero-graph` (S2-Hilbert encoder & `.ggtile` v2 header/edge codec), `gekkzero-runtime` (`rtrb` SPSC rings), `gekkzero-replay` (MCAP `0.26.0` + 6 Dubai synthetic scenarios), `gekkzero-cli`, and `gekkzero-wasm` interactive browser demo.
- Peer-verified architecture RFC ([docs/RFC-0001.md](docs/RFC-0001.md)).
