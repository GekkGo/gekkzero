// The 3D drive: an ink-drawing of what the engine reported. It only draws; app.js feeds it.
"use strict";
(function () {
  const STATE_HEX = {
    Uninit: 0x9d9da4, Nominal: 0x5db896, DegradedMultipath: 0xddb359, JammedDenied: 0xe8e8ea,
    SuspectSpoof: 0xe89a5f, ConfirmedSpoof: 0xe0706a, RecoveryAcquisition: 0x8fd8ba
  };
  const INK = 0x0a0a0a, PAPER = 0xffffff, ALERT = 0xe0706a;

  function create(canvas) {
    const T = window.THREE;
    if (!T) return null;
    let renderer;
    try {
      renderer = new T.WebGLRenderer({ canvas, antialias: true, powerPreference: "high-performance" });
    } catch { return null; }
    renderer.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
    renderer.setClearColor(0x101012);

    const scene = new T.Scene();
    scene.fog = new T.Fog(0x101012, 90, 330);
    const camera = new T.PerspectiveCamera(42, 1, 1, 900);

    const flat = (color, extra) => new T.MeshBasicMaterial({ color, ...extra });
    const lineMat = (color, opacity = 1) => new T.LineBasicMaterial({ color, transparent: opacity < 1, opacity });
    // Cel shading in three greys, and a black hull around it: the thick line of the GekkGo drawings.
    const ramp = new T.DataTexture(new Uint8Array([140, 140, 140, 255, 210, 210, 210, 255, 255, 255, 255, 255]), 3, 1, T.RGBAFormat);
    ramp.magFilter = ramp.minFilter = T.NearestFilter;
    ramp.needsUpdate = true;
    const toon = (color) => new T.MeshToonMaterial({ color, gradientMap: ramp });
    scene.add(new T.AmbientLight(0xffffff, 0.45));
    const sun = new T.DirectionalLight(0xffffff, 0.75);
    sun.position.set(30, 80, 45);
    scene.add(sun);

    function outlined(geometry, material, grow = 0.12) {
      const group = new T.Group();
      group.add(new T.Mesh(geometry, material));
      geometry.computeBoundingBox();
      const size = geometry.boundingBox.getSize(new T.Vector3());
      const hull = new T.Mesh(geometry, flat(INK, { side: T.BackSide }));
      hull.scale.set(1 + grow * 2 / size.x, 1 + grow * 2 / size.y, 1 + grow * 2 / size.z);
      const centre = geometry.boundingBox.getCenter(new T.Vector3());
      hull.position.set(centre.x * (1 - hull.scale.x), centre.y * (1 - hull.scale.y), centre.z * (1 - hull.scale.z));
      group.add(hull);
      return group;
    }
    function roundedSlab(length, width, height, radius, bevel) {
      const s = new T.Shape(), x = length / 2 - bevel, z = width / 2 - bevel, r = radius;
      s.moveTo(-x + r, -z); s.lineTo(x - r, -z); s.quadraticCurveTo(x, -z, x, -z + r);
      s.lineTo(x, z - r); s.quadraticCurveTo(x, z, x - r, z); s.lineTo(-x + r, z);
      s.quadraticCurveTo(-x, z, -x, z - r); s.lineTo(-x, -z + r); s.quadraticCurveTo(-x, -z, -x + r, -z);
      const g = new T.ExtrudeGeometry(s, { depth: height - bevel * 2, bevelEnabled: true, bevelThickness: bevel, bevelSize: bevel, bevelSegments: 3, curveSegments: 8 });
      g.rotateX(-Math.PI / 2);
      g.translate(0, bevel, 0);
      return g;
    }

    // The car, nose toward +x.
    const car = new T.Group();
    const body = outlined(roundedSlab(8.6, 4.2, 1.7, 1.3, 0.45), toon(PAPER), 0.22);
    body.position.y = 0.7;
    car.add(body);
    const cabin = outlined(roundedSlab(4.4, 3.5, 1.45, 1.2, 0.5), toon(0x2b2b30), 0.18);
    cabin.position.set(-0.7, 2.3, 0);
    car.add(cabin);
    const roof = outlined(roundedSlab(2.6, 3.0, 0.45, 0.8, 0.18), toon(PAPER), 0.14);
    roof.position.set(-0.95, 3.6, 0);
    car.add(roof);
    const wheelGeo = new T.CylinderGeometry(0.95, 0.95, 0.8, 22);
    wheelGeo.rotateX(Math.PI / 2);
    for (const [wx, wz] of [[2.7, 2.05], [-2.7, 2.05], [2.7, -2.05], [-2.7, -2.05]]) {
      const wheel = new T.Mesh(wheelGeo, flat(INK));
      wheel.position.set(wx, 0.95, wz);
      const hub = new T.Mesh(new T.CircleGeometry(0.38, 16), flat(0xc9c9cf));
      hub.position.set(wx, 0.95, wz + Math.sign(wz) * 0.42);
      hub.rotation.y = wz > 0 ? 0 : Math.PI;
      car.add(wheel, hub);
    }
    // Headlights drawn as Gekk's eyes, tail lights as two red bars.
    for (const side of [-1.15, 1.15]) {
      const eye = new T.Group();
      eye.add(new T.Mesh(new T.CircleGeometry(0.55, 24), flat(INK)));
      const white = new T.Mesh(new T.CircleGeometry(0.4, 24), flat(PAPER));
      white.position.z = 0.02;
      const pupil = new T.Mesh(new T.CircleGeometry(0.2, 18), flat(INK));
      pupil.position.set(0.05, 0.03, 0.04);
      eye.add(white, pupil);
      eye.position.set(4.34, 1.65, side);
      eye.rotation.y = Math.PI / 2;
      car.add(eye);
      const tail = new T.Mesh(new T.BoxGeometry(0.12, 0.35, 1.0), flat(ALERT));
      tail.position.set(-4.34, 1.65, side);
      car.add(tail);
    }
    scene.add(car);

    // Where the car really is.
    const truthPts = [[-4.4, -2.2], [4.4, -2.2], [4.4, 2.2], [-4.4, 2.2], [-4.4, -2.2]].map(([x, z]) => new T.Vector3(x, 0, z));
    const truth = new T.Line(new T.BufferGeometry().setFromPoints(truthPts), new T.LineDashedMaterial({ color: 0xe8e8ea, dashSize: 0.9, gapSize: 0.6 }));
    truth.computeLineDistances();
    scene.add(truth);

    // Error radius, to scale.
    const ring = new T.Group();
    const ringFill = new T.Mesh(new T.CircleGeometry(1, 96), flat(PAPER, { transparent: true, opacity: 0.09, depthWrite: false }));
    const ringEdge = new T.Mesh(new T.RingGeometry(0.975, 1, 128), flat(PAPER, { transparent: true, opacity: 0.95, depthWrite: false }));
    ringFill.rotation.x = ringEdge.rotation.x = -Math.PI / 2;
    ring.add(ringFill, ringEdge);
    ring.renderOrder = 2;
    scene.add(ring);

    // What GPS claims: a map pin.
    const pin = new T.Group();
    const head = outlined(new T.SphereGeometry(1.7, 24, 18), toon(ALERT), 0.25);
    head.position.y = 7.4;
    const tip = new T.ConeGeometry(1.45, 4.2, 24);
    tip.rotateX(Math.PI);
    const cone = outlined(tip, toon(ALERT), 0.18);
    cone.position.y = 4.4;
    const dot = new T.Mesh(new T.CircleGeometry(0.62, 20), flat(PAPER));
    dot.position.set(0, 7.4, 1.72);
    const dotBack = dot.clone();
    dotBack.position.z = -1.72;
    dotBack.rotation.y = Math.PI;
    const spot = new T.Mesh(new T.RingGeometry(1, 1.5, 32), flat(ALERT, { transparent: true, opacity: 0.8, depthWrite: false }));
    spot.rotation.x = -Math.PI / 2;
    spot.position.y = 0.12;
    pin.add(head, cone, dot, dotBack, spot);
    scene.add(pin);
    const dynLine = (count, material) => {
      const g = new T.BufferGeometry();
      g.setAttribute("position", new T.BufferAttribute(new Float32Array(count * 3), 3));
      const l = new T.Line(g, material);
      l.frustumCulled = false;
      scene.add(l);
      return l;
    };
    const tether = dynLine(2, new T.LineDashedMaterial({ color: ALERT, dashSize: 1.6, gapSize: 1.2 }));

    // Breadcrumbs: the engine's track and the fixes GPS sent.
    const trail = dynLine(64, lineMat(PAPER, 0.75));
    const dots = [];
    const dotGeo = new T.CircleGeometry(0.75, 14);
    dotGeo.rotateX(-Math.PI / 2);
    for (let i = 0; i < 24; i++) {
      const d = new T.Mesh(dotGeo, flat(ALERT, { transparent: true, opacity: 1 - i / 26 }));
      d.visible = false;
      scene.add(d);
      dots.push(d);
    }

    // Satellites and the lines to them.
    const sats = [];
    for (const [ahead, side, up] of [[62, -34, 17], [112, -6, 24], [46, 33, 15], [96, 30, 21]]) {
      const sat = new T.Group();
      sat.add(outlined(new T.BoxGeometry(1.8, 1.8, 1.8), toon(PAPER), 0.2));
      for (const s of [-1, 1]) {
        const panel = new T.Mesh(new T.BoxGeometry(2.8, 0.15, 1.5), flat(0x6c6c72));
        panel.position.x = s * 2.6;
        sat.add(panel);
      }
      const link = dynLine(3, new T.LineDashedMaterial({ color: PAPER, dashSize: 2.4, gapSize: 2.4, transparent: true, opacity: 0.45 }));
      scene.add(sat);
      sats.push({ sat, link, ahead, side, up });
    }

    // Static around the car when the radio is jammed.
    const noiseGeo = new T.BufferGeometry();
    const noisePos = new Float32Array(420 * 3);
    noiseGeo.setAttribute("position", new T.BufferAttribute(noisePos, 3));
    const noise = new T.Points(noiseGeo, new T.PointsMaterial({ color: PAPER, size: 0.55, transparent: true, opacity: 0.7 }));
    noise.frustumCulled = false;
    scene.add(noise);

    // Ground grid that stays under the car.
    const grid = new T.GridHelper(960, 48, 0x222226, 0x222226);
    grid.position.y = -0.3;
    scene.add(grid);

    let world = null, path = [], towersAt = [];
    const V = (p, lift = 0) => new T.Vector3(p.x, p.z + lift, -p.y);

    // Position, height and heading of the road at time t.
    function sample(t) {
      const i = Math.max(0, Math.min(path.length - 2, Math.floor(t - path[0].t)));
      const a = path[i], b = path[i + 1], u = Math.max(0, Math.min(1, t - a.t));
      return { x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u, z: a.z + (b.z - a.z) * u, yaw: a.yaw + (b.yaw - a.yaw) * u };
    }

    function ribbon(samples, from, to, lift) {
      const pos = [], idx = [];
      samples.forEach((p, i) => {
        const nx = -Math.sin(p.yaw), ny = Math.cos(p.yaw);
        for (const off of [from, to]) pos.push(p.x + nx * off, p.z + lift, -(p.y + ny * off));
        if (i) { const k = i * 2; idx.push(k - 2, k - 1, k, k - 1, k + 1, k); }
      });
      const g = new T.BufferGeometry();
      g.setAttribute("position", new T.Float32BufferAttribute(pos, 3));
      g.setIndex(idx);
      return g;
    }

    // Builds the road and its surroundings for one drive.
    function load(truthPath, cfg) {
      if (world) {
        scene.remove(world);
        world.traverse((o) => { if (o.geometry) o.geometry.dispose(); if (o.material) o.material.dispose(); });
      }
      world = new T.Group();
      path = truthPath;
      towersAt = [];
      const fine = [];
      for (let t = path[0].t; t <= path[path.length - 1].t; t += 0.2) fine.push({ t, ...sample(t) });
      const paint = (geometry, color, extra) => world.add(new T.Mesh(geometry, flat(color, { side: T.DoubleSide, ...extra })));
      paint(ribbon(fine, -11, 11, -0.08), 0x1c1c20);
      paint(ribbon(fine, 10.2, 10.8, 0.02), 0xd6d6da);
      paint(ribbon(fine, -10.8, -10.2, 0.02), 0xd6d6da);
      for (let i = 0; i + 4 < fine.length; i += 7) paint(ribbon(fine.slice(i, i + 4), -0.28, 0.28, 0.02), 0x6c6c72);

      const pole = new T.BoxGeometry(0.3, 9, 0.3), arm = new T.BoxGeometry(0.22, 0.22, 3.4), bulb = new T.BoxGeometry(0.7, 0.25, 1.1);
      const poleMat = flat(0x55555c), bulbMat = flat(PAPER);
      for (let t = path[0].t + 0.5; t < path[path.length - 1].t; t += 1.6) {
        if (cfg.kind === "tunnel" && t > cfg.from - 1 && t < cfg.to + 1) continue;
        const p = sample(t);
        const lamp = new T.Group();
        const a = new T.Mesh(pole, poleMat), b = new T.Mesh(arm, poleMat), c = new T.Mesh(bulb, bulbMat);
        a.position.y = 4.5; b.position.set(0, 9, 1.55); c.position.set(0, 8.85, 3.1);
        lamp.add(a, b, c);
        lamp.position.copy(V({ x: p.x - Math.sin(p.yaw) * 14.5, y: p.y + Math.cos(p.yaw) * 14.5, z: p.z }));
        lamp.rotation.y = p.yaw;
        world.add(lamp);
      }

      let seed = 7;
      const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
      const city = cfg.kind === "marina";
      const tower = new T.BoxGeometry(1, 1, 1), edges = new T.EdgesGeometry(tower);
      const nearRoad = (x, y, d) => fine.some((p, i) => i % 3 === 0 && (p.x - x) ** 2 + (p.y - y) ** 2 < d * d);
      for (let t = path[0].t + 1; t < path[path.length - 1].t; t += city ? 0.55 : 1.5) {
        const p = sample(t);
        for (const side of [-1, 1]) {
          if (!city && rand() < 0.35) continue;
          const w = 9 + rand() * 9, d = 9 + rand() * 9;
          const h = city && t > cfg.from - 2 && t < cfg.to + 2 ? 30 + rand() * 46 : 3 + rand() * (city ? 14 : 9);
          const off = side * (city ? 27 + rand() * 8 : 34 + rand() * 40);
          const x = p.x - Math.sin(p.yaw) * off, y = p.y + Math.cos(p.yaw) * off;
          if (nearRoad(x, y, 20)) continue;
          const box = new T.Group();
          box.add(new T.Mesh(tower, flat(city ? 0x17171a : 0x141417)));
          box.add(new T.LineSegments(edges, lineMat(city ? 0x6c6c72 : 0x3a3a40)));
          if (h > 7) {
            for (let f = 1; f < h / (city ? 6 : 3.5); f++) {
              const floor = new T.LineSegments(edges, lineMat(0x2b2b30));
              floor.scale.set(1.001, 0.001, 1.001);
              floor.position.y = (f * (city ? 6 : 3.5)) / h - 0.5;
              box.add(floor);
            }
          }
          box.scale.set(w, h, d);
          box.position.set(x, p.z + h / 2 - 0.3, -y);
          box.rotation.y = p.yaw;
          world.add(box);
          if (city && h > 25) towersAt.push({ x, y, h, t });
        }
      }

      if (cfg.kind === "tunnel") {
        const hoop = new T.TorusGeometry(15, 0.34, 6, 30, Math.PI);
        for (let t = cfg.from; t <= cfg.to; t += 0.45) {
          const p = sample(t);
          const portal = t === cfg.from || t + 0.45 > cfg.to;
          const arch = new T.Mesh(hoop, flat(portal ? PAPER : 0x55555c));
          arch.position.copy(V(p, -0.5));
          arch.rotation.y = p.yaw + Math.PI / 2;
          if (portal) arch.scale.set(1.04, 1.04, 4);
          world.add(arch);
        }
        const inside = fine.filter((p) => p.t >= cfg.from && p.t <= cfg.to);
        for (const off of [-14.2, 14.2]) paint(ribbon(inside, off, off + 0.5, 4.6), 0x8a8a90);
        paint(ribbon(inside, -0.3, 0.3, 14.4), 0xd6d6da);
      }
      scene.add(world);
      camInit = false;
    }

    const camPos = new T.Vector3(), camLook = new T.Vector3(), wantPos = new T.Vector3(), wantLook = new T.Vector3();
    let camInit = false, pointer = 0, width = 0, height = 0;
    canvas.addEventListener("pointermove", (e) => {
      const r = canvas.getBoundingClientRect();
      pointer = (e.clientX - r.left) / r.width - 0.5;
    });
    canvas.addEventListener("pointerleave", () => { pointer = 0; });

    function setPoints(line, points) {
      const a = line.geometry.attributes.position;
      points.forEach((p, i) => a.setXYZ(i, p.x, p.y, p.z));
      line.geometry.setDrawRange(0, points.length);
      a.needsUpdate = true;
      if (line.material.isLineDashedMaterial) line.computeLineDistances();
    }

    // frame: { t, est:{x,y}, hpl, state, gps:{x,y}|null, gpsOff, trail:[{x,y,z}], fixes:[{x,y,z}], sky, jam, echo, inTunnel, dt }
    function draw(f) {
      const w = canvas.clientWidth, h = canvas.clientHeight;
      if (!w || !h || !path.length) return;
      if (w !== width || h !== height) {
        width = w; height = h;
        renderer.setSize(w, h, false);
        camera.aspect = w / h;
        camera.fov = w / h < 1 ? 56 : 40;
        // The controls lie over the bottom of the view on wide screens: centre the picture above them.
        const covered = matchMedia("(min-width:1041px)").matches ? 150 : 0;
        camera.setViewOffset(w, h, 0, covered / 2, w, h);
      }
      const real = sample(f.t);
      const fwd = new T.Vector3(Math.cos(real.yaw), 0, -Math.sin(real.yaw));
      const right = new T.Vector3(Math.sin(real.yaw), 0, Math.cos(real.yaw));
      const hasEst = Number.isFinite(f.est.x);
      const at = V({ x: hasEst ? f.est.x : real.x, y: hasEst ? f.est.y : real.y, z: real.z });
      car.position.copy(at);
      car.rotation.y = real.yaw;
      truth.position.copy(V(real, 0.15));
      truth.rotation.y = real.yaw;

      const colour = STATE_HEX[f.state] || PAPER;
      ring.visible = hasEst && Number.isFinite(f.hpl);
      if (ring.visible) {
        ring.position.copy(at).y += 0.22;
        ring.scale.setScalar(Math.max(6.5, f.hpl));
        ringFill.material.color.setHex(colour);
        ringEdge.material.color.setHex(colour);
      }

      // A claim far off the scene is pinned at the edge of it; the label says how far it really is.
      pin.visible = tether.visible = !!f.gps;
      if (f.gps) {
        let dx = f.gps.x - real.x, dy = f.gps.y - real.y;
        const d = Math.hypot(dx, dy), max = 46;
        if (d > max) { dx *= max / d; dy *= max / d; }
        pin.position.copy(V({ x: real.x + dx, y: real.y + dy, z: real.z }));
        pin.rotation.y = real.yaw - Math.PI / 2;
        const away = pin.position.distanceTo(at) > 6;
        tether.visible = away;
        if (away) setPoints(tether, [at.clone().setY(at.y + 4), pin.position.clone().setY(pin.position.y + 6)]);
      }

      setPoints(trail, f.trail.slice(-64).map((p) => V(p, 0.3)));
      dots.forEach((d, i) => {
        const p = f.fixes[i];
        d.visible = !!p;
        if (p) d.position.copy(V(p, 0.25));
      });

      const top = at.clone().setY(at.y + 4.4);
      sats.forEach((s, i) => {
        s.sat.position.copy(at).addScaledVector(fwd, s.ahead).addScaledVector(right, s.side);
        s.sat.position.y += s.up;
        s.sat.rotation.y = f.t * 0.2 + i;
        s.link.visible = f.sky !== "none";
        s.link.material.color.setHex(f.sky === "rejected" ? ALERT : f.sky === "suspect" ? 0xddb359 : PAPER);
        if (!s.link.visible) return;
        const pts = [s.sat.position.clone()];
        if (f.echo && towersAt.length) {
          // Bounce off the nearest tall tower on this satellite's side.
          let best = null, bd = Infinity;
          for (const tw of towersAt) {
            const v = new T.Vector3(tw.x - at.x, 0, -tw.y - at.z);
            const d = v.lengthSq();
            if (v.dot(right) * s.side > 0 && d < bd && v.dot(fwd) > -10) { bd = d; best = tw; }
          }
          if (best) pts.push(new T.Vector3(best.x, at.y + Math.min(24, best.h * 0.6), -best.y));
        }
        pts.push(top);
        setPoints(s.link, pts);
      });

      noise.visible = f.jam;
      if (f.jam) {
        for (let i = 0; i < noisePos.length; i += 3) {
          const a = Math.random() * Math.PI * 2, r = 10 + Math.random() * 30;
          noisePos[i] = at.x + Math.cos(a) * r;
          noisePos[i + 1] = at.y + Math.random() * 22;
          noisePos[i + 2] = at.z + Math.sin(a) * r;
        }
        noiseGeo.attributes.position.needsUpdate = true;
      }

      grid.position.set(Math.round(at.x / 20) * 20, at.y - 0.6, Math.round(at.z / 20) * 20);

      const narrow = width / height < 1;
      const back = f.inTunnel ? 30 : narrow ? 58 : 44;
      const lift = f.inTunnel ? 9.5 : narrow ? 37 : 23;
      const orbit = f.inTunnel ? 0 : (narrow ? 0 : -8) + pointer * 24;
      wantPos.copy(at).addScaledVector(fwd, -back).addScaledVector(right, orbit);
      wantPos.y += lift;
      wantLook.copy(at).addScaledVector(fwd, f.inTunnel ? 20 : 13);
      wantLook.y += f.inTunnel ? 3 : 4;
      const k = camInit ? 1 - Math.exp(-(f.dt || 0.016) * 3.2) : 1;
      camPos.lerp(wantPos, k);
      camLook.lerp(wantLook, k);
      camInit = true;
      // Height follows the road without lag, so the camera never ends up under it.
      camPos.y = Math.max(camPos.y, at.y + 8);
      camera.position.copy(camPos);
      camera.lookAt(camLook);
      renderer.render(scene, camera);
    }

    return { load, draw, reset() { camInit = false; } };
  }

  window.GZScene = { create };
})();
