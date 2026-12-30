"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { DEMO } = require("./dom.js");
const { openPage, ATTACKS } = require("./page.js");

const scrub = async (page, t) => {
  await page.$("scrub").fire("input", { target: { value: String(t) } });
  page.frame(0);
};
const pressed = (page, id) => page.$(id).getAttribute("aria-pressed");

test("the page starts with a running engine and enabled controls", async () => {
  const page = await openPage();
  assert.equal(page.$("controls").disabled, false);
  assert.equal(page.$("stageMsg").hidden, false);
  assert.match(page.$("stageMsg").textContent, /3D view did not load/);
  assert.match(page.$("tick").textContent, /^[1-9]\d*$/);
  assert.equal(page.$("timeEnd").textContent, "110 s");
  assert.equal(page.$("stateVal").textContent, "Nominal");
  assert.equal(page.benchRow.children[1].children[0].children[0].style.width, "100%");
  assert.deepEqual(page.sample.children.filter((n) => n.className === "c").map((n) => n.textContent), ["# comment"]);
});

// Regression: the page did not say why the engine was missing and left the controls active.
for (const [name, options, reason] of [
  ["a missing file", { fetch: async () => ({ ok: false, status: 404 }) }, /Run \.\/demo\/build\.sh/],
  ["a server error", { fetch: async () => ({ ok: false, status: 500 }) }, /HTTP 500/],
  ["a failed download", { fetch: async () => { throw new Error("offline"); } }, /The download failed/],
  ["no WebAssembly", { webAssembly: undefined }, /WebAssembly switched off/]
]) {
  test(`${name} is explained and the controls are disabled`, async () => {
    const page = await openPage(options);
    assert.match(page.$("stageMsg").textContent, reason);
    assert.equal(page.$("controls").disabled, true);
    assert.equal(page.$("scrub").disabled, true);
    assert.ok(page.attacks.every((b) => b.disabled));
  });
}

// Regression: the panel said that all was clear while GNSS was lost or refused.
test("every state of the replay lab is explained", async () => {
  const page = await openPage({ reducedMotion: true });
  await scrub(page, 50);
  assert.equal(page.$("stateVal").textContent, "JammedDenied");
  assert.match(page.$("stateNote").textContent, /No usable GPS/);
  assert.match(page.$("hud").textContent, /no GPS signal/);
  page.$("scenario").value = "teleport";
  await page.$("scenario").fire("change");
  await scrub(page, 40);
  assert.equal(page.$("stateVal").textContent, "ConfirmedSpoof");
  assert.match(page.$("stateNote").textContent, /rejected as spoofed/);
  assert.match(page.$("hud").textContent, /km off the map/);
  assert.ok(page.$("flags").children.length > 0);
  page.$("scenario").value = "jammer";
  await page.$("scenario").fire("change");
  await scrub(page, 30);
  assert.match(page.$("hud").textContent, /GPS jammed/);
});

// Regression: state changes were silent and buttons did not say whether they were on.
test("state changes are announced and injection buttons are exposed as pressed", async () => {
  const page = await openPage({ reducedMotion: true });
  page.$("scenario").value = "highway";
  await page.$("scenario").fire("change");
  await scrub(page, 10);
  assert.equal(pressed(page, "injDrop"), "false");
  page.$("injDrop").textContent = "Cut the signal";
  await page.$("injDrop").fire("click");
  assert.equal(pressed(page, "injDrop"), "true");
  assert.equal(page.$("live").textContent, "Cut the signal: on from 11 s");
  assert.match(page.$("hud").textContent, /injected: signal cut from 11 s/);
  await scrub(page, 30);
  assert.match(page.$("live").textContent, /30 s: JammedDenied/);
  assert.match(page.$("scenarioNote").textContent, /You injected a fault/);
  assert.equal(page.$("scrub").getAttribute("aria-valuetext"), "30 seconds, JammedDenied");
});

