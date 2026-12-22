// TEST HARNESS ONLY — the scripted human.
//
// This file is NOT part of the product. It drives the real static interface
// (ui/crucible-ui/ui), served by tools/e2e/bridge.py and connected to the real
// engine host, through a real Chromium browser, with no person in the loop.
//
// It can be used in two ways:
//   * `node walk.mjs <baseUrl> <configPath> <screenshotsDir> <resultFile>` —
//     launches the browser, records the video and executes the walk;
//   * imported: `import { walk } from "./walk.mjs"; await walk(page, opts);`
//     for another Playwright runner that owns the page and its recording.
//
// The walk is a faithful transcription of the scripted human of A_control:
//   New study → wizard → register → frozen copy → start run → freeze the design →
//   register sites → open the run → the twelve steps of "What to do now"
//   (design change DC-A-01 approved by the Supervisor in the Design changes
//   card and applied through the Method console right after the first
//   gate.plan, then the plan proposed again; every required evidence item
//   acknowledged in the card before sign-off 1 signs the plan; after sign-off
//   1 the two column decisions of the scripted human — DM.DTHFL and
//   QS.QSDAT — are recorded through the Decisions screen; the cutover form
//   is filled with the declarations of the host test and marked GO) →
//   Close act: external sign-off (sponsor_qa, UAT-SAMPLING-0001, the path of
//   a real document whose BLAKE3 the host computes), signed twice → the
//   project is CLOSED.
//
// Every wait is on a real change of state of the interface (the answer of the
// bridge and the re-rendered screen: the advice card, the state box, the
// persistent work band), never a fixed long sleep. If the host refuses an act,
// the error panel is captured (a screenshot plus its full text with reason and
// detail) and the act is retried once; if it is refused again the walk stops.
//
// It also writes the product-guide screenshots under <work>/guide/ (viewport
// 1440x900, deviceScaleFactor 2, light theme, Guided mode unless the name says
// otherwise) and <work>/guide/shots.json with the CSS-pixel rectangle of the
// act button visible in the capture (or null).

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const DEFAULT_TOOLS_DIR =
  process.env.CRUCIBLE_E2E_TOOLS || path.join(os.tmpdir(), "crucible-e2e-tools");
const DEFAULT_WORK_DIR =
  process.env.CRUCIBLE_E2E_WORK || path.join(os.tmpdir(), "crucible-e2e");

const BROWSER_CANDIDATES = [
  process.env.CRUCIBLE_E2E_BROWSER,
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
].filter(Boolean);

// Generous: GATE 3, GATE 4 and the rehearsal take minutes on a large study.
const STEP_TIMEOUT_MS = Number(process.env.CRUCIBLE_E2E_STEP_TIMEOUT_MS || 30 * 60 * 1000);
const FAST_TIMEOUT_MS = Number(process.env.CRUCIBLE_E2E_FAST_TIMEOUT_MS || 2 * 60 * 1000);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export class StepRefused extends Error {
  constructor({ screen, method, message, dom, answer, full }) {
    super(`The host refused "${method}" on "${screen}": ${message}`);
    this.name = "StepRefused";
    this.screen = screen;
    this.method = method;
    this.message = message;
    this.dom = dom;
    this.answer = answer;
    this.full = full;
  }
}

// The column decisions of the scripted human of A_control (docs/25 §3.6):
// the columns triaged REDUNDANT by a rule the engine cannot evaluate, which
// crates/crucible-engine/tests/test_run_from_host.rs records with
// record_decisions_after_signoff1. Here they are recorded through the
// Decisions screen, as a Supervisor would.
const COLUMN_DECISIONS = [
  { dataset: "DM", column: "DTHFL", reason_code: "NO_TARGET_ITEM", triage: "REDUNDANT", source_outcome: "NO_INFORMATION", action: "INTENTIONAL_DROP" },
  { dataset: "QS", column: "QSDAT", reason_code: "NO_TARGET_ITEM", triage: "REDUNDANT", source_outcome: "NO_INFORMATION", action: "INTENTIONAL_DROP" },
];

