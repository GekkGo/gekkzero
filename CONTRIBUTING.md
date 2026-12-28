# Contributing to GekkZero

Welcome! You can improve a guide, reproduce a reported result or write a test. Draft pull requests are welcome if you want feedback early.

## Good First Contributions

1. [Find an open starter issue](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22). Check its comments and linked PRs before you begin. If someone is already working on it, ask about teaming up or pick another task.
2. Comment with the part you want to try. If a step is unclear, include the command you ran and what happened. You can also [ask in the welcome discussion](https://github.com/GekkGo/gekkzero/discussions/13).
3. Fork the repository, branch from the latest `main` and keep the change focused. Open a draft PR to GekkZero if you want early feedback. Link the issue and share the checks you ran.

### Choose a starting point

- [Python](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+label%3Apython) — Use small synthetic inputs to test the [UrbanNav tools](bench/urbannav). Check the issue for the test command.
- [Rust](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+label%3Arust) — The [CLI tests](crates/gekkzero-cli/tests/cli.rs) show how to check output and exit codes. Run `cargo test --locked -p gekkzero-cli --test cli`.
- [Web](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+label%3Aweb) — Follow the [local demo instructions](README.md#quick-start). Include browser steps and what changed for someone using the demo.
- [Documentation](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+label%3Adocumentation) — Try a guide from a fresh checkout. For [C and C++ tasks](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+label%3Ac-abi), include your operating system and compiler version.

The [Learn GekkZero lessons](https://github.com/faseehfawaz/learn-gekkzero) introduce the navigation concepts. You can start with the issue directly.

For larger work, browse [intermediate](https://github.com/GekkGo/gekkzero/issues?q=is%3Aopen+is%3Aissue+label%3Aintermediate) or [advanced](https://github.com/GekkGo/gekkzero/issues?q=is%3Aopen+is%3Aissue+label%3Aadvanced) issues. Check dependencies on anything marked `blocked`.

## Try the engine

Documentation edits need no Rust setup. For code, use Rust 1.85 or newer. From the repository root, run the graph tests and try the simulated benchmark.

```bash
cargo test -p gekkzero-graph
cargo run --release -p gekkzero-cli -- bench
```

## What to check

| Change | Local checks |
| --- | --- |
| Documentation | Preview the Markdown and check links and examples. |
| Small code fix | Run `cargo fmt --all -- --check` and `cargo test -p <crate>` for the affected crate. Include a regression test. |
| Engine, math or format changes | Run the [full checks](#full-checks) and report benchmark changes and regressions. |

In your PR, describe what you tested and any gaps. You can open a draft while checks are pending. All required CI checks and [maintainer approvals](GOVERNANCE.md) still apply before merge.

## Core Engineering Rules

Before sending a pull request, please keep these invariants intact:

1. **Zero-alloc `#![no_std]` core:** `gekkzero-core`, `gekkzero-graph`, `gekkzero-anti-spoof`, and `gekkzero-fusion` must stay `#![no_std]`, zero heap allocation, and `#![forbid(unsafe_code)]`.
2. **Bit-exact determinism:** Route transcendentals through `libm`, avoid non-deterministic hash iteration (`HashMap`/`HashSet`), and keep seeded `ChaCha8Rng` replay outputs identical.
3. **Honest observability:** Never claim "100% spoof-proof" positioning on single-antenna consumer hardware, never clamp covariance `P` during dead reckoning, and keep `hpl_is_overbound` `true` only when genuinely backed by `RawGnss`/`MultiAntOrOsnma` in `Nominal` mode.
4. **Licensing & ODbL hygiene:**
   - All engine, spec, tooling, and binding code is dual-licensed **`Apache-2.0 OR MIT`** (no GPL/AGPL dependencies; checked by `deny.toml`).
   - OpenStreetMap/Overture road-graph packs (`.ggtile`, ODbL v1.0) must remain physically separate from proprietary sidecars (`.ggmag`, `.ggbump`, `.ggspoof`), joined only in RAM via S2 cell + quantized geometry hash.

## Setup for full checks

```bash
rustup target add wasm32-unknown-unknown thumbv7em-none-eabihf
rustup component add clippy rustfmt
cargo install --locked cargo-deny   # only needed when you change dependencies
```

The minimum supported Rust version is 1.85 (`rust-version` in `Cargo.toml`).

## Full checks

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
cargo build --release --target thumbv7em-none-eabihf -p gekkzero-core -p gekkzero-graph -p gekkzero-anti-spoof -p gekkzero-fusion -p gekkzero
cargo test -p gekkzero --all-features
python3 scripts/check_release.py
cargo deny check  # when dependencies change
```

The `tests/properties.rs` of three crates feed seeded random input to the readers of tiles, traces and C structs. A failing test prints its seed last. Repeat that seed alone, or try more seeds than CI does:

```bash
GEKKZERO_SEEDS=17..18 cargo test --locked -p gekkzero-graphc --test properties
GEKKZERO_SEEDS=0..20000 cargo test --locked --release -p gekkzero-graphc -p gekkzero-replay -p gekkzero-ffi --test properties
```

If you touch `crates/gekkzero-ffi/`, also run the commands of the CI step "C header and static library": they compile, link and run the C sample against `gekkzero.h`, as C11 and as C++11. If you touch `crates/gekkzero-wasm/` or the engine, `./demo/build.sh` rebuilds the browser demo.

Every crate carries copies of the license files, because a published crate contains only its own folder. After changing one of them, run `python3 scripts/check_release.py --fix-licenses`. A new crate also needs a README of its own.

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

## Submitting Changes

1. Fork the repository and create a topic branch (`git checkout -b feat/your-topic`).
2. Keep PRs focused, include unit/regression tests for bug fixes or math changes, and update `CHANGELOG.md` / `docs/RFC-0001.md` when behavior or wire formats change.
3. By submitting a pull request, you agree to license your contributions under **`Apache-2.0 OR MIT`** (same as the project).

## Security and release checks

- Include automated tests for major new features. For fixes, include a regression test and explain what failed before the change.
- Pin actions to full upstream commit IDs. Verify the referenced release and retain the version in a comment. Review dependency changes and their advisories before merging.
- Review CodeQL and dependency results for the release commit. Triage advisory findings even when CI allows the advisory job to fail. Use [private reporting](SECURITY.md) for sensitive findings.
- Follow [docs/RELEASING.md](docs/RELEASING.md) to publish a version. For the release files, run **Prepare release assets** on reviewed `main`. Confirm the run SHA matches the intended release commit, and wait for both jobs to succeed. Extract the workflow artifact in a clean directory and [verify all four files](SECURITY.md#verifying-release-assets). Attach those exact files to the release and include the commit, target platform, verification instructions and applicable public security advisory identifiers in its notes.

## Community Standards

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md) and report security vulnerabilities privately per [SECURITY.md](SECURITY.md).
