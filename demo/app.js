// Page behaviour: the hero drive, the replay lab, the detection table and the small controls.
"use strict";
(function () {
  const { Drive, truthPath, LAYER_FAULTS, MODES } = window.GZ;
  const $ = (id) => document.getElementById(id);
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const fmt = (v, digits, unit) => (Number.isFinite(v) ? v.toFixed(digits) + unit : "–");
  const dist = (m) => (!Number.isFinite(m) ? "–" : m >= 1000 ? `${(m / 1000).toFixed(1)} km` : `${m.toFixed(m < 10 ? 1 : 0)} m`);

  const STATE_PAPER = {
    Uninit: "#5f5f66", Nominal: "#2B7A5C", DegradedMultipath: "#8A6A1F", JammedDenied: "#3a3a40",
    SuspectSpoof: "#a5551f", ConfirmedSpoof: "#A53C36", RecoveryAcquisition: "#1f6f86"
  };
  const STATE_INK = {
    Uninit: "#9D9DA4", Nominal: "#5DB896", DegradedMultipath: "#DDB359", JammedDenied: "#E8E8EA",
    SuspectSpoof: "#E89A5F", ConfirmedSpoof: "#E0706A", RecoveryAcquisition: "#8FD8BA"
  };
  const STATE_PLAIN = {
    Uninit: "Starting", Nominal: "All good", DegradedMultipath: "Echoes", JammedDenied: "No signal",
    SuspectSpoof: "Suspicious", ConfirmedSpoof: "Spoofed", RecoveryAcquisition: "Probation"
  };
  const STATE_TEXT = {
    Uninit: "Waiting for a first usable fix.",
    Nominal: "GPS position and velocity are in use.",
    DegradedMultipath: "GPS is in use, but it looks like reflections, so the error radius is widened.",
    JammedDenied: "No usable GPS, because of jamming or because nothing arrives. The position comes from the motion sensors and barometer.",
    SuspectSpoof: "GPS contradicts the other checks and is not used for now.",
    ConfirmedSpoof: "GPS is rejected as spoofed. The position comes from the motion sensors and barometer.",
    RecoveryAcquisition: "GPS is back on probation: its velocity is used, its position not yet."
  };

  let engineModule = null;
  const newEngine = async () => (await WebAssembly.instantiate(engineModule, {})).exports;

  /* ---------- hero ---------- */
  // Each attack is a short drive: clean for four seconds, then the fault, then the recovery.
  const ATTACKS = {
    teleport: { dur: 40, from: 4, to: 18, say: "A transmitter claims you are 5 km away." },
    frogboil: { dur: 50, from: 4, to: 26, say: "A transmitter drags your position away, 3.5 m every second." },
    jammer: { dur: 36, from: 4, to: 20, say: "A jammer drowns the satellites in noise." },
    tunnel: { dur: 42, from: 5, to: 28, say: "You drive into a tunnel and the sky disappears." },
    marina: { dur: 34, from: 4, to: 22, say: "Glass towers bounce the signal before it reaches you." },
    highway: { dur: 30, from: 1e9, to: 1e9, say: "A clean drive. The satellites and the car agree." }
  };
  const REACTIONS = {
    DegradedMultipath: "GekkZero keeps using GPS, but widens its error radius.",
    JammedDenied: "GekkZero drives on by feel: motion sensors and air pressure.",
    SuspectSpoof: "Something is off. GekkZero stops using the fixes.",
    ConfirmedSpoof: "Rejected as spoofed. The car stays where the motion says it is.",
    RecoveryAcquisition: "The signal looks real again, but has to prove it first."
  };
  const ORDER = ["teleport", "tunnel", "frogboil", "jammer", "marina", "highway"];
  const HERO_RATE = 2.5;
  const hero = { wasm: null, scene: null, kind: "teleport", drive: null, t: 0, playing: !calm, picked: false, visible: true, raf: 0, last: 0, shown: -1, built: 0 };

  function loadAttack(kind) {
    hero.kind = kind;
    const cfg = { kind, ...ATTACKS[kind] };
    hero.drive = new Drive(hero.wasm, cfg);
    hero.drive.runTo(cfg.dur);
    // Without motion the still frame is the most telling second: the fault in full swing.
    hero.t = calm && cfg.from < cfg.dur ? cfg.from + 6 : 0;
    hero.shown = -1;
    if (hero.scene) hero.scene.load(truthPath(cfg, -8, cfg.dur + 10), cfg);
    for (const b of document.querySelectorAll("[data-attack]")) b.setAttribute("aria-pressed", String(b.dataset.attack === kind));
    const fault = $("ribbonFault");
    fault.hidden = cfg.from > cfg.dur;
    fault.style.left = `${(cfg.from / (cfg.dur + 1)) * 100}%`;
    fault.style.width = `${((cfg.to - cfg.from + 1) / (cfg.dur + 1)) * 100}%`;
    const track = $("ribbon");
    track.replaceChildren(...hero.drive.sols.map(() => document.createElement("i")));
    drawHero(0.016);
  }

  const mix = (a, b, u) => a + (b - a) * u;
  function heroFrame(dt) {
    const d = hero.drive, i = Math.min(d.dur, Math.floor(hero.t)), j = Math.min(d.dur, i + 1), u = hero.t - i;
    const g0 = d.gt[i], g1 = d.gt[j], e0 = d.est[i], e1 = d.est[j];
    const real = { x: mix(g0[0], g1[0], u), y: mix(g0[1], g1[1], u) };
    // Interpolate the engine's offset from the truth, so the car follows the bends between seconds.
    const ex = real.x + mix(e0[0] - g0[0], e1[0] - g1[0], u), ey = real.y + mix(e0[1] - g0[1], e1[1] - g1[1], u);
    const fix = d.raw[i];
    const offX = fix ? fix[0] - g0[0] : 0, offY = fix ? fix[1] - g0[1] : 0;
    const state = d.stateAt(i);
    const at = (k, p) => ({ x: p[0], y: p[1], z: d.gt[k][2] });
    const trail = [], fixes = [];
    for (let k = Math.max(0, i - 26); k <= i; k++) if (Number.isFinite(d.est[k][0])) trail.push(at(k, d.est[k]));
    trail.push({ x: ex, y: ey, z: mix(g0[2], g1[2], u) });
    for (let k = i; k >= 0 && fixes.length < 24; k--) {
      const r = d.raw[k];
      if (r && Math.hypot(r[0] - d.gt[k][0], r[1] - d.gt[k][1]) < 120) fixes.push(at(k, r));
    }
    const sol = d.sols[i];
    const attack = ATTACKS[hero.kind];
    const inFault = i >= attack.from && i <= attack.to;
    return {
      i, sol, state, dt,
      t: hero.t,
      est: { x: ex, y: ey },
      hpl: mix(e0[3], Number.isFinite(e1[3]) ? e1[3] : e0[3], u),
      gps: fix ? { x: real.x + offX, y: real.y + offY } : null,
      gpsOff: fix ? Math.hypot(offX, offY) : NaN,
      err: Math.hypot(ex - real.x, ey - real.y),
      trail, fixes,
      jam: sol.jam,
      sky: sol.jam || !fix ? "none" : state === "ConfirmedSpoof" ? "rejected" : state === "SuspectSpoof" ? "suspect" : "ok",
      echo: hero.kind === "marina" && inFault,
      inTunnel: hero.kind === "tunnel" && hero.t > attack.from - 1.5 && hero.t < attack.to + 0.5
    };
  }

  function drawHero(dt) {
    if (!hero.drive) return;
    const f = heroFrame(dt);
    if (hero.scene) hero.scene.draw(f);
    $("rHpl").textContent = fmt(f.hpl, f.hpl < 10 ? 1 : 0, " m") + (f.sol.hplOverbound ? "" : "*");
    $("rNote").hidden = !!f.sol.hplOverbound;
    $("rErr").textContent = dist(f.err);
    $("rGps").textContent = f.gps ? dist(f.gpsOff) : "no signal";
    const far = $("gpsFar");
    far.hidden = !(f.gps && f.gpsOff > 100);
    if (!far.hidden) far.textContent = `GPS says you are ${dist(f.gpsOff)} away`;
    if (f.i === hero.shown) return;
    hero.shown = f.i;
    $("rState").textContent = STATE_PLAIN[f.state] || f.state;
    $("rDot").style.background = STATE_INK[f.state];
    const attack = ATTACKS[hero.kind];
    let line = attack.say;
    if (f.state !== "Nominal" && REACTIONS[f.state]) line = REACTIONS[f.state];
    else if (f.i > attack.to) line = "Trusted again. The drive carries on.";
    $("say").textContent = line;
    [...$("ribbon").children].forEach((el, k) => {
      el.style.background = k <= f.i ? STATE_INK[hero.drive.stateAt(k)] : "";
    });
  }

  function heroLoop(ts) {
    hero.raf = 0;
    const dt = hero.last ? Math.min(0.05, (ts - hero.last) / 1000) : 0.016;
    hero.last = ts;
    hero.t += dt * HERO_RATE;
    if (hero.t >= hero.drive.dur) {
      // Left alone, the page tours every situation; after a choice it repeats that one.
      loadAttack(hero.picked ? hero.kind : ORDER[(ORDER.indexOf(hero.kind) + 1) % ORDER.length]);
    }
    drawHero(dt);
    scheduleHero();
  }
  function scheduleHero() {
    if (!hero.raf && hero.playing && hero.visible && hero.drive && !document.hidden) hero.raf = requestAnimationFrame(heroLoop);
  }
  function stopHero() {
    if (hero.raf) cancelAnimationFrame(hero.raf);
    hero.raf = 0;
    hero.last = 0;
  }
  function setHeroPlaying(on) {
    hero.playing = on;
    $("heroPause").textContent = on ? "Pause" : "Play";
    if (on) scheduleHero(); else stopHero();
  }

  /* ---------- replay lab ---------- */
  const SCENARIOS = {
    tunnel: { dur: 110, from: 20, to: 80, text: "No GPS signal reaches the car from 20 s to 80 s. Expect Nominal, then JammedDenied, then RecoveryAcquisition, then Nominal." },
    marina: { dur: 75, from: 15, to: 55, text: "Reflections scatter the fixes by 18 m per axis from 15 s to 55 s. Expect Nominal, then DegradedMultipath, then Nominal." },
    teleport: { dur: 75, from: 25, to: 55, text: "The fixes jump 5 km east and 2 km north from 25 s to 55 s. Expect Nominal, then ConfirmedSpoof, then RecoveryAcquisition, then Nominal." },
    frogboil: { dur: 75, from: 20, to: 55, text: "The fixes creep away at 3.5 m/s from 20 s to 55 s. Expect Nominal, SuspectSpoof, ConfirmedSpoof, RecoveryAcquisition, then Nominal." },
    jammer: { dur: 75, from: 20, to: 50, text: "Noise drowns the signal and no fix arrives from 20 s to 50 s. Expect Nominal, then JammedDenied, then RecoveryAcquisition, then Nominal." },
    highway: { dur: 75, from: 1e9, to: 1e9, text: "The signal is clean all the way. Expect Nominal throughout." }
  };
  const INJECT = { teleport: "injTeleport", ramp: "injRamp", drop: "injDrop" };
  const lab = { wasm: null, drive: null, t: 0, playing: false, last: 0, raf: 0, announced: "", target: null };
  const atEnd = () => lab.t >= lab.drive.dur;
  const announce = (text) => { $("live").textContent = text; };

  function newDrive(changes) {
    const kind = $("scenario").value;
    return new Drive(lab.wasm, { kind, ...SCENARIOS[kind] }, changes);
  }
  function restart() {
    lab.drive = newDrive();
    $("scrub").max = lab.drive.dur;
    $("timeEnd").textContent = `${lab.drive.dur} s`;
    lab.last = 0;
    show(0);
    scheduleLab();
  }
  function show(t) {
    lab.drive.runTo(t);
    lab.t = t;
    renderLab();
  }
  function scheduleLab() {
    if (!lab.raf && lab.playing && lab.drive && !atEnd()) lab.raf = requestAnimationFrame(labLoop);
  }
  function labLoop(ts) {
    lab.raf = 0;
    if (!lab.playing || atEnd()) return;
    if (!lab.last || ts - lab.last >= 1000 / Number($("speed").value)) {
      lab.last = ts;
      show(lab.t + 1);
    }
    scheduleLab();
  }
  function stopLab() {
    if (lab.raf) cancelAnimationFrame(lab.raf);
    lab.raf = 0;
  }
  // An injection starts at the next second. Seconds already shown keep the inputs they ran with.
  function toggleInjection(key) {
    if (atEnd()) {
      $("hud").textContent = "This run is over. Scrub back or replay to inject a fault.";
      announce($("hud").textContent);
      return;
    }
    const shown = lab.t, t = shown + 1;
    const next = { ...lab.drive.injectionAt(t), t };
    next[key] = !next[key];
    // There is one fix per second, so it is either teleported or dragged.
    if (next[key] && key === "teleport") next.ramp = false;
    if (next[key] && key === "ramp") next.teleport = false;
    const changes = lab.drive.changes.filter((c) => c.t < t).concat(next);
    if (lab.drive.tSec > t) lab.drive = newDrive(changes);
    else lab.drive.changes = changes;
    show(shown);
    announce(`${$(INJECT[key]).textContent}: ${next[key] ? "on" : "off"} from ${t} s`);
  }

  function renderLab() {
    const d = lab.drive, s = d.sols[lab.t], name = d.stateAt(lab.t);
    const colour = STATE_PAPER[name];
    $("stateVal").textContent = name;
    $("stateVal").style.color = colour;
    $("navVal").textContent = MODES[s.nm] || `Mode ${s.nm}`;
    $("stateNote").textContent = STATE_TEXT[name] || "";
    $("errVal").textContent = fmt(s.err, 1, " m");
    $("hplVal").textContent = fmt(s.hpl, 1, s.hplOverbound ? " m" : " m*");
    $("brgVal").textContent = fmt(Math.round(s.brg) % 360, 0, "°");
    $("altVal").textContent = fmt(s.altMsl, 1, " m");
    const score = Number.isFinite(s.score) ? Math.max(0, Math.min(1, s.score)) : 0;
    $("scoreVal").textContent = score.toFixed(2);
    $("scoreFill").style.width = `${Math.round(score * 100)}%`;
    $("scoreFill").style.background = score > 0.6 ? "#A53C36" : score > 0.35 ? "#C89A3C" : "#2B7A5C";
    const faults = d.faultsAt(lab.t);
    if (faults.length) $("flags").replaceChildren(...faults.map((f) => Object.assign(document.createElement("span"), { textContent: f })));
    else $("flags").textContent = "None.";

    const now = d.injectionAt(lab.t), next = d.injectionAt(lab.t + 1);
    for (const [key, id] of Object.entries(INJECT)) $(id).setAttribute("aria-pressed", String(next[key]));
    const manual = [next.teleport && "5 km jump", next.ramp && "slow pull", next.drop && "signal cut"].filter(Boolean);
    const pending = Object.keys(INJECT).some((k) => now[k] !== next[k]);
    const fix = d.raw[lab.t], truth = d.gt[lab.t];
    const off = fix ? Math.hypot(fix[0] - truth[0], fix[1] - truth[1]) : 0;
    const gps = !fix ? (s.jam ? "GPS jammed" : "no GPS signal") : off >= 1000 ? `GPS ${(off / 1000).toFixed(1)} km off the map` : `GPS ${off.toFixed(1)} m from truth`;
    const tick = Number.isFinite(s.tickUs) ? ` · ${s.tickUs.toFixed(0)} µs per tick here` : "";
    const injected = manual.length || pending ? ` · injected: ${manual.join(" + ") || "off"}${pending ? ` from ${lab.t + 1} s` : ""}` : "";
    $("hud").textContent = `t = ${lab.t} s · ${gps}${injected}${tick}`;
    const touched = d.changes.some((c) => c.t <= lab.t + 1 && (c.teleport || c.ramp || c.drop));
    $("scenarioNote").textContent = touched ? "You injected a fault, so this run no longer follows its script. The panel explains each state as it comes up." : SCENARIOS[d.kind].text;
    $("scrub").value = String(lab.t);
    $("scrub").setAttribute("aria-valuetext", `${lab.t} seconds, ${name}`);
    $("timeNow").textContent = `${lab.t} s`;
    $("play").textContent = atEnd() ? "Replay" : lab.playing ? "Pause" : "Play";
    if (name !== lab.announced && lab.announced) announce(`${lab.t} s: ${name}. ${STATE_TEXT[name]}`);
    lab.announced = name;
    drawMap();
  }

  function drawMap() {
    const d = lab.drive, n = lab.t + 1;
    const gt = d.gt.slice(0, n), raw = d.raw.slice(0, n), est = d.est.slice(0, n);
    const canvas = $("map"), dpr = window.devicePixelRatio || 1;
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h) return;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const last = est[n - 1];
    const hasPos = Number.isFinite(last[0]) && Number.isFinite(last[1]);
    const [ex, ey] = hasPos ? last : gt[n - 1];
    const hpl = Number.isFinite(last[3]) ? last[3] : 0;
    // Fixes close to the road count for the view; one teleported kilometres away does not.
    const nearRaw = raw.filter((r, i) => r && Math.hypot(r[0] - gt[i][0], r[1] - gt[i][1]) < 1000);
    let minX = ex - hpl - 20, maxX = ex + hpl + 20, minY = ey - hpl - 20, maxY = ey + hpl + 20;
    for (const [px, py] of gt.concat(est, nearRaw)) {
      if (!Number.isFinite(px) || !Number.isFinite(py)) continue;
      minX = Math.min(minX, px); maxX = Math.max(maxX, px); minY = Math.min(minY, py); maxY = Math.max(maxY, py);
    }
    const legend = canvas.parentElement.querySelector(".legend"), hud = $("hud");
    const top = legend.offsetTop + legend.offsetHeight, bottom = h - hud.offsetTop;
    const scale = Math.min(w / Math.max(240, maxX - minX + 96), (h - top - bottom) / Math.max(180, maxY - minY + 96));
    const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2 + (top - bottom) / (2 * scale);
    const px = (x, y) => [w / 2 + (x - cx) * scale, h / 2 - (y - cy) * scale];

    ctx.strokeStyle = "#e1e1e4"; ctx.lineWidth = 1;
    for (let x = Math.floor((cx - w / 2 / scale) / 100) * 100; x <= cx + w / 2 / scale; x += 100) {
      const [a] = px(x, 0); ctx.beginPath(); ctx.moveTo(a, 0); ctx.lineTo(a, h); ctx.stroke();
    }
    for (let y = Math.floor((cy - h / 2 / scale) / 100) * 100; y <= cy + h / 2 / scale; y += 100) {
      const [, b] = px(0, y); ctx.beginPath(); ctx.moveTo(0, b); ctx.lineTo(w, b); ctx.stroke();
    }
    const line = (points, colour, width, dash) => {
      ctx.beginPath(); ctx.strokeStyle = colour; ctx.lineWidth = width; ctx.lineCap = ctx.lineJoin = "round"; ctx.setLineDash(dash || []);
      let started = false;
      for (const p of points) {
        if (!Number.isFinite(p[0])) continue;
        const [a, b] = px(p[0], p[1]);
        if (started) ctx.lineTo(a, b); else ctx.moveTo(a, b);
        started = true;
      }
      ctx.stroke(); ctx.setLineDash([]);
    };
    // A road under the real track, then the track, the fixes and the engine's answer.
    line(gt, "#fff", 16);
    line(gt, "#6c6c72", 2, [6, 6]);
    ctx.fillStyle = "#C8504A";
    for (const r of raw) {
      if (!r) continue;
      const [a, b] = px(r[0], r[1]); ctx.beginPath(); ctx.arc(a, b, 3.2, 0, Math.PI * 2); ctx.fill();
    }
    line(est, "#0A0A0A", 3.5);

    const colour = STATE_PAPER[d.stateAt(lab.t)];
    $("ringSwatch").style.borderColor = colour;
    const enlarged = hasPos && hpl * scale < 9;
    $("ringHint").hidden = !enlarged;
    if (!hasPos) return;
    const [a, b] = px(ex, ey);
    ctx.fillStyle = colour + "1f"; ctx.strokeStyle = colour; ctx.lineWidth = 2;
    ctx.setLineDash(enlarged ? [3, 3] : []);
    ctx.beginPath(); ctx.arc(a, b, enlarged ? 9 : hpl * scale, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#0A0A0A"; ctx.beginPath(); ctx.arc(a, b, 7, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = "#fff"; ctx.beginPath(); ctx.arc(a, b, 2.6, 0, Math.PI * 2); ctx.fill();
  }

  /* ---------- which check caught what ---------- */
  async function fillMatrix() {
    const table = $("matrix");
    const kinds = [...table.querySelectorAll("thead th[data-kind]")].map((th) => th.dataset.kind);
    const wasm = await newEngine();
    const cell = (className, text, label) => {
      const el = Object.assign(document.createElement("span"), { className, textContent: text });
      el.setAttribute("aria-label", label);
      if (!text) el.setAttribute("role", "img");
      return el;
    };
    for (const [col, kind] of kinds.entries()) {
      $("matrixStatus").textContent = `Running drive ${col + 1} of ${kinds.length}…`;
      await new Promise((r) => setTimeout(r, 30)); // let the page paint between drives
      const sc = SCENARIOS[kind];
      const drive = new Drive(wasm, { kind, ...sc });
      drive.runTo(sc.dur);
      const first = {}, states = new Set();
      for (let t = 0; t <= sc.dur; t++) {
        states.add(drive.stateAt(t));
        for (const f of drive.faultsAt(t)) if (!(f in first)) first[f] = t;
      }
      LAYER_FAULTS.forEach((faults, layer) => {
        const times = faults.map((f) => first[f]).filter((t) => t !== undefined && t >= sc.from);
        const td = table.querySelector(`tbody tr[data-layer="${layer}"]`).children[col + 1];
        const after = times.length ? Math.min(...times) - sc.from + 1 : 0;
        td.replaceChildren(times.length ? cell("hit", `${after} s`, `flagged after ${after} seconds`) : cell("none", "", "no flag"));
      });
      table.querySelector("tfoot tr").children[col + 1].textContent =
        states.has("ConfirmedSpoof") ? "Spoof"
          : states.has("JammedDenied") ? "Outage"
            : states.has("DegradedMultipath") ? "Echoes" : "Trusted";
    }
    const quiet = [...table.querySelectorAll("tbody tr")].filter((tr) => !tr.querySelector(".hit")).map((tr) => tr.dataset.layer);
    if (quiet.length) $("quiet").textContent = `${quiet.length > 1 ? "Layers" : "Layer"} ${quiet.join(" and ")} stayed quiet in these five drives: the other checks got there first, or nothing called for ${quiet.length > 1 ? "them" : "it"}.`;
    $("matrixStatus").textContent = "Run just now on your device. Times count from the first faulty second.";
  }

  /* ---------- small controls ---------- */
  function bindCopy(button, source) {
    let timer = 0;
    button.addEventListener("click", async () => {
      const el = source(), label = button.textContent;
      if (timer) return;
      let done = "Copied";
      try { await navigator.clipboard.writeText(el.textContent); }
      catch { getSelection().selectAllChildren(el); done = "Selected"; }
      button.textContent = done;
      announce(done);
      timer = setTimeout(() => { button.textContent = label; timer = 0; }, 1800);
    });
  }
  for (const b of document.querySelectorAll("[data-copy]")) bindCopy(b, () => $(b.dataset.copy));

  const tabs = [...document.querySelectorAll("[role=tab]")];
  const selectTab = (tab) => {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
      $(t.getAttribute("aria-controls")).hidden = !on;
    }
  };
  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => selectTab(tab));
    tab.addEventListener("keydown", (e) => {
      if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const n = tabs.length;
      const next = {
        ArrowRight: tabs[(i + 1) % n],
        ArrowLeft: tabs[(i - 1 + n) % n],
        Home: tabs[0],
        End: tabs[n - 1],
      }[e.key];
      if (!next) return;
      e.preventDefault();
      next.focus();
      selectTab(next);
    });
  });
  bindCopy($("copyTab"), () => document.querySelector("[role=tabpanel]:not([hidden])"));

  // Grey out comment lines in the code samples.
  for (const code of document.querySelectorAll(".code pre code")) {
    const parts = code.textContent.split("\n").flatMap((line) => {
      const isComment = /^\s*(#\s|\/\/|\/\*)/.test(line) && !line.startsWith("#include");
      const node = isComment ? Object.assign(document.createElement("span"), { className: "c", textContent: line }) : document.createTextNode(line);
      return [node, document.createTextNode("\n")];
    });
    parts.pop();
    code.replaceChildren(...parts);
  }

  // Benchmark bars, drawn from the numbers already in the table.
  const rows = [...document.querySelectorAll("#bench tbody tr")];
  const scaleMax = Math.max(...rows.map((r) => Number(r.dataset.max)));
  for (const row of rows) {
    const bar = Object.assign(document.createElement("span"), { className: "hbar" });
    bar.setAttribute("aria-hidden", "true");
    const max = document.createElement("s"), rms = document.createElement("i");
    max.style.width = `${(row.dataset.max / scaleMax) * 100}%`;
    rms.style.width = `${(row.dataset.rms / scaleMax) * 100}%`;
    bar.append(max, rms);
    row.children[1].append(bar);
  }

  const setMenu = (open) => { $("navLinks").classList.toggle("open", open); $("menu").setAttribute("aria-expanded", String(open)); };
  $("menu").addEventListener("click", () => setMenu($("menu").getAttribute("aria-expanded") !== "true"));
  $("navLinks").addEventListener("click", (e) => { if (e.target.tagName === "A") setMenu(false); });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    const wasOpen = $("menu").getAttribute("aria-expanded") === "true";
    setMenu(false);
    // The open menu's links are hidden now, so move focus to the button that opened it.
    if (wasOpen && $("navLinks").contains(e.target)) $("menu").focus();
  });

  $("fool").addEventListener("click", () => {
    $("stage").scrollIntoView({ behavior: calm ? "auto" : "smooth", block: "center" });
    document.querySelector("[data-attack]").focus({ preventScroll: true });
  });

  /* ---------- start ---------- */
  function failed(reason) {
    const text = `The live engine is not available. ${reason}`;
    $("stageMsg").textContent = text;
    $("stageMsg").hidden = false;
    $("hud").textContent = text;
    $("matrixStatus").textContent = text;
    $("say").textContent = text;
    $("rState").textContent = "Unavailable";
    $("controls").disabled = $("scrub").disabled = true;
    for (const b of document.querySelectorAll(".attacks button, #fool")) b.disabled = true;
  }

  async function boot() {
    if (typeof WebAssembly === "undefined") throw new Error("This browser has WebAssembly switched off.");
    const response = await fetch("gekkzero_wasm.wasm").catch(() => { throw new Error("The download failed. Check the connection and reload."); });
    if (!response.ok) throw new Error(response.status === 404 ? "Its file is missing. Run ./demo/build.sh, then reload." : `The server answered HTTP ${response.status}.`);
    engineModule = await WebAssembly.compile(await response.arrayBuffer());
    hero.wasm = await newEngine();
    lab.wasm = await newEngine();

    hero.scene = window.GZScene.create($("scene"));
    if (hero.scene) $("stageMsg").hidden = true;
    else $("stageMsg").textContent = `${window.THREE ? "This browser cannot draw 3D." : "The 3D view did not load."} The engine is still running: the numbers and the replay lab below are live.`;
    loadAttack("teleport");
    setHeroPlaying(!calm);
    const busy = hero.drive;
    $("tick").textContent = String(Math.max(1, Math.round((busy.busyMs * 1000) / busy.ticks)));

    for (const button of document.querySelectorAll("[data-attack]")) {
      button.addEventListener("click", () => {
        hero.picked = true;
        stopHero();
        loadAttack(button.dataset.attack);
        if (!calm) setHeroPlaying(true);
      });
    }
    $("heroPause").addEventListener("click", () => setHeroPlaying(!hero.playing));
    new IntersectionObserver(([entry]) => {
      hero.visible = entry.isIntersecting;
      if (hero.visible) scheduleHero(); else stopHero();
    }).observe($("stage"));
    document.addEventListener("visibilitychange", () => { if (document.hidden) stopHero(); else scheduleHero(); });
    new ResizeObserver(() => requestAnimationFrame(() => drawHero(1))).observe($("scene"));

    $("controls").disabled = $("scrub").disabled = false;
    $("scenario").addEventListener("change", restart);
    $("reset").addEventListener("click", restart);
    $("play").addEventListener("click", () => {
      if (atEnd()) { lab.playing = true; restart(); return; }
      lab.playing = !lab.playing;
      lab.last = 0;
      if (lab.playing) scheduleLab(); else stopLab();
      renderLab();
    });
    $("scrub").addEventListener("input", (e) => {
      lab.playing = false;
      stopLab();
      const queued = lab.target !== null;
      lab.target = Number(e.target.value);
      if (queued) return; // one redraw per frame, however fast the pointer moves
      requestAnimationFrame(() => {
        const t = Math.min(lab.target, lab.drive.dur);
        lab.target = null;
        show(t);
      });
    });
    for (const [key, id] of Object.entries(INJECT)) $(id).addEventListener("click", () => toggleInjection(key));
    restart();
    new ResizeObserver(() => requestAnimationFrame(drawMap)).observe($("map"));

    // The lab starts playing when it is first seen; the table is computed when it gets close.
    const once = (el, margin, run) => {
      const io = new IntersectionObserver(([entry]) => { if (entry.isIntersecting) { io.disconnect(); run(); } }, { rootMargin: margin });
      io.observe(el);
    };
    once($("map"), "0px", () => { if (!calm && lab.t === 0) { lab.playing = true; renderLab(); scheduleLab(); } });
    once($("checks"), "400px", () => fillMatrix().catch((err) => { $("matrixStatus").textContent = `The table could not be filled: ${err.message}`; }));
  }

  boot().catch((err) => failed(err.message));
})();