// Regression: an injection used to change seconds that had already been shown.
test("injecting after scrubbing back keeps the seconds already shown", async () => {
  const page = await openPage({ reducedMotion: true });
  page.$("scenario").value = "highway";
  await page.$("scenario").fire("change");
  await scrub(page, 40);
  await scrub(page, 10);
  const before = page.$("errVal").textContent;
  await page.$("injTeleport").fire("click");
  await page.$("injRamp").fire("click");
  assert.equal(pressed(page, "injTeleport"), "false");
  assert.equal(pressed(page, "injRamp"), "true");
  await page.$("injTeleport").fire("click");
  assert.equal(pressed(page, "injRamp"), "false");
  assert.equal(page.$("errVal").textContent, before);
  await scrub(page, 40);
  assert.match(page.$("hud").textContent, /km off the map/);
});

test("a finished run refuses injections and can be replayed", async () => {
  const page = await openPage({ reducedMotion: true });
  await scrub(page, 500);
  assert.equal(page.$("play").textContent, "Replay");
  // Regression: the last second showed the time of the whole step as the tick time.
  assert.doesNotMatch(page.$("hud").textContent, /per tick/);
  await page.$("injDrop").fire("click");
  assert.match(page.$("hud").textContent, /This run is over/);
  await page.$("play").fire("click");
  assert.equal(page.$("timeNow").textContent, "0 s");
  assert.equal(page.$("play").textContent, "Pause");
  page.frame(1000);
  page.frame(1300);
  assert.equal(page.$("timeNow").textContent, "2 s");
  await page.$("play").fire("click");
  assert.equal(page.$("play").textContent, "Play");
  await page.$("play").fire("click");
  await page.$("play").fire("click");
  await page.$("reset").fire("click");
  assert.equal(page.$("timeNow").textContent, "0 s");
});

// Regression: the error ring was clipped to a size that did not match the stated radius.
test("the error ring is drawn to scale, and marked when it has to be enlarged", async () => {
  const page = await openPage({ reducedMotion: true });
  page.$("map").clientWidth = 200; // a small map, where a few metres are only a few pixels
  await scrub(page, 0);
  const radius = () => page.drawn.calls.filter((c) => c[0] === "arc" && c[3] !== 7 && c[3] !== 2.6 && c[3] !== 3.2).at(-1)[3];
  assert.equal(page.$("ringHint").hidden, false);
  assert.equal(radius(), 9);
  page.drawn.calls.length = 0;
  await scrub(page, 80);
  assert.equal(page.$("ringHint").hidden, true);
  assert.ok(radius() > 9, "the ring grows with the outage");
});

test("the map is not drawn while it has no size", async () => {
  const page = await openPage({ reducedMotion: true });
  page.$("map").clientWidth = 0;
  page.drawn.calls.length = 0;
  await scrub(page, 5);
  assert.equal(page.drawn.calls.length, 0);
});

