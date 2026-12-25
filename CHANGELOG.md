# Changelog

All notable changes to **GekkZero** are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project intends to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) starting at `1.0.0`.

## [Unreleased]

### Added
- `gekkzero-graph` Tier 3 `#![no_std]` HMM-Graph matcher (`GraphMatcher`, `K_max = 16`, overshoot carry, U-turn filter allowing 3-node loops, `cos(grade)` scaling, edge-marginal fork entropy).
- `gekkzero-graphc` offline `.ggtile` v2 compiler, topology QA validator, and Dubai stacked-deck/Y-fork corridor generator.
- `gekkzero-ffi` flat `#[repr(C)]` C11 ABI (`include/gekkzero.h`, `_Static_assert` layout parity, `u8` flags, unaligned safe R/W, `!Send + !Sync`).
- Full OSS governance and community scaffolding (`CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `GOVERNANCE.md`, `SUPPORT.md`, issue/PR templates, Dependabot, GitHub Pages workflow).
- Security and math regression tests (`one_frame_jam_then_5km_hijack_is_rejected`, `degraded_multipath_disguised_carryoff_trips_layer4_cusum`, `two_way_road_skips_immediate_uturn_and_allows_three_node_loop`, `.ggtile` archive validation tests).

### Fixed
- Full-matrix 24×24 attitude reset Jacobian (`P ← G P Gᵀ`) preserving PSD covariance across `q_np` and `q_vp`.
- Outage-aware tunnel-exit recovery snapshotting `recovery_prev_pair` after `update_gnss_vel` (fixing `P_pv`-shift false `NIS_POS_GATE`), plus covariance-bounded `fix1_plausible` and cumulative displacement guards.
- `DegradedMultipath` HPL scaling (`3.5×`, `24 m` floor) and shadow-window hold (`vel_cusum > 2.5`) preventing disguised 2 m/s carry-offs.
- `baro.rs` 5-sample median pre-filter, non-mutating `ref_pressure_pa`, blanking guards, and `dt_s`-scaled `baro_z_score` uncertainty.
- `detectors.rs` exact `i128` Android `GnssClock` delta, closed `classify_rf_2d` gaps, `layers_mask` bitmask, and non-vetoed `prev_fix_enu`.
- `gekkzero-wasm` `unreachable()` panic trap, `+atomics` compile error, `SingleThreadCell` re-entrancy guard, and `demo/index.html` zero-phase-skew `BigInt` timestamps.
- GitHub-native math rendering (`$`...`$` and fenced ```` ```math ````) in `README.md` and `docs/RFC-0001.md`.
- CI workflow linking `target/release/libgekkzero_ffi.a` and executing the C11 ABI smoke test.

## [0.1.0] - 2026-12-25

### Added
- Pure `#![no_std]` zero-alloc core workspace: `gekkzero-core` (26-nom / 24-err FEJ-ESKF, Savage coning/sculling, virtual-temp baro physics, UAE EGM2008 geoid helper, corrected `P_B - P_A` solution separation, `ChaCha8Rng`), `gekkzero-anti-spoof` (Layers 0–6, outage-aware `TrustFsm`), `gekkzero-fusion` (`GekkZeroEngine`, `ReorderQueue`, `ThermalBiasSpline`, `MotionCueDetector`), `gekkzero-graph` (S2-Hilbert encoder & `.ggtile` v2 header/edge codec), `gekkzero-runtime` (`rtrb` SPSC rings), `gekkzero-replay` (MCAP `0.26.0` + 6 Dubai synthetic scenarios), `gekkzero-cli`, and `gekkzero-wasm` interactive browser demo.
- Peer-verified architecture RFC ([docs/RFC-0001.md](docs/RFC-0001.md)).
