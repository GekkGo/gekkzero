# Changelog

All notable changes to **GekkZero** are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project intends to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) starting at `1.0.0`.

## [Unreleased]

## [0.3.1] - 2026-12-31

A maintenance release, and the first with a signed tag. The nine benchmark digests are the same as with 0.3.0, and no public item of the Rust API or of the C ABI has changed.

### Known limitations
- **After a GNSS outage, a false position can be trusted.** A signal that returns at a wrong position, with velocities that fit the drive, can be reported as `Nominal` with a radius that does not reach the true position. 0.3.0 does the same, and this release does not fix it. Right after an outage, do not rely on `Nominal` or `hpl_m` alone: compare with a source other than GNSS.
- **A spoofing alarm can last for minutes while GNSS keeps giving fixes.** This is a separate problem from the one above. In a replay of a recording of one phone in a car, the engine stayed in `ConfirmedSpoof` for 264 seconds with about one fix a second. It did not use those fixes, and `hpl_m` grew to more than 1 km. The alarm began as a disagreement between the receiver's velocity and the engine's own inertial estimate. After the first five fixes of it no check objected again, and the engine's memory of the accused signal held the state. The recording has no reference track, and the cause is still under investigation. 0.3.0 does the same, and this release does not fix it. Do not treat `ConfirmedSpoof` on its own as proof of deliberate interference.
- False spoofing alarms when GNSS returns after an outage ([#20](https://github.com/GekkGo/gekkzero/issues/20)) and on wrong receiver speeds ([#21](https://github.com/GekkGo/gekkzero/issues/21)), long rejection of valid fixes after a bad speed reading ([#22](https://github.com/GekkGo/gekkzero/issues/22)), and missed gradual pulls ([#24](https://github.com/GekkGo/gekkzero/issues/24)) remain open.

### Performance
- Processing an IMU sample costs about a tenth of what it did: the covariance is propagated in place over the non-zero blocks only ([#76](https://github.com/GekkGo/gekkzero/pull/76) by [@null-pointer-craft](https://github.com/null-pointer-craft)). With `imu_bench` on an Apple M1 Pro the median fell from 21.4 to 2.2 µs.

### Added
- Python bindings in [`python/`](python/README.md), with their own version and [changelog](python/CHANGELOG.md): replay of recordings, live measurements, the simulated drives, and export to NumPy and pandas ([#94](https://github.com/GekkGo/gekkzero/pull/94)).
- `bench/gsdc`: the score reports the median and largest time offset between solutions and reference epochs ([#101](https://github.com/GekkGo/gekkzero/pull/101) by [@jay23606](https://github.com/jay23606)).

### Changed
- `gekkzero-graphc inspect` says that it takes one file when it is given more ([#103](https://github.com/GekkGo/gekkzero/pull/103) by [@Henry-lge](https://github.com/Henry-lge)).

### Demo
- Home and End move between the code tabs ([#93](https://github.com/GekkGo/gekkzero/pull/93) by [@jay23606](https://github.com/jay23606)), Escape returns the focus to the menu button ([#89](https://github.com/GekkGo/gekkzero/pull/89) by [@jay23606](https://github.com/jay23606)), and the result tables have accessible names ([#77](https://github.com/GekkGo/gekkzero/pull/77) by [@sarthakshetty94](https://github.com/sarthakshetty94)).

### Signed releases
- The tag `v0.3.1` is signed with an SSH key of the maintainer. The public key is in [`.github/release-signers`](.github/release-signers) and on the maintainer's GitHub profile.
- The crates are published by the [publish workflow](.github/workflows/publish.yml) with crates.io Trusted Publishing, so no registry token is stored. Each uploaded package has a signed build attestation.
- The release files, which now include a source archive, and their `SHA256SUMS.txt` are attested by the [release workflow](.github/workflows/release-assets.yml).
- [SECURITY.md](SECURITY.md#verifying-release-assets) says how to check the tag, the files and the crates. Releases up to 0.3.0 have no signed tag and no attested crates.

### Tests
- Property tests feed seeded random and damaged input to the tile reader, the road matcher, the trace readers and the C ABI ([#74](https://github.com/GekkGo/gekkzero/pull/74) by [@Nitjsefnie](https://github.com/Nitjsefnie)).
- More tests of the phone log converter and the UrbanNav tools ([#78](https://github.com/GekkGo/gekkzero/pull/78), [#79](https://github.com/GekkGo/gekkzero/pull/79), [#92](https://github.com/GekkGo/gekkzero/pull/92) by [@daoyyy7777](https://github.com/daoyyy7777), [#102](https://github.com/GekkGo/gekkzero/pull/102) by [@namanraii](https://github.com/namanraii)).
- Tests of the demo, the Python tools and more of the engine, with statement coverage ([#85](https://github.com/GekkGo/gekkzero/pull/85)).
- A test keeps unknown fault bits visible in the replay output ([#104](https://github.com/GekkGo/gekkzero/pull/104) by [@sar-kaar](https://github.com/sar-kaar)).

### Build and release
- Trusted Publishing, signed tags and the attested source archive were set up in [#86](https://github.com/GekkGo/gekkzero/pull/86), and the signing key was registered in [#90](https://github.com/GekkGo/gekkzero/pull/90).
- The publish workflow no longer tries to upload `gekkzero-ffi`, which is not published. It dry-runs the upload before asking for approval, and it attests the packages also when an upload stops half way.
- The copied JavaScript and fonts are recorded and checked in CI ([#84](https://github.com/GekkGo/gekkzero/pull/84)).

### Documentation
- A new README opening and website, and guidance for first-time contributors ([#55](https://github.com/GekkGo/gekkzero/pull/55), [#72](https://github.com/GekkGo/gekkzero/pull/72), [#73](https://github.com/GekkGo/gekkzero/pull/73)).
- The project has the [OpenSSF Best Practices passing badge](https://www.bestpractices.dev/projects/18914) ([#81](https://github.com/GekkGo/gekkzero/pull/81)).
- A top-level [LICENSE](LICENSE), [governance](GOVERNANCE.md), the [roadmap](docs/ROADMAP.md) and a security assurance case ([#80](https://github.com/GekkGo/gekkzero/pull/80), [#82](https://github.com/GekkGo/gekkzero/pull/82), [#83](https://github.com/GekkGo/gekkzero/pull/83)).

### Compatibility
- Rust 1.85 or later, as before. No dependency of the published crates has changed.
- C ABI version 2 and road tiles `.ggtile` v2, as before.

## [0.3.0] - 2026-12-28

The first version prepared for crates.io. See [Upgrading from 0.2.0](#upgrading-from-020) for what breaks.

### Added
- UrbanNav tests check that damaged NMEA lines are skipped and valid sentences stay in order ([#48](https://github.com/GekkGo/gekkzero/pull/48) by [@SaltGardenia](https://github.com/SaltGardenia)).
- UrbanNav CSV tests cover dotted receiver names, missing speed accuracy and alarm counts ([#49](https://github.com/GekkGo/gekkzero/pull/49) by [@SaltGardenia](https://github.com/SaltGardenia)).
- Straight-tunnel tests combine gyro and accelerometer biases in all four sign combinations ([#50](https://github.com/GekkGo/gekkzero/pull/50) by [@daoyyy7777](https://github.com/daoyyy7777)).
- The crate `gekkzero`: the engine and the types a host needs in one dependency. It only re-exports them, and is `no_std` without features. The feature `runtime` adds the ring buffers of `gekkzero-runtime`.
- `GekkZeroEngine::update_map_match_tile`, `update_map_match_archive`, `apply_map_match_tile`, `apply_map_match_archive` and `last_map_match` run the road matcher from the Rust engine. The `apply_*` methods correct the filter only without GNSS and with `EngineConfig::has_map_graph`, which is off by default ([#14](https://github.com/GekkGo/gekkzero/pull/14)).
- `gekkzero-graph`: `TileHeaderV2::verify_digest` checks BLAKE3 content digests (`digest_algo = 1`) over header metadata and length-framed sections, and `blake3_content_digest` computes them without allocation or `unsafe` ([#15](https://github.com/GekkGo/gekkzero/pull/15) by [@OussamaBouali88](https://github.com/OussamaBouali88)).
- `FejEskf::level_by` levels a phone anew ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- `gekkzero-replay`: the example `score_events` replays JSONL sensor logs and prints one CSV line per solution ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- `bench/urbannav`: tests on recorded drives through Hong Kong with ground truth, and their results. A tunnel drive, and city drives with withheld fixes and added attacks. The pass marks were set before each test ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- `bench/spoofing`: results after the fixes for slow pulls and for refused positions, on drives of Google, attacks of Jammertest 2025 and the UrbanNav drives ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- `bench/gsdc`: convert Smartphone Decimeter Challenge phone logs to MCAP and measure horizontal errors and empirical HPL coverage against optional ground truth ([#31](https://github.com/GekkGo/gekkzero/pull/31) by [@daoyyy7777](https://github.com/daoyyy7777)).
- Tests of the UrbanNav clock across midnight UTC ([#47](https://github.com/GekkGo/gekkzero/pull/47) by [@SaltGardenia](https://github.com/SaltGardenia)).

### Changed
- The CLI rejects repeated options that take a value before writing output. Flags can still be repeated ([#53](https://github.com/GekkGo/gekkzero/pull/53) by [@SaltGardenia](https://github.com/SaltGardenia)).
- **Breaking (Rust):** `FejEskf::update_nhc` takes every IMU sample with its duration, and returns `None` unless the averaged constraint was applied ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- **Breaking (Rust):** `LayerState::eval_gnss_fix` has the new parameters `is_pulling` and `fading` ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- **Breaking (Rust):** `AccusedTrack::follow` returns `track::Followed` instead of `bool`. It also tells that the signal has just left an accused track ([#46](https://github.com/GekkGo/gekkzero/pull/46)).
- `EskfConfig::gyro_noise_std` is `0.0005` by default instead of `0.008`.
- A missing speed accuracy counts as `0.2` times the accuracy of the position, at least `0.5 m/s`, instead of as `2 m/s`.
- A standstill is noticed about 2.5 s after the car stopped, before within 1 to 2 s.
- A false signal that is pulled away and also feigns a growing weakness is noticed later: at `3 m/s` after about 22 s, before after 7 s. At `2 m/s` it is noticed after about 25 s.
- After an outage or an attack during which dead reckoning got too uncertain to judge a position, the position of GNSS is used at once, but reported as `RecoveryAcquisition` with the radius from before. It counts as proven when the signal moves like the phone, when dead reckoning confirms it, after three `OSNMA` passes, or after 5 minutes, and after an attack 30 minutes. A phone that is carried about but not driven therefore stays longer in `RecoveryAcquisition`.
- `gekkzero-graphc` writes BLAKE3 archive digests (`digest_algo = 1`) instead of the dev FNV1a-256 digest (`digest_algo = 0`). `verify_digest` still checks legacy FNV1a-256 archives ([#15](https://github.com/GekkGo/gekkzero/pull/15) by [@OussamaBouali88](https://github.com/OussamaBouali88)).
- All benchmark digests have changed.

### Fixed
- `inspect-mcap` shows `-` when multiple samples share one timestamp and preserves nanosecond differences late in a trace ([#51](https://github.com/GekkGo/gekkzero/pull/51) by [@SaltGardenia](https://github.com/SaltGardenia)).
- During a GNSS outage the optional Rust map matcher counted its own prediction of progress along a road as a new fix, so `hpl_m` got too small. It now constrains cross-track position and deck height, preserving along-road uncertainty on a straight road ([#43](https://github.com/GekkGo/gekkzero/pull/43) by [@daoyyy7777](https://github.com/daoyyy7777)).
- A poor position in a street canyon also weakened useful Doppler velocities. With raw multipath evidence, velocities that keep agreeing with both inertial predictions now retain their usual weight. The first disagreement restores the fade penalty until integrity returns to `Nominal`, even if the raw multipath flag flickers ([#30](https://github.com/GekkGo/gekkzero/pull/30) by [@daoyyy7777](https://github.com/daoyyy7777)).
- Map matching keeps a newly recovered road when all 16 hypothesis slots are occupied, replacing the weakest hypothesis instead of silently dropping the road ([#16](https://github.com/GekkGo/gekkzero/pull/16) by [@OussamaBouali88](https://github.com/OussamaBouali88)).
- At each instant the motion constraint took a car that rocks on its springs for a slower one, so the speed could fade in long tunnels. It is now averaged over 2 s.
- A car that creeps in a queue passed for a standing one, which spoiled the gyro bias and the heading.
- A fix before the first motion sample laid the phone flat, whichever way it was mounted.
- One pothole passed for a hand on the phone, and the mounting was forgotten.
- Motion samples that the host stamps on arrival made a rattling phone seem to turn.
- The heading drifted in tunnels, for the filter trusted the gyro too little, and a mounting that was not known at the entry was never found inside.
- After a pull of about 28 s or more the true signal could stay refused for up to 30 minutes, while dead reckoning drifted by kilometres. The averaged evidence against the pull outlived it by a fix or two and was held against the true signal, or the return of the true signal passed for a new pull. When a signal leaves an accused track, the detectors now start afresh, and a pull goes on only if the next three fixes still run away ([#46](https://github.com/GekkGo/gekkzero/pull/46)). 0.2.0 did not have this fault: it came with [#17](https://github.com/GekkGo/gekkzero/pull/17).
- False spoofing alarms when a signal fades at a tunnel or among high buildings, when fixes get better by degrees after an outage, and when a receiver's velocity errs in one direction for some seconds.
- The comments of `gekkzero.h` and `gekkzero-ffi` called the C ABI version 1. It has been 2 since 0.2.0.

### Security
- A pull at 2 m/s took the filter along, which then blamed its own tilt. A second filter that sees no GNSS now shows it after 25 s, and the engine goes back to where that filter is ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- A false position that had been refused was accepted once dead reckoning had become uncertain enough, and shown as `Nominal` with a small radius ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- A signal that drove off gently while the phone stood was followed, if the phone had not been driven yet.
- An accusation was cleared by a stop of the signal although the phone had been steady all along.
- GitHub Actions are pinned to commits, permissions are narrowed, new dependencies are reviewed, and release files can be built with signed attestations ([#29](https://github.com/GekkGo/gekkzero/pull/29)).

### Performance
- The engine runs a second filter without GNSS, so an IMU sample costs about 1.8 times as much and `GekkZeroEngine` is about 7 kB larger ([#17](https://github.com/GekkGo/gekkzero/pull/17)).
- `gekkzero-fusion`: the example `imu_bench` times the processing of IMU samples in a steady state ([#44](https://github.com/GekkGo/gekkzero/pull/44) by [@daoyyy7777](https://github.com/daoyyy7777)).

### Documentation
- Each crate has its own README, whose Rust examples are compiled and run by the tests. The sensor samples, solutions and settings say units, missing values and limits.
- [NOTICE](NOTICE) and [CITATION.cff](CITATION.cff) ([#27](https://github.com/GekkGo/gekkzero/pull/27)), and an easier start for contributors ([#28](https://github.com/GekkGo/gekkzero/pull/28), [#42](https://github.com/GekkGo/gekkzero/pull/42)).
- [docs/RELEASING.md](docs/RELEASING.md) describes how to publish a version.

### Packaging
- Every package contains `LICENSE-APACHE`, `LICENSE-MIT` and `NOTICE`. CI checks them, the versions and the packaged files.
- `gekkzero-ffi` is marked as not published on crates.io. C and C++ hosts use the files of the GitHub release.

### Compatibility
- **C ABI:** still version `2`. Symbols, layouts and return codes are unchanged. The engine behind them behaves differently, see above.
- **Road tiles:** still `.ggtile` v2, and archives of 0.2.0 can still be read and checked. 0.2.0 reads the new archives but cannot check their digest: its `verify_digest` returns `None`.
- **Traces:** the MCAP and JSONL formats are unchanged.
- **Rust:** the minimum version is still 1.85.

### Known limitations
- After a slow pull the engine can still refuse the true signal for a long time if it had already believed the pull, or if the pull began before the engine knew its heading.
- Pulls that begin gently are mostly missed, false alarms still happen, and no attack on a moving car has been tested: [bench/spoofing](bench/spoofing/README.md).
- With the u-blox M8T logs of UrbanNav the engine does worse than the receiver alone: [bench/urbannav](bench/urbannav/README.md).
- Map matching is not available from C or WebAssembly, and there is no importer for OpenStreetMap or Overture roads yet.

### Upgrading from 0.2.0
- **Hosts that only use `GekkZeroEngine::new`, `push_event`, `step` and `flush`** compile without changes. Depending on the crate `gekkzero` instead of `gekkzero-fusion` and `gekkzero-core` is optional: the types are the same.
- **If you set `EskfConfig::gyro_noise_std` yourself**, compare it with the new default `0.0005`. The old `0.008` makes the heading drift in tunnels.
- **If you call `FejEskf::update_nhc`**, call it for every IMU sample, pass its duration `dt` in seconds before the gate, and expect `None` most of the time.
- **If you call `LayerState::eval_gnss_fix`**, pass `is_pulling = false` and `fading = 1.0` for the behaviour without the new evidence.
- **If you call `AccusedTrack::follow`**, read the field `unresolved` for the old answer.
- **If you compare benchmark digests or trust states with stored ones**, record them again.
- **If you react to `RecoveryAcquisition`**, expect it for longer after an attack or a long outage, up to 30 minutes for a phone that is not driven.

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