test("the lab starts when it is first seen and the table of checks is filled", async () => {
  const page = await openPage();
  page.reveal(page.$("map"));
  assert.equal(page.$("play").textContent, "Pause");
  page.reveal(page.$("checks"));
  for (let i = 0; i < 200 && !/Run just now/.test(page.$("matrixStatus").textContent); i++) {
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  assert.match(page.$("matrixStatus").textContent, /Run just now/);
  assert.equal(page.foot.children[1].textContent, "Spoof");
  assert.equal(page.foot.children[3].textContent, "Outage");
  assert.match(page.rows[0].children[1].children[0].textContent, /^\d+ s$/);
});

test("the drive at the top plays, tours the attacks and repeats a chosen one", async () => {
  const page = await openPage();
  const say = () => page.$("say").textContent;
  const shown = () => page.attacks.findIndex((b) => b.getAttribute("aria-pressed") === "true");
  assert.equal(shown(), ATTACKS.indexOf("teleport"));
  const play = (seconds) => {
    let ts = page.clock || 0;
    for (let i = 0; i < seconds * 20; i++) page.frame((ts += 50));
    page.clock = ts;
  };
  play(4);
  assert.match(say(), /Rejected as spoofed|Something is off/);
  assert.match(page.$("gpsFar").textContent, /km away/);
  play(14);
  assert.notEqual(shown(), ATTACKS.indexOf("teleport"));
  for (const kind of ATTACKS) {
    await page.attacks[ATTACKS.indexOf(kind)].fire("click");
    play(8);
    assert.equal(shown(), ATTACKS.indexOf(kind));
    assert.ok(say().length > 0);
  }
  await page.$("heroPause").fire("click");
  assert.equal(page.$("heroPause").textContent, "Play");
  await page.$("heroPause").fire("click");
  page.reveal(page.$("stage"), false);
  page.reveal(page.$("stage"), true);
  page.document.hidden = true;
  await page.document.fire("visibilitychange");
  page.document.hidden = false;
  await page.document.fire("visibilitychange");
});

// Regression: the page could not be used with the keyboard alone.
test("the code tabs follow the arrow keys and Escape closes the menu", async () => {
  const page = await openPage({ reducedMotion: true });
  await page.tabs[0].fire("keydown", { key: "ArrowLeft" });
  assert.equal(page.tabs[2].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[2].focused, true);
  assert.equal(page.$("code-c").hidden, false);
  assert.equal(page.tabs[0].tabIndex, -1);
  await page.tabs[2].fire("keydown", { key: "ArrowRight" });
  assert.equal(page.tabs[0].getAttribute("aria-selected"), "true");
  await page.tabs[0].fire("keydown", { key: "a" });
  await page.tabs[1].fire("click");
  assert.equal(page.tabs[1].getAttribute("aria-selected"), "true");

  await page.$("menu").fire("click");
  assert.equal(page.$("menu").getAttribute("aria-expanded"), "true");
  await page.document.fire("keydown", { key: "Escape" });
  assert.equal(page.$("menu").getAttribute("aria-expanded"), "false");
  await page.$("menu").fire("click");
  await page.$("navLinks").fire("click", { target: { tagName: "A" } });
  assert.equal(page.$("menu").getAttribute("aria-expanded"), "false");
  await page.$("fool").fire("click");
  assert.equal(page.attacks[0].focused, true);
});

// Regression: Escape closed the mobile menu but left focus on a link that was now hidden.
test("Escape from a navigation link returns focus to the Menu button", async () => {
  const page = await openPage({ reducedMotion: true });
  const link = page.document.createElement("a");
  page.$("navLinks").append(link);
  await page.$("menu").fire("click");
  await page.document.fire("keydown", { key: "Escape", target: link });
  assert.equal(page.$("menu").getAttribute("aria-expanded"), "false");
  assert.equal(page.$("menu").focused === true, true);
  // With the menu closed, Escape leaves focus on the control that has it.
  const other = page.$("fool");
  page.$("menu").focused = false;
  other.focused = true;
  await page.document.fire("keydown", { key: "Escape", target: other });
  assert.notEqual(page.$("menu").focused, true);
  assert.equal(other.focused, true);
});

test("code is copied, or selected where the clipboard is refused", async () => {
  const page = await openPage({ reducedMotion: true });
  await page.copy.fire("click");
  assert.deepEqual(page.clipboard, ["cargo run"]);
  assert.equal(page.copy.textContent, "Copied");
  await page.$("copyTab").fire("click");
  assert.equal(page.clipboard.length, 2);
  globalThis.navigator.clipboard.writeText = async () => { throw new Error("denied"); };
  const second = await openPage({ reducedMotion: true });
  globalThis.navigator.clipboard.writeText = async () => { throw new Error("denied"); };
  await second.copy.fire("click");
  assert.equal(second.copy.textContent, "Selected");
  assert.equal(second.selected.length, 1);
});

// Regression: the page had no content security policy.
test("the page and the host headers state the same content security policy", () => {
  const html = fs.readFileSync(path.join(DEMO, "index.html"), "utf8");
  const headers = fs.readFileSync(path.join(DEMO, "_headers"), "utf8");
  const inPage = html.match(/http-equiv="Content-Security-Policy" content="([^"]+)"/)[1];
  const atHost = headers.match(/Content-Security-Policy: (.+)/)[1];
  assert.equal(atHost, `${inPage}; frame-ancestors 'none'`);
  assert.match(inPage, /default-src 'none'; script-src 'self' 'wasm-unsafe-eval';/);
});