/** The scripted human. `page` is a Playwright Page already opened by the caller. */
export async function walk(page, opts) {
  const pid = opts.pid || "prj_a-control";
  const baseUrl = opts.baseUrl.replace(/\/+$/, "");
  const configPath = opts.configPath;
  const screenshotsDir = opts.screenshotsDir;
  const workDir = opts.workDir || path.dirname(opts.resultFile || "") || DEFAULT_WORK_DIR;
  const guideDir = opts.guideDir || path.join(workDir, "guide");
  const log = opts.log || ((line) => console.log(`[walk] ${line}`));
  const report = opts.report || {};
  const shots = Array.isArray(report.shots) ? report.shots : (report.shots = []);
  const timeline = Array.isArray(report.timeline) ? report.timeline : (report.timeline = []);
  const timings = Array.isArray(report.timings) ? report.timings : (report.timings = []);
  const incidents = Array.isArray(report.incidents) ? report.incidents : (report.incidents = []);
  const guideShots = report.guideShots || (report.guideShots = {});
  const acts = report.acts || (report.acts = []);
  const waits = report.waits || (report.waits = []);
  const guidedSteps = report.guidedSteps || (report.guidedSteps = []);
  const videoStartEpochMs = opts.videoStartEpochMs || report.videoStartEpochMs || Date.now();
  report.videoStartEpochMs = videoStartEpochMs;
  const forbiddenTokens = (() => {
    try {
      const raw = JSON.parse(process.env.CRUCIBLE_E2E_FORBIDDEN_IDENTITY || "[]");
      if (Array.isArray(raw)) {
        return [...new Set(raw.filter((x) => typeof x === "string" && x.trim().length >= 4))];
      }
    } catch {
      /* no verification tokens configured */
    }
    return [];
  })();
  const identityLeaks = report.identityLeaks || (report.identityLeaks = []);
  const identityChecked = report.identityChecked || (report.identityChecked = { captures: 0, tokens: forbiddenTokens.length });
  const guideDirFinal = path.isAbsolute(guideDir) ? guideDir : path.resolve(workDir, guideDir);
  const screenTextFile = path.join(guideDirFinal, "screen-text.json");
  let screenText = {};
  try {
    if (fs.existsSync(screenTextFile)) screenText = JSON.parse(fs.readFileSync(screenTextFile, "utf8")) || {};
  } catch {
    screenText = {};
  }
  fs.mkdirSync(screenshotsDir, { recursive: true });
  fs.mkdirSync(guideDirFinal, { recursive: true });
  const shotsJsonPath = path.join(guideDirFinal, "shots.json");
  report.guide = { dir: guideDirFinal, shotsJson: shotsJsonPath };
  // A resumed run keeps the captures of the earlier run: their entries are
  // read back from shots.json for files that are still on disk.
  if (fs.existsSync(shotsJsonPath)) {
    try {
      const previous = JSON.parse(fs.readFileSync(shotsJsonPath, "utf8")) || {};
      for (const [name, rect] of Object.entries(previous)) {
        if (!(name in guideShots) && fs.existsSync(path.join(guideDirFinal, name))) {
          guideShots[name] = rect === undefined ? null : rect;
        }
      }
    } catch {
      /* a broken shots.json is written again below */
    }
  }

  function writeShotsJson() {
    fs.writeFileSync(shotsJsonPath, JSON.stringify(guideShots, null, 2), "utf8");
  }
  writeShotsJson();

  function beginAct(title, method, label) {
    const act = {
      title: title || label || method || "act",
      method: method || "",
      label: label || title || method || "act",
      startMs: Date.now(),
      endMs: null,
    };
    acts.push(act);
    return act;
  }

  function endAct(act) {
    if (act && act.endMs === null) act.endMs = Date.now();
  }

  async function waitNoToast(timeoutMs = 8500) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      try {
        const hidden = await page.evaluate(() => {
          const toast = document.getElementById("toast");
          return !toast || toast.hidden;
        });
        if (hidden) return;
      } catch {
        return;
      }
      await sleep(200);
    }
  }

  async function checkIdentity(captureName) {
    if (!forbiddenTokens.length) return;
    identityChecked.captures += 1;
    let texts;
    try {
      texts = await page.evaluate(() => ({
        visible: document.body ? document.body.innerText || "" : "",
        text: document.documentElement ? document.documentElement.textContent || "" : "",
        html: document.documentElement ? document.documentElement.outerHTML || "" : "",
      }));
    } catch {
      return;
    }
    const haystacks = {
      visible: texts.visible.toLowerCase(),
      text: texts.text.toLowerCase(),
      html: texts.html.toLowerCase(),
    };
    for (const token of forbiddenTokens) {
      const needle = token.toLowerCase();
      for (const [scope, hay] of Object.entries(haystacks)) {
        if (hay.includes(needle)) {
          identityLeaks.push({ capture: captureName, token, scope });
          note(`IDENTITY LEAK in ${captureName} (${scope}): forbidden identity token found`);
        }
      }
    }
  }

  function recordTiming(label, method, startedMs, extra = {}) {
    const seconds = Math.round((Date.now() - startedMs) / 10) / 100;
    timings.push({ label, method, seconds, ...extra });
    note(`timing ${method}: ${seconds} s (${label})`);
  }

  let shotCounter = 0;
  async function shot(name) {
    await waitNoToast();
    await checkIdentity(String(name));
    shotCounter += 1;
    const base = String(name).replace(/\.png$/i, "");
    const file = path.join(screenshotsDir, `${String(shotCounter).padStart(2, "0")}-${base}.png`);
    await page.screenshot({ path: file, fullPage: true });
    shots.push(file);
    return file;
  }

  function note(text) {
    timeline.push({ at: new Date().toISOString(), text });
    log(text);
  }

  // ---- Guide screenshots (<work>/guide/*.png + shots.json) ----------------

  async function guideShot(name, options = {}) {
    await waitNoToast();
    await checkIdentity(name);
    const wantButton = options.button === true;
    const selectors = Array.isArray(options.selectors) ? options.selectors : [];
    await page
      .evaluate(() => {
        const main = document.getElementById("main");
        if (main) main.scrollTop = 0;
        const side = document.getElementById("side");
        if (side) side.scrollTop = 0;
        window.scrollTo(0, 0);
      })
      .catch(() => {});
    await sleep(150);
    let rect = null;
    if (wantButton || selectors.length) {
      rect = await page.evaluate(
        ({ wantActButton, wantedSelectors }) => {
          const round = (v) => Math.round(v * 100) / 100;
          const visibleRect = (el) => {
            if (!el) return null;
            const style = window.getComputedStyle(el);
            if (style.display === "none" || style.visibility === "hidden") return null;
            const r = el.getBoundingClientRect();
            if (r.width <= 0 || r.height <= 0) return null;
            if (r.bottom <= 0 || r.top >= window.innerHeight || r.right <= 0 || r.left >= window.innerWidth) return null;
            return { x: round(r.x), y: round(r.y), width: round(r.width), height: round(r.height) };
          };
          for (const selector of wantedSelectors) {
            for (const el of document.querySelectorAll(selector)) {
              const r = visibleRect(el);
              if (r) return r;
            }
          }
          if (wantActButton) {
            const cards = [...document.querySelectorAll('section.advice[aria-label="What to do now"]')];
            for (const card of cards) {
              for (const button of card.querySelectorAll("[data-act-button]")) {
                const r = visibleRect(button);
                if (r) return r;
              }
            }
          }
          return null;
        },
        { wantActButton: wantButton, wantedSelectors: selectors }
      );
    }
    const file = path.join(guideDirFinal, name);
    await page.screenshot({ path: file, fullPage: false });
    guideShots[name] = rect;
    writeShotsJson();
    const visible = await page.evaluate(() => (document.body ? document.body.innerText || "" : "")).catch(() => "");
    screenText[name] = visible;
    try {
      fs.writeFileSync(screenTextFile, JSON.stringify(screenText, null, 2), "utf8");
    } catch {
      /* the visible text record is best effort */
    }
    note(`guide shot ${name} (rect ${rect ? JSON.stringify(rect) : "null"})`);
    return file;
  }

  // ---- The answers of the bridge (the Tauri `invoke` calls) --------------

  const invocations = [];
  let listening = true;
  page.on("response", (response) => {
    if (!listening) return;
    if (!response.url().endsWith("/__invoke")) return;
    const request = response.request();
    let payload = {};
    try {
      payload = JSON.parse(request.postData() || "{}");
    } catch {
      return;
    }
    response
      .json()
      .then((answer) => {
        invocations.push({
          cmd: payload.cmd,
          method: payload.args && payload.args.method,
          args: payload.args || {},
          answer,
          at: Date.now(),
        });
      })
      .catch(() => {});
  });

  async function bandState() {
    try {
      return await page.evaluate(() => {
        const band = document.getElementById("work-band");
        const label = document.getElementById("work-label");
        const timer = document.getElementById("work-timer");
        return {
          visible: !!(band && !band.hidden),
          label: label ? label.textContent.trim() : "",
          timer: timer ? timer.textContent.trim() : "",
        };
      });
    } catch {
      return { visible: false, label: "", timer: "" };
    }
  }

  async function waitForInvocation(method, beforeCount, timeoutMs, label, options = {}) {
    const deadline = Date.now() + timeoutMs;
    const wantBand = options.band === true;
    const bandMinSeconds = options.bandMinSeconds || 2;
    let bandCaptured = !wantBand || guideShots["working-band.png"] !== undefined;
    let bandStartMs = null;
    let bandLastMs = null;
    const flushBand = () => {
      if (bandStartMs !== null && bandLastMs !== null && bandLastMs - bandStartMs >= 500) {
        waits.push({
          title: options.title || label,
          label,
          method,
          startMs: bandStartMs,
          endMs: bandLastMs,
        });
      }
      bandStartMs = null;
      bandLastMs = null;
    };
    while (Date.now() < deadline) {
      const hit = invocations
        .slice(beforeCount)
        .find((entry) => entry.cmd === "call" && entry.method === method);
      if (hit) {
        flushBand();
        return hit;
      }
      const band = await bandState();
      const now = Date.now();
      if (band.visible) {
        if (bandStartMs === null) bandStartMs = now;
        bandLastMs = now;
      } else if (bandStartMs !== null) {
        flushBand();
      }
      if (!bandCaptured) {
        let seconds = -1;
        const match = /^(\d\d):(\d\d)$/.exec(band.timer || "");
        if (match) seconds = Number(match[1]) * 60 + Number(match[2]);
        if (band.visible && seconds >= bandMinSeconds) {
          await sleep(150);
          await guideShot("working-band.png", { button: false });
          note(`working band captured during ${method}: "${band.label}" ${band.timer}`);
          bandCaptured = true;
          continue;
        }
      }
      await sleep(100);
    }
    flushBand();
    throw new Error(
      `Timed out after ${timeoutMs} ms waiting for the host answer to ${method} (${label})`
    );
  }

  async function waitForDom(fn, description, timeoutMs = FAST_TIMEOUT_MS, arg = undefined) {
    const deadline = Date.now() + timeoutMs;
    let last = null;
    while (Date.now() < deadline) {
      try {
        last = await page.evaluate(fn, arg);
      } catch (err) {
        last = { ok: false, error: String(err) };
      }
      if (last && last.ok) return last;
      await sleep(150);
    }
    // The interface keeps the last method asked of the host on
    // window.__lastHostMethod (ui/js/app.js and ui/js/transport.js): a
    // timeout says which call the screen was waiting for.
    let lastHostMethod = "";
    try {
      lastHostMethod = await page.evaluate(() =>
        typeof window.__lastHostMethod === "string" ? window.__lastHostMethod : ""
      );
    } catch {
      /* the page may already be gone */
    }
    throw new Error(
      `Timed out after ${timeoutMs} ms waiting for ${description}; last=${JSON.stringify(last)}` +
        (lastHostMethod ? `; last host method=${lastHostMethod}` : "")
    );
  }

  async function waitIdle(timeoutMs = FAST_TIMEOUT_MS, label = "idle") {
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const dialog = document.getElementById("confirm");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !(dialog && dialog.open),
        };
      },
      `the interface idle (${label})`,
      timeoutMs
    );
  }

  // ---- The confirm dialog of the interface --------------------------------

  async function waitForDialog(expectedTitle, timeoutMs = 20000) {
    await waitForDom(
      (title) => {
        const dialog = document.getElementById("confirm");
        if (!dialog || !dialog.open) return { ok: false, open: false };
        const h2 = dialog.querySelector("form h2");
        if (!h2) return { ok: false, open: true };
        const text = h2.textContent.trim();
        return { ok: !title || text === title, open: true, title: text };
      },
      `the confirm dialog "${expectedTitle}"`,
      timeoutMs,
      expectedTitle
    );
  }

  async function clickConfirm() {
    const before = invocations.length;
    await page.locator('#confirm form button[type="submit"]').click();
    return before;
  }

  // ---- The persistent error panel (errors.js) -----------------------------

  async function collectDisplayedFailure() {
    const deadline = Date.now() + 8000;
    let info = null;
    while (Date.now() < deadline) {
      info = await page.evaluate(() => {
        const clean = (s) => String(s || "").replace(/\s+/g, " ").trim();
        const panels = [...document.querySelectorAll(".error-panel")].map((el) => ({
          kind: el.dataset.kind || "",
          code: el.dataset.code || "",
          role: el.getAttribute("role") || "",
          title: clean((el.querySelector(".error-title") || {}).textContent),
          causes: [...el.querySelectorAll(".error-cause")].map((x) => clean(x.textContent)),
          failed: [...el.querySelectorAll(".failed-list li")].map((x) => clean(x.textContent)),
          failedTitle: clean((el.querySelector(".failed-title") || {}).textContent),
          next: clean((el.querySelector(".error-next") || {}).textContent),
          technical: [...el.querySelectorAll("details.tech-detail")].map((d) => ({
            summary: clean((d.querySelector("summary") || {}).textContent),
            open: !!d.open,
            text: clean(d.textContent),
          })),
          text: clean(el.textContent),
          innerText: clean(el.innerText),
        }));
        const boxes = [...document.querySelectorAll(".state-box")]
          .filter((el) => ["error", "locked"].includes(el.dataset.state))
          .map((el) => {
            const strong = el.querySelector("strong");
            const p = el.querySelector("p");
            return {
              state: el.dataset.state,
              title: clean(strong ? strong.textContent : ""),
              message: clean(p ? p.textContent : ""),
              text: clean(el.textContent),
            };
          });
        const toastEl = document.getElementById("toast");
        const toast =
          toastEl && !toastEl.hidden
            ? { tone: toastEl.dataset.tone || "", text: clean(toastEl.textContent) }
            : null;
        const consoleOutput = clean(
          [...document.querySelectorAll("main pre.raw")].map((p) => p.textContent).join("\n")
        );
        return { panels, boxes, toast, consoleOutput };
      });
      const badToast = info.toast && info.toast.tone === "bad";
      if (info.panels.length || info.boxes.length || badToast) break;
      await sleep(150);
    }
    return info;
  }

  function failureText(dom, hit) {
    const panel = dom && dom.panels && dom.panels.length ? dom.panels[dom.panels.length - 1] : null;
    const box = dom && dom.boxes && dom.boxes.length ? dom.boxes[dom.boxes.length - 1] : null;
    const toast = dom && dom.toast && dom.toast.tone === "bad" ? dom.toast : null;
    const answer = (hit && hit.answer) || {};
    const parts = [];
    if (panel) {
      if (panel.title) parts.push(panel.title);
      for (const cause of panel.causes || []) parts.push(cause);
      for (const item of panel.failed || []) parts.push(item);
      if (panel.next) parts.push(panel.next);
    }
    if (!parts.length && box) parts.push(box.message || box.text);
    if (!parts.length && toast) parts.push(toast.text);
    if (!parts.length && dom && dom.consoleOutput) parts.push(dom.consoleOutput);
    if (!parts.length) parts.push(answer.message || "refused without a message");
    return parts.join(" | ");
  }

  async function captureRefusal({ screen, method, hit, extraShotName, dom: givenDom }) {
    const dom = givenDom || (await collectDisplayedFailure());
    const answer = (hit && hit.answer) || {};
    const panel = dom && dom.panels && dom.panels.length ? dom.panels[dom.panels.length - 1] : null;
    const message = failureText(dom, hit);
    const full = {
      kind: answer.kind || null,
      message: answer.message || null,
      reason: answer.reason !== undefined ? answer.reason : null,
      reason_code: answer.reason_code !== undefined ? answer.reason_code : null,
      detail: answer.detail !== undefined ? answer.detail : null,
      failed: answer.failed !== undefined ? answer.failed : null,
      code: answer.code !== undefined ? answer.code : null,
      exit_code: answer.exit_code !== undefined ? answer.exit_code : null,
      panel: panel
        ? {
            kind: panel.kind,
            code: panel.code,
            title: panel.title,
            causes: panel.causes,
            failed: panel.failed,
            next: panel.next,
            technical: panel.technical,
            text: panel.innerText || panel.text,
            textContent: panel.text,
          }
        : null,
      boxes: dom ? dom.boxes : [],
      toast: dom ? dom.toast : null,
      consoleOutput: dom ? dom.consoleOutput : "",
      domText: (dom && dom.consoleOutput) || "",
    };
    const file = await shot(extraShotName || `refused-${method}`);
    note(
      `REFUSED by the host on "${screen}" calling ${method}: ${message} ` +
        `[answer=${JSON.stringify(answer)}] [panel=${JSON.stringify(full.panel)}] [shot=${file}]`
    );
    return { message, dom, answer, full, shot: file };
  }

  function refusalRecord(extra) {
    return Object.assign({}, extra);
  }

  async function fillCutover() {
    const values = {
      "#f-freeze_declared_by": "DOM\\jbolado",
      "#f-freeze_reference": "CHG-0001",
      "#f-window_from": "2026-01-01T00:00:00Z",
      "#f-window_to": "2026-01-02T00:00:00Z",
      "#f-measured_records_per_hour": "1000000",
      "#f-measured_api_hours": "1.5",
      "#f-access_control": "study_migration_mode",
      "#f-rollback_criteria": "rollback to A if the readback of GATE 5.5 is not 100 %",
    };
    for (const [selector, value] of Object.entries(values)) {
      await page.locator(selector).fill(value);
    }
    await page.locator('input[name="go"][value="GO"]').check();
  }

  // ---- Advice card ("What to do now") and state helpers --------------------

  async function adviceInfo() {
    return page.evaluate(() => {
      const card = document.querySelector('section.advice[aria-label="What to do now"]');
      if (!card) return null;
      const h2 = card.querySelector("h2");
      const tech = card.querySelector("p.tech.muted");
      const button = card.querySelector("button.primary");
      const band = document.getElementById("work-band");
      return {
        title: h2 ? h2.textContent.trim() : "",
        tech: tech ? tech.textContent.trim() : "",
        buttonText: button ? button.textContent.trim() : "",
        buttonDisabled: button ? button.disabled : null,
        busy: document.getElementById("main").getAttribute("aria-busy") === "true",
        bandHidden: !band || band.hidden,
        dialogOpen: !!document.getElementById("confirm").open,
      };
    });
  }

  async function waitAdvice(expectedTitle, timeoutMs, label) {
    const deadline = Date.now() + timeoutMs;
    let last = null;
    while (Date.now() < deadline) {
      try {
        last = await adviceInfo();
      } catch (err) {
        last = { error: String(err) };
      }
      if (
        last &&
        last.title === expectedTitle &&
        (last.buttonDisabled === false || last.buttonDisabled === null) &&
        !last.busy &&
        last.bandHidden &&
        !last.dialogOpen
      ) {
        return last;
      }
      await sleep(150);
    }
    throw new Error(
      `Timed out waiting for the advice card "${expectedTitle}" (${label}); last=${JSON.stringify(last)}`
    );
  }

  async function waitAdviceMethod(method, timeoutMs, label) {
    const deadline = Date.now() + timeoutMs;
    let last = null;
    while (Date.now() < deadline) {
      try {
        last = await adviceInfo();
      } catch (err) {
        last = { error: String(err) };
        await sleep(150);
        continue;
      }
      if (
        last &&
        last.tech.startsWith(`Method ${method} `) &&
        last.buttonDisabled === false &&
        !last.busy &&
        last.bandHidden &&
        !last.dialogOpen
      ) {
        return last;
      }
      await sleep(150);
    }
    throw new Error(
      `Timed out waiting for the advice card of ${method} (${label}); last=${JSON.stringify(last)}`
    );
  }

  async function performAdviceStep({ method, verb, nextTitle, timeoutMs, shotName, cutover, label, guide }) {
    for (let attempt = 1; attempt <= 2; attempt += 1) {
      const card = await waitAdviceMethod(method, FAST_TIMEOUT_MS, label);
      if (card.buttonText !== verb) {
        throw new Error(
          `The advice card of ${method} shows the button "${card.buttonText}", expected "${verb}"`
        );
      }
      const startedMs = Date.now();
      const act = beginAct(label, method, label);
      note(`${label}: pressing "${verb}" (${method})${attempt > 1 ? ` (retry ${attempt})` : ""}`);
      await page.locator('section.advice[aria-label="What to do now"] button.primary').click();
      await waitForDialog(`${verb}?`);
      if (cutover) await fillCutover();
      const before = await clickConfirm();
      const hit = await waitForInvocation(method, before, timeoutMs, label, {
        band: method.startsWith("gate."),
        title: label,
      });
      endAct(act);
      if (hit.answer.kind !== "ready") {
        recordTiming(label, method, startedMs, { refused: true, attempt });
        const suffix = shotName.replace(/\.png$/, "");
        const captured = await captureRefusal({
          screen: label,
          method,
          hit,
          extraShotName: `refused-${suffix}${attempt > 1 ? `-attempt-${attempt}` : ""}`,
        });
        incidents.push(
          refusalRecord({
            screen: label,
            method,
            attempt,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        note(
          `${label}: the host refused the attempt ${attempt}; ${attempt === 1 ? "retrying once" : "stopping"}`
        );
        if (attempt === 1) {
          await sleep(400);
          continue;
        }
        throw new StepRefused({
          screen: label,
          method,
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      await waitAdvice(nextTitle, timeoutMs, label);
      recordTiming(label, method, startedMs, { stage: (hit.answer.result || {}).stage || null });
      await shot(shotName);
      note(`${label}: done (${method} -> ${(hit.answer.result || {}).stage || "ok"})`);
      return hit;
    }
    throw new Error(`unreachable: performAdviceStep ${method}`);
  }

  // Before sign-off 1 the Supervisor acknowledges every date column and every
  // required item the plan requires (evidence.required / evidence.ack), in
  // the Required evidence card of the overview.
  async function acknowledgeRequiredEvidence() {
    const cardInfo = await waitForDom(
      () => {
        const main = document.getElementById("main");
        if (!main || main.getAttribute("aria-busy") === "true") return { ok: false, busy: true };
        const card = main.querySelector("section[data-evidence-review]");
        if (!card) return { ok: false, card: false };
        return { ok: true, buttons: card.querySelectorAll("button[data-evidence-ack]").length };
      },
      "the Required evidence card before sign-off 1",
      STEP_TIMEOUT_MS
    );
    const hits = invocations.filter((entry) => entry.cmd === "call" && entry.method === "evidence.required");
    const requiredHit = hits.length ? hits[hits.length - 1] : await waitForInvocation("evidence.required", 0, STEP_TIMEOUT_MS, "evidence.required", {
      title: "Required evidence before sign-off 1",
    });
    if (requiredHit.answer.kind !== "ready") {
      const captured = await captureRefusal({
        screen: "Required evidence before sign-off 1",
        method: "evidence.required",
        hit: requiredHit,
        extraShotName: "refused-evidence-required",
      });
      throw new StepRefused({
        screen: "Required evidence before sign-off 1",
        method: "evidence.required",
        message: captured.message,
        dom: captured.dom,
        answer: captured.answer,
        full: captured.full,
      });
    }
    const total = cardInfo.buttons;
    note(`required evidence before sign-off 1: ${total} item(s)`);
    let acknowledged = 0;
    for (;;) {
      const next = await waitForDom(
        () => {
          const main = document.getElementById("main");
          if (!main || main.getAttribute("aria-busy") === "true") return { ok: false, busy: true };
          const card = main.querySelector("section[data-evidence-review]");
          if (!card) return { ok: false, card: false };
          const button = card.querySelector("button[data-evidence-ack]:not([disabled])");
          return { ok: true, item: button ? button.dataset.evidenceAck || "" : "", present: card.querySelectorAll("button[data-evidence-ack]").length };
        },
        "the Required evidence card before sign-off 1",
        STEP_TIMEOUT_MS
      );
      if (!next.item) break;
      const item = next.item;
      const startedMs = Date.now();
      const act = beginAct(`Acknowledge required evidence ${item}`, "evidence.ack", `Required evidence — ${item}`);
      note(`acknowledge required evidence ${item} (evidence.ack)`);
      await page.locator('section[data-evidence-review] button[data-evidence-ack]:not([disabled])').first().click();
      await waitForDialog("Acknowledge this evidence?");
      const before = await clickConfirm();
      const hit = await waitForInvocation("evidence.ack", before, FAST_TIMEOUT_MS, `Required evidence — ${item}`, {
        title: `Required evidence — ${item}`,
      });
      endAct(act);
      if (hit.answer.kind !== "ready") {
        recordTiming(`Acknowledge required evidence (${item})`, "evidence.ack", startedMs, { refused: true });
        const captured = await captureRefusal({
          screen: "Required evidence before sign-off 1",
          method: "evidence.ack",
          hit,
          extraShotName: "refused-evidence-ack",
        });
        incidents.push(
          refusalRecord({
            screen: "Required evidence before sign-off 1",
            method: "evidence.ack",
            attempt: 1,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        throw new StepRefused({
          screen: "Required evidence before sign-off 1",
          method: "evidence.ack",
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      recordTiming(`Acknowledge required evidence (${item})`, "evidence.ack", startedMs);
      acknowledged += 1;
      await waitForDom(
        (acked) => {
          const main = document.getElementById("main");
          if (!main || main.getAttribute("aria-busy") === "true") return { ok: false, busy: true };
          const card = main.querySelector("section[data-evidence-review]");
          if (!card) return { ok: false, card: false };
          const button = [...card.querySelectorAll("button[data-evidence-ack]")].find((b) => b.dataset.evidenceAck === acked);
          return { ok: !!button && button.disabled };
        },
        `the acknowledgement of ${item}`,
        STEP_TIMEOUT_MS,
        item
      );
    }
    await waitIdle(FAST_TIMEOUT_MS, "all required evidence acknowledged");
    note(`required evidence acknowledged (${acknowledged} of ${total})`);
  }

  // The A_control column decisions that are not recorded yet, read from the
  // run's decisions document.
  async function missingColumnDecisions() {
    return await page.evaluate(async ({ targetPid, rid, wanted }) => {
      const C = window.CRUCIBLE;
      const answer = await C.api.get("evidence.get", { name: "decisions", project_id: targetPid, run_id: rid });
      const list = answer.ok && answer.result && answer.result.document && Array.isArray(answer.result.document.column_decisions)
        ? answer.result.document.column_decisions : [];
      const has = (dataset, column) => list.some((entry) => entry && entry.dataset === dataset && entry.column === column);
      return wanted.filter((item) => !has(item.dataset, item.column));
    }, {
      targetPid: pid, rid: runId,
      wanted: COLUMN_DECISIONS.map((d) => ({ dataset: d.dataset, column: d.column })),
    });
  }

  // Records the column decisions through the Decisions screen (decide.js): the
  // User opens "A column that is not carried", writes the decision as the
  // engine reads it and confirms; the method is column.decide.
  async function recordColumnDecisionsThroughUi(decisions) {
    if (!decisions.length) {
      note("A_control column decisions already recorded");
      return;
    }
    await clickSideLink("Decisions", `${runHash}/decisions`, "decisions");
    await waitIdle(FAST_TIMEOUT_MS, "decisions screen");
    for (const wanted of decisions) {
      const decision = COLUMN_DECISIONS.find((d) => d.dataset === wanted.dataset && d.column === wanted.column);
      if (!decision) throw new Error(`no scripted column decision for ${wanted.dataset}.${wanted.column}`);
      const label = `${decision.dataset}.${decision.column}`;
      const details = page.locator("details.decide-kind", { hasText: "A column that is not carried" }).first();
      await details.waitFor({ state: "visible", timeout: 15000 });
      if (!(await details.evaluate((el) => el.open))) await details.locator("summary").click();
      const textarea = page.locator("#d-json-column");
      await textarea.waitFor({ state: "visible", timeout: 15000 });
      await textarea.fill(JSON.stringify(decision, null, 2));
      const submit = details.locator('button[type="submit"]');
      await submit.waitFor({ state: "visible", timeout: 15000 });
      const startedMs = Date.now();
      const act = beginAct(`Record column decision ${label}`, "column.decide", `Decisions — column ${label}`);
      note(`record column decision ${label} through the Decisions screen (column.decide)`);
      await submit.click();
      await waitForDialog("Record this decision?");
      const before = await clickConfirm();
      const hit = await waitForInvocation("column.decide", before, FAST_TIMEOUT_MS, `Decisions — column ${label}`, {
        title: `Decisions — column ${label}`,
      });
      endAct(act);
      if (hit.answer.kind !== "ready") {
        recordTiming(`Record column decision ${label}`, "column.decide", startedMs, { refused: true });
        const captured = await captureRefusal({
          screen: `Decisions — column ${label}`,
          method: "column.decide",
          hit,
          extraShotName: `refused-column-decide-${label.replace(/\W+/g, "-").toLowerCase()}`,
        });
        incidents.push(
          refusalRecord({
            screen: `Decisions — column ${label}`,
            method: "column.decide",
            attempt: 1,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        throw new StepRefused({
          screen: `Decisions — column ${label}`,
          method: "column.decide",
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      recordTiming(`Record column decision ${label}`, "column.decide", startedMs);
      await waitForDom(
        (args) => {
          const main = document.getElementById("main");
          const band = document.getElementById("work-band");
          const dialog = document.getElementById("confirm");
          const text = main ? main.textContent : "";
          return {
            ok:
              !!main &&
              main.getAttribute("aria-busy") !== "true" &&
              (!band || band.hidden) &&
              !(dialog && dialog.open) &&
              text.includes(args.dataset) &&
              text.includes(args.column),
          };
        },
        `the recorded column decision ${label} on the Decisions screen`,
        FAST_TIMEOUT_MS,
        { dataset: decision.dataset, column: decision.column }
      );
    }
    await clickSideLink("Overview", runHash, "run overview");
    await waitIdle(FAST_TIMEOUT_MS, "run overview after the column decisions");
  }

  // A column decision recorded after GATE 3 is applied by running GATE 3
  // again from its step screen (views.js retransformCard); the design checks
  // and the rehearsal are re-run afterwards.
  async function retransformThroughUi() {
    await gotoHash(`${runHash}/step/3`, "step 3 view after the column decisions");
    await waitIdle(FAST_TIMEOUT_MS, "step 3 view after the column decisions");
    await waitForDom(
      () => {
        const button = [...document.querySelectorAll('section[data-retransform="1"] button')]
          .find((b) => b.textContent.trim() === "Transform again to apply the new decision");
        const band = document.getElementById("work-band");
        const main = document.getElementById("main");
        return {
          ok: !!main && main.getAttribute("aria-busy") !== "true" && (!band || band.hidden) && !!button && !button.disabled,
        };
      },
      "the enabled Transform again button on the step 3 screen",
      STEP_TIMEOUT_MS
    );
    const startedMs = Date.now();
    const act = beginAct("Transform again with the column decisions", "gate.transform", "Step 4 — Transform and audit twice (column decisions)");
    note("transform again to apply the column decisions (gate.transform)");
    await page.locator('section[data-retransform="1"] button').click();
    await waitForDialog("Transform again to apply the new decision?");
    const before = await clickConfirm();
    const hit = await waitForInvocation("gate.transform", before, STEP_TIMEOUT_MS, "Step 4 — transform again (column decisions)", {
      band: true,
      title: "Step 4 — Transform and audit twice (column decisions)",
    });
    endAct(act);
    if (hit.answer.kind !== "ready") {
      recordTiming("Transform again with the column decisions", "gate.transform", startedMs, { refused: true });
      const captured = await captureRefusal({
        screen: "Step 4 — Transform and audit twice (column decisions)",
        method: "gate.transform",
        hit,
        extraShotName: "refused-transform-again",
      });
      incidents.push(
        refusalRecord({
          screen: "Step 4 — Transform and audit twice (column decisions)",
          method: "gate.transform",
          attempt: 1,
          message: captured.message,
          answer: captured.answer,
          full: captured.full,
          dom: captured.dom,
          shot: captured.shot,
        })
      );
      throw new StepRefused({
        screen: "Step 4 — Transform and audit twice (column decisions)",
        method: "gate.transform",
        message: captured.message,
        dom: captured.dom,
        answer: captured.answer,
        full: captured.full,
      });
    }
    recordTiming("Transform again with the column decisions", "gate.transform", startedMs, {
      stage: (hit.answer.result || {}).stage || null,
    });
    await waitForDom(
      async (args) => {
        const st = await window.CRUCIBLE.api.get("run.state", { project_id: args.pid, run_id: args.rid });
        return { ok: st.ok && st.result.stage === "TRANSFORMED", stage: st.ok ? st.result.stage : null };
      },
      "the run back at TRANSFORMED after the column decisions",
      STEP_TIMEOUT_MS,
      { pid, rid: runId }
    );
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const dialog = document.getElementById("confirm");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !(dialog && dialog.open),
        };
      },
      "the interface idle after transforming again",
      STEP_TIMEOUT_MS
    );
    await gotoHash(runHash, "run overview after transforming again");
    await waitIdle(FAST_TIMEOUT_MS, "run overview after transforming again");
  }

  async function gotoHash(hash, description) {
    await page.evaluate((target) => {
      location.hash = target;
    }, hash);
    await waitForDom(
      (target) => ({ ok: location.hash === target }),
      `the route ${description || hash}`,
      FAST_TIMEOUT_MS,
      hash
    );
  }

  // One card of the Run tools screen (acts.js): fill its inputs, press its
  // button, confirm when it asks, and return the host's answer.
  async function runToolCard(hash, method, buttonText, confirmTitle, inputs = {}) {
    await gotoHash(`${hash}/tools`, "run tools");
    const card = page.locator(`#main section[data-act="${method}"]`);
    const button = card.locator("button[type=submit]");
    await button.waitFor({ state: "visible", timeout: 20000 });
    await waitForDom(
      (m) => {
        const b = document.querySelector(`#main section[data-act="${m}"] button[type=submit]`);
        return { ok: !!b && !b.disabled && document.getElementById("main").getAttribute("aria-busy") !== "true" };
      },
      `the enabled ${method} card`,
      FAST_TIMEOUT_MS,
      method
    );
    for (const [id, value] of Object.entries(inputs)) await page.fill(`#${id}`, value);
    const before = invocations.length;
    await button.click();
    if (confirmTitle) {
      await waitForDialog(confirmTitle);
      await clickConfirm();
    }
    return waitForInvocation(method, before, STEP_TIMEOUT_MS, method, { title: buttonText });
  }

  async function captureStepScreen(stepIndex, name, expectedTitle) {
    await gotoHash(`${runHash}/step/${stepIndex}`, `step ${stepIndex} view`);
    await waitForDom(
      (arg) => {
        const main = document.getElementById("main");
        if (!main || main.getAttribute("aria-busy") === "true") return { ok: false, busy: true };
        const h1 = main.querySelector("h1");
        const done = [...main.querySelectorAll(".badge")].some((b) => b.textContent.trim() === "Done");
        return {
          ok: !!h1 && (!arg.title || h1.textContent.trim() === arg.title) && done,
          title: h1 ? h1.textContent.trim() : null,
          done,
        };
      },
      `the completed screen of step ${stepIndex}`,
      STEP_TIMEOUT_MS,
      { title: expectedTitle || null }
    );
    await waitIdle(STEP_TIMEOUT_MS, `step ${stepIndex} screen`);
    await guideShot(name, {
      selectors: ["#main .tiles .tile", "#main section.block .tile", "#main .badge[data-tone=\"ok\"]", "#main h1"],
    });
  }

  // The step editor (U5) while the plan is still unsigned (PLANNED): open Plan
  // steps, choose the first mapping that carries a parse_date step, press
  // Preview and wait for the RAW-to-result table. Nothing is saved: Save as
  // draft is never pressed and the plan hash does not change.
  async function captureStepPreview() {
    await clickSideLink("Plan steps", `${runHash}/steps`, "plan steps");
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const h1 = main ? main.querySelector("h1") : null;
        const select = document.getElementById("pe-mapping");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !!h1 &&
            h1.textContent.trim() === "Plan steps" &&
            !!select &&
            select.options.length > 0,
          title: h1 ? h1.textContent.trim() : null,
          options: select ? select.options.length : 0,
        };
      },
      "the plan steps screen with the step editor",
      FAST_TIMEOUT_MS
    );
    const chosen = await page.evaluate(() => {
      const select = document.getElementById("pe-mapping");
      if (!select) return null;
      for (const option of [...select.options]) {
        select.value = option.value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
        const ops = [...document.querySelectorAll("#main .pe-step-json")].map((area) => {
          try {
            return JSON.parse(area.value);
          } catch {
            return null;
          }
        });
        if (ops.some((op) => op && op.op === "parse_date")) {
          return { mapping: option.value, ops: ops.length };
        }
      }
      return null;
    });
    if (!chosen) {
      throw new Error("no mapping with a parse_date step in the plan steps editor before sign-off 1");
    }
    note(`step editor: previewing mapping ${chosen.mapping} (${chosen.ops} step(s), parse_date)`);
    await page.locator("#main .pe-editor button", { hasText: "Preview" }).first().click();
    const previewDeadline = Date.now() + FAST_TIMEOUT_MS;
    let preview = null;
    for (;;) {
      preview = await page.evaluate(() => {
        const result = document.querySelector("#main .pe-result");
        if (!result) return { ok: false, found: false };
        const title = result.querySelector(".pe-result-title");
        const text = title ? title.textContent.trim() : "";
        const stateBox = result.querySelector(".state-box");
        const panel = result.querySelector(".error-panel");
        const rows = result.querySelectorAll("table.grid tbody tr").length;
        const refused = stateBox
          ? (stateBox.dataset.state || "") + ": " + String(stateBox.innerText || "").replace(/\s+/g, " ").trim().slice(0, 300)
          : panel
            ? "error: " + String(panel.innerText || "").replace(/\s+/g, " ").trim().slice(0, 300)
            : null;
        return {
          ok: text.startsWith("Preview of ") && rows > 0,
          found: true,
          title: text || null,
          rows,
          state: refused,
        };
      });
      if (preview.ok) break;
      if (preview.state) {
        throw new Error(`the step editor preview before sign-off 1 showed a state instead of the result table: ${preview.state}`);
      }
      if (Date.now() >= previewDeadline) {
        throw new Error(
          `Timed out after ${FAST_TIMEOUT_MS} ms waiting for the step editor preview of ${chosen.mapping}; last=${JSON.stringify(preview)}`
        );
      }
      await sleep(150);
    }
    const previewCall = [...invocations]
      .reverse()
      .find((entry) => entry.cmd === "call" && entry.method === "plan.preview_column");
    if (previewCall && previewCall.answer && previewCall.answer.kind !== "ready") {
      throw new Error(`the host refused plan.preview_column before sign-off 1: ${JSON.stringify(previewCall.answer).slice(0, 400)}`);
    }
    note(`step editor preview: ${preview.title} (${preview.rows} row(s))`);
    await guideShot("plan-steps.png", { selectors: ["#main .pe-result table.grid", "#main .pe-result-title", "#main h1"] });
    await shot("step-plan-steps.png");
    await gotoHash(runHash, "run overview after the step preview");
    await waitIdle(FAST_TIMEOUT_MS, "run overview after the step preview");
    await waitAdvice("Your turn: Approve the mapping", FAST_TIMEOUT_MS, "overview before sign-off 1 after the step preview");
  }

  // The data grid (U6) after GATE 3 (run TRANSFORMED or later): open Data grid,
  // wait for real rows of the grid served by grid.page, capture the page, then
  // filter outcome PENDING (an empty state is valid) and capture that too. The
  // walk leaves the Data grid right after the captures.
  async function captureDataGrid() {
    await clickSideLink("Data grid", `${runHash}/grid`, "data grid");
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const h1 = main ? main.querySelector("h1") : null;
        const holder = document.querySelector("#main .data-grid-rows");
        const rows = document.querySelectorAll("#main table tbody tr").length;
        const stateBox = holder ? holder.querySelector(".state-box") : null;
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !!h1 &&
            h1.textContent.trim() === "Data grid" &&
            (!holder || holder.getAttribute("aria-busy") !== "true") &&
            rows > 0,
          title: h1 ? h1.textContent.trim() : null,
          rows,
          state: stateBox
            ? (stateBox.dataset.state || "") + ": " + String(stateBox.innerText || "").replace(/\s+/g, " ").trim().slice(0, 300)
            : null,
        };
      },
      "the data grid with data rows after GATE 3",
      FAST_TIMEOUT_MS
    );
    await waitIdle(FAST_TIMEOUT_MS, "data grid after GATE 3");
    await guideShot("data-grid.png", { selectors: ["#main h1"] });
    const hasOutcomeFilter = await page.evaluate(() => {
      const select = document.getElementById("grid-outcome");
      return !!select && [...select.options].some((option) => option.value === "PENDING");
    });
    if (!hasOutcomeFilter) {
      note("data grid: the outcome filter is not available; data-grid-pending.png not captured");
      return;
    }
    await page.locator("#grid-outcome").selectOption("PENDING");
    await waitForDom(
      () => {
        const holder = document.querySelector("#main .data-grid-rows");
        if (!holder) return { ok: false, holder: false };
        if (holder.getAttribute("aria-busy") === "true") return { ok: false, busy: true };
        const rows = holder.querySelectorAll("table.grid.data-grid tbody tr").length;
        const empty = !!holder.querySelector(".state-box");
        return { ok: rows > 0 || empty, rows, empty };
      },
      "the data grid filtered to outcome PENDING",
      FAST_TIMEOUT_MS
    );
    await waitIdle(FAST_TIMEOUT_MS, "data grid filtered to outcome PENDING");
    await guideShot("data-grid-pending.png", { selectors: ["#main .data-grid-rows", "#main h1"] });
  }

  async function backToOverview(nextTitle, label) {
    await gotoHash(runHash, "run overview");
    await waitIdle(FAST_TIMEOUT_MS, "run overview");
    if (nextTitle) await waitAdvice(nextTitle, STEP_TIMEOUT_MS, label || "overview after step");
  }

  async function setMode(mode) {
    const button = page.locator(`#mode button[data-mode="${mode}"]`);
    await button.click();
    await waitForDom(
      (wanted) => ({ ok: document.body.dataset.mode === wanted }),
      `the ${mode} reading mode`,
      FAST_TIMEOUT_MS,
      mode
    );
  }

  async function clickSideLink(text, expectedHash, description) {
    const link = page.locator("#side a", { hasText: text }).first();
    await link.waitFor({ state: "visible", timeout: 15000 });
    await link.click();
    if (expectedHash) {
      await waitForDom(
        (target) => ({ ok: location.hash === target }),
        `the route ${description || expectedHash}`,
        FAST_TIMEOUT_MS,
        expectedHash
      );
    }
  }

  // ---- Setup acts (the five cards of the Set-up screen) -------------------

  async function waitSetupButton(buttonName, timeoutMs = 20000) {
    await waitForDom(
      (name) => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        if (!main || main.getAttribute("aria-busy") === "true" || (band && !band.hidden)) {
          return { ok: false, busy: true, name };
        }
        const buttons = [...document.querySelectorAll("#main button")];
        const button = buttons.find((b) => b.textContent.trim() === name);
        if (!button) return { ok: false, found: false, name };
        const r = button.getBoundingClientRect();
        if (button.disabled || r.width <= 0 || r.height <= 0) {
          return { ok: false, found: true, disabled: button.disabled, name };
        }
        return { ok: true, found: true, disabled: false, name };
      },
      `the enabled set-up button "${buttonName}"`,
      timeoutMs,
      buttonName
    );
  }

  // The new-study wizard, answered with the values of the prepared
  // configuration file: every field is typed except the target design, which
  // is chosen with the in-app file browser (fs.list) to walk it too. The
  // installation-level keys ([semantics], [runtime]) are not asked: the host
  // copies them from its own configuration.
  async function fillStudyWizard(values) {
    const field = (name) => page.locator(`#w-${name}`);
    await field("project_id").fill(pid);
    await field("source_profile").selectOption(values["project.source_profile"]);
    await field("source_path").fill(values["source.path"]);
    await field("timezone").fill(values["source.timezone"]);
    await field("encoding").selectOption(values["source.encoding"] || "utf-8");
    for (const name of ["template", "rulepack", "rulepack_seed", "bindings", "sites", "design_changes", "target_db"]) {
      if (values[`study.${name}`]) await field(name).fill(values[`study.${name}`]);
    }
    const design = values["study.design"];
    await field("design").fill(design);
    note("wizard: choosing the target design with the file browser");
    await page.getByRole("button", { name: "Browse for target study design", exact: true }).click();
    const picker = page.locator("dialog#picker");
    await picker.waitFor({ state: "visible", timeout: FAST_TIMEOUT_MS });
    const base = design.split(/[\\/]/).pop();
    await picker.locator("button.picker-entry", { hasText: base }).first().click();
    await picker.waitFor({ state: "hidden", timeout: FAST_TIMEOUT_MS });
    const chosen = await field("design").inputValue();
    if (chosen.toLowerCase() !== design.toLowerCase()) {
      throw new Error(`the file browser chose ${chosen}, not ${design}`);
    }
    await shot("new-study-wizard");
    note("wizard: checking the answers (project.draft)");
    await page.getByRole("button", { name: "Check the answers", exact: true }).click();
    await waitForDom(
      () => {
        const box = document.querySelector(".wizard-outcome .state-box");
        return { ok: !!box, detail: box ? box.textContent : "" };
      },
      "the answer of project.draft"
    );
    const outcome = await page.locator(".wizard-outcome .state-box").getAttribute("data-state");
    if (outcome !== "ok") {
      const text = await page.locator(".wizard").innerText();
      await shot("new-study-wizard-refused");
      throw new Error(`the wizard refused the answers: ${text.slice(0, 2000)}`);
    }
    await shot("new-study-wizard-checked");
  }

  /** `section.key` -> value of every `key = "value"` line of a TOML file. */
  function configTomlValues(text) {
    const out = {};
    let section = "";
    for (const raw of text.split(/\r?\n/)) {
      const line = raw.trim();
      const header = line.match(/^\[([^\]]+)\]$/);
      if (header) { section = header[1]; continue; }
      const pair = line.match(/^([A-Za-z_]+)\s*=\s*"((?:[^"\\]|\\.)*)"/);
      if (pair) out[`${section}.${pair[1]}`] = pair[2].replace(/\\\\/g, "\\");
    }
    return out;
  }

  async function performSetupAct({ buttonName, dialogTitle, method, timeoutMs, screen, label }) {
    for (let attempt = 1; attempt <= 2; attempt += 1) {
      await waitSetupButton(buttonName, FAST_TIMEOUT_MS);
      const startedMs = Date.now();
      const act = beginAct(buttonName, method, label);
      note(`${label}: pressing "${buttonName}" (${method})${attempt > 1 ? ` (retry ${attempt})` : ""}`);
      await page.getByRole("button", { name: buttonName, exact: true }).click();
      await waitForDialog(dialogTitle, 20000);
      const before = await clickConfirm();
      const hit = await waitForInvocation(method, before, timeoutMs, label, { title: label });
      endAct(act);
      if (hit.answer.kind !== "ready") {
        recordTiming(label, method, startedMs, { refused: true, attempt });
        const suffix = (screen || method).replace(/[^A-Za-z0-9]+/g, "-").toLowerCase();
        const captured = await captureRefusal({
          screen: label,
          method,
          hit,
          extraShotName: `refused-${suffix}${attempt > 1 ? `-attempt-${attempt}` : ""}`,
        });
        incidents.push(
          refusalRecord({
            screen: label,
            method,
            attempt,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        note(
          `${label}: the host refused the attempt ${attempt}; ${attempt === 1 ? "retrying once" : "stopping"}`
        );
        if (attempt === 1) {
          await sleep(400);
          continue;
        }
        throw new StepRefused({
          screen: label,
          method,
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      return { hit, startedMs };
    }
    throw new Error(`unreachable: performSetupAct ${method}`);
  }

  // ---- Start: the live connection ----------------------------------------

  const connectStart = Date.now();
  const connectAct = beginAct("Open the interface and connect", "connect", "Open the interface and connect (session.hello)");
  note(`opening ${baseUrl}/`);
  await page.goto(`${baseUrl}/`, { waitUntil: "domcontentloaded" });
  await waitForDom(
    () => {
      const source = document.getElementById("source");
      const h1 = document.querySelector("#main h1");
      const text = document.getElementById("main").innerText || "";
      const unreachable = text.includes("The engine host is not reachable");
      return {
        ok: !!(source && source.dataset.tone === "ok" && h1) || unreachable,
        source: source ? source.textContent.trim() : "",
        unreachable,
      };
    },
    "the connection to the engine host",
    FAST_TIMEOUT_MS
  );
  const connected = await page.evaluate(() => {
    const text = document.getElementById("main").innerText || "";
    return {
      unreachable: text.includes("The engine host is not reachable"),
      text: text.replace(/\s+/g, " ").trim().slice(0, 400),
      source: document.getElementById("source").textContent.trim(),
      actor: document.getElementById("actor").textContent.trim(),
    };
  });
  endAct(connectAct);
  if (connected.unreachable) {
    await shot("host-unreachable");
    throw new Error(`The interface could not connect to the host: ${connected.text}`);
  }
  note(`connected: ${connected.source} · ${connected.actor}`);
  recordTiming("Open the interface and connect (session.hello)", "connect", connectStart);
  try {
    const steps = await page.evaluate(() =>
      (window.CRUCIBLE.journey.STEPS || []).map((s) => ({
        stage: s.stage,
        title: s.title,
        plain: s.plain,
        method: s.method,
        gate: s.gate,
      }))
    );
    guidedSteps.push(...steps);
  } catch {
    /* the timeline can still be made without the step texts */
  }
  await shot("studies-portfolio");

  // welcome.png: the first-start screen appears only when the engine host
  // reports no projects at all (portfolio() returns welcomePage()). The walk
  // lands on it with an empty data root, before anything is registered; a data
  // root that already holds studies never passes through that state, so the
  // capture is skipped and noted here for a run with a fresh data root.
  if (!report.guideShots["welcome.png"]) {
    const landing = await page.evaluate(() => {
      const main = document.getElementById("main");
      const h1 = main ? main.querySelector("h1") : null;
      return {
        title: h1 ? h1.textContent.trim() : "",
        welcome: !!document.querySelector("#main section.welcome"),
      };
    });
    if (landing.welcome && landing.title === "Welcome to CRUCIBLE") {
      await guideShot("welcome.png", { selectors: ["#main .welcome .actions .button.primary", "#main h1"] });
      note("guide shot welcome.png captured from the empty-project welcome screen");
    } else {
      note(`guide shot welcome.png not captured: the data root already has studies (landing screen "${landing.title}"); the welcome screen only appears with an empty data root`);
    }
  }

  // ---- Resume: what the host already holds for this study -----------------

  const resumeInfo = await page.evaluate(async (targetPid) => {
    const C = window.CRUCIBLE;
    const projects = await C.api.get("project.list", {});
    const list = projects.ok ? (projects.result.projects || []) : [];
    const found = list.some((p) => p && p.project_id === targetPid);
    if (!found) return { has: false };
    const prj = await C.api.get("project.get", { project_id: targetPid });
    const events = await C.api.get("audit.events", { project_id: targetPid });
    const kinds = events.ok ? (events.result.events || []).map((e) => String(e.kind || "")) : [];
    const runs = await C.api.get("run.list", { project_id: targetPid });
    const all = runs.ok ? runs.result.runs || [] : [];
    const current =
      all.filter((r) => r.state !== "SUPERSEDED" && r.state !== "ABANDONED").slice(-1)[0] ||
      all.slice(-1)[0] ||
      null;
    let stage = null;
    let reached = -1;
    let history = [];
    if (current) {
      const st = await C.api.get("run.state", { project_id: targetPid, run_id: current.run_id });
      if (st.ok) {
        const pos = C.journey.position(st.result);
        stage = pos.stage;
        reached = pos.reached;
        history = (st.result.history || []).map((e) => ({ act: e.act, to: e.to, note: e.note || "" }));
      }
    }
    const evList = events.ok ? (events.result.events || []) : [];
    const lastSigned = [...evList].reverse().find((e) => e && e.kind === "CLOSE_ACT_SIGNED");
    const lastClosedEvent = [...evList].reverse().find((e) => e && e.kind === "PROJECT_CLOSED");
    const closePending = !!(
      lastSigned &&
      lastSigned.data &&
      lastSigned.data.act_hash &&
      !(
        lastClosedEvent &&
        lastClosedEvent.data &&
        lastClosedEvent.data.act_hash === lastSigned.data.act_hash
      )
    );
    const ext = await C.api.get("evidence.get", { name: "signoffs", project_id: targetPid });
    const extCount = ext.ok && Array.isArray(ext.result.document) ? ext.result.document.length : 0;
    const contractSnapshot = evList.some((e) => e && e.kind === "PRECONDITION_CHECKED" && e.data && e.data.scope === "contract");
    return {
      has: true,
      projectState: prj.ok ? prj.result.project.state : null,
      projectHash: prj.ok ? prj.result.project_hash : null,
      configPath: prj.ok ? prj.result.project.config_path : null,
      extractWritten: kinds.includes("EXTRACT_WRITTEN"),
      contractSnapshot,
      designChangeApplied: kinds.includes("DESIGN_CHANGE_APPLIED"),
      runId: current ? current.run_id : null,
      stage,
      reached,
      history,
      closePending,
      externalSignoffs: extCount,
    };
  }, pid);
  const resumed = !!resumeInfo.has;
  report.resume = resumeInfo.has ? resumeInfo : null;
  if (resumed) note(`RESUME: project ${pid} already holds state (run ${resumeInfo.runId}, stage ${resumeInfo.stage}, reached ${resumeInfo.reached})`);

  let projectHash = resumeInfo.projectHash || null;
  let runId = resumeInfo.runId || null;
  const runHashFor = (rid) => `#/p/${pid}/${rid}`;

  // ---- 1. Register the study ---------------------------------------------

  let setupHref = `#/new/${encodeURIComponent(pid)}`;
  if (!resumed) {
    await clickSideLink("New study", "#/new", "New study");
    await waitForDom(
      () => ({ ok: !!document.querySelector("#w-project_id") && !!document.querySelector("#s-config") }),
      "the new study form"
    );
    await shot("new-study");
    if (process.env.E2E_REGISTER === "config") {
      // The hand-written configuration file, typed into the folded form.
      await page.locator("details", { has: page.locator("#s-config") }).locator("summary").click();
      await page.locator("#s-pid").fill(pid);
      await page.locator("#s-config").fill(configPath);
    } else {
      await fillStudyWizard(configTomlValues(fs.readFileSync(configPath, "utf-8")));
    }
    const { hit, startedMs } = await performSetupAct({
      buttonName: "Register the study",
      dialogTitle: "Register the study?",
      method: "project.create",
      timeoutMs: FAST_TIMEOUT_MS,
      screen: "register-study",
      label: "Register the study",
    });
    await waitForDom(
      (target) => ({
        ok: location.hash === target && !!document.querySelector("main section.setup-act"),
      }),
      "the set-up screen of the registered study",
      FAST_TIMEOUT_MS,
      setupHref
    );
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const buttons = [...document.querySelectorAll("#main button")];
        const freeze = buttons.find((b) => b.textContent.trim() === "Take the frozen copy");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !!freeze &&
            !freeze.disabled,
        };
      },
      "the set-up screen after registering the study"
    );
    projectHash = await page.evaluate(async (targetPid) => {
      const answer = await window.CRUCIBLE.api.get("project.get", { project_id: targetPid });
      return answer.ok ? answer.result.project_hash : null;
    }, pid);
    note(`study ${pid} registered (project hash ${projectHash || "not shown"})`);
    recordTiming("Register the study", "project.create", startedMs);
    await shot("study-registered");
  }

  // ---- 2. Take the frozen copy (GATE 0 + GATE 1) -------------------------

  const needFreeze = !resumed || !resumeInfo.extractWritten;
  if (needFreeze) {
    if (resumed) {
      await gotoHash(setupHref, "set-up screen");
      await waitForDom(
        () => ({
          ok:
            !document.getElementById("main").getAttribute("aria-busy") &&
            !!document.querySelector("main section.setup-act"),
        }),
        "the set-up screen on resume"
      );
    }
    const { hit, startedMs } = await performSetupAct({
      buttonName: "Take the frozen copy",
      dialogTitle: "Take the frozen copy?",
      method: "extract.start",
      timeoutMs: STEP_TIMEOUT_MS,
      screen: "extract-start",
      label: "Take the frozen copy (GATE 0 + GATE 1)",
    });
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const text = main ? main.innerText : "";
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            text.includes("Datasets read") &&
            text.includes("Fingerprint of the frozen copy"),
        };
      },
      "the frozen copy tiles",
      STEP_TIMEOUT_MS
    );
    note("frozen copy taken (extract.start)");
    recordTiming("Take the frozen copy (GATE 0 + GATE 1)", "extract.start", startedMs, {
      stage: (hit.answer.result || {}).stage || null,
    });
    await shot("frozen-copy");
  }

  // ---- 3. Start a run -----------------------------------------------------

  if (!runId) {
    if (resumed) {
      await gotoHash(setupHref, "set-up screen");
      await waitForDom(
        () => ({
          ok:
            !document.getElementById("main").getAttribute("aria-busy") &&
            !!document.querySelector("main section.setup-act"),
        }),
        "the set-up screen before starting a run"
      );
    }
    const { hit, startedMs } = await performSetupAct({
      buttonName: "Start a run",
      dialogTitle: "Start a run?",
      method: "run.create",
      timeoutMs: FAST_TIMEOUT_MS,
      screen: "run-create",
      label: "Start a run",
    });
    runId = hit.answer.result.run_id;
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !!document.querySelector('a[href*="/run_"]'),
        };
      },
      "the run created on the set-up screen"
    );
    note(`run ${runId} created`);
    recordTiming("Start a run", "run.create", startedMs);
    await shot("run-created");
  }

  const runHash = runHashFor(runId);

  // ---- 3b. Freeze the target's design for the run (GATE 0 #6) -----------
  // The set-up screen's fourth act (contract.snapshot), right after run.create
  // and before site.register, as crates/crucible-engine/tests/test_run_from_host.rs.
  if (!resumeInfo.contractSnapshot) {
    if (resumed) {
      await gotoHash(setupHref, "set-up screen");
      await waitForDom(
        () => ({
          ok:
            !document.getElementById("main").getAttribute("aria-busy") &&
            !!document.querySelector("main section.setup-act"),
        }),
        "the set-up screen before freezing the design"
      );
    }
    const { hit, startedMs } = await performSetupAct({
      buttonName: "Freeze the design",
      dialogTitle: "Freeze the design?",
      method: "contract.snapshot",
      timeoutMs: STEP_TIMEOUT_MS,
      screen: "contract-snapshot",
      label: "Freeze the target design contract",
    });
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const card = document.querySelector('main section.setup-act[aria-label^="Freeze the target"]');
        return { ok: !!main && main.getAttribute("aria-busy") !== "true" && !!card && card.dataset.status === "done" };
      },
      "the frozen design on the set-up screen"
    );
    const contracts = ((hit.answer.result || {}).contracts || []).length;
    recordTiming("Freeze the target design contract", "contract.snapshot", startedMs, { contracts });
    note(`target design contract frozen (contract.snapshot, ${contracts} contract(s))`);
    await shot("contract-frozen");
  }

  // ---- 4. Register the sites ----------------------------------------------

  // On resume with the run past CREATED the sites were already registered.
  const needSites = !resumed || (resumeInfo.reached !== null && resumeInfo.reached <= 0);
  if (needSites) {
    if (resumed) {
      await gotoHash(setupHref, "set-up screen");
      await waitForDom(
        () => ({
          ok:
            !document.getElementById("main").getAttribute("aria-busy") &&
            !!document.querySelector("main section.setup-act"),
        }),
        "the set-up screen before registering the sites"
      );
    }
    const { hit, startedMs } = await performSetupAct({
      buttonName: "Register the sites",
      dialogTitle: "Register the sites?",
      method: "site.register",
      timeoutMs: STEP_TIMEOUT_MS,
      screen: "site-register",
      label: "Register the sites",
    });
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const text = main ? main.innerText : "";
        const acts = [...document.querySelectorAll("main section.setup-act")];
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            document.getElementById("confirm").open === false &&
            (text.includes("Sites added now") || text.includes("Sites already in the target")),
          acts: acts.length,
        };
      },
      "the sites registered in the target",
      STEP_TIMEOUT_MS
    );
    note("sites registered (site.register)");
    recordTiming("Register the sites", "site.register", startedMs, {
      stage: (hit.answer.result || {}).stage || null,
    });
    await shot("sites-registered");
    // The Set-up screen with its five acts done, for the product guide.
    await waitForDom(
      () => {
        const acts = [...document.querySelectorAll("main section.setup-act")];
        const done = acts.filter((a) => a.dataset.status === "done").length;
        return {
          ok: acts.length === 5 && done === 5 && document.getElementById("main").getAttribute("aria-busy") !== "true",
          acts: acts.length,
          done,
        };
      },
      "the five set-up acts done"
    );
    if (!report.guideShots["setup.png"]) {
      await guideShot("setup.png", {
        selectors: ["#main .setup-act .badge[data-tone=\"ok\"]", "#main .setup-act", "#main h1"],
      });
    }
  }

  // ---- 5. Open the run ----------------------------------------------------

  if (!resumed) {
    await page.locator('a.button.primary[href*="/"]', { hasText: "Open the run" }).click();
  } else {
    await gotoHash(runHash, "the overview of the run");
  }
  await waitForDom(
    (target) => ({ ok: location.hash === target }),
    "the overview of the run",
    FAST_TIMEOUT_MS,
    runHash
  );
  let positioned = resumed ? resumeInfo.reached : -1;
  if (positioned < 1) {
    await waitAdvice("Your turn: Propose the mapping", STEP_TIMEOUT_MS, "overview after run.create");
    await waitIdle(FAST_TIMEOUT_MS, "overview after run.create");
    await shot("run-overview-created");
    if (!report.guideShots["CREATED.png"]) {
      await captureStepScreen(0, "CREATED.png", guidedSteps[0] && guidedSteps[0].title);
      await backToOverview("Your turn: Propose the mapping", "overview after CREATED screen");
    }
  } else {
    await waitIdle(STEP_TIMEOUT_MS, "overview on resume");
  }

  // ---- 6. Propose the plan and design change DC-A-01 ----------------------

  let planDone = positioned >= 1;

  if (!planDone) {
    await performAdviceStep({
      method: "gate.plan",
      verb: "Propose the plan",
      nextTitle: "Your turn: Approve the mapping",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-plan-first.png",
      label: "Step 2 — Propose the mapping",
    });
    await clickSideLink("Mapping plan", `${runHash}/plan`, "mapping plan");
    await waitForDom(
      () => ({
        ok: document.getElementById("main").innerText.includes("Column mappings"),
      }),
      "the mapping plan screen"
    );
    await shot("mapping-plan");
    // The Supervisor approves DC-A-01 before it is applied: the approval is
    // recorded over the BLAKE3 of the change document (design_change.approve).
    {
      const idInput = page.locator("#dc-change-id");
      await idInput.waitFor({ state: "visible", timeout: 15000 });
      await idInput.fill("DC-A-01");
      await waitForDom(
        () => {
          const main = document.getElementById("main");
          const band = document.getElementById("work-band");
          const buttons = [...document.querySelectorAll("#main button")];
          const approve = buttons.find((b) => b.textContent.trim() === "Approve the design change");
          return {
            ok:
              !!main &&
              main.getAttribute("aria-busy") !== "true" &&
              (!band || band.hidden) &&
              !!approve &&
              !approve.disabled,
            text: main ? main.innerText.replace(/\s+/g, " ").trim().slice(0, 200) : "",
          };
        },
        "the enabled Approve button of the Design changes card"
      );
      let approved = false;
      for (let attempt = 1; attempt <= 2; attempt += 1) {
        const startedMs = Date.now();
        const act = beginAct("Approve design change DC-A-01", "design_change.approve", "Design changes — approve DC-A-01");
        note(`approve design change DC-A-01 (design_change.approve)${attempt > 1 ? ` (retry ${attempt})` : ""}`);
        await page.getByRole("button", { name: "Approve the design change", exact: true }).click();
        await waitForDialog("Approve this design change?");
        const before = await clickConfirm();
        const hit = await waitForInvocation("design_change.approve", before, FAST_TIMEOUT_MS, "Design changes — approve DC-A-01", {
          title: "Design changes — approve DC-A-01",
        });
        endAct(act);
        if (hit.answer.kind !== "ready") {
          recordTiming("Approve design change DC-A-01", "design_change.approve", startedMs, { refused: true, attempt });
          const captured = await captureRefusal({
            screen: "Design changes — approve DC-A-01",
            method: "design_change.approve",
            hit,
            extraShotName: `refused-design-change-approve${attempt > 1 ? `-attempt-${attempt}` : ""}`,
          });
          incidents.push(
            refusalRecord({
              screen: "Design changes — approve DC-A-01",
              method: "design_change.approve",
              attempt,
              message: captured.message,
              answer: captured.answer,
              full: captured.full,
              dom: captured.dom,
              shot: captured.shot,
            })
          );
          if (attempt === 1) {
            await sleep(400);
            continue;
          }
          throw new StepRefused({
            screen: "Design changes — approve DC-A-01",
            method: "design_change.approve",
            message: captured.message,
            dom: captured.dom,
            answer: captured.answer,
            full: captured.full,
          });
        }
        recordTiming("Approve design change DC-A-01", "design_change.approve", startedMs);
        approved = true;
        break;
      }
      if (!approved) throw new Error("design_change.approve was not completed");
      await waitForDom(
        () => {
          const main = document.getElementById("main");
          const band = document.getElementById("work-band");
          const text = main ? main.innerText : "";
          return {
            ok:
              !!main &&
              main.getAttribute("aria-busy") !== "true" &&
              (!band || band.hidden) &&
              text.includes("is approved by a Supervisor"),
          };
        },
        "the approved design change on the mapping plan screen",
        FAST_TIMEOUT_MS
      );
      await shot("design-changes-approved");
    }
    await clickSideLink("Overview", runHash, "run overview");
    await waitAdvice("Your turn: Approve the mapping", FAST_TIMEOUT_MS, "overview before design change");

    // ---- 7. Design change DC-A-01 through the Method console ------------
    const consoleCall = async (method, params, timeoutMs, screen, timingLabel) => {
      for (let attempt = 1; attempt <= 2; attempt += 1) {
        await page.locator("#c-method").fill(method);
        await page.locator("#c-params").fill(JSON.stringify(params, null, 2));
        const startedMs = Date.now();
        const before = invocations.length;
        const act = beginAct(timingLabel, method, screen);
        await page.locator('form.console button[type="submit"]').click();
        const hit = await waitForInvocation(method, before, timeoutMs, screen, { title: screen });
        endAct(act);
        if (hit.answer.kind !== "ready") {
          recordTiming(timingLabel, method, startedMs, { refused: true, attempt });
          let consoleText = "";
          const consoleDeadline = Date.now() + 5000;
          while (Date.now() < consoleDeadline) {
            consoleText = await page.locator("main pre.raw").first().textContent().catch(() => "");
            if (consoleText && consoleText.trim().length) break;
            await sleep(100);
          }
          const consoleDom = {
            panels: [],
            boxes: [],
            toast: null,
            consoleOutput: String(consoleText || "").replace(/\s+/g, " ").trim(),
          };
          const captured = await captureRefusal({
            screen,
            method,
            hit,
            extraShotName: `refused-${method}${attempt > 1 ? `-attempt-${attempt}` : ""}`,
            dom: consoleDom,
          });
          incidents.push(
            refusalRecord({
              screen,
              method,
              attempt,
              message: captured.message,
              answer: captured.answer,
              full: captured.full,
              dom: captured.dom,
              shot: captured.shot,
            })
          );
          if (attempt === 1) {
            await sleep(400);
            continue;
          }
          throw new StepRefused({
            screen,
            method,
            message: captured.message,
            dom: captured.dom,
            answer: captured.answer,
            full: captured.full,
          });
        }
        await sleep(200);
        recordTiming(timingLabel, method, startedMs, {
          stage: (hit.answer.result || {}).stage || null,
        });
        return hit;
      }
      throw new Error(`unreachable: consoleCall ${method}`);
    };

    await setMode("technical");
    await clickSideLink("Method console", "#/console", "method console");
    await waitForDom(() => ({ ok: !!document.querySelector("#c-method") }), "the method console form");
    note("applying design change DC-A-01 through the Method console");
    await consoleCall(
      "design_change.apply",
      { project_id: pid, run_id: runId, change_id: "DC-A-01" },
      STEP_TIMEOUT_MS,
      "Method console — design_change.apply DC-A-01",
      "Apply design change DC-A-01 (Method console)"
    );
    note("proposing the plan again after the design change (gate.plan)");
    await consoleCall(
      "gate.plan",
      { project_id: pid, run_id: runId },
      STEP_TIMEOUT_MS,
      "Method console — gate.plan after DC-A-01",
      "Propose the mapping again after DC-A-01 (Method console)"
    );
    await shot("method-console-design-change-applied");
    await setMode("guided");

    await clickSideLink("All studies", "#/", "all studies");
    const studyCard = page.locator(`a.study-open[href="${runHash}"]`);
    await studyCard.waitFor({ state: "visible", timeout: 15000 });
    await studyCard.click();
    await waitForDom(
      (target) => ({ ok: location.hash === target }),
      "the run overview after the Method console",
      FAST_TIMEOUT_MS,
      runHash
    );
    await waitAdvice("Your turn: Approve the mapping", STEP_TIMEOUT_MS, "overview after re-plan");
  } else if (positioned === 1) {
    // Resumed at PLANNED: finish DC-A-01 if the history does not show the re-plan.
    const replanned = (resumeInfo.history || []).some((e) => String(e.act || "").includes("re-plan"));
    if (!replanned) {
      const consoleCall = async (method, params, timeoutMs, screen, timingLabel) => {
        await setMode("technical");
        await clickSideLink("Method console", "#/console", "method console");
        await waitForDom(() => ({ ok: !!document.querySelector("#c-method") }), "the method console form");
        await page.locator("#c-method").fill(method);
        await page.locator("#c-params").fill(JSON.stringify(params, null, 2));
        const startedMs = Date.now();
        const before = invocations.length;
        const act = beginAct(timingLabel, method, screen);
        await page.locator('form.console button[type="submit"]').click();
        const hit = await waitForInvocation(method, before, timeoutMs, screen, { title: screen });
        endAct(act);
        if (hit.answer.kind !== "ready") {
          let consoleText = "";
          const consoleDeadline = Date.now() + 5000;
          while (Date.now() < consoleDeadline) {
            consoleText = await page.locator("main pre.raw").first().textContent().catch(() => "");
            if (consoleText && consoleText.trim().length) break;
            await sleep(100);
          }
          const consoleDom = {
            panels: [],
            boxes: [],
            toast: null,
            consoleOutput: String(consoleText || "").replace(/\s+/g, " ").trim(),
          };
          const captured = await captureRefusal({ screen, method, hit, extraShotName: `refused-${method}`, dom: consoleDom });
          throw new StepRefused({ screen, method, message: captured.message, dom: captured.dom, answer: captured.answer, full: captured.full });
        }
        recordTiming(timingLabel, method, startedMs);
        return hit;
      };
      await consoleCall("design_change.approve", { project_id: pid, run_id: runId, change_id: "DC-A-01" }, STEP_TIMEOUT_MS, "Method console — design_change.approve DC-A-01", "Approve design change DC-A-01 (Method console)");
      await consoleCall("design_change.apply", { project_id: pid, run_id: runId, change_id: "DC-A-01" }, STEP_TIMEOUT_MS, "Method console — design_change.apply DC-A-01", "Apply design change DC-A-01 (Method console)");
      await consoleCall("gate.plan", { project_id: pid, run_id: runId }, STEP_TIMEOUT_MS, "Method console — gate.plan after DC-A-01", "Propose the mapping again after DC-A-01 (Method console)");
      await setMode("guided");
      await gotoHash(runHash, "run overview");
      await waitAdvice("Your turn: Approve the mapping", STEP_TIMEOUT_MS, "overview after re-plan");
    }
  }

  // The plan step screen, with the design change applied.
  if (!report.guideShots["PLANNED.png"]) {
    await captureStepScreen(1, "PLANNED.png", guidedSteps[1] && guidedSteps[1].title);
  }
  await gotoHash(runHash, "run overview");
  await waitIdle(FAST_TIMEOUT_MS, "run overview");
  if (positioned <= 1) {
    await waitAdvice("Your turn: Approve the mapping", FAST_TIMEOUT_MS, "overview before sign-off 1");
    await captureStepPreview();
  } else {
    await waitIdle(STEP_TIMEOUT_MS, "overview after plan");
  }

  // ---- 8. The ten steps from "What to do now" -----------------------------

  const RUN_STEPS = [
    {
      method: "gate.signoff1",
      verb: "Sign the plan",
      nextTitle: "Your turn: Transform and audit twice",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-signoff1-plan-signed.png",
      label: "Step 3 — Approve the mapping (sign-off 1)",
      guide: "SIGNED_OFF_1.png",
    },
    {
      method: "gate.transform",
      verb: "Transform",
      nextTitle: "Your turn: Check against the target design",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-transform.png",
      label: "Step 4 — Transform and audit twice",
      guide: "TRANSFORMED.png",
    },
    {
      method: "gate.check",
      verb: "Run the checks",
      nextTitle: "Your turn: Rehearse in the test environment",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-check.png",
      label: "Step 5 — Check against the target design",
      guide: "CHECKED.png",
    },
    {
      method: "gate.rehearse",
      verb: "Rehearse",
      nextTitle: "Your turn: Approve the load",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-rehearse.png",
      label: "Step 6 — Rehearse in the test environment",
      guide: "REHEARSED.png",
    },
    {
      method: "gate.signoff2",
      verb: "Sign the evidence",
      nextTitle: "Your turn: Record the go / no-go",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-signoff2-load-approved.png",
      label: "Step 7 — Approve the load (sign-off 2)",
      guide: "SIGNED_OFF_2.png",
    },
    {
      method: "gate.cutover",
      verb: "Record the decision",
      nextTitle: "Your turn: Write the load package",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-cutover-go.png",
      label: "Step 8 — Record the go / no-go (cutover)",
      cutover: true,
      guide: "CUTOVER.png",
    },
    {
      method: "gate.load",
      verb: "Write the package",
      nextTitle: "Your turn: Write to and read back the simulated vault (vaultsim)",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-load.png",
      label: "Step 9 — Write the load package",
      guide: "LOADED.png",
    },
    {
      method: "gate.verify",
      verb: "Verify",
      nextTitle: "Your turn: Sign the final report",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-verify.png",
      label: "Step 10 — Write to and read back the simulated vault (vaultsim)",
      guide: "VERIFIED.png",
    },
    {
      method: "gate.report",
      verb: "Write the report",
      nextTitle: "Your turn: Close the run",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-report.png",
      label: "Step 11 — Sign the final report",
      guide: "REPORTED.png",
    },
    {
      method: "gate.close",
      verb: "Close the run",
      nextTitle: "This run is complete",
      timeoutMs: STEP_TIMEOUT_MS,
      shotName: "step-close-run-closed.png",
      label: "Step 12 — Close the run",
      guide: "CLOSED.png",
    },
  ];

  // A resumed run that has not recorded the A_control column decisions yet:
  // record them through the Decisions screen; if GATE 3 already ran, apply
  // them by transforming again and let the loop redo GATE 4 and the rehearsal.
  if (resumed) {
    const missing = await missingColumnDecisions();
    if (missing.length) {
      if (positioned >= 3 && positioned <= 5) {
        await recordColumnDecisionsThroughUi(missing);
        await retransformThroughUi();
        positioned = 3;
      } else if (positioned === 2) {
        await recordColumnDecisionsThroughUi(missing);
        await gotoHash(runHash, "run overview after the column decisions");
        await waitIdle(FAST_TIMEOUT_MS, "run overview after the column decisions");
      }
    }
  }

  // RUN_STEPS[k] is journey STEPS[k + 2] (STEPS[0] is run.create and STEPS[1]
  // is gate.plan); a stage reached at index i means the steps 0..i are done.
  for (let k = 0; k < RUN_STEPS.length; k += 1) {
    const step = RUN_STEPS[k];
    if (positioned >= k + 2) {
      note(`${step.label}: already done in the host (resume), skipping`);
      continue;
    }
    if (step.method === "gate.signoff1") {
      await acknowledgeRequiredEvidence();
    }
    await performAdviceStep(step);
    if (step.method === "gate.signoff1") {
      const missing = await missingColumnDecisions();
      if (missing.length) {
        await recordColumnDecisionsThroughUi(missing);
        await gotoHash(runHash, "run overview after the column decisions");
        await waitIdle(FAST_TIMEOUT_MS, "run overview after the column decisions");
      }
    }
    if (step.method === "gate.transform") {
      await captureDataGrid();
    }
    const stepIndex = k + 2;
    if (step.guide && !report.guideShots[step.guide]) {
      await captureStepScreen(stepIndex, step.guide, guidedSteps[stepIndex] && guidedSteps[stepIndex].title);
    }
    await backToOverview(step.nextTitle, step.label);
  }

  // ---- 9. The Close act: external sign-off, two signatures ----------------

  const alreadyClosed = resumed && resumeInfo.projectState === "CLOSED";
  await clickSideLink("Close act", `${runHash}/close`, "close act");
  if (alreadyClosed) {
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const text = main ? main.innerText : "";
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            !document.querySelector('section.advice[aria-label="Close the project"]') &&
            (text.includes("What a reviewer checks") || text.includes("Runs named by the act")),
        };
      },
      "the closed close act screen (project already CLOSED)",
      STEP_TIMEOUT_MS
    );
    await waitIdle(FAST_TIMEOUT_MS, "closed close act screen");
  } else {
    await waitForDom(
      () => ({
        ok:
          !document.getElementById("main").getAttribute("aria-busy") &&
          !!document.querySelector('section.advice[aria-label="Close the project"]'),
      }),
      "the close act screen with the closing panel",
      STEP_TIMEOUT_MS
    );
    await waitIdle(FAST_TIMEOUT_MS, "close act screen");
    await shot("close-act-before-signatures");
  }

  // Attach the external sign-off: the host reads the signed document from
  // this path, computes its BLAKE3 itself and keeps a copy (W0).
  const closePending = resumed && !!resumeInfo.closePending;
  const hasExternalSignoff = resumed && (resumeInfo.externalSignoffs || 0) > 0;
  let attached = hasExternalSignoff;
  if (!hasExternalSignoff) {
    const evidencePath = path.resolve(workDir, `evidence-${pid}-uat-sampling.txt`);
    fs.writeFileSync(evidencePath, "the UAT sampling plan and its result\n", "utf8");
    const details = page.locator("details.tech-detail", {
      hasText: "Attach an external sign-off",
    });
    if (!(await details.evaluate((el) => el.open).catch(() => false))) {
      await details.locator("summary").click();
    }
    await page.locator("#x-role").fill("sponsor_qa");
    await page.locator("#x-ref").fill("UAT-SAMPLING-0001");
    await page.locator("#x-path").fill(evidencePath);
    for (let attempt = 1; attempt <= 2; attempt += 1) {
      const startedMs = Date.now();
      const button = page.getByRole("button", { name: "Attach the sign-off", exact: true });
      await button.waitFor({ state: "visible", timeout: 15000 });
      if (await button.isDisabled()) {
        throw new Error("The button 'Attach the sign-off' is disabled on the close act screen");
      }
      note(`Attach an external sign-off: pressing "Attach the sign-off" (signoff.attach)${attempt > 1 ? ` (retry ${attempt})` : ""}`);
      const attachAct = beginAct("Attach an external sign-off", "signoff.attach", "Attach an external sign-off (sponsor_qa / UAT-SAMPLING-0001)");
      await button.click();
      await waitForDialog("Attach this sign-off?");
      const before = await clickConfirm();
      const hit = await waitForInvocation("signoff.attach", before, FAST_TIMEOUT_MS, "Attach the sign-off", {
        title: "Attach an external sign-off",
      });
      endAct(attachAct);
      if (hit.answer.kind !== "ready") {
        recordTiming("Attach an external sign-off (sponsor_qa / UAT-SAMPLING-0001)", "signoff.attach", startedMs, { refused: true, attempt });
        const captured = await captureRefusal({
          screen: "Close act — Attach an external sign-off",
          method: "signoff.attach",
          hit,
          extraShotName: `refused-signoff-attach${attempt > 1 ? `-attempt-${attempt}` : ""}`,
        });
        incidents.push(
          refusalRecord({
            screen: "Close act — Attach an external sign-off",
            method: "signoff.attach",
            attempt,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        if (attempt === 1) {
          await sleep(400);
          const stillOpen = await details.evaluate((el) => el.open).catch(() => false);
          if (!stillOpen) await details.locator("summary").click();
          continue;
        }
        throw new StepRefused({
          screen: "Close act — Attach an external sign-off",
          method: "signoff.attach",
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      recordTiming("Attach an external sign-off (sponsor_qa / UAT-SAMPLING-0001)", "signoff.attach", startedMs);
      attached = true;
      break;
    }
    if (!attached) throw new Error("signoff.attach was not completed");
    await waitForDom(
      () => {
        const main = document.getElementById("main");
        const text = main ? main.innerText : "";
        const band = document.getElementById("work-band");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            document.getElementById("confirm").open === false &&
            (text.includes("UAT-SAMPLING-0001") || text.includes("external sign-off(s) attached")),
        };
      },
      "the external sign-off listed on the close act screen",
      STEP_TIMEOUT_MS
    );
    note("external sign-off attached (signoff.attach, sponsor_qa / UAT-SAMPLING-0001)");
    await shot("close-act-signoff-attached");
  }

  async function signClose(buttonText, dialogTitle, label) {
    for (let attempt = 1; attempt <= 2; attempt += 1) {
      await waitForDom(
        (name) => {
          const main = document.getElementById("main");
          const band = document.getElementById("work-band");
          if (!main || main.getAttribute("aria-busy") === "true" || (band && !band.hidden)) return { ok: false, busy: true };
          if (document.getElementById("confirm").open) return { ok: false, dialog: true };
          const buttons = [...document.querySelectorAll('#main section.advice[aria-label="Close the project"] button')];
          const button = buttons.find((b) => b.textContent.trim() === name);
          if (!button) return { ok: false, found: false, name };
          const r = button.getBoundingClientRect();
          return { ok: !button.disabled && r.width > 0 && r.height > 0, found: true, disabled: button.disabled };
        },
        `the enabled button "${buttonText}" on the close act screen`,
        STEP_TIMEOUT_MS,
        buttonText
      );
      const button = page.getByRole("button", { name: buttonText, exact: true });
      if (await button.isDisabled()) {
        await shot(`close-blocked-${buttonText.replace(/\W+/g, "-").toLowerCase()}`);
        const why = await page.evaluate(() => {
          const panel = document.querySelector('section.advice[aria-label="Close the project"]');
          return panel ? panel.innerText.replace(/\s+/g, " ").trim() : "";
        });
        throw new Error(`The button "${buttonText}" is disabled on the close act screen: ${why}`);
      }
      note(`${label}: pressing "${buttonText}" (project.close)${attempt > 1 ? ` (retry ${attempt})` : ""}`);
      // The first signature answers what no file can say (docs/22 §6.2).
      if (await page.locator("#c-extract").count()) {
        await page.locator("#c-extract").selectOption("purge");
        await page.locator("#c-test-records").fill("The records of the rehearsal stay in the simulated test vault.");
      }
      const startedMs = Date.now();
      const closeActRec = beginAct(label, "project.close", label);
      await button.click();
      await waitForDialog(dialogTitle, 20000);
      const before = await clickConfirm();
      const hit = await waitForInvocation("project.close", before, STEP_TIMEOUT_MS, label, { title: label });
      endAct(closeActRec);
      if (hit.answer.kind !== "ready") {
        recordTiming(label, "project.close", startedMs, { refused: true, attempt });
        const captured = await captureRefusal({
          screen: `Close act — ${label}`,
          method: "project.close",
          hit,
          extraShotName: `refused-project-close${attempt > 1 ? `-attempt-${attempt}` : ""}`,
        });
        incidents.push(
          refusalRecord({
            screen: `Close act — ${label}`,
            method: "project.close",
            attempt,
            message: captured.message,
            answer: captured.answer,
            full: captured.full,
            dom: captured.dom,
            shot: captured.shot,
          })
        );
        if (attempt === 1) {
          await sleep(400);
          continue;
        }
        throw new StepRefused({
          screen: `Close act — ${label}`,
          method: "project.close",
          message: captured.message,
          dom: captured.dom,
          answer: captured.answer,
          full: captured.full,
        });
      }
      recordTiming(label, "project.close", startedMs, {
        state: (hit.answer.result || {}).state || null,
      });
      return hit;
    }
    throw new Error(`unreachable: signClose ${label}`);
  }

  // The project may already be CLOSED on a resumed run.
  if (!alreadyClosed) {
    // First signature: builds the act and signs it; the project stays OPEN.
    if (!closePending) {
      const hit = await signClose("Sign the close act (1 of 2)", "Sign the close act?", "Close act — first signature");
      const result = hit.answer.result || {};
      if (result.state && result.state !== "OPEN") {
        throw new Error(`After the first signature the project state is ${result.state}, expected OPEN`);
      }
      await waitForDom(
        () => {
          const main = document.getElementById("main");
          const text = main ? main.innerText : "";
          const band = document.getElementById("work-band");
          const next = [...document.querySelectorAll("#main button")].find(
            (b) => b.textContent.trim() === "Add the second signature"
          );
          return {
            ok:
              !!main &&
              main.getAttribute("aria-busy") !== "true" &&
              (!band || band.hidden) &&
              !!next &&
              !next.disabled &&
              text.includes("The act waits for its second signature"),
          };
        },
        "the close act waiting for its second signature",
        STEP_TIMEOUT_MS
      );
      note("close act signed once (project stays OPEN)");
      await shot("close-act-signed-once.png");
    }

    // Second signature: signs the same act and closes the project.
    {
      const hit = await signClose("Add the second signature", "Add the second signature?", "Close act — second signature");
      const result = hit.answer.result || {};
      if (result.state && result.state !== "CLOSED") {
        throw new Error(`After the second signature the project state is ${result.state}, expected CLOSED`);
      }
    }
  }
  await waitForDom(
    () => {
      const main = document.getElementById("main");
      const text = main ? main.innerText : "";
      const band = document.getElementById("work-band");
      return {
        ok:
          !!main &&
          main.getAttribute("aria-busy") !== "true" &&
          (!band || band.hidden) &&
          !document.querySelector('section.advice[aria-label="Close the project"]') &&
          (text.includes("What a reviewer checks") || text.includes("Runs named by the act")),
      };
    },
    "the close act of the closed project",
    STEP_TIMEOUT_MS
  );
  note("project closed after the second signature (project.close)");
  await shot("close-act-closed.png");
  if (!report.guideShots["close-act.png"]) {
    await guideShot("close-act.png", { selectors: ["#main .tiles .tile", "#main .meta-row .badge", "#main h1"] });
  }

  // ---- 9b. Run tools on the closed study: audit verify and goto ----------
  // Two acts of acts.js that change nothing, driven from the screen against
  // the live host: every chain verifies, and a cell address resolves.
  {
    const verified = await runToolCard(runHash, "audit.verify", "Verify every chain", "Verify the audit trail of this study?");
    if (verified.answer.kind !== "ready") throw new Error(`audit.verify from Run tools was refused: ${JSON.stringify(verified.answer).slice(0, 400)}`);
    const chains = ((verified.answer.result || {}).report || {}).chains || [];
    const broken = chains.filter((c) => c.status !== "OK");
    if (!chains.length || broken.length) throw new Error(`audit.verify from Run tools: ${chains.length} chain(s), ${broken.length} not OK`);
    note(`Run tools: audit.verify — ${chains.length} chain(s), all OK`);
    const found = await runToolCard(runHash, "goto", "Find it", null, { "act-goto-addr": "DM!A1" });
    if (found.answer.kind !== "ready") throw new Error(`goto from Run tools was refused: ${JSON.stringify(found.answer).slice(0, 400)}`);
    note(`Run tools: goto DM!A1 -> ${(found.answer.result || {}).qualified_address}`);
    await shot("run-tools");
  }

  // ---- 10. The project is CLOSED on the run overview ----------------------

  await clickSideLink("Overview", runHash, "run overview");
  await waitForDom(
    () => {
      const main = document.getElementById("main");
      const text = main ? main.innerText : "";
      const closedBadge = [...document.querySelectorAll("#main .badge")]
        .some((b) => b.textContent.includes("Project") && /CLOSED|Closed/.test(b.textContent));
      return {
        ok:
          !!main &&
          main.getAttribute("aria-busy") !== "true" &&
          closedBadge &&
          text.includes("This run is complete"),
      };
    },
    "the run overview showing the project closed",
    STEP_TIMEOUT_MS
  );
  await waitIdle(FAST_TIMEOUT_MS, "overview project closed");
  await shot("run-complete-project-closed");

  // guided.png and technical.png: the same closed overview, side by side.
  if (!report.guideShots["guided.png"]) {
    await guideShot("guided.png", { selectors: ["#main .tiles .tile", "#main .meta-row .badge", "#main h1"] });
  }

  // technical.png: the overview in Technical mode (light theme).
  await setMode("technical");
  await waitForDom(
    () => {
      const main = document.getElementById("main");
      const closedBadge = [...document.querySelectorAll("#main .badge")]
        .some((b) => b.textContent.includes("Project") && /CLOSED|Closed/.test(b.textContent));
      return {
        ok:
          !!main &&
          main.getAttribute("aria-busy") !== "true" &&
          document.body.dataset.mode === "technical" &&
          closedBadge,
      };
    },
    "the overview in Technical mode",
    STEP_TIMEOUT_MS
  );
  await waitIdle(FAST_TIMEOUT_MS, "technical overview");
  if (!report.guideShots["technical.png"]) {
    await guideShot("technical.png", { selectors: ["#main .tiles .tile", "#main .meta-row .badge", "#main h1"] });
  }
  await setMode("guided");
  await waitIdle(FAST_TIMEOUT_MS, "guided overview");

  // dark.png: the overview in the dark theme, Guided mode.
  await page.emulateMedia({ colorScheme: "dark" }).catch(() => {});
  await sleep(400);
  if (!report.guideShots["dark.png"]) {
    await guideShot("dark.png", { selectors: ["#main .tiles .tile", "#main .meta-row .badge", "#main h1"] });
  }
  await page.emulateMedia({ colorScheme: "light" }).catch(() => {});
  await sleep(250);

  // portfolio-board.png (the Kanban board with the closed study card) and
  // portfolio.png (the existing List view with the closed study row). W10
  // made the board the default view: the walk captures the board first and
  // then switches to List for the existing portfolio.png step, whose steps and
  // titles stay unchanged.
  await clickSideLink("All studies", "#/", "all studies");
  await waitForDom(
    () => {
      const main = document.getElementById("main");
      const band = document.getElementById("work-band");
      const board = main ? main.querySelector(".kanban-board") : null;
      const list = main ? main.querySelector(".study-list") : null;
      const rows = document.querySelectorAll("#main .study-row").length;
      return {
        ok: !!main && main.getAttribute("aria-busy") !== "true" && (!band || band.hidden) && (!!board || !!list || rows > 0),
        board: !!board,
        list: !!list,
      };
    },
    "the portfolio screen",
    FAST_TIMEOUT_MS
  );
  if (!report.guideShots["portfolio-board.png"]) {
    if (!(await page.evaluate(() => !!document.querySelector("#main .kanban-board")))) {
      const boardButton = page.locator('#main button[data-view="board"]').first();
      if (await boardButton.count()) {
        await boardButton.click();
        await waitIdle(FAST_TIMEOUT_MS, "portfolio board");
      }
    }
    const boardReady = await page.evaluate(() => !!document.querySelector("#main .kanban-board"));
    if (boardReady) {
      await waitForDom(
        () => {
          const main = document.getElementById("main");
          const band = document.getElementById("work-band");
          const cards = document.querySelectorAll("#main .kanban-card").length;
          return {
            ok: !!main && main.getAttribute("aria-busy") !== "true" && (!band || band.hidden) && cards > 0,
            cards,
          };
        },
        "the portfolio board with the study card",
        STEP_TIMEOUT_MS
      );
      await waitIdle(FAST_TIMEOUT_MS, "portfolio board");
      await guideShot("portfolio-board.png", { selectors: ["#main .kanban-card", "#main .kanban-col", "#main h1"] });
    } else {
      note("guide shot portfolio-board.png not captured: the portfolio board view is not in this interface");
    }
  }
  // Back to the List view for the existing portfolio.png step: the board and
  // the list share the same Board/List toggle.
  if (await page.evaluate(() => !!document.querySelector("#main .kanban-board"))) {
    const listButton = page.locator('#main button[data-view="list"]').first();
    if (await listButton.count()) {
      await listButton.click();
      await waitIdle(FAST_TIMEOUT_MS, "portfolio list");
    }
  }
  await waitForDom(
    (target) => {
      const main = document.getElementById("main");
      const links = [...document.querySelectorAll("#main .study-row a")];
      return {
        ok:
          !!main &&
          main.getAttribute("aria-busy") !== "true" &&
          (main.innerText.includes("Studies") || !!main.querySelector(".study-list")) &&
          links.some((c) => (c.getAttribute("href") || "").includes(target)),
      };
    },
    "the portfolio with the study row",
    FAST_TIMEOUT_MS,
    runHash
  );
  await waitIdle(FAST_TIMEOUT_MS, "portfolio");
  if (!report.guideShots["portfolio.png"]) {
    await guideShot("portfolio.png", { selectors: ["#main .study-row", "#main h1"] });
  }

  // Back to the run for its evidence screens (the portfolio sidebar has no run).
  await gotoHash(runHash, "run overview");
  await waitForDom(
    () => {
      const main = document.getElementById("main");
      return {
        ok:
          !!main &&
          main.getAttribute("aria-busy") !== "true" &&
          !!main.querySelector("h1") &&
          document.querySelectorAll("#side a").length > 0,
      };
    },
    "the run overview from the portfolio",
    STEP_TIMEOUT_MS
  );
  await waitIdle(STEP_TIMEOUT_MS, "run overview from the portfolio");

  // A last look at the evidence screens of the finished migration.
  for (const [linkText, view, shotName, guideName, marker] of [
    ["Sign-offs and cutover", "signoffs", "evidence-signoffs.png", "signoffs.png", "Cutover record"],
    ["Outcome", "outcome", "evidence-outcome.png", "outcome.png", "Readback from the simulated vault"],
    ["Loss register", "loss", "evidence-loss-register.png", "loss.png", "By reason"],
    ["Decisions", "decisions", "evidence-decisions.png", "decisions.png", "Decisions"],
    ["Close act", "close", "evidence-close-act.png", "close-act.png", "What a reviewer checks"],
    ["Audit trail", "audit", "evidence-audit-trail.png", "audit.png", "Audit trail"],
  ]) {
    await clickSideLink(linkText, `${runHash}/${view}`, view);
    await waitForDom(
      (want) => {
        const main = document.getElementById("main");
        const text = main ? main.innerText : "";
        const band = document.getElementById("work-band");
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            text.includes(want.marker),
        };
      },
      `the ${view} screen`,
      STEP_TIMEOUT_MS,
      { marker }
    );
    await waitIdle(FAST_TIMEOUT_MS, `${view} screen`);
    await shot(shotName);
    if (guideName && !report.guideShots[guideName]) {
      await guideShot(guideName, { selectors: ["#main .tiles .tile", "#main h1"] });
    }
  }

  // plan-steps.png and data-grid.png: the two W10 evidence views of the
  // finished migration, at the same 1440x900 viewport as the other captures.
  // A fresh walk already captured them with their screens live: plan-steps.png
  // from the step editor before sign-off 1 (captureStepPreview) and data-grid.png
  // right after GATE 3 (captureDataGrid), so this block only covers a resumed
  // walk that skipped those steps. plan-steps waits for the "Ordered steps"
  // tile; data-grid waits for real rows of the grid.table.grid served by
  // grid.page (at least one data row).
  for (const [view, guideName, title, marker, selectors] of [
    ["steps", "plan-steps.png", "Plan steps", "Ordered steps", ["#main .tiles .tile", "#main h1"]],
    ["grid", "data-grid.png", "Data grid", null, ["#main h1"]],
  ]) {
    if (report.guideShots[guideName]) continue;
    await gotoHash(`${runHash}/${view}`, `${view} view`);
    await waitForDom(
      (want) => {
        const main = document.getElementById("main");
        const band = document.getElementById("work-band");
        const h1 = main ? main.querySelector("h1") : null;
        const text = main ? main.innerText : "";
        // Data rows of the grid only: the close-act pair summary is a table.grid too.
        const gridRows = [...document.querySelectorAll("#main table.grid tbody tr")]
          .filter((tr) => tr.closest("table.grid.data-grid")).length;
        return {
          ok:
            !!main &&
            main.getAttribute("aria-busy") !== "true" &&
            (!band || band.hidden) &&
            !!h1 &&
            h1.textContent.trim() === want.title &&
            (want.marker ? text.includes(want.marker) : gridRows > 0),
          title: h1 ? h1.textContent.trim() : null,
          marker: want.marker || null,
          gridRows,
        };
      },
      `the ${view} screen`,
      STEP_TIMEOUT_MS,
      { title, marker }
    );
    await waitIdle(FAST_TIMEOUT_MS, `${view} screen`);
    await guideShot(guideName, { selectors });
  }

  // Best-effort catch-up of step captures that a resumed walk skipped.
  if (resumed) {
    const missing = [
      ["CREATED.png", 0],
      ["TRANSFORMED.png", 3],
      ["CHECKED.png", 4],
      ["REHEARSED.png", 5],
      ["LOADED.png", 8],
      ["VERIFIED.png", 9],
      ["REPORTED.png", 10],
      ["CLOSED.png", 11],
    ].filter(([name]) => !report.guideShots[name]);
    for (const [name, stepIndex] of missing) {
      try {
        await gotoHash(`${runHash}/step/${stepIndex}`, `step ${stepIndex} view`);
        await waitForDom(
          () => {
            const main = document.getElementById("main");
            const text = main ? main.innerText : "";
            return {
              ok:
                !!main &&
                main.getAttribute("aria-busy") !== "true" &&
                text.includes("Done") &&
                !!(main.querySelector("h1")),
            };
          },
          `the completed step ${stepIndex}`,
          STEP_TIMEOUT_MS
        );
        await guideShot(name, { selectors: ["#main .tiles .tile", "#main .badge[data-tone=\"ok\"]", "#main h1"] });
        note(`resume catch-up: ${name} captured from the step view`);
      } catch (err) {
        note(`resume catch-up: could not capture ${name}: ${String(err)}`);
      }
    }
    if (!report.guideShots["PLANNED.png"]) {
      try {
        await gotoHash(`${runHash}/plan`, "plan view");
        await waitForDom(
          () => ({ ok: document.getElementById("main").innerText.includes("Column mappings") }),
          "the plan screen",
          STEP_TIMEOUT_MS
        );
        await guideShot("PLANNED.png", { selectors: ["#main .tiles .tile", "#main h1"] });
      } catch (err) {
        note(`resume catch-up: could not capture PLANNED.png: ${String(err)}`);
      }
    }
    for (const name of ["SIGNED_OFF_1.png", "SIGNED_OFF_2.png", "CUTOVER.png"]) {
      if (!report.guideShots[name]) {
        try {
          await gotoHash(`${runHash}/signoffs`, "signoffs view");
          await waitForDom(
            () => ({ ok: document.getElementById("main").innerText.includes("Sign-offs and cutover") }),
            "the signoffs screen",
            STEP_TIMEOUT_MS
          );
          await guideShot(name, { selectors: ["#main .tiles .tile", "#main h1"] });
        } catch (err) {
          note(`resume catch-up: could not capture ${name}: ${String(err)}`);
        }
      }
    }
  }

  writeShotsJson();
  report.identity = {
    capturesChecked: identityChecked.captures,
    forbiddenTokens: identityChecked.tokens,
    leaks: identityLeaks,
  };
  if (identityLeaks.length) {
    throw new Error(
      `The real account identity leaked into the browser DOM in ${identityLeaks.length} place(s): ${JSON.stringify(identityLeaks.slice(0, 5))}`
    );
  }
  listening = false;
  return {
    ok: true,
    pid,
    runId,
    projectHash,
    shots,
    timeline,
    guide: report.guide,
    guideShots,
  };
}

// ---- Direct runner (when executed as a script) ------------------------------

function findBrowser() {
  for (const candidate of BROWSER_CANDIDATES) {
    if (candidate && fs.existsSync(candidate)) return candidate;
  }
  throw new Error(
    "No installed Chrome or Edge found; set CRUCIBLE_E2E_BROWSER to its executable path"
  );
}

function ffmpegInPath() {
  try {
    const probe = spawnSync("ffmpeg", ["-version"], { encoding: "utf8", timeout: 15000 });
    return probe.status === 0 && !probe.error;
  } catch {
    return false;
  }
}

function makeSpeedup(videoPath, videoDir, result) {
  if (process.env.CRUCIBLE_E2E_SPEEDUP !== "1") return;
  if (!ffmpegInPath()) {
    result.speedup = {
      ok: false,
      skipped: true,
      reason: "ffmpeg is not available in PATH; no accelerated copy was produced",
    };
    console.log("walk: speedup requested but ffmpeg is not in PATH; skipped");
    return;
  }
  const factor = Number(process.env.CRUCIBLE_E2E_SPEEDUP_FACTOR || 8);
  const fast = path.join(videoDir, `e2e-walk-fast-x${factor}.webm`);
  const run = spawnSync(
    "ffmpeg",
    [
      "-y",
      "-i",
      videoPath,
      "-filter:v",
      `setpts=PTS/${factor}`,
      "-an",
      "-c:v",
      "libvpx-vp9",
      "-b:v",
      "0",
      "-crf",
      "35",
      fast,
    ],
    { encoding: "utf8", timeout: 30 * 60 * 1000 }
  );
  if (run.status === 0 && fs.existsSync(fast)) {
    result.speedup = { ok: true, factor, video: fast };
    console.log(`walk: accelerated video (x${factor}) -> ${fast}`);
  } else {
    result.speedup = {
      ok: false,
      reason: (run.stderr || run.error || "ffmpeg failed").toString().slice(-2000),
    };
    console.log("walk: ffmpeg failed to produce the accelerated video");
  }
}

async function main() {
  const [baseUrl, configPath, screenshotsDir, resultFile] = process.argv.slice(2);
  if (!baseUrl || !configPath || !screenshotsDir || !resultFile) {
    console.error(
      "usage: node walk.mjs <baseUrl> <configPath> <screenshotsDir> <resultFile>"
    );
    process.exit(2);
  }
  const pid = process.env.CRUCIBLE_E2E_PROJECT || "prj_a-control";
  const toolsDir = DEFAULT_TOOLS_DIR;
  const workDir = process.env.CRUCIBLE_E2E_WORK || path.dirname(resultFile) || DEFAULT_WORK_DIR;
  const guideDir = process.env.CRUCIBLE_E2E_GUIDE_DIR || path.join(workDir, "guide");
  const videoDir = process.env.CRUCIBLE_E2E_VIDEO_DIR || path.join(workDir, "video");
  fs.mkdirSync(videoDir, { recursive: true });
  fs.mkdirSync(guideDir, { recursive: true });
  fs.mkdirSync(path.dirname(resultFile), { recursive: true });

  if (!process.env.PLAYWRIGHT_BROWSERS_PATH) {
    // Playwright's video recorder needs its ffmpeg binary; it is kept next to
    // playwright-core under the tools directory (no global install).
    process.env.PLAYWRIGHT_BROWSERS_PATH = path.join(toolsDir, "pw-browsers");
  }
  const requireFromTools = createRequire(path.join(toolsDir, "package.json"));
  let chromium;
  try {
    ({ chromium } = requireFromTools("playwright-core"));
  } catch (err) {
    console.error(
      `walk: playwright-core is not installed under ${toolsDir}: ${err.message}`
    );
    process.exit(2);
  }
  const executablePath = findBrowser();
  const headed = process.env.CRUCIBLE_E2E_HEADED === "1";
  const browser = await chromium.launch({
    executablePath,
    headless: !headed,
    args: ["--disable-dev-shm-usage", "--hide-scrollbars"],
  });
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
    colorScheme: "light",
    recordVideo: { dir: videoDir, size: { width: 1440, height: 900 } },
  });
  const videoStartEpochMs = Date.now();
  const page = await context.newPage();
  page.setDefaultTimeout(30000);
  const consoleErrors = [];
  page.on("pageerror", (err) => consoleErrors.push(String(err)));
  const video = page.video();
  const result = {
    ok: false,
    browser: { executablePath, headless: !headed, deviceScaleFactor: 2, viewport: { width: 1440, height: 900 } },
    startedAt: new Date().toISOString(),
    videoStartEpochMs,
    shots: [],
    consoleErrors,
  };
  try {
    const outcome = await walk(page, {
      baseUrl,
      configPath,
      screenshotsDir,
      workDir,
      guideDir,
      videoStartEpochMs,
      pid,
      report: result,
      log: (line) => console.log(line),
    });
    Object.assign(result, outcome);
    result.guideShots = result.guideShots || {};
    result.ok = true;
  } catch (err) {
    result.ok = false;
    if (err instanceof StepRefused) {
      result.stopped = {
        screen: err.screen,
        method: err.method,
        message: err.message,
        dom: err.dom,
        answer: err.answer,
        full: err.full,
      };
    } else {
      result.harnessError = String((err && err.stack) || err);
      try {
        const file = path.join(screenshotsDir, "zz-failure.png");
        await page.screenshot({ path: file, fullPage: true });
        result.shots.push(file);
      } catch {
        /* the page may already be gone */
      }
    }
  } finally {
    result.finishedAt = new Date().toISOString();
    try {
      await context.close();
    } catch {
      /* ignore */
    }
    await browser.close();
    if (video) {
      try {
        const recorded = await video.path();
        if (recorded && fs.existsSync(recorded)) {
          const stable = path.join(videoDir, "e2e-walk.webm");
          try {
            fs.renameSync(recorded, stable);
          } catch {
            fs.copyFileSync(recorded, stable);
            try {
              fs.unlinkSync(recorded);
            } catch {
              /* keep the original if it cannot be removed */
            }
          }
          result.video = stable;
          makeSpeedup(stable, videoDir, result);
        }
      } catch (err) {
        result.videoError = String(err);
      }
    }
  }
  fs.writeFileSync(resultFile, JSON.stringify(result, null, 2), "utf8");
  console.log(
    `walk: ${result.ok ? "COMPLETE" : result.stopped ? "STOPPED (host refusal)" : "FAILED (harness)"} · ${result.shots.length} screenshots · video ${result.video || "none"}`
  );
  if (!result.ok) {
    if (result.stopped) {
      console.log(`walk: ${result.stopped.screen} · ${result.stopped.method} · ${result.stopped.message}`);
    } else if (result.harnessError) {
      console.log(result.harnessError);
    }
  }
  process.exit(result.ok ? 0 : 1);
}

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(__filename)) {
  main().catch((err) => {
    console.error(err);
    process.exit(1);
  });
}
