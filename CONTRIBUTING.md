# Contributing to GekkZero

Thank you for your interest in contributing to **GekkZero** — an open-source, vendor-neutral, spoof-resistant, tunnel-continuous 6-DoF positioning kernel built in Rust.

## Core Engineering Rules

Before sending a pull request, please keep these invariants intact:

1. **Zero-alloc `#![no_std]` core:** `gekkzero-core`, `gekkzero-graph`, `gekkzero-anti-spoof`, and `gekkzero-fusion` must stay `#![no_std]`, zero heap allocation, and `#![forbid(unsafe_code)]`.
2. **Bit-exact determinism:** Route transcendentals through `libm`, avoid non-deterministic hash iteration (`HashMap`/`HashSet`), and keep seeded `ChaCha8Rng` replay outputs identical.
3. **Honest observability:** Never claim "100% spoof-proof" positioning on single-antenna consumer hardware, never clamp covariance `P` during dead reckoning, and keep `hpl_is_overbound` `true` only when genuinely backed by `RawGnss`/`MultiAntOrOsnma` in `Nominal` mode.
4. **Licensing & ODbL hygiene:**
   - All engine, spec, tooling, and binding code is dual-licensed **`Apache-2.0 OR MIT`** (no GPL/AGPL dependencies; checked by `deny.toml`).
   - OpenStreetMap/Overture road-graph packs (`.ggtile`, ODbL v1.0) must remain physically separate from proprietary sidecars (`.ggmag`, `.ggbump`, `.ggspoof`), joined only in RAM via S2 cell + quantized geometry hash.

## Local Setup

```bash
rustup target add wasm32-unknown-unknown thumbv7em-none-eabihf
rustup component add clippy rustfmt
cargo install --locked cargo-deny   # only needed when you change dependencies
```

The minimum supported Rust version is 1.85 (`rust-version` in `Cargo.toml`).

## Required Checks Before Opening a PR

CI runs these, plus a check with the minimum Rust version (the full list is in [ci.yml](.github/workflows/ci.yml)):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude gekkzero-wasm --all-targets -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-wasm -p gekkzero-graph -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude gekkzero-wasm --no-deps
cargo test --workspace --exclude gekkzero-wasm
cargo test --workspace --exclude gekkzero-wasm --release
cargo test -p gekkzero-wasm
cargo run --release -p gekkzero-cli -- bench --verify-determinism
cargo build --release --target thumbv7em-none-eabihf -p gekkzero-core -p gekkzero-graph -p gekkzero-anti-spoof -p gekkzero-fusion
cargo deny check
```

If you touch `crates/gekkzero-ffi/`, also run the commands of the CI step "C header and static library": they compile, link and run the C sample against `gekkzero.h`, as C11 and as C++11. If you touch `crates/gekkzero-wasm/` or the engine, `./demo/build.sh` rebuilds the browser demo.

## Recording a Trace

A trace of the sensor events is the most useful thing to attach to a bug report, because anyone can replay it. From Rust, collect the `SensorEvent`s you push into the engine and call `gekkzero_replay::write_events_mcap`. From any other language, log one JSON object per line as in [events.jsonl](crates/gekkzero-replay/tests/data/events.jsonl) and convert the file:

```bash
cargo run --release -p gekkzero-cli -- record-mcap --events drive.jsonl --out drive.mcap
cargo run --release -p gekkzero-cli -- inspect-mcap drive.mcap   # events and rate per sensor
cargo run --release -p gekkzero-cli -- replay drive.mcap         # when and why the trust state changed
```

- Log events in the order in which they arrive, with the `mono_ns` you pass to the engine. All sensors must use the same clock, one that keeps running while the phone sleeps (`elapsedRealtimeNanos`, `mach_continuous_time` converted from ticks to nanoseconds), and must be written as whole numbers.
- Acceleration is in m/s² and includes gravity: a phone lying face up reads `z = +9.8`, as on Android. iOS reports g with the opposite sign.
- Pressure is in Pa. Android reports hPa, iOS kPa.
- Write `null` for a number you do not have, such as the vertical accuracy of a fix without one.
- A trace contains exact positions and times. Start and stop recording away from home and work.

## Good First Contributions

- **Field traces (`.mcap`, see [Recording a Trace](#recording-a-trace)):** Dual-phone (iOS + Android) recordings through tunnels, glass canyons, spiral garages, or interchanges (no PII, no proprietary vendor data).
- **Public dataset loaders:** Fetch scripts (never redistributing dataset bytes) for **GSDC**, **UrbanNav**, **EuRoC MAV**, **IO-VNBD**, and **OxIOD**.
- **Tile compiler (`gekkzero-graphc`):** OSM/Overture PBF ingestion, adaptive S2 L13–L15 splitting, and real `blake3` archive digests (`digest_algo = 1`).
- **Bindings & adapters:** `uniffi` XCFramework (Swift 6 `@Sendable`), Android AAR (`GnssMeasurementsEvent` + `getGnssAutomaticGainControls()`), Python wheels, ROS 2 (`rclrs`), and MAVLink (`#232`/`#331`).
- **Testing & math verification:** Fuzzing / `proptest` on `TileHeaderV2::decode`, `TileView::parse`, and `gekkzero-ffi`; isolated Layer 4 AR(1)-CUSUM replay calibration; `s_gz` gyro scale-factor ablation.

## Submitting Changes

1. Fork the repository and create a topic branch (`git checkout -b feat/your-topic`).
2. Keep PRs focused, include unit/regression tests for bug fixes or math changes, and update `CHANGELOG.md` / `docs/RFC-0001.md` when behavior or wire formats change.
3. By submitting a pull request, you agree to license your contributions under **`Apache-2.0 OR MIT`** (same as the project).

## Community Standards

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md) and report security vulnerabilities privately per [SECURITY.md](SECURITY.md).
