// The simulated drive that feeds the engine. No DOM in here, so it runs in Node too.
// Sensors are simulated; the engine that reads them is the compiled Rust in gekkzero_wasm.wasm.
"use strict";
(function (root) {
  const STATES = ["Uninit", "Nominal", "DegradedMultipath", "JammedDenied", "SuspectSpoof", "ConfirmedSpoof", "RecoveryAcquisition"];
  const MODES = ["Initializing", "GnssAided", "DeadReckoningTunnel", "DeadReckoningFree", "MultiHypothesisFork", "StationaryZupt"];
  const FAULTS = [
    "MOCK_LOCATION", "OSNMA_FAIL", "UTC_TIME_JUMP", "CLOCK_JUMP", "RF_BROADBAND_JAM", "RF_CW_JAM",
    "RF_OVERPOWER_SPOOF", "RF_CROSS_SV_CORR", "RAIM_CHI2", "SOL_SEP_DIV", "RAIM_SYNTH_LOW",
    "NIS_POS_GATE", "NIS_VEL_GATE", "SHADOW_CUSUM_RAMP", "IMU_BIAS_POISON", "SPEC_FORCE_MISMATCH",
    "GYRO_COURSE_MISMATCH", "ZUPT_CONFLICT", "BARO_VERT_MISMATCH", "TELEPORT_VELOCITY",
    "CELL_WIFI_CONFLICT", "GRAPH_IMPLAUSIBLE"
  ];
  // Which detection layer raises which flag (crates/gekkzero-anti-spoof/src/detectors.rs).
  const LAYER_FAULTS = [
    ["MOCK_LOCATION", "OSNMA_FAIL", "UTC_TIME_JUMP", "CLOCK_JUMP", "TELEPORT_VELOCITY"],
    ["RF_BROADBAND_JAM", "RF_CW_JAM", "RF_OVERPOWER_SPOOF", "RF_CROSS_SV_CORR"],
    ["RAIM_CHI2", "SOL_SEP_DIV", "RAIM_SYNTH_LOW"],
    ["NIS_POS_GATE", "NIS_VEL_GATE"],
    ["SHADOW_CUSUM_RAMP"],
    ["ZUPT_CONFLICT", "BARO_VERT_MISMATCH", "SPEC_FORCE_MISMATCH", "CELL_WIFI_CONFLICT"]
  ];

  const ORIGIN_LAT = 25.20, ORIGIN_LON = 55.27, ORIGIN_ALT = -17.2;
  const M_PER_DEG_LAT = 110775.87;
  const M_PER_DEG_LON = 100786.06;
  const G_DXB = 9.7897;
  const BARO_H_SCALE_M = 9534.33; // virtual-temp scale height @ 45°C, 60% RH, g = 9.7897 m/s²
  const LEAD_IN_S = 60, LEAD_IN_TURN = Math.PI / 2;

  const enuToLla = (x, y, z) => [ORIGIN_LAT + y / M_PER_DEG_LAT, ORIGIN_LON + x / M_PER_DEG_LON, ORIGIN_ALT + z];
  const llaToEnu = (lat, lon) => [(lon - ORIGIN_LON) * M_PER_DEG_LON, (lat - ORIGIN_LAT) * M_PER_DEG_LAT];
  const now = () => (typeof performance !== "undefined" ? performance.now() : Date.now());

  function mulberry32(a) {
    return () => {
      a |= 0; a = a + 0x6D2B79F5 | 0;
      let t = Math.imul(a ^ a >>> 15, 1 | a);
      t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
      return ((t ^ t >>> 14) >>> 0) / 4294967296;
    };
  }
  function randn(rng) {
    const u1 = Math.max(1e-7, rng()), u2 = rng();
    return Math.sqrt(-2 * Math.log(u1)) * Math.cos(2 * Math.PI * u2);
  }

  // Speed and turn rate during the seconds before the timeline starts: away from a red light,
  // round a corner, slow down, speed up again. From that the engine finds how the phone is mounted.
  function leadIn(t) {
    const ramp = (from, to) => { const u = Math.max(0, Math.min(1, (t - from) / (to - from))); return u * u * (3 - 2 * u); };
    const speed = 14 * ramp(-56, -46) - 6 * ramp(-36, -31) + 12 * ramp(-20, -8);
    const yawRate = (LEAD_IN_TURN / 5) * (ramp(-31, -29) - ramp(-26, -24));
    return [speed, yawRate];
  }

  // The car itself, without any sensor: the same motion for the sensors and for the 3D road.
  function makeCar() {
    return { x: 0, y: 0, z: 0, yaw: 0.25 - LEAD_IN_TURN, vx: 0, vy: 0, prevVx: 0, prevVy: 0, prevVz: 0, prevYaw: 0.25 - LEAD_IN_TURN };
  }
  function moveCar(car, cfg, t, dt) {
    const tunnel = cfg.kind === "tunnel";
    const [speed, yawRate] = t < 0 ? leadIn(t)
      : [20.0 + 2.5 * Math.sin(t * 0.09), (tunnel && t > cfg.from + 5 && t < cfg.to - 10) ? 0.02 * Math.sin(t * 0.2) : 0.035 * Math.sin(t * 0.12)];
    const span = cfg.to - cfg.from;
    const zTarget = (tunnel && t >= cfg.from && t <= cfg.to) ? -9 * (1 - Math.cos(2 * Math.PI * (t - cfg.from) / span)) : 0;
    const vz = Math.max(-3, Math.min(3, (zTarget - car.z) / dt));
    car.yaw += yawRate * dt;
    car.vx = speed * Math.cos(car.yaw);
    car.vy = speed * Math.sin(car.yaw);
    const m = {
      speed, vz,
      axW: (car.vx - car.prevVx) / dt,
      ayW: (car.vy - car.prevVy) / dt,
      azW: (vz - car.prevVz) / dt,
      dYaw: (car.yaw - car.prevYaw) / dt
    };
    car.x += car.vx * dt; car.y += car.vy * dt; car.z += vz * dt;
    car.prevVx = car.vx; car.prevVy = car.vy; car.prevVz = vz; car.prevYaw = car.yaw;
    return m;
  }

  // Positions of the car at every whole second from `first` to `last`, for drawing the road.
  function truthPath(cfg, first, last) {
    const car = makeCar(), out = [];
    for (let i = -LEAD_IN_S * 100; i <= last * 100; i++) {
      const t = i / 100;
      if (i % 100 === 0 && t >= first) out.push({ t, x: car.x, y: car.y, z: car.z, yaw: car.yaw });
      moveCar(car, cfg, t, 0.01);
    }
    return out;
  }

  class Drive {
    // cfg: { kind, dur, from, to }. `from`/`to` are the first and last second of the fault.
    constructor(wasm, cfg, changes) {
      this.wasm = wasm;
      this.cfg = cfg;
      this.kind = cfg.kind;
      this.dur = cfg.dur;
      wasm.gekkzero_init(1); // RawGnss tier
      this.tSec = -LEAD_IN_S;
      this.rng = mulberry32(42);
      this.car = makeCar();
      this.prevPitch = 0;
      this.rampOffX = 0;
      this.gt = []; this.raw = []; this.est = []; this.sols = [];
      this.changes = changes || [{ t: -LEAD_IN_S, teleport: false, ramp: false, drop: false }];
      this.ticks = 0; this.busyMs = 0;
      this.pushImuAndBaro(-LEAD_IN_S, this.monoNsAt(-LEAD_IN_S), true);
    }

    monoNsAt(t) { return BigInt(t + LEAD_IN_S + 1) * 1000000000n; }

    // Manual injections in force at second `t`: the latest change made at or before it.
    injectionAt(t) { return this.changes.filter((c) => c.t <= t).pop(); }

    pushImuAndBaro(t, monoNs, emitBaro) {
      const { rng, car, wasm } = this;
      const dt = 0.01;
      const m = moveCar(car, this.cfg, t, dt);
      // The phone is fixed in the car, so on the tunnel ramps it pitches with the road.
      const pitch = m.speed > 1 ? Math.atan2(m.vz, m.speed) : 0;
      const dPitch = (pitch - this.prevPitch) / dt;
      this.prevPitch = pitch;
      const c = Math.cos(car.yaw), s = Math.sin(car.yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
      const ahead = c * m.axW + s * m.ayW, up = m.azW + G_DXB;
      const axP = cp * ahead + sp * up + 0.03 + 0.04 * randn(rng);
      const ayP = -s * m.axW + c * m.ayW - 0.02 + 0.04 * randn(rng);
      const azP = cp * up - sp * ahead + 0.01 + 0.04 * randn(rng);
      const gxP = sp * m.dYaw + 0.001 + 0.002 * randn(rng);
      const gyP = -dPitch - 0.001 + 0.002 * randn(rng);
      const gzP = cp * m.dYaw + 0.0008 + 0.002 * randn(rng);
      const dieTemp = 45.0 - 25.0 * Math.min(1, Math.max(0, t) / this.dur);
      wasm.gekkzero_push_imu(monoNs, axP, ayP, azP, gxP, gyP, gzP, dieTemp);
      if (emitBaro) {
        const p = 101050 * Math.exp(-car.z / BARO_H_SCALE_M) + 2.0 * randn(rng);
        wasm.gekkzero_push_baro(monoNs, p, 45.0, 60.0);
      }
    }

    stepSecond() {
      if (this.tSec > this.dur) return;
      const { kind, rng, car, wasm, cfg } = this;
      const t = this.tSec;
      const inj = this.injectionAt(t);
      const monoNs = this.monoNsAt(t);
      const tStart = now();

      const fault = t >= cfg.from && t <= cfg.to;
      const autoTunnel = kind === "tunnel" && fault;
      const autoJam = kind === "jammer" && fault;
      const autoMp = kind === "marina" && fault;
      const autoTel = kind === "teleport" && fault;
      const autoRamp = kind === "frogboil" && fault;

      let fix = null;
      if (autoJam) {
        wasm.gekkzero_push_raw_gnss(monoNs, 22.0, 1, -13.0, 1.5, NaN, NaN, 0, NaN, 0);
      } else if (autoTunnel || inj.drop) {
        // Nothing arrives, not even a report about the radio.
      } else {
        let gx = car.x + 1.5 * randn(rng), gy = car.y + 1.5 * randn(rng), gz = car.z + 2.5 * randn(rng);
        let gvx = car.vx + 0.2 * randn(rng), gvy = car.vy + 0.2 * randn(rng);
        let hAcc = 3.0, agc = 34.0 + 0.3 * randn(rng), cn0 = 0.2 * randn(rng), mad = 4.5, corr = 0.15, raim = 4.5, sep = 1.2, extDt = NaN;

        if (autoMp) {
          agc = 34.8; cn0 = -6.5; mad = 6.2; raim = 32.0; hAcc = 12.0;
          gx = car.x + 18 * randn(rng); gy = car.y + 18 * randn(rng);
        }
        if (inj.teleport || autoTel) {
          gx = car.x + 5000; gy = car.y + 2000; agc = 31.2; cn0 = 4.0; mad = 1.0; corr = 0.94; extDt = 8.0;
        } else if (inj.ramp || autoRamp) {
          this.rampOffX += 3.5;
          gx = car.x + this.rampOffX; gvx = car.vx + 3.5;
          agc = 32.0; cn0 = 2.5; mad = 1.4; corr = 0.91; sep = 34.0;
        } else {
          this.rampOffX = 0;
        }

        const [lat, lon, alt] = enuToLla(gx, gy, gz);
        wasm.gekkzero_push_raw_gnss(monoNs, agc, 1, cn0, mad, corr, raim, 6, sep, 11);
        wasm.gekkzero_push_gnss(monoNs, lat, lon, alt, hAcc, gvx, gvy, 0, 1, 0, extDt);
        fix = [gx, gy];
      }

      wasm.gekkzero_step(monoNs);
      const [ex, ey] = llaToEnu(wasm.gekkzero_last_lat(), wasm.gekkzero_last_lon());
      const st = wasm.gekkzero_last_integrity();
      const nm = wasm.gekkzero_last_nav_mode();
      const hpl = wasm.gekkzero_last_hpl();
      const hplOverbound = wasm.gekkzero_last_hpl_overbound() !== 0;
      const score = wasm.gekkzero_last_spoof_score();
      const altMsl = wasm.gekkzero_last_alt_msl();
      const brg = wasm.gekkzero_last_bearing_deg();
      const fl = (BigInt(wasm.gekkzero_last_fault_hi() >>> 0) << 32n) | BigInt(wasm.gekkzero_last_fault_lo() >>> 0);
      const err = Math.hypot(ex - car.x, ey - car.y);
      const none = { hpl: NaN, altMsl: NaN, brg: NaN, err: NaN };
      const sol = { st, nm, hpl, hplOverbound, score, altMsl, brg, fl, err, jam: autoJam, ...(st === 0 ? none : {}) };
      if (t >= 0) {
        this.gt.push([car.x, car.y, car.z, car.yaw]);
        this.raw.push(fix);
        this.est.push(st === 0 ? [NaN, NaN, st, NaN] : [ex, ey, st, hpl]); // no position before the first fix
        this.sols.push(sol);
      }

      let ticks = 0;
      if (t < this.dur) {
        for (let k = 1; k <= 100; k++) {
          this.pushImuAndBaro(t + k * 0.01, monoNs + BigInt(k) * 10000000n, k % 10 === 0);
        }
        ticks = 100;
      }
      const ms = now() - tStart;
      this.ticks += ticks; this.busyMs += ms;
      sol.tickUs = ticks ? ms * 1000 / ticks : NaN; // no ticks after the last second
      this.tSec = t + 1;
    }

    runTo(t) { while (this.tSec <= Math.min(t, this.dur)) this.stepSecond(); }
    stateAt(t) { return STATES[this.sols[t].st] || `State ${this.sols[t].st}`; }
    faultsAt(t) {
      const out = [];
      for (let b = 0; b < 64; b++) if ((this.sols[t].fl & (1n << BigInt(b))) !== 0n) out.push(FAULTS[b] || `BIT_${b}`);
      return out;
    }
  }

  const api = { Drive, truthPath, STATES, MODES, FAULTS, LAYER_FAULTS, LEAD_IN_S };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.GZ = api;
})(typeof window !== "undefined" ? window : globalThis);