test("Home and End jump to the first and last code tab", async () => {
  const page = await openPage({ reducedMotion: true });
  await page.tabs[0].fire("keydown", { key: "End" });
  assert.equal(page.tabs[2].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[2].focused, true);
  assert.equal(page.$("code-c").hidden, false);
  assert.equal(page.tabs[2].tabIndex, 0);
  assert.equal(page.tabs[0].tabIndex, -1);
  await page.tabs[2].fire("keydown", { key: "Home" });
  assert.equal(page.tabs[0].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[0].focused, true);
  assert.equal(page.tabs[2].getAttribute("aria-selected"), "false");
});

test("Home and End work from the Rust tab, and Left wraps from the first tab", async () => {
  const page = await openPage({ reducedMotion: true });
  await page.tabs[1].fire("click");
  await page.tabs[1].fire("keydown", { key: "ArrowLeft" });
  assert.equal(page.tabs[0].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[0].focused, true);
  assert.equal(page.$("code-start").hidden, false);
  assert.equal(page.$("code-rust").hidden, true);
  assert.equal(page.tabs[0].tabIndex, 0);
  assert.equal(page.tabs[1].tabIndex, -1);
  await page.tabs[0].fire("keydown", { key: "End" });
  assert.equal(page.tabs[2].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[2].focused, true);
  assert.equal(page.$("code-c").hidden, false);
  assert.equal(page.$("code-start").hidden, true);
  assert.equal(page.tabs[2].tabIndex, 0);
  assert.equal(page.tabs[0].tabIndex, -1);
  await page.tabs[2].fire("keydown", { key: "Home" });
  assert.equal(page.tabs[0].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[0].focused, true);
  assert.equal(page.$("code-start").hidden, false);
  assert.equal(page.$("code-c").hidden, true);
  assert.equal(page.tabs[0].tabIndex, 0);
  assert.equal(page.tabs[2].tabIndex, -1);
  await page.tabs[0].fire("keydown", { key: "ArrowLeft" });
  assert.equal(page.tabs[2].getAttribute("aria-selected"), "true");
  assert.equal(page.tabs[2].focused, true);
  assert.equal(page.$("code-c").hidden, false);
});

// Regression: Ctrl+End, Alt+Left and similar browser shortcuts were taken over by the code tabs.
test("modified keys do not switch the code tabs", async () => {
  const page = await openPage({ reducedMotion: true });
  await page.tabs[0].fire("click");
  for (const event of [
    { key: "End", ctrlKey: true },
    { key: "Home", ctrlKey: true },
    { key: "ArrowLeft", altKey: true },
    { key: "ArrowRight", metaKey: true },
    { key: "End", shiftKey: true },
  ]) {
    let prevented = false;
    await page.tabs[0].fire("keydown", { ...event, preventDefault() { prevented = true; } });
    assert.equal(prevented, false, JSON.stringify(event));
    assert.equal(page.tabs[0].getAttribute("aria-selected"), "true", JSON.stringify(event));
    assert.notEqual(page.tabs[2].focused, true, JSON.stringify(event));
    assert.equal(page.tabs[2].getAttribute("aria-selected"), "false", JSON.stringify(event));
    assert.equal(page.$("code-start").hidden, false, JSON.stringify(event));
  }
});

// Regression: the map had no text alternative, the tables could not be scrolled from the keyboard
// and there was no way past the navigation.
test("the map is described, wide tables take focus and the navigation can be skipped", () => {
  const html = fs.readFileSync(path.join(DEMO, "index.html"), "utf8");
  assert.match(html, /<canvas id="map" role="img" aria-label="[^"]{40,}"/);
  assert.match(html, /<a class="skip" href="#main">/);
  const scrolling = html.match(/<div class="scroll"[^>]*>/g);
  assert.ok(scrolling.length >= 2);
  for (const tag of scrolling) assert.match(tag, /tabindex="0" role="region" aria-label="/);
});

// Regression: a second click while "Copied" was shown left the button labelled that way.
test("the copy button gets its label back after two quick clicks", async (t) => {
  const page = await openPage({ reducedMotion: true });
  t.mock.timers.enable({ apis: ["setTimeout"] });
  await page.copy.fire("click");
  await page.copy.fire("click");
  t.mock.timers.tick(1800);
  assert.equal(page.copy.textContent, "Copy");
});
