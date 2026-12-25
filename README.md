# GekkZero (*GEKK-zee-roh*)

> **Zero-GPS. Zero-trust GNSS. Zero-alloc.**  
> *Physics-locked, spoof-resistant 6-DoF positioning engine in Rust that keeps gripping the road when GPS dies, drifts underground, or gets spoofed.*

Built under **GekkGo**, `gekkzero` is a vendor-neutral, zero-UI, `#![no_std]`-core positioning kernel designed to sit **underneath** Apple Maps, Google Maps, MapLibre, Valhalla, drones, and ROS 2 robots.

> **Honest Scope:** GekkZero does **not** claim "100% spoof-proof" positioning on a single-antenna smartphone. It is **spoof-resistant, tunnel-continuous, and brutally honest about observability** — outputting calibrated protection levels (`hpl_m`, `vpl_m`, `hpl_is_overbound`) and orthogonal trust/navigation states instead of fabricating certainty.

## Workspace (`v0.1` + `v0.5` Graph Foundation)

| Crate | Purpose | `no_std` / `unsafe` |
| --- | --- | --- |
| `gekkzero-core` | Canonical ENU/FLU math, Somigliana gravity, virtual-temp baro physics (`45°C/60% RH`), UAE EGM2008 geoid helper, **26-nom / 24-err FEJ-ESKF**, finite-diff-verified `H_NHC` Jacobian, `P_B - P_A` solution separation, AR(1)-CUSUM, `ChaCha8Rng` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| `gekkzero-graph` | **`v0.5` foundation:** Pure `#![no_std]` S2-Hilbert encoder (L13–L15), `.ggtile` v2 (`GGGT`) 128 B header / 24 B root directory / 36 B edge record zero-copy codec, and Tier 3 `GraphMatcher` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| `gekkzero-graphc` | **`v0.5` foundation:** Offline `.ggtile` v2 compiler, topology QA validator, and Dubai demo corridor generator | `std` |
| `gekkzero-anti-spoof` | Layers 0–6 integrity pipeline (`RawGnss` vs. `PvtOnly`), 2D `(ΔAGC, ΔC/N0)` classifier, outage-aware tunnel-exit recovery FSM | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| `gekkzero-fusion` | Bounded monotonic reorder queue, virtual-temp baro + HVAC/window/piston blanking, live die-temp bias spline `b(T_imu)`, mount classifier, `GekkZeroEngine` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| `gekkzero-runtime` | Host `rtrb 0.4.1` wait-free SPSC rings with bounded per-tick drain | `std`, `#![forbid(unsafe_code)]` |
| `gekkzero-ffi` | **`v0.5` foundation:** Flat `#[repr(C)]` C11 ABI (`include/gekkzero.h`) for C/C++/Swift/Kotlin/ROS bridges. Note: workspace `[profile.release]` uses `panic = "abort"`; compile with `panic = "unwind"` if host unwind containment is required. | `cdylib`/`staticlib` |
| `gekkzero-replay` | **MCAP (`0.26.0`)** writer/reader, 6 synthetic Dubai benchmark scenarios & scorecard | `std` |
| `gekkzero-cli` | `gekkzero` CLI (`bench`, `record-mcap`, `inspect-mcap`, `verify-determinism`) | `std` |
| `gekkzero-wasm` | Compact `#![no_std]` `wasm32-unknown-unknown` library (**~28 KiB gzipped**, zero bundler) | `cdylib` |

## Live Browser WASM Demo

```bash
chmod +x demo/build.sh && ./demo/build.sh
python3 -m http.server 4179 --directory demo
# Open http://127.0.0.1:4179 — scrub a 60 s Dubai tunnel or inject live spoofs!
```

## Quickstart & Verification

```bash
cargo test --workspace --exclude gekkzero-wasm
cargo clippy --workspace --exclude gekkzero-wasm --all-targets -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-wasm -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-graph -- -D warnings
cargo run --release -p gekkzero-cli -- bench --verify-determinism
```

## Architecture RFC & Licensing
- Full peer-verified design, math, audit trail, API matrices, and ToS/ODbL boundaries: [docs/RFC-0001.md](docs/RFC-0001.md).
- Engine & bindings are dual-licensed **`Apache-2.0 OR MIT`** (`LICENSE-APACHE`, `LICENSE-MIT`). ODbL road-graph packs (`.ggtile`) stay physically separated from proprietary sidecars (`.ggmag`, `.ggbump`, `.ggspoof`).
