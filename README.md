<div align="center">

# GekkZero

**(*GEKK-zee-roh*)**

### Zero-GPS. Zero-trust GNSS. Zero-alloc.

*A physics-locked, spoof-resistant, tunnel-continuous 6-DoF positioning kernel in Rust that keeps gripping the true road when GPS dies, drifts underground, or lies.*

[![Live Demo: zero.gekkgo.com](https://img.shields.io/badge/demo-zero.gekkgo.com-267858.svg)](https://zero.gekkgo.com)
[![License: Apache-2.0 OR MIT](https://img.shields.io/badge/license-Apache--2.0%20OR%20MIT-111111.svg)](#licensing--odbl-hygiene)
[![Rust: Edition 2024](https://img.shields.io/badge/rust-no__std%20core%20%7C%200--alloc-000000.svg)](#workspace-crates)
[![WASM: ~31.8 KiB gz](https://img.shields.io/badge/wasm32-~31.8%20KiB%20gzipped-10b981.svg)](#live-browser-wasm-demo)
[![CI Status](https://github.com/GekkGo/gekkzero/actions/workflows/ci.yml/badge.svg)](https://github.com/GekkGo/gekkzero/actions)

[**Live Demo ↗**](https://zero.gekkgo.com) · [**In Simple Language**](#why-gekkzero-explained-simply) · [**Architecture & UML**](#architecture--uml-25-diagrams) · [**Physics & Math**](#the-physics--mathematics) · [**Anti-Spoofing**](#multi-layer-gnss-anti-spoofing) · [**Benchmarks**](#verified-benchmark-scorecard) · [**Contribute**](#contributing--pull-requests)

</div>

---

## Why GekkZero? (Explained Simply)

Have you ever been driving when your navigation app suddenly:

- **Freezes** inside a tunnel or underground parking mall — right before the exit you actually needed to take?
- **Jumps onto the parallel highway or the wrong deck** of a multi-level interchange?
- **Drops you in the middle of the sea or an airport** because someone nearby is jamming or spoofing GPS signals?

That happens because most apps treat GPS coordinates like gospel truth. When satellites get blocked by concrete, bounce off glass skyscrapers, or get overpowered by a fake transmitter, the blue dot panics.

### Think of GekkZero like a blindfolded co-pilot who feels the car move

Even with zero satellite signal, your phone already has tiny physical sensors inside it:
1. **Motion & turn sensors (accelerometer + gyroscope)** feel every turn, brake, speed bump, and acceleration.
2. **A tiny air-pressure sensor (barometer)** feels when you dip down into a tunnel or spiral down to basement level B3.
3. **A road-shape awareness layer** (optional `.ggtile` 3D map packs) knows the curves, ramps, bridges, and tunnel decks around you.

GekkZero cross-checks **what satellites claim** against **what physics proves your body actually felt**:
- If you drive into a **60-second tunnel**, GekkZero seamlessly switches to dead reckoning and smoothly guides you through instead of freezing — and when GPS returns at the exit, it verifies the signal before snapping back instead of falsely accusing the real satellites of spoofing.
- If a **spoofer teleports your GPS 5 km away** in one second, GekkZero laughs at the impossible jump and keeps you locked to your real trajectory.
- If a **clever spoofer tries to slowly drag you off course** ("frog-boiling" at a few meters per second), GekkZero compares GPS against a protected, frozen-bias physics shadow and raises the alarm.
- If **tall glass towers bounce GPS signals** around you (multipath), GekkZero does *not* falsely scream "spoofing!" — it honestly widens its uncertainty circle around your dot so you and your app know how accurate the fix really is.

### GekkZero is NOT another map app

It has **zero UI**. It sits **underneath** Apple Maps, Google Maps, MapLibre, Valhalla, Waze-like apps, delivery fleets, drones, and ROS 2 robots — turning raw, noisy, untrusted sensors into a single honest, deterministic, cross-platform position stream.

> **Honest Scope:** GekkZero does **not** claim "100% spoof-proof" positioning on a single-antenna smartphone. No software can guarantee that against a matched-power multi-constellation cold-start attack (especially on closed OSes like iOS that hide raw satellite measurements). GekkZero is **spoof-resistant, tunnel-continuous, and brutally honest about observability** — emitting calibrated protection bounds (`hpl_m`, `vpl_m`, `hpl_is_overbound`) and orthogonal trust states instead of fabricating certainty.

---

## Live Browser WASM Demo

**Try it live (no install):** **[https://zero.gekkgo.com](https://zero.gekkgo.com)** — hosted on Cloudflare Workers Static Assets (`116,558 B` raw / `32,550 B` gzipped, zero bundler, zero heap allocator).

Or run the exact same `#![no_std]` Rust 24-DoF FEJ-ESKF + Layers 0–6 anti-spoofing kernel locally:

```bash
chmod +x demo/build.sh && ./demo/build.sh
python3 -m http.server 4179 --bind 127.0.0.1 --directory demo
# Open http://127.0.0.1:4179/
```

Try scrubbing the **Shindagha 60 s Tunnel Blackout** (`t = 41s` `JammedDenied` → `t = 82–85s` `RecoveryAcquisition` → `t = 90s` clean `Nominal` recovery), inspecting **Dubai Marina Multipath Canyon** (`DegradedMultipath`, HPL ≥ error, zero false spoofs), or clicking **Inject +5 km Spoof**, **Toggle Frog-Boil**, and **Drop Signal** live.

---

## Architecture & UML 2.5 Diagrams

### 1. System Context & Deployment Topology

GekkZero compiles the same `#![no_std]` core once and embeds everywhere — native mobile apps, web browsers, C/C++ firmware, and robotics middleware — while keeping map rendering and ODbL road data strictly decoupled.

```mermaid
flowchart LR
    subgraph SENSORS["Hardware / OS Sensor Feeds"]
        IMU["IMU (100-400 Hz) + Die Temp"]
        BARO["Unfused Barometer (10 Hz)"]
        GNSS["GNSS (PVT or Raw + AGC)"]
        AUX["Optional OBD-II / AA Speed / Cell"]
    end

    subgraph CORE["GekkZero Kernel (Apache-2.0 OR MIT)"]
        RT["gekkzero-runtime (rtrb SPSC Rings)"]
        ENG["GekkZeroEngine (#![no_std], 0-alloc)"]
        GR["gekkzero-graph (.ggtile v2 mmap)"]
    end

    subgraph ABI["Language & Target Bindings"]
        CABI["gekkzero-ffi (C11 ABI, 200 B DTO)"]
        WASM["gekkzero-wasm (31.8 KiB gz)"]
        NEXT["Roadmap: UniFFI / ROS 2 / MAVLink"]
    end

    subgraph APPS["Host Maps & Autonomy"]
        MAPL["MapLibre / Valhalla"]
        MOB["Apple Maps / Google Maps (BYO-SDK)"]
        BOT["Drones / Fleets / ROS 2 Robots"]
    end

    IMU --> RT
    BARO --> RT
    GNSS --> RT
    AUX --> RT
    RT --> ENG
    GR -->|"Optional 3D pose priors"| ENG
    ENG --> CABI
    ENG --> WASM
    ENG --> NEXT
    CABI --> MAPL
    CABI --> MOB
    WASM --> MAPL
    NEXT --> BOT
```

### 2. Multi-Rate Real-Time Component Architecture

```mermaid
flowchart TB
    subgraph PRODUCERS["Host OS Callbacks (Wait-Free Producers)"]
        P0["IMU + Die Temp"]
        P1["Barometer"]
        P2["GNSS Fix + RawGnssSummary"]
        P3["Speed / Coarse Anchor"]
    end

    P0 -->|"rtrb SPSC #0"| RQ
    P1 -->|"rtrb SPSC #1"| RQ
    P2 -->|"rtrb SPSC #2"| RQ
    P3 -->|"rtrb SPSC #3"| RQ

    subgraph RT_THREAD["Single-Owner 100 Hz Real-Time Thread (0 Heap Allocations)"]
        RQ["Bounded Monotonic Reorder Queue (CLOCK_BOOTTIME / mach_continuous_time)"]
        CAL["ThermalBiasSpline b(T_imu) + MotionCueDetector"]
        BARO_T["BaroTracker (5-Sample Median + Step Blanking)"]
        AS["gekkzero-anti-spoof: Layers 0-6 + TrustFsm"]
        ESKF["Tier 1: 26-nom / 24-err FEJ-ESKF + ShadowPropagator (L <= 12 s)"]
        T3["Tier 3: GraphMatcher (K_max = 16, HMM + Overshoot Carry)"]
    end

    RQ --> CAL
    RQ --> BARO_T
    RQ --> AS
    CAL --> ESKF
    BARO_T --> ESKF
    AS <-->|"NIS, shadow vel, recovery gates"| ESKF
    ESKF <-->|"s_m, yaw, curvature, deck layer"| T3
    ESKF --> OUT["PositionSolution (#[repr(C)], 200 B)"]
    T3 --> OUT
```

### 3. UML 2.5 Class Diagram (Core Domain Model)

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
        +push_event(SensorEvent)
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
        +update_nhc(gyro, accel_v, rough, scale_r, gate)
        +update_gnss_pos(meas_enu, r_pos, gate)
        +update_gnss_vel(meas_vel, r_vel, gate)
        +update_baro_height(rel_h, z_ref, std_m, gate)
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
        +velocity_std_mps() f64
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
        +on_gnss_evidence(mono_ns, DetectorEvidence) TrustAction
        +should_suppress_raw_pos_gate() bool
        +should_suppress_pos_nis_for_recovery() bool
    }

    class BaroTracker {
        +f64 lat_deg
        +anchor(pressure_pa, z_m)
        +update(BaroSample) Option
        +is_blanked(mono_ns: u64) bool
        +last_pressure_pa() f64
    }

    class GraphMatcher {
        +Hypothesis hyps[16]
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

### 4. UML 2.5 State Machine Diagram (`IntegrityState` Trust FSM)

`IntegrityState` is strictly **orthogonal** to `NavMode` (`Initializing | GnssAided | DeadReckoningTunnel | DeadReckoningFree | MultiHypothesisFork | StationaryZupt`) and `context_flags` (`TRANSIT_AMBIGUITY | AIRBORNE_CABIN | ELEVATOR_VERTICAL | GARAGE_MULTI_DECK | HANDHELD_DETACHED | ACCESSORY_GNSS | VALET_UNMOUNTED | THERMAL_SHEDDING`).

Baselines (AGC, `C/N0`, and thermal bias spline `b(T_imu)`) adapt **only** inside `Nominal` and are frozen in every other state.

```mermaid
stateDiagram-v2
    [*] --> Uninit

    Uninit --> Nominal : First clean GNSS fix
    Uninit --> ConfirmedSpoof : Mock / hard veto
    Uninit --> JammedDenied : Empty jam / outage

    Nominal --> DegradedMultipath : Multipath detected (n_layers == 0)
    Nominal --> SuspectSpoof : n_layers >= 1
    Nominal --> JammedDenied : Outage > 2s or RF jam

    DegradedMultipath --> Nominal : Clean for 6 epochs
    DegradedMultipath --> SuspectSpoof : n_layers >= 1 (incl. Layer 4 CUSUM)
    DegradedMultipath --> JammedDenied : Outage > 2s or RF jam

    JammedDenied --> RecoveryAcquisition : Signal returns (preserves backoff)
    JammedDenied --> ConfirmedSpoof : Hard veto (mock / OSNMA fail / hijack)

    SuspectSpoof --> ConfirmedSpoof : n_layers >= 2 (3x) or >= 1 (5x)
    SuspectSpoof --> RecoveryAcquisition : Clean for 4 epochs
    SuspectSpoof --> JammedDenied : Outage > 2s or RF jam

    ConfirmedSpoof --> RecoveryAcquisition : Clean for 3 epochs (no jam/MP)

    RecoveryAcquisition --> Nominal : Dwell met & !multipath (re-anchor)
    RecoveryAcquisition --> SuspectSpoof : Non-spoof & n_layers >= 1
    RecoveryAcquisition --> ConfirmedSpoof : Spoof-recovery & fault or hard veto (2x backoff)
    RecoveryAcquisition --> JammedDenied : Outage > 2s (keeps from_spoof_recovery)
```

*Post-tunnel clean dwell: `6 s` · Post-spoof exponential backoff: `15 s → 30 s → 60 s → 120 s` (shortened to `6 s` only after 3 consecutive Galileo `OSNMA` passes).*

### 5. UML 2.5 Sequence Diagram (60 s Tunnel Exit Without Deadlock)

Naive filters fail at tunnel exits because accumulated DR drift (e.g., 236 m after 60 s) blows past raw position $`\chi^2(3)`$ gates (`d² >> 25.9`) and deadlocks in `ConfirmedSpoof`. Here is how GekkZero avoids that trap **without** opening a 1-frame jam hijack hole:

```mermaid
sequenceDiagram
    participant S as Sensors (IMU/Baro/GNSS)
    participant E as GekkZeroEngine
    participant D as LayerState (Layers 0-6)
    participant F as TrustFsm
    participant K as FejEskf

    Note over S,K: t = 20s..80s (Tunnel Blackout)
    S->>E: IMU 100 Hz + Baro 10 Hz (no GNSS)
    E->>K: propagate_imu + 10 Hz NHC + update_baro_height
    E->>F: on_tick (dt > 2s)
    F-->>E: JammedDenied (DeadReckoningTunnel, HPL grows honestly)

    Note over S,K: t = 81s (First Clean Exit Fix)
    S->>E: RawGnss + GnssFix (clean RF, Doppler vel matches)
    E->>E: Check fix1_plausible <= 4.5*sigma_p + 3*h_sig + 40m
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
    E->>K: reset_position(meas_enu, R_pos) + re-anchor baro
    E-->>S: PositionSolution (Nominal, GnssAided, continuity_break if > 200m)
```

### 6. Entity-Relationship Diagram (`.ggtile` v2 & ODbL Separation)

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
        bytes32 content_digest "over root_dir || tile_data"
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

---

## The Physics & Mathematics

### Coordinate Frames & Quaternion Convention
- **World frame $`N`$:** **ENU** (`East` $`x`$, `North` $`y`$, `Up` $`z`$) with WGS84 Somigliana gravity $`\mathbf{g}^N = [0, 0, -g(\phi, h)]^\top`$ (Dubai $`25.2^\circ\text{N} \Rightarrow g \approx 9.7897\text{ m/s}^2`$).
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

### Non-Holonomic Constraints (NHC) — Finite-Difference Verified

At 10 Hz (decimated to avoid over-tightening covariance), imposing zero lateral and vertical rear-axle velocity ($`S_{yz}`$ selects rows $`y, z`$):

```math
\mathbf{z}_{\text{NHC}} = \mathbf{0} = S_{yz}\left(R_{VP} R_{NP}^\top \mathbf{v}_P^N - \big[R_{VP}(\boldsymbol{\omega}_m - \mathbf{b}_g - \mathbf{b}_{g,\text{TCO}})\big]_\times \mathbf{r}_{V\to P}^V\right) + \boldsymbol{\nu}_{\text{NHC}}
```

```math
\mathbf{H}_{\text{NHC}} = S_{yz}\Big[\underbrace{\hat{R}_{VP}\hat{R}_{NP}^\top}_{\partial/\partial\delta\mathbf{v}}, \quad  \quad \underbrace{\hat{R}_{VP}[\hat{\mathbf{v}}_P^P]_\times}_{\partial/\partial\delta\boldsymbol{\theta}}, \quad  \quad \underbrace{-[\hat{\mathbf{r}}]_\times\hat{R}_{VP}}_{\partial/\partial\delta\mathbf{b}_g}, \quad  \quad \underbrace{-\hat{R}_{VP}[\hat{\mathbf{v}}_P^P]_\times - [\hat{\mathbf{r}}]_\times\hat{R}_{VP}[\hat{\boldsymbol{\omega}}]_\times}_{\partial/\partial\delta\boldsymbol{\phi}_{VP}}\Big]
```

Verified against central finite differences (`< 1e-6` unit test in `gekkzero-core`). Guarded by mount-invariant vertical shock gating ($`\big|\|\hat{\mathbf{f}}\| - g\big| \le 4.0\text{ m/s}^2`$) and dynamic slip/bank/roughness noise scaling.

### Virtual-Temperature Barometer & Geoid Separation

Standard ISA assumes $`15^\circ\text{C}`$ dry air ($`H_{\text{ISA}} \approx 8{,}434\text{ m}`$). In **Dubai summer** (45°C, 60% RH), virtual temperature reaches $`T_v \approx 52.0^\circ\text{C}`$ — inflating the hydrostatic scale height to **9,534 m (+13.0%)**:

```math
H(T_v) = \frac{R_d T_v}{g(\phi, h)}, \qquad \Delta h = -H(T_v)\ln\left(\frac{P_{\text{med},5}}{P_{\text{ref}}}\right), \qquad H_{\text{MSL}} = h_{\text{WGS84}} - N_{\text{EGM2008}}
```

- Raw 10 Hz pressure passes through a **5-sample median filter** before the `> 60 Pa/s` HVAC/window/tunnel-piston blanking gate (which freezes updates for 3 s without corrupting $`P_{\text{ref}}`$).
- Dual `alt_ellipsoid_m` and `alt_msl_m` fields prevent the **~34 m geoid jump** in the UAE when comparing WGS84 GPS against EGM2008 barometric altitude.

### Corrected Solution Separation & Protection Levels

For nested BLUE subsets ($`A`$ = all-in-view, $`B`$ = subset), covariance is **$`P_B - P_A`$** (never $`P_A + P_B`$!), and for disjoint subsets $`P_A + P_B - P_{AB} - P_{AB}^\top`$. Horizontal protection level:

```math
\text{HPL} = k_{\sigma} \cdot s_{\text{state}} \cdot \sqrt{\lambda_{\max}(P_{2\text{D}})}, \qquad k_{\sigma} = \begin{cases} 4.5 & \text{PvtOnly (iOS)} \\ 3.5 & \text{RawGnss (Android)} \\ 3.0 & \text{MultiAnt / OSNMA} \end{cases}
```

In `DegradedMultipath`, HPL scales by `3.5×` with a `24.0 m` floor (`vpl` floor `18.0 m`), and `hpl_is_overbound` is explicitly `true` **only** inside `Nominal` non-`PvtOnly` operation.

---

## Multi-Layer GNSS Anti-Spoofing

| Layer | Observable | Platform Tier | Mechanism |
| :---: | --- | --- | --- |
| **0** | Provenance & Clock | All / `RawGnss` | Mock flags, TLS/UTC delta, **exact `i128` Android `GnssClock`** ($`t_{\text{GNSS}} = T - (\text{FullBias} + \text{Bias})`$), hardware discontinuity resets, non-vetoed teleport speed check (`> 300 m/s`), Galileo `OSNMA` |
| **1** | RF Physical Layer | `RawGnss` | **2D $`(\Delta\text{AGC}, \Delta C/N_0)`$ region classifier** (broadband jam, CW/notched jam, overpower spoof, urban blockage, ambiguous carry-off) + non-attenuated cross-SV fading correlation $`\bar{\rho}`$ |
| **2** | Measurement Domain | `RawGnss` | Post-fit RAIM ($`\text{dof} \ge 2`$), corrected Solution Separation ($`P_B - P_A`$), synthetic-low RAIM streak |
| **3** | Filter Innovation | All | Pre-fit Mahalanobis NIS $`\nu^\top S^{-1} \nu \sim \chi^2_3`$, anisotropic canyon $`R_k`$ inflation |
| **4** | Ramp-Off Carry-Off | All | Bounded **frozen-bias `ShadowPropagator`** ($`L \le 12\text{ s}`$, velocity residuals $`O(L)`$ instead of $`O(L^3)`$ position) + two-sided AR(1)-whitened CUSUM ($`\rho = 0.25, k = 0.5, h = 9.0`$) |
| **5** | Physical Cross-Checks | All | ZUPT/ZARU conflict (transit-flagged safe), `dt`-propagated baro vertical rate check, Cell/Wi-Fi coarse anchor |
| **6** | Evidence Fusion | All | **Layer bitmask** (prevents L1+L5 dual-band double-counting) + clipped log-odds accumulator + hysteresis FSM |

---

## Workspace Crates

| Crate | Purpose | Guarantees |
| --- | --- | --- |
| [`gekkzero-core`](crates/gekkzero-core) | ENU/FLU math, Somigliana gravity, virtual-temp baro, EGM2008 helper, **26-nom / 24-err FEJ-ESKF**, `ShadowPropagator`, $`\chi^2`$/CUSUM/Solution Separation, `ChaCha8Rng` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-graph`](crates/gekkzero-graph) | Pure S2-Hilbert encoder (L13–L15, verified bit-exact vs Google `s2geometry`), `.ggtile` v2 (`GGGT`) codec + archive validator, Tier 3 `GraphMatcher` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-anti-spoof`](crates/gekkzero-anti-spoof) | Layers 0–6 integrity detectors, 2D RF classifier, `i128` clock tracker, outage-aware `TrustFsm` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-fusion`](crates/gekkzero-fusion) | Bounded monotonic reorder queue, `BaroTracker`, `ThermalBiasSpline`, `MotionCueDetector`, `GekkZeroEngine` | `#![no_std]`, zero alloc, `#![forbid(unsafe_code)]` |
| [`gekkzero-runtime`](crates/gekkzero-runtime) | Host `rtrb 0.4.1` wait-free SPSC rings with bounded per-tick drain (`64/stream`) & drop accounting | `std`, `#![forbid(unsafe_code)]` |
| [`gekkzero-ffi`](crates/gekkzero-ffi) | Flat `#[repr(C)]` C11 ABI (`include/gekkzero.h`, `_Static_assert` layout parity, `u8` flags, unaligned safe R/W, `!Send + !Sync`) | `cdylib` / `staticlib` |
| [`gekkzero-graphc`](crates/gekkzero-graphc) | Offline `.ggtile` v2 compiler, topology QA checker, Dubai stacked-deck/fork corridor generator | `std` |
| [`gekkzero-replay`](crates/gekkzero-replay) | **MCAP (`0.26.0`)** trace writer/reader (`gekkzero.v1.raw`), 6 synthetic Dubai scenarios & scorecard | `std` |
| [`gekkzero-cli`](crates/gekkzero-cli) | `gekkzero` CLI (`bench --verify-determinism`, `record-mcap`, `inspect-mcap`) + 100k-tick zero-alloc test | `std` |
| [`gekkzero-wasm`](crates/gekkzero-wasm) | Zero-bundler `#![no_std]` `wasm32-unknown-unknown` `cdylib` (**31.8 KiB gz**, `unreachable()` panic trap, `+atomics` guard) | `cdylib` |

*Binary ABI sizes (verified with `clang -std=c11` + `rustc` on `aarch64-apple-darwin` & `x86_64-linux-gnu`):* `ImuSample = 64 B` · `BaroSample = 24 B` · `GnssFix = 72 B` · `RawGnssSummary = 96 B` · `PositionSolution = 200 B`.

---

## Verified Benchmark Scorecard

Reproduce locally with `cargo run --release -p gekkzero-cli -- bench --verify-determinism` (`CapabilityTier::RawGnss`, deterministic `seed = 42`, **synthetic Dubai physics traces** — `g = 9.7897 m/s²`, `45°C / 60% RH`, `N = −33.7 m`):

| Scenario | ATE 2D (m) | Max (m) | Tunnel Exit (m) | TTD (s) | False Spoofs | Jam / MP | Tick p99 (µs) |
| --- | ---: | ---: | ---: | ---: | ---: | :---: | ---: |
| `clean_highway` | **0.92** | 2.41 | — | — | **0** | `-/-` | 31.6 |
| `dubai_marina_multipath` | **0.87** | 2.24 | — | — | **0** | `-/M` | 32.1 |
| `shindagha_tunnel_60s` *(graph-free)* | 115.65 | 236.83 | 236.8 | — | **0** | `J/-` | 25.5 |
| `spoof_teleport_5km` | 4.41 | 11.60 | — | **1.0** | **0** | `-/-` | 26.1 |
| `spoof_frog_boil_2mps` *(3.5 m/s ramp)* | 6.33 | 18.07 | — | **1.0** | **0** | `-/-` | 25.8 |
| `broadband_jammer` | 5.35 | 12.38 | — | — | **0** | `J/-` | 25.8 |

*Bit-exact replay determinism: **PASS** · 100,000-tick hot-path heap allocations: **0** · Notice `shindagha_tunnel_60s` runs graph-free here (matching our honest phone-only drift budget in [RFC-0001 §8](docs/RFC-0001.md)); real-world RTK Dubai drive logs are the next benchmark milestone.*

---

## Quickstart & Verification

```bash
# Format & strict lint (host + wasm32)
cargo fmt --all -- --check
cargo clippy --workspace --exclude gekkzero-wasm --all-targets -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-wasm -- -D warnings
cargo clippy --release --target wasm32-unknown-unknown -p gekkzero-graph -- -D warnings

# Debug + release tests (incl. 100k-tick zero-alloc & hijack/CUSUM/U-turn regression tests)
cargo test --workspace --exclude gekkzero-wasm
cargo test --workspace --exclude gekkzero-wasm --release

# Determinism benchmark, MCAP roundtrip, and .ggtile generator
cargo run --release -p gekkzero-cli -- bench --verify-determinism
cargo run --release -p gekkzero-cli -- record-mcap --out /tmp/tunnel.mcap
cargo run --release -p gekkzero-cli -- inspect-mcap /tmp/tunnel.mcap
cargo run --release -p gekkzero-graphc -- /tmp/dubai_corridor.ggtile
```

### Important Implementation Notes
- **`gekkzero-ffi` unwind policy:** Workspace `[profile.release]` uses `panic = "abort"`. Host callers requiring `catch_unwind` containment must compile `gekkzero-ffi` with `panic = "unwind"`.
- **`.ggtile` dev digest:** `gekkzero-graphc` currently writes a non-cryptographic FNV1a-256 digest explicitly tagged `digest_algo = 0` (`BLAKE3` is planned for `digest_algo = 1`).
- **Roadmap vs. shipped:** Today's workspace delivers `v0.1` + the `v0.5` `.ggtile` v2 / Tier 3 / C11 ABI foundation. Planned next: OSM/Overture full-city compiler, real dual-phone RTK `gekkzero-dubai-bench`, UniFFI Swift/Kotlin packages, optional off-RT `full-fgo` banded-Cholesky smoother, and `rclrs` ROS 2 / MAVLink (`#232`/`#331`) adapters.

---

## Contributing & Pull Requests

**Pull requests, bug reports, field traces, and adversarial math reviews are warmly welcome!** We want GekkZero to become a credible, community-owned open standard that any map, fleet, drone, or robotics project can drop in underneath their stack.

### Great First Contributions
- **Real-world `.mcap` traces:** Dual-phone (iOS + Android) drives through tunnels, multi-level interchanges, spiral garages, or urban glass canyons — plus public dataset loaders (**GSDC**, **UrbanNav**, **EuRoC MAV**, **IO-VNBD**, **OxIOD**).
- **Tile compiler (`gekkzero-graphc`):** OSM/Overture PBF ingestion, adaptive S2 L13–L15 splitting, and real `blake3` digest (`digest_algo = 1`).
- **Platform SDK bindings:** `uniffi` XCFramework (Swift 6 `@Sendable`), Android AAR (`GnssMeasurementsEvent` + `getGnssAutomaticGainControls()`), Python wheel, and **ROS 2 / MAVLink** adapters.
- **Anti-spoofing & estimation:** Isolated Layer 4 CUSUM replay benchmark (calibrated against real urban-canyon AR(1) residuals), `s_gz` gyro scale-factor ablation for spiral parking ramps, and a finer global EGM2008 geoid grid (now 5°, 2 m 1σ).
- **Testing & tooling:** `proptest`/fuzz harnesses on `TileHeaderV2::decode`, `TileView::parse`, and `gekkzero-ffi`.

### Before Opening a PR
1. Keep `gekkzero-core`, `gekkzero-graph`, `gekkzero-anti-spoof`, and `gekkzero-fusion` strictly **`#![no_std]`**, zero-alloc, and **`#![forbid(unsafe_code)]`**.
2. Keep every PR green on the commands in [Quickstart & Verification](#quickstart--verification) (especially `clippy -D warnings`, determinism, and the zero-alloc test).
3. Respect licensing hygiene: **code is `Apache-2.0 OR MIT` only** (no GPL/AGPL; no ODbL data baked into code crates).

---

## Architecture RFC & Documentation
- Full peer-verified design, adversarial critic audit trail, platform API matrices, drift budgets, and MapKit/Google Maps ToS boundaries: **[docs/RFC-0001.md](docs/RFC-0001.md)**.
- License & source policy: **[deny.toml](deny.toml)**.
- C11 ABI specification: **[crates/gekkzero-ffi/include/gekkzero.h](crates/gekkzero-ffi/include/gekkzero.h)**.

## Licensing & ODbL Hygiene
- All engine, spec, tool, and binding crates are dual-licensed under **`Apache-2.0 OR MIT`** ([LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT)).
- Compiled road-graph packs (`.ggtile`, **ODbL v1.0** from OSM/Overture) must remain **physically separated** from any proprietary sidecars (`.ggmag`, `.ggbump`, `.ggspoof`), joined only in RAM at runtime via S2 cell + quantized geometry hash.

<div align="center">
<sub>Built under <b>GekkGo</b> · Contributions welcome — open an issue, share a canyon trace, or break our math with a PR.</sub>
</div>
