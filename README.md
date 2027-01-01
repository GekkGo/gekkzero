<div align="center">

<h1><img src="docs/media/gekkzero.svg" alt="GekkZero" width="200"></h1>

**An open-source positioning engine that does not take GPS at its word.**

[![Try it live](https://img.shields.io/badge/Try_it_live-267858?style=for-the-badge)](https://zero.gekkgo.com)
[![Read the docs](https://img.shields.io/badge/Read_the_docs-57606a?style=for-the-badge)](https://docs.rs/gekkzero/)
[![Contribute](https://img.shields.io/badge/Contribute-57606a?style=for-the-badge)](#make-your-first-contribution)

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18914/badge)](https://www.bestpractices.dev/projects/18914)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/GekkGo/gekkzero/badge)](https://scorecard.dev/viewer/?uri=github.com/GekkGo/gekkzero)

<a href="https://zero.gekkgo.com">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/drive-still.png">
    <img src="docs/media/drive.webp" alt="A simulated drive. In a tunnel GPS disappears and GekkZero keeps the position. Later a fake signal claims the car is 5.4 km away and GekkZero rejects it. Opens the live demo." width="100%">
  </picture>
</a>

<sub>Simulated drive at three times real speed. GekkZero's part is computed by the engine in this repository.</sub>

</div>

Phones and cars usually believe whatever GPS tells them. GekkZero checks each fix against what the motion sensors felt. When the signal disappears it keeps going on those sensors, when a fix looks false it is refused, and every position comes with how far off it may be.

It is written in `no_std` Rust with no heap allocation: inertial dead reckoning, a 24-state error-state Kalman filter and layered GNSS integrity checks. It sits underneath a map, a fleet system or a robot. [Known limits](#status-and-limits) are listed as openly as the results.

<div align="center">

[Quick start](#quick-start) · [Architecture](#architecture) · [Mathematics](#mathematics) · [Integrity](#gnss-integrity) · [Benchmarks](#benchmarks) · [Design RFC](docs/RFC-0001.md) · [Contributing](#contributing)

[![CI](https://github.com/GekkGo/gekkzero/actions/workflows/ci.yml/badge.svg)](https://github.com/GekkGo/gekkzero/actions)
[![CLI container workflow](https://github.com/GekkGo/gekkzero/actions/workflows/cli-container.yml/badge.svg)](#cli-container)
[![Coverage](https://codecov.io/gh/GekkGo/gekkzero/branch/main/graph/badge.svg)](https://codecov.io/gh/GekkGo/gekkzero)
[![Latest release](https://img.shields.io/github/v/release/GekkGo/gekkzero?color=111111)](https://github.com/GekkGo/gekkzero/releases/latest)
[![crates.io](https://img.shields.io/crates/v/gekkzero.svg)](https://crates.io/crates/gekkzero)
[![PyPI](https://img.shields.io/pypi/v/gekkzero.svg)](https://pypi.org/project/gekkzero/)
[![docs.rs](https://docs.rs/gekkzero/badge.svg)](https://docs.rs/gekkzero/)
[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25706159.svg)](https://doi.org/10.5281/zenodo.25706159)
[![License: Apache-2.0 OR MIT](https://img.shields.io/badge/license-Apache--2.0%20OR%20MIT-111111.svg)](#license-and-data-hygiene)
[![Rust 2024](https://img.shields.io/badge/rust-2024%20%7C%20no__std-111111.svg)](#workspace)
[![WASM 54.9 KiB gzipped](https://img.shields.io/badge/wasm32-54.9%20KiB%20gzipped-267858.svg)](#quick-start)

</div>

---

## Make your first contribution

New to GekkZero? Try a [simulated tunnel drive](#from-python) on your laptop. You can run it with the published Python package, without a GPS receiver or a recorded trip.

For a first PR, try checking an exported CSV against its recording, testing a CLI error or improving keyboard navigation. The [contribution sprint](https://github.com/GekkGo/gekkzero/discussions/13) has examples and setup advice.

**[Browse unassigned starter issues](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22)** · [Rust](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Arust) · [Python](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Apython) · [Web](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Aweb) · [Documentation](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Adocumentation) · [C and C++](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Ac-abi)

Check the issue for recent comments and linked PRs, then leave a short note about what you plan to try. [Draft PRs](CONTRIBUTING.md#good-first-contributions) are welcome. If you need help choosing, [tell us what you want to learn](https://github.com/GekkGo/gekkzero/discussions/13).

## Contents

1. [The problem](#the-problem)
2. [What GekkZero does](#what-gekkzero-does)
3. [Quick start](#quick-start)
4. [Architecture](#architecture)
5. [Behaviour](#behaviour)
6. [Mathematics](#mathematics)
7. [GNSS integrity](#gnss-integrity)
8. [Design decisions](#design-decisions)
9. [Workspace](#workspace)
10. [Benchmarks](#benchmarks)
11. [Integration](#integration)
12. [Status and limits](#status-and-limits)
13. [Contributing](#contributing)
14. [Using GekkZero?](#using-gekkzero)

## The problem

A satellite fix is a claim, not a measurement of where you are. It disappears in tunnels, bounces off glass towers, is drowned out by jammers and can be forged by a transmitter. Software that draws the reported coordinate directly inherits every one of those failures.

## What GekkZero does

GekkZero compares each fix with what the device physically felt, and reports a position together with how far it may be wrong and whether the signal is trusted.

| Situation | Response |
| --- | --- |
| Tunnel or garage | Continues by dead reckoning, with a growing error radius, and verifies the signal at the exit |
| Position jump | Rejects a physically impossible fix |
| Slow drift of a false signal | Compares against a frozen-bias shadow trajectory and accumulates the disagreement |
| Urban canyon echoes | Widens the error radius instead of raising a spoofing alarm |
| Jamming | Holds position from the motion sensors |

It has no user interface and no map. It sits underneath a map SDK, a fleet system or a robot and turns untrusted sensor streams into one position stream.

> **Scope.** GekkZero is spoof resistant, not spoof proof. No software on a single-antenna phone can guarantee detection of a well-matched false constellation, and a slow enough deception can look like ordinary sensor error. The benchmark below is simulated. On [recorded drives](#on-recorded-drives) false alarms still happen.

## Quick start

Try it in the browser at **[zero.gekkgo.com](https://zero.gekkgo.com)**, or run it locally:

```bash
chmod +x demo/build.sh && ./demo/build.sh
python3 -m http.server 4179 --bind 127.0.0.1 --directory demo
# Open http://127.0.0.1:4179/
```

Run the benchmark:

```bash
cargo run --release -p gekkzero-cli -- bench --verify-determinism
```

Add GekkZero to your Rust project:

```sh
cargo add gekkzero
```

Minimal Rust loop, of which [crates/gekkzero/examples/drive.rs](crates/gekkzero/examples/drive.rs) is a complete version (see [crates/gekkzero-ffi/examples/basic.c](crates/gekkzero-ffi/examples/basic.c) for C11/C++11):

```rust
use gekkzero::{EngineConfig, GekkZeroEngine};

let mut engine = GekkZeroEngine::new(EngineConfig::default());
engine.push_event(sensor_event); // false if implausible/NaN (C ABI returns -4)
let sol = engine.step(now_mono_ns); // check sol.integrity, sol.hpl_m, sol.nav_mode
```

### From Python

[`python/`](python/README.md) holds Python bindings of the same engine, for analysis, teaching and experiments. In a Python 3.11+ virtual environment, install [gekkzero from PyPI](https://pypi.org/project/gekkzero/) and simulate a tunnel outage without a recording:

```bash
python -m pip install gekkzero
python -c 'import gekkzero as gz; drive = gz.simulate("tunnel", seed=42); print(drive.solutions[-1])'
```

To inspect integrity changes in your own recording, replace `drive.mcap` with its path.

```python
import gekkzero

result = gekkzero.replay("drive.mcap")            # your own recording
for change in gekkzero.integrity_changes(result.solutions):
    print(change.seconds, change.solution.integrity, change.solution.hpl_m)
```

### CLI container

The [container workflow](docs/RELEASING.md#cli-container) prepares the GekkZero CLI for GitHub Packages
for Linux amd64 and arm64. Once version `0.3.1` is published and public, run the benchmark or replay a local MCAP trace:

```bash
docker run --rm --network none ghcr.io/gekkgo/gekkzero:0.3.1 bench --verify-determinism
docker run --rm --network none \
  --mount "type=bind,src=$PWD,dst=/data,readonly" \
  ghcr.io/gekkgo/gekkzero:0.3.1 replay /data/tunnel.mcap
```

The image runs as UID and GID `65532`. The trace must be readable by that user. For `record-mcap`, use a
writable mount and grant that user write access to it. The image includes the CLI, its runtime libraries and
license notices. It has no shell or live GNSS device integration.

## Architecture

The diagrams follow UML 2.5 concepts and are written in Mermaid, so GitHub renders them and they are reviewed like code. Mermaid has no native component, deployment or activity notation, so those views use flowcharts.

### Context and deployment

```mermaid
flowchart LR
    subgraph device["«device» Phone or embedded host"]
        S["«component»<br>Sensor drivers<br>IMU · barometer · GNSS"]
        subgraph proc["«executionEnvironment» Host application"]
            B["«component»<br>Binding: Rust · C ABI · WASM"]
            K["«component»<br>GekkZeroEngine"]
            A["«component»<br>Map or autonomy layer"]
        end
    end
    S -->|SensorEvent| B
    B -->|push_event / step| K
    K -->|PositionSolution| B
    B --> A
```

### Components and dependencies

Arrows point from a crate to the crate it depends on, as declared in each `Cargo.toml`.

```mermaid
flowchart BT
    core["gekkzero-core<br>math · filter · statistics"]
    spoof["gekkzero-anti-spoof<br>layers 0–6 · trust FSM"]
    fusion["gekkzero-fusion<br>GekkZeroEngine"]
    hosts["gekkzero-ffi · gekkzero-wasm<br>gekkzero-runtime"]
    facade["gekkzero<br>re-exports for Rust hosts"]
    tools["gekkzero-cli"]
    replay["gekkzero-replay"]
    graph_["gekkzero-graph<br>map tiles · matcher"]
    graphc["gekkzero-graphc"]
    spoof --> core
    fusion --> core
    fusion --> spoof
    fusion --> graph_
    hosts --> fusion
    facade --> fusion
    facade -. "feature runtime" .-> hosts
    replay --> fusion
    tools --> replay
    tools --> fusion
    graphc --> graph_
```

`GekkZeroEngine` integrates `gekkzero-graph` directly via zero-alloc `update_map_match_*` and `apply_map_match_*` methods (opt-in via `EngineConfig::has_map_graph`).

### Domain model

```mermaid
classDiagram
    class GekkZeroEngine {
        +EngineConfig cfg
        +FejEskf eskf
        +ShadowPropagator shadow
        +LayerState anti_spoof
        +TrustFsm fsm
        +ReorderQueue reorder
        +BaroTracker baro
        +ThermalBiasSpline thermal_spline
        +MotionCueDetector motion_cue
        +RestDetector rest
        +u64 rejected_count
        +push_event(SensorEvent) bool
        +step(now_mono_ns: u64) PositionSolution
        +flush(now_mono_ns: u64) PositionSolution
    }

    class FejEskf {
        +Vec3 p
        +Vec3 v
        +Quat q_np
        +Vec3 b_a
        +Vec3 b_g
        +Quat q_vp
        +f64 cov[24][24]
        +propagate_imu(accel, gyro, dt, mount_scale)
        +nhc_residual_and_jacobian(gyro)
        +update_nhc(gyro, accel_v, rough, scale_r, dt, gate)
        +update_gnss_pos(meas_enu, r_pos, gate)
        +update_gnss_vel(meas_vel, r_vel, gate)
        +update_baro_height(rel_h, z_ref, m_per_pa, std_m, gate)
        +hpl_m(k_sigma: f64) f64
        +vpl_m(k_sigma: f64) f64
    }

    class ShadowPropagator {
        +bool active
        +f64 age_s
        +f64 max_window_s
        +Vec3 v
        +Quat q_np
        +sync_from(FejEskf)
        +propagate(accel, gyro, dt)
        +velocity_std_mps() f64[2]
    }

    class LayerState {
        +AntiSpoofConfig cfg
        +TwoSidedCusum vel_cusum_x
        +TwoSidedCusum vel_cusum_y
        +f64 log_odds_ema
        +eval_raw_gnss(RawGnssSummary, adapt, DetectorEvidence)
        +eval_gnss_fix(GnssFix, nis, shadow_vel, gates, DetectorEvidence)
        +decay_outage(dt_s: f64)
    }

    class TrustFsm {
        +RecoveryConfig cfg
        +IntegrityState state
        +u64 last_fault_reasons
        +on_tick(now_ns: u64) TrustAction
        +notify_restarted(mono_ns: u64)
        +on_gnss_evidence(mono_ns, DetectorEvidence) TrustAction
        +should_suppress_raw_pos_gate() bool
        +should_suppress_pos_nis_for_recovery() bool
    }

    class BaroTracker {
        +f64 lat_deg
        +anchor(pressure_pa, z_m)
        +update(BaroSample) Option
        +is_blanked(mono_ns: u64) bool
        +needs_anchor() bool
        +last_pressure_pa() f64
    }

    class GraphMatcher {
        -Hypothesis hyps[16]
        +seed_from_pose(TileView, px, py, pz, yaw, sig_xy, sig_z) usize
        +step(TileView, pose, v_fwd, omega, dt, sig, is_tunnel) Option
    }

    class TileHeaderV2 {
        +u16 version
        +u8 compression
        +u8 digest_algo
        +u64 root_dir_off
        +u64 tile_data_off
        +u8 content_digest[32]
        +decode(bytes) Option
        +validate_archive(bytes) bool
        +verify_digest(bytes) Option
        +lookup_tile_slice(bytes, cell_id) Option
    }

    class PositionSolution {
        +u64 mono_ns
        +f64 lat_deg
        +f64 lon_deg
        +f64 alt_ellipsoid_m
        +f64 alt_msl_m
        +f64 cov_enu_m2[9]
        +f32 hpl_m
        +f32 vpl_m
        +bool hpl_is_overbound
        +IntegrityState integrity
        +NavMode nav_mode
        +u64 active_fault_reasons
    }

    GekkZeroEngine *-- FejEskf
    GekkZeroEngine *-- ShadowPropagator
    GekkZeroEngine *-- LayerState
    GekkZeroEngine *-- TrustFsm
    GekkZeroEngine *-- BaroTracker
    GekkZeroEngine ..> PositionSolution : emits
    GraphMatcher ..> TileHeaderV2 : queries TileView
```

## Behaviour

### One engine tick

```mermaid
sequenceDiagram
    autonumber
    participant H as Host
    participant E as GekkZeroEngine
    participant Q as ReorderQueue
    participant K as FejEskf
    participant L as LayerState
    participant F as TrustFsm
    H->>E: push_event(sample)
    E->>E: plausibility check
    E->>Q: push
    H->>E: step(now)
    E->>Q: pop events older than the reorder window
    loop each event, in time order
        alt IMU
            E->>K: propagate_imu, vehicle constraints
        else barometer
            E->>K: update_baro_height
        else GNSS fix
            E->>L: eval_gnss_fix
            L-->>E: DetectorEvidence
            E->>F: on_gnss_evidence
            F-->>E: TrustAction
            opt fix accepted
                E->>K: update_gnss_pos, update_gnss_vel
            end
        end
    end
    E->>F: on_tick(now)
    E-->>H: PositionSolution
```

### Life of a GNSS fix

```mermaid
flowchart TD
    start(("●")) --> p{"Plausible values?"}
    p -- no --> drop["Refuse and count"]
    p -- yes --> order["Order by measurement time"]
    order --> ev["Evaluate layers 0–5"]
    ev --> fuse["Fuse evidence, update trust state"]
    fuse --> d{"Trust state allows use?"}
    d -- yes --> upd["Correct the filter"]
    d -- no --> dr["Stay on dead reckoning"]
    upd --> out["Publish solution and error radius"]
    dr --> out
    drop --> stop(("◉"))
    out --> stop
```

### Trust state machine

`IntegrityState` (how far GNSS is trusted) is independent of `NavMode` (how the position is being produced).

```mermaid
stateDiagram-v2
    [*] --> Uninit

    Uninit --> Nominal : First clean GNSS fix
    Uninit --> ConfirmedSpoof : Mock / hard veto
    Uninit --> JammedDenied : Empty jam / outage

    Nominal --> DegradedMultipath : Multipath detected (n_layers == 0)
    Nominal --> SuspectSpoof : n_layers >= 1
    Nominal --> JammedDenied : Outage > 2s or RF jam

    DegradedMultipath --> Nominal : 6 clean epochs in a row
    DegradedMultipath --> SuspectSpoof : n_layers >= 1 (incl. Layer 4 CUSUM)
    DegradedMultipath --> JammedDenied : Outage > 2s or RF jam

    JammedDenied --> RecoveryAcquisition : Signal returns, n_layers == 0 (preserves backoff)
    JammedDenied --> SuspectSpoof : Signal returns, n_layers >= 1
    JammedDenied --> ConfirmedSpoof : Hard veto, or n_layers >= 1 after a spoof

    SuspectSpoof --> ConfirmedSpoof : n_layers >= 2 (3x), one decisive layer (5x) or hard veto
    SuspectSpoof --> RecoveryAcquisition : 4 clean epochs in a row, or restart
    SuspectSpoof --> JammedDenied : Outage > 2s or RF jam

    ConfirmedSpoof --> RecoveryAcquisition : 3 clean epochs in a row (no jam/MP) off the accused track, or restart

    RecoveryAcquisition --> Nominal : Dwell met & !multipath (re-anchor)
    RecoveryAcquisition --> SuspectSpoof : Non-spoof & n_layers >= 1
    RecoveryAcquisition --> ConfirmedSpoof : Spoof-recovery & fault or hard veto (2x backoff)
    RecoveryAcquisition --> JammedDenied : Outage > 2s (keeps from_spoof_recovery)
```

*Post-tunnel clean dwell: `6 s` · Post-spoof exponential backoff: `15 s → 30 s → 60 s → 120 s` (shortened to `6 s` only after 3 consecutive Galileo `OSNMA` passes).*

- **Epochs** count at most once per `0.8 s`, so a 10 Hz receiver neither accuses nor clears sooner than a 1 Hz one.
- **Decisive layers** are 0, 3, 4 and 5. Radio (1) or ranges (2) alone raise `SuspectSpoof`, but only both together confirm it.
- **Hard vetoes** (mock flag, `OSNMA` failure, UTC jump, teleport) lead to `ConfirmedSpoof` at once, from every state.
- **An accusation sticks to the track:** within a minute the uncertainty of dead reckoning covers a slow drift, and nothing contradicts a false signal any more. Once the velocity of a signal has been contradicted, `ConfirmedSpoof` counts clean epochs only after the signal leaves the track by a jump (never cleared by vetoed fixes or unknown heading) or an unfelt acceleration, after it stops together with the car, after 3+ consecutive `OSNMA`-verified clean epochs, or after `30 min` without another contradiction.
- **Restart:** sometimes dead reckoning is the one that is wrong. While fixes are rejected, the engine keeps comparing the motion they describe with the motion the phone feels. If that shows for `10 s` that its own heading is wrong, or if dead reckoning claims more than `100 m/s` on the ground, it starts afresh at the next fix. It reports `continuity_break`, a position uncertainty of 1 km (1σ) and `RecoveryAcquisition`, and the signal has to serve the full dwell before it is trusted.
- **Patience proves nothing**, because a false signal may last for hours. Only a track that itself had been trusted for less than `30 s` gives way after `300 s` of rejected fixes, and `hpl_is_overbound` then stays `false` until an `OSNMA` pass.
- **An unproven position is not `Nominal`:** the longer dead reckoning has to do without GNSS, the less it can object to a false position. If its radius had grown so far that it could not judge the new position, the engine uses that position, but goes on to report `RecoveryAcquisition` and the old radius. The position is proven once the signal gains speed or turns like the phone, once the velocities agree above 5 m/s for `4 s`, or after 3 `OSNMA` passes. Without any of that it counts as proven after `5 min`, or `30 min` if there was an attack. A phone that slept is treated like one that starts.

### Tunnel exit

After a minute without satellites, honest drift can be larger than a naive acceptance gate, which would reject the real signal forever. The engine checks velocity first and re-anchors only after a verification period.

Naive filters fail at tunnel exits because accumulated DR drift (50–200 m after 60 s on a typical phone, see [RFC-0001 §8](docs/RFC-0001.md)) blows past raw position $`\chi^2(3)`$ gates (`d² >> 25.9`) and deadlocks in `ConfirmedSpoof`. Here is how GekkZero avoids that trap **without** opening a 1-frame jam hijack hole:

```mermaid
sequenceDiagram
    participant S as Sensors (IMU/Baro/GNSS)
    participant E as GekkZeroEngine
    participant D as LayerState (Layers 0-6)
    participant F as TrustFsm
    participant K as FejEskf

    Note over S,K: t = 20s..80s (Tunnel Blackout)
    S->>E: IMU 100 Hz + Baro 10 Hz (no GNSS)
    E->>K: propagate_imu + averaged NHC + update_baro_height
    E->>F: on_tick (dt > 2s)
    F-->>E: JammedDenied (DeadReckoningTunnel, HPL grows honestly)

    Note over S,K: t = 81s (First Clean Exit Fix)
    S->>E: RawGnss + GnssFix (clean RF, Doppler vel matches)
    E->>E: Check fix1_plausible <= 4.5*sigma_p + 3*h_sig + min(2m + 1.5m/s of outage, 40m)
    E->>D: eval_gnss_fix (suppress TELEPORT only if fix1_plausible)
    D-->>F: n_layers == 0, rf_clean, clock_clean
    F-->>E: RecoveryAcquisition (accept_gnss_vel=true, pos=false)
    E->>K: update_gnss_vel (applies P_pv correction)
    E->>E: Snapshot recovery_prev_pair AFTER update_gnss_vel

    Note over S,K: t = 82s..86s (6 s Verification Dwell)
    S->>E: RawGnss + GnssFix
    E->>E: Check incremental dg vs dp AND cumulative drift
    E->>D: eval_gnss_fix (vel_nis + clock + RF + disp guard)
    D-->>F: n_layers == 0

    Note over S,K: t = 87s (Promotion)
    F-->>E: Nominal + promote_reanchor = true
    E->>K: if drift > 50m, reset_position(meas_enu, R_pos) + re-anchor baro
    E-->>S: PositionSolution (Nominal, GnssAided, continuity_break if > 200m)
```

## Mathematics

### Coordinate Frames & Quaternion Convention
- **World frame $`N`$:** **ENU** (`East` $`x`$, `North` $`y`$, `Up` $`z`$) with WGS84 Somigliana gravity $`\mathbf{g}^N = [0, 0, -g(\phi, h)]^\top`$ (Dubai $`25.2^\circ\text{N} \Rightarrow g \approx 9.7897\text{ m/s}^2`$). The tangent plane follows the vehicle: its origin moves whenever the vehicle is 1 km away from it.
- **Vehicle body frame $`V`$:** **FLU** (`Forward` $`x`$, `Left` $`y`$, `Up` $`z`$, rear-axle midpoint, ROS 2 REP-103 compatible).
- **Phone IMU frame $`P`$:** $`R_{NP} = R_{NV} R_{VP}`$, Hamilton quaternions `{w, x, y, z}`, **right-multiplicative** attitude perturbation:

```math
\mathbf{q} = \hat{\mathbf{q}} \otimes \exp\left(\tfrac{1}{2}\delta\boldsymbol{\theta}\right), \qquad R = \hat{R}\exp([\delta\boldsymbol{\theta}]_\times)
```

### 26-Nominal / 24-Error-DoF FEJ-ESKF State Vector

```math
\mathbf{x} = \Big[\underbrace{\mathbf{p}_P^N}_{3}, \quad  \underbrace{\mathbf{v}_P^N}_{3}, \quad  \underbrace{\mathbf{q}_{NP}}_{4}, \quad  \underbrace{\mathbf{b}_a}_{3}, \quad  \underbrace{\mathbf{b}_g}_{3}, \quad  \underbrace{b_p}_{1}, \quad  \underbrace{\dot{b}_p}_{1}, \quad  \underbrace{s_{\text{odo}}}_{1}, \quad  \underbrace{\mathbf{q}_{VP}}_{4}, \quad  \underbrace{b_{\text{clk}}}_{1}, \quad  \underbrace{\dot{b}_{\text{clk}}}_{1}, \quad  \underbrace{\delta t_{\text{odo}}}_{1}\Big]
```

- Fixed static lever arm $`\mathbf{r}_{V\to P}^V`$ (default `[1.8, 0.0, 0.9] m`) — because flat yaw turns only observe $`r_x`$ via NHC, floating 3D $`\mathbf{r}_{VP}`$ drifts along unobservable $`r_y, r_z`$.
- Out-of-state live **die-temperature bias spline** $`\mathbf{b}_a(T_{\text{imu}}), \mathbf{b}_g(T_{\text{imu}})`$ updated only during clean `Nominal` ZUPTs with **atomic $`\Delta\text{TCO}`$ transfer** keeping $`\mathbf{b} + \mathbf{b}_{\text{TCO}}`$ strictly invariant across bin boundaries (critical for a $`45^\circ\text{C} \to 18^\circ\text{C}`$ AC thermal soak, where MEMS gyro drift is 18–71× larger than Earth rate!).

### Strapdown Integration (Coning, Sculling & Coriolis)

With bias- and temperature-compensated specific force $`\hat{\mathbf{f}} = \mathbf{f}_m - \hat{\mathbf{b}}_a - \mathbf{b}_{a,\text{TCO}}`$ and angular rate $`\hat{\boldsymbol{\omega}} = \boldsymbol{\omega}_m - \hat{\mathbf{b}}_g - \mathbf{b}_{g,\text{TCO}}`$, Earth rate $`\boldsymbol{\omega}_{ie}^N = \omega_{ie}[0, \cos\phi, \sin\phi]^\top`$ ($`\omega_{ie} = 7.292115\times 10^{-5}\text{ rad/s}`$):

```math
\Delta\boldsymbol{\theta}_{\text{net}} = \Delta\boldsymbol{\theta}_k + \frac{1}{12}(\Delta\boldsymbol{\theta}_{k-1} \times \Delta\boldsymbol{\theta}_k) - \hat{R}_{NP}^\top \boldsymbol{\omega}_{ie}^N \Delta t_k
```

```math
\Delta\mathbf{v}_{\text{scull}} = \frac{1}{12}\big(\Delta\boldsymbol{\theta}_{k-1} \times \Delta\mathbf{v}_k + \Delta\mathbf{v}_{k-1} \times \Delta\boldsymbol{\theta}_k\big)
```

```math
\mathbf{a}^N = \frac{1}{\Delta t_k} R_{\text{mid}}\left(\frac{\hat{\mathbf{f}}_{k-1} + \hat{\mathbf{f}}_k}{2}\Delta t_k + \Delta\mathbf{v}_{\text{scull}}\right) + \mathbf{g}^N - 2 \boldsymbol{\omega}_{ie}^N \times \hat{\mathbf{v}}
```

*(Omitting the classic double-counted $`\tfrac{1}{2}\Delta\boldsymbol{\theta}\times\Delta\mathbf{v}`$ term because $`R_{\text{mid}} = \hat{R}_{NP}\exp(\tfrac{1}{2}\Delta\boldsymbol{\theta}_{\text{net}})`$ already supplies it!)*

### Error Dynamics, Joseph Update & Full-Matrix PSD Attitude Reset

```math
\delta\dot{\mathbf{p}} = \delta\mathbf{v}, \qquad \delta\dot{\mathbf{v}} = -\hat{R}_{NP}[\hat{\mathbf{f}}]_\times\delta\boldsymbol{\theta} - \hat{R}_{NP}\delta\mathbf{b}_a - \hat{R}_{NP}\mathbf{n}_a, \qquad \delta\dot{\boldsymbol{\theta}} = -[\hat{\boldsymbol{\omega}}]_\times\delta\boldsymbol{\theta} - \delta\mathbf{b}_g - \mathbf{n}_g
```

All updates use the **Joseph-form covariance update** and full 24×24 congruence reset (transforming the entire row/column strips for both $`\delta\boldsymbol{\theta}`$ and $`\delta\boldsymbol{\phi}_{VP}`$ to strictly preserve PSD):

```math
P \leftarrow (I - KH)P(I - KH)^\top + KRK^\top, \qquad P \leftarrow G P G^\top, \qquad G_{\theta\theta} = I - \tfrac{1}{2}[\delta\hat{\boldsymbol{\theta}}]_\times
```

### Levelling, Heading & Mounting

The phone may lie in the car in any direction. The engine finds out which one while driving:

1. Gravity gives the **level**. Until the heading is known, the filter holds the speed and turns it with the gyro.
2. `HeadingAligner` compares the speed changes that GNSS reports with those the accelerometer feels. This gives the **heading** once the car has sped up, braked or turned.
3. On the next straight above `5 m/s`, the course of the car gives the **mounting** $`\mathbf{q}_{VP}`$. Handling the phone drops the mounting until it is found again.

A Rust host with a fixed device can set `EngineConfig::mount` (rotation from phone to vehicle axes) and gets the heading from the first fix above `5 m/s` on a straight. The C ABI and the WASM build have no such setting yet. `yaw_enu_rad` is the heading of the car, or its course while the mounting is unknown.

### Non-Holonomic Constraints (NHC) — Finite-Difference Verified

Imposing zero lateral and vertical rear-axle velocity ($`S_{yz}`$ selects rows $`y, z`$):

```math
\mathbf{z}_{\text{NHC}} = \mathbf{0} = S_{yz}\left(R_{VP} R_{NP}^\top \mathbf{v}_P^N - \big[R_{VP}(\boldsymbol{\omega}_m - \mathbf{b}_g - \mathbf{b}_{g,\text{TCO}})\big]_\times \mathbf{r}_{V\to P}^V\right) + \boldsymbol{\nu}_{\text{NHC}}
```

```math
\mathbf{H}_{\text{NHC}} = S_{yz}\Big[\underbrace{\hat{R}_{VP}\hat{R}_{NP}^\top}_{\partial/\partial\delta\mathbf{v}}, \quad  \quad \underbrace{\hat{R}_{VP}[\hat{\mathbf{v}}_P^P]_\times}_{\partial/\partial\delta\boldsymbol{\theta}}, \quad  \quad \underbrace{-[\hat{\mathbf{r}}]_\times\hat{R}_{VP}}_{\partial/\partial\delta\mathbf{b}_g}, \quad  \quad \underbrace{-\hat{R}_{VP}[\hat{\mathbf{v}}_P^P]_\times - [\hat{\mathbf{r}}]_\times\hat{R}_{VP}[\hat{\boldsymbol{\omega}}]_\times}_{\partial/\partial\delta\boldsymbol{\phi}_{VP}}\Big]
```

A car body rocks on its springs one to two times a second. At each instant that looks like a car whose nose swings while nothing moves the way it points, which only a standing car can do, so without GNSS the speed would shrink. The constraint is therefore averaged over `2 s`, fading in and out, in two overlapping windows. Each is applied when it ends, so once a second.

Verified against central finite differences (`< 1e-6` unit test in `gekkzero-core`). Guarded by mount-invariant vertical shock gating ($`\big|\|\hat{\mathbf{f}}\| - g\big| \le 4.0\text{ m/s}^2`$) and dynamic slip/bank/brake-dip/roughness noise scaling. Off below `1.5 m/s`, above $`4\text{ m/s}^2`$ of lateral acceleration, while the phone is handled, and until heading and mounting are known.

### Virtual-Temperature Barometer & Geoid Separation

Standard ISA assumes $`15^\circ\text{C}`$ dry air ($`H_{\text{ISA}} \approx 8{,}434\text{ m}`$). In **Dubai summer** (45°C, 60% RH), virtual temperature reaches $`T_v \approx 52.0^\circ\text{C}`$ — inflating the hydrostatic scale height to **9,534 m (+13.0%)**:

```math
H(T_v) = \frac{R_d T_v}{g(\phi, h)}, \qquad \Delta h = -H(T_v)\ln\left(\frac{P_{\text{med},5}}{P_{\text{ref}}}\right), \qquad H_{\text{MSL}} = h_{\text{WGS84}} - N_{\text{EGM2008}}
```

- Raw 10 Hz pressure passes through a **5-sample median filter** before the `> 60 Pa/s` HVAC/window/tunnel-piston blanking gate, judged over at least `0.5 s`. It freezes updates for 3 s, then takes $`P_{\text{ref}}`$ anew at the height of the filter.
- The pressure bias $`b_p`$ takes part in the measurement. It starts with the height error at the moment of anchoring, so `vpl_m` covers that error. A change of pressure that no motion explains counts as one of the cabin (fan, window), not as a hill.
- Dual `alt_ellipsoid_m` and `alt_msl_m` fields prevent the **~34 m geoid jump** in the UAE when comparing WGS84 GPS against EGM2008 barometric altitude.

### Corrected Solution Separation & Protection Levels

For nested BLUE subsets ($`A`$ = all-in-view, $`B`$ = subset), covariance is **$`P_B - P_A`$** (never $`P_A + P_B`$!), and for disjoint subsets $`P_A + P_B - P_{AB} - P_{AB}^\top`$. Horizontal protection level:

```math
\text{HPL} = k_{\sigma} \sqrt{\lambda_{\max}\big(s_{\text{state}}^2 P_{2\text{D}} + C_{2\text{D}}\big)}, \qquad k_{\sigma} = \begin{cases} 4.5 & \text{PvtOnly (iOS)} \\ 3.5 & \text{RawGnss (Android)} \\ 3.0 & \text{MultiAnt / OSNMA} \end{cases}
```

$`P`$ is the filter covariance, extrapolated to the output time. $`C`$ is the error that successive fixes share (atmosphere, reflections). It is derived from the accuracy the receiver states, and averaging does not remove it. `vpl_m` uses the vertical terms in the same way, and `cov_enu_m2` is $`P + C`$.

| State | $`s_{\text{state}}`$ | `hpl_m` floor | `vpl_m` floor |
| --- | ---: | ---: | ---: |
| `Nominal`, `JammedDenied` | 1.0 | — | — |
| `DegradedMultipath` | 3.5 | 24 m | 18 m |
| `SuspectSpoof`, `ConfirmedSpoof` | 1.5 | 18 m | 15 m |
| `RecoveryAcquisition` | 1.5 | 15 m | 12 m |

The bounds depend on an honest accuracy from the receiver and have only been checked in simulated drives. `hpl_is_overbound` is explicitly `true` **only** inside `Nominal` non-`PvtOnly` operation, and not after the engine gave way to a signal without proof (see [Restart](#trust-state-machine)).

## GNSS integrity

Independent layers each look at a different physical observable. Layer 6 combines their evidence, so one noisy detector cannot decide alone.

| Layer | Observable | Platform Tier | Mechanism |
| :---: | --- | --- | --- |
| **0** | Provenance & Clock | All / `RawGnss` | Mock flags, TLS/UTC delta, **exact `i128` Android `GnssClock`** ($`t_{\text{GNSS}} = T - (\text{FullBias} + \text{Bias})`$), hardware discontinuity resets, non-vetoed teleport speed check (`> 300 m/s`, `> 350 m/s` after outages `>= 5 s`), Galileo `OSNMA` |
| **1** | RF Physical Layer | `RawGnss` | **2D $`(\Delta\text{AGC}, \Delta C/N_0)`$ region classifier** (broadband jam, CW/notched jam, overpower spoof, urban blockage, ambiguous carry-off; a change of input power alone is only a hint) + non-attenuated cross-SV fading correlation $`\bar{\rho}`$ |
| **2** | Measurement Domain | `RawGnss` | Checks statistics that the host computes: post-fit RAIM ($`\text{dof} \ge 2`$), corrected Solution Separation ($`P_B - P_A`$), synthetic-low RAIM streak |
| **3** | Filter Innovation | All | Pre-fit Mahalanobis NIS $`\nu^\top S^{-1} \nu \sim \chi^2_3`$, `9×` $`R_k`$ inflation in multipath. A refused velocity makes the gate for the next one narrower. While a signal gets less accurate, its velocity counts for less |
| **4** | Ramp-Off Carry-Off | All | Two staggered **frozen-bias `ShadowPropagator`s** ($`L \le 12\text{ s}`$, or `24 s` while a suspicion builds up in multipath; velocity residuals $`O(L)`$ instead of $`O(L^3)`$ position) + two-sided AR(1)-whitened CUSUM ($`\rho = 0.25, k = 0.5, h = 9.0`$, or `5.0` with a radio hint, and more while a signal gets less accurate); learns by how much the receiver's velocity lags. A **second filter without GNSS** exposes slow pulls: a step of the velocity that the phone did not feel, and that still leads away from this filter after `25 s`. Before the heading is known, a signal that drives off without the phone |
| **5** | Physical Cross-Checks | All | Standstill conflict (only a rest that GNSS itself confirmed before; transit-flagged safe), climb of the last 1–2 minutes by GNSS against the barometer, Cell/Wi-Fi coarse anchor |
| **6** | Evidence Fusion | All | **Layer bitmask** (prevents L1+L5 dual-band double-counting) + clipped log-odds accumulator + hysteresis FSM |

## Design decisions

| Decision | Reason | Cost |
| --- | --- | --- |
| Error-state filter over a full-state one | The error stays small, so linearisation holds and attitude remains a valid rotation | A separate reset step for the covariance |
| First-estimate Jacobians | Avoids the filter gaining false confidence in unobservable directions | Linearisation points are fixed early |
| `no_std`, no heap | Predictable timing, runs on phones, microcontrollers and WASM | Fixed-size buffers everywhere |
| `forbid(unsafe_code)` in the engine crates | Memory safety where the logic lives | `unsafe` is confined to the binding crates |
| Frozen-bias shadow propagators | A slow false signal cannot drag the reference along with it | Extra propagation per IMU sample |
| Protection level separate from trust state | "How wrong could this be" and "is GNSS honest" are different questions | Callers must read both |
| Deterministic replay | Every bug report can be reproduced bit for bit | No wall clock or hidden randomness |

## Workspace

| Crate | Purpose | Guarantees |
| --- | --- | --- |
| [`gekkzero`](crates/gekkzero) | What a Rust host needs in one dependency: re-exports the engine, its configuration, samples and solutions. Feature `runtime` adds the ring buffers | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` without features |
| [`gekkzero-core`](crates/gekkzero-core) | ENU/FLU math, Somigliana gravity, virtual-temp baro, EGM2008 helper, **26-nom / 24-err FEJ-ESKF**, `ShadowPropagator`, $`\chi^2`$/CUSUM/Solution Separation, `ChaCha8Rng` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-graph`](crates/gekkzero-graph) | Pure S2-Hilbert encoder (L13–L15, verified against Google `s2geometry`; points exactly on a cell edge may differ), `.ggtile` v2 (`GGGT`) codec + archive validator, Tier 3 `GraphMatcher` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-anti-spoof`](crates/gekkzero-anti-spoof) | Layers 0–6 integrity detectors, 2D RF classifier, `i128` clock tracker, `AccusedTrack`, outage-aware `TrustFsm` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-fusion`](crates/gekkzero-fusion) | Bounded monotonic reorder queue, `BaroTracker`, `ThermalBiasSpline`, `MotionCueDetector`, `RestDetector`, `HeadingAligner`, `GekkZeroEngine` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-runtime`](crates/gekkzero-runtime) | Host `rtrb 0.4.1` wait-free SPSC rings with bounded per-tick drain (`64` × streams, merged by timestamp) & drop accounting | `std`, `#![forbid(unsafe_code)]` |
| [`gekkzero-ffi`](crates/gekkzero-ffi) | Flat `#[repr(C)]` C11 ABI v2 (`include/gekkzero.h`, `_Static_assert` layout parity, `u8` flags, unaligned safe R/W, `!Send + !Sync`) + [C sample](crates/gekkzero-ffi/examples/basic.c) | `cdylib` / `staticlib` |
| [`gekkzero-graphc`](crates/gekkzero-graphc) | Offline `.ggtile` v2 compiler (one tile per archive), topology QA checker, Dubai stacked-deck/fork corridor generator, `inspect` command | `std` |
| [`gekkzero-replay`](crates/gekkzero-replay) | **MCAP (`0.26.0`)** trace writer/reader (`gekkzero.v1.raw`), 9 synthetic Dubai scenarios & scorecard | `std` |
| [`gekkzero-cli`](crates/gekkzero-cli) | `gekkzero` CLI (`bench`, `record-mcap`, `inspect-mcap`, `replay`) + zero-alloc test (first fix, outage, spoof, recovery) | `std` |
| [`gekkzero-wasm`](crates/gekkzero-wasm) | Zero-bundler `#![no_std]` `wasm32-unknown-unknown` `cdylib` (**54.9 KiB gz**, `unreachable()` panic trap, `+atomics` guard) | `cdylib` |

*Binary ABI sizes (verified with `clang -std=c11` + `rustc` on `aarch64-apple-darwin` & `x86_64-linux-gnu`):* `ImuSample = 64 B` · `BaroSample = 24 B` · `GnssFix = 72 B` · `RawGnssSummary = 96 B` · `PositionSolution = 200 B`.

## Benchmarks

Reproduce locally with `cargo run --release -p gekkzero-cli -- bench --verify-determinism` (`CapabilityTier::RawGnss`, deterministic `seed = 42`, **synthetic Dubai physics traces** — `g = 9.7897 m/s²`, `45°C / 60% RH`, `N = −33.7 m`):

| Scenario | ATE 2D (m) | Max (m) | Tunnel Exit (m) | TTD (s) | False Spoofs | Jam / MP | Tick p99 (µs) |
| --- | ---: | ---: | ---: | ---: | ---: | :---: | ---: |
| `clean_highway` | **0.85** | 2.40 | — | — | **0** | `-/-` | 23.6 |
| `dubai_marina_multipath` | **1.37** | 2.68 | — | — | **0** | `-/M` | 20.5 |
| `shindagha_tunnel_60s` *(graph-free)* | 4.50 | 10.26 | 7.3 | — | **0** | `J/-` | 15.1 |
| `spoof_teleport_5km` | 4.06 | 9.67 | — | **1.0** | **0** | `-/-` | 15.1 |
| `spoof_frog_boil_2mps` *(3.5 m/s ramp)* | 3.02 | 6.35 | — | **1.0** | **0** | `-/-` | 15.1 |
| `broadband_jammer` | 3.78 | 9.62 | — | — | **0** | `J/-` | 15.1 |
| `urban_stop_and_go` | **0.72** | 3.23 | — | — | **0** | `-/-` | 41.1 |
| `urban_portrait_mount` *(tilted phone)* | **0.71** | 3.23 | — | — | **0** | `-/-` | 41.4 |
| `urban_app_suspended` *(no data for 10 s)* | **0.86** | 3.23 | — | — | **0** | `J/-` | 41.7 |

*Values of v0.3.1, from the [CI run of the release commit](https://github.com/GekkGo/gekkzero/actions/runs/52945962925) · Bit-exact replay determinism: **PASS** · Heap allocations in the engine, from first fix through outage, spoof and recovery: **0** · Tick times depend on the machine · The error never exceeded `hpl_m` or `vpl_m` where the engine vouched for them · The first six scenarios set `EngineConfig::mount`; in the `urban_*` ones the engine finds the mounting · Simulated sensors are cleaner than a phone's: `shindagha_tunnel_60s` runs graph-free and still stays far below the drift budget of a real phone in [RFC-0001 §8](docs/RFC-0001.md). Real-world RTK Dubai drive logs are the next benchmark milestone.*

### On recorded drives

Four drives through Hong Kong from the [UrbanNav dataset](https://github.com/IPNL-POLYU/UrbanNavDataset), a Xiaomi 8's motion sensors with a u-blox F9P receiver, against a survey-grade reference. The pass marks were fixed in advance, and Deep and Harsh were not opened before the engine was finished:

| Drive | Without GNSS for | Error then | Holding the last fix | False alarms |
| --- | ---: | ---: | ---: | ---: |
| Cross-Harbour Tunnel | 152 s | 202 m | 1,798 m | 0 |
| Medium-Urban | 3 × 60 s | 3 m | 286 m | 1 |
| Deep-Urban *(held out)* | 6 × 60 s | 5 m | 106 m | 0 |
| Harsh-Urban *(held out)* | 9 × 60 s | 18 m | 85 m | 3 |

With the receivers of other phones false alarms are more frequent and a few runs go far astray. With three poor receivers the engine fails. All 144 runs, the failures and how to repeat them: [`bench/urbannav`](bench/urbannav/README.md).

On 30 recordings of Pixel phones (Google, 14.9 h), 22 pulls of 2 m/s added by software were caught in time and 8 were not, with a false alarm in 6 recordings. In 8 real attacks from Jammertest 2025, with simulated motion of a phone in a hand, the false position was never shown as `Nominal`. No attack on a moving car has been tested, and pulls that begin gently are mostly missed: [`bench/spoofing`](bench/spoofing/README.md).

## Integration

### What the host provides

| Input | Units & Frame | Notes |
| --- | --- | --- |
| **IMU** *(required)* | m/s² incl. gravity, rad/s, phone frame | `+9.8` on the axis pointing up at rest (iOS: opposite sign, in g). A gap above `0.5 s` is bridged with growing uncertainty. |
| **GNSS fix** *(required)* | degrees, **ellipsoid** height in m, ENU m/s, 1σ accuracies | A missing position accuracy counts as `50 m`. A missing speed accuracy counts as `0.2` times the position accuracy, at least `0.5 m/s`, or as `2 m/s` if both are missing. Send the velocity if the receiver has one: several checks need it. |
| Barometer | **Pa** (Android: hPa, iOS: kPa), °C, % | Outside air, never the phone's temperature. Values outside `30,000–120,000 Pa` are refused. |
| Raw GNSS summary | see [`gekkzero.h`](crates/gekkzero-ffi/include/gekkzero.h) | One per band and epoch, pushed before the fix. The host computes the $`C/N_0`$ residuals, the RAIM statistic and the solution separation. |
| Vehicle speed | m/s, negative in reverse | Limits the drift in tunnels. |
| Cell / Wi-Fi position | degrees, radius in m | Only checks GNSS, never used as a position. |

- **One clock for everything:** nanoseconds of a monotonic clock that keeps running during sleep (`CLOCK_BOOTTIME`, `elapsedRealtimeNanos`, `mach_continuous_time`). Stamp samples with the time of measurement, not of delivery.
- Samples may arrive up to `60 ms` out of order, a fix up to `10 s` late. `push_event` returns `false` for impossible values (C ABI push calls return `GEKKZERO_ERR_SAMPLE_REFUSED` = `-4`).
- Call `step(now)` at your output rate. There is no position until `nav_mode` leaves `Initializing`.
- On a ferry or a car train, call `set_transit_ambiguity(true)`: there the phone feels a car that stands, while GNSS sees it move.

### Implementation notes
- **`gekkzero-ffi` unwind policy:** Workspace `[profile.release]` uses `panic = "abort"`. Host callers requiring `catch_unwind` containment must compile `gekkzero-ffi` with `panic = "unwind"`.
- **`.ggtile` content digest:** `gekkzero-graphc` writes a BLAKE3 digest (`digest_algo = 1`) over the header metadata and length-framed sections. `TileHeaderV2::verify_digest` checks it and still checks legacy FNV1a-256 archives (`digest_algo = 0`). The digest is unkeyed and stored in the archive, so it detects corruption, and detects tampering only when compared with a digest from a trusted source.
- **Roadmap vs. shipped** (see the [roadmap](docs/ROADMAP.md)): The workspace has the engine with C ABI v2, `.ggtile` v2, `GraphMatcher` in the Rust `GekkZeroEngine`, and converters for UrbanNav and GSDC drives. Planned next: exposing map matching on C ABI/WASM, OSM/Overture full-city compiler, a loader for TEXBAT and RTK `gekkzero-dubai-bench`, UniFFI Swift/Kotlin packages, optional off-RT `full-fgo` banded-Cholesky smoother, and `rclrs` ROS 2 / MAVLink (`#232`/`#331`) adapters.

### Build and verify

```bash
# Format & strict lint (host + wasm32)
cargo fmt --all -- --check
cargo clippy --workspace --exclude gekkzero-wasm --all-targets -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-wasm -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-graph -- -D warnings

# Debug + release tests (incl. zero-alloc & hijack/CUSUM/U-turn regression tests)
cargo test --workspace --exclude gekkzero-wasm
cargo test --workspace --exclude gekkzero-wasm --release
cargo test -p gekkzero-wasm

# Determinism benchmark, MCAP roundtrip, trust states of a trace, and .ggtile generator
cargo run --release -p gekkzero-cli -- bench --verify-determinism
cargo run --release -p gekkzero-cli -- record-mcap --out /tmp/tunnel.mcap
cargo run --release -p gekkzero-cli -- inspect-mcap /tmp/tunnel.mcap
cargo run --release -p gekkzero-cli -- replay /tmp/tunnel.mcap
cargo run --release -p gekkzero-graphc -- /tmp/dubai_corridor.ggtile
cargo run --release -p gekkzero-graphc -- inspect /tmp/dubai_corridor.ggtile
```

`gekkzero --help` lists every option, such as `record-mcap --scenario NAME`, `record-mcap --events FILE` for your own sensor log, and `--seed` or `--tier`.

### Map tile format

The `.ggtile` v2 format used by the standalone matcher:

Road geometry derived from OpenStreetMap / Overture stays physically separated from any proprietary sidecars. Sidecars index by **S2 cell + quantized geometry hash** — never `osm_way_id` — preventing ODbL collective-database taint.

```mermaid
erDiagram
    TILE_HEADER_V2 ||--|{ ROOT_DIR_ENTRY : "indexes (sorted u64 cell_id)"
    ROOT_DIR_ENTRY ||--|| TILE_PAYLOAD : "rel_off, len (64B aligned raw)"
    TILE_PAYLOAD ||--|{ TILE_NODE : "CSR adjacency"
    TILE_PAYLOAD ||--|{ EDGE_RECORD_V2 : "36 B directed edge"
    TILE_NODE ||--o{ EDGE_RECORD_V2 : "outgoing CSR list"
    EDGE_RECORD_V2 ||--|{ VERTEX_3D : "geom_off polyline"

    PROPRIETARY_SIDECAR ||..|| TILE_PAYLOAD : "RAM-only join via S2 + geom hash"

    TILE_HEADER_V2 {
        char4 magic "GGGT"
        u16 version "2"
        u8 compression "0=raw 1=LZ4 2=Zstd"
        u8 digest_algo "0=dev_FNV1a 1=BLAKE3"
        u64 root_dir_off "128 (8B aligned)"
        u64 tile_data_off ">=128, %64==0 if raw"
        bytes32 content_digest "BLAKE3 over header metadata + framed sections"
    }
    ROOT_DIR_ENTRY {
        u64 cell_id "S2 Hilbert L13-L15"
        u64 rel_off "within tile_data"
        u32 len "bytes"
        u32 flags
    }
    EDGE_RECORD_V2 {
        u16 u_node
        u16 v_node
        u16 len_dm "max 6553.5 m"
        u16 bearing_start_q "CW+ North, 0.0055 deg"
        i8 mean_curv "1e-4 rad/m"
        i8 grade_qtr_pct
        i8 banking_est
        i8 layer "-12..+12"
        u8 structure "surface/tunnel/bridge/ramp"
        u16 transit_flags "ferry/rail/oneway/svf"
    }
    PROPRIETARY_SIDECAR {
        string format ".ggmag / .ggbump / .ggspoof"
        string join_key "S2 cell + quantized (lat,lon,hdg)"
        string license "Proprietary / separate file"
    }
```

## Status and limits

- Interfaces may change before `1.0`. The [changelog](CHANGELOG.md) lists what breaks.
- The benchmark table comes from simulated drives. The [recorded drives](#on-recorded-drives) are few, none of them is from the Gulf, and their results name the engine commit they were made with. More recorded drives with reference positions are the most valuable missing piece.
- The road matcher is wired into the Rust engine (`update_map_match_*` / `apply_map_match_*`); C ABI/WASM bindings and a full-city OSM compiler are not built yet.
- On a single-antenna phone, detection of a well-matched false signal cannot be guaranteed.
- After a GNSS outage, a signal that returns at a wrong position can be reported as `Nominal` with a radius that does not reach the true position. Do not rely on `Nominal` alone right after an outage.
- A `ConfirmedSpoof` alarm can last for minutes while GNSS keeps giving fixes (264 s in one recording of a phone in a car, see the [changelog](CHANGELOG.md)). Do not treat it on its own as proof of interference.
- Not certified for safety-of-life use.
- Planned work and what is out of scope: [roadmap](docs/ROADMAP.md). How decisions are made: [governance](GOVERNANCE.md).

## Contributing

Use the links below to find open starter issues without an assignee or an **in progress** label. Check recent comments for volunteers before you start.

| If you enjoy | A place to start |
| --- | --- |
| [Rust](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Arust) | Check CLI messages or test a recording round trip |
| [Python](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Apython) | [Set up the bindings](CONTRIBUTING.md#python-bindings) and check recordings, plots or data exports |
| [Web development](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Aweb) | Make the interactive demo easier to use |
| [Documentation](https://github.com/GekkGo/gekkzero/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee+-label%3A%22in+progress%22+label%3Adocumentation) | Run an example from a fresh checkout and explain the tricky steps |

New to positioning? Try the [Learn GekkZero lessons](https://github.com/faseehfawaz/learn-gekkzero), then follow the [contributor guide](CONTRIBUTING.md#good-first-contributions) to open a PR here.

Thanks to everyone who has improved the engine, tests and guides. Meet the [contributors](https://github.com/GekkGo/gekkzero/graphs/contributors) and explore their [merged pull requests](https://github.com/GekkGo/gekkzero/pulls?q=is%3Apr+is%3Amerged).

Check [which tests to run](CONTRIBUTING.md#what-to-check) for your change. Before sharing a sensor recording, read [Recording a Trace](CONTRIBUTING.md#recording-a-trace) and remove sensitive location data.

## Using GekkZero?

We’d love to hear what you’re building. Share your project in [Show and tell](https://github.com/GekkGo/gekkzero/discussions/categories/show-and-tell) and let us know if we can feature it here.

A mention is always welcome. For research, cite the version you used, with [CITATION.cff](CITATION.cff) and the DOI of that version on Zenodo: v0.3.1 is [10.5281/zenodo.25831766](https://doi.org/10.5281/zenodo.25831766). The [project DOI](https://doi.org/10.5281/zenodo.25706159) links to the latest archived version. Mentions and citations are optional. The [license terms](#license-and-data-hygiene) still apply.

## Documentation and license

- Full design, platform API matrices, drift budgets and map provider terms: **[docs/RFC-0001.md](docs/RFC-0001.md)**.
- Project attribution: [NOTICE](NOTICE).
- License & source policy: **[deny.toml](deny.toml)**.
- C11 ABI specification: **[crates/gekkzero-ffi/include/gekkzero.h](crates/gekkzero-ffi/include/gekkzero.h)** · complete C sample: **[crates/gekkzero-ffi/examples/basic.c](crates/gekkzero-ffi/examples/basic.c)**.

### License and data hygiene
- All engine, spec, tool, and binding crates are dual-licensed under **`Apache-2.0 OR MIT`** ([LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT)).
- Compiled road-graph packs (`.ggtile`, **ODbL v1.0** from OSM/Overture) must remain **physically separated** from any proprietary sidecars (`.ggmag`, `.ggbump`, `.ggspoof`), joined only in RAM at runtime via S2 cell + quantized geometry hash.

<div align="center">
<sub>Built under <b>GekkGo</b> · Conceived and directed by <a href="https://github.com/faseehfawaz">@faseehfawaz</a> · Contributions welcome — open an issue, share a canyon trace, or break our math with a PR.</sub>
</div>
