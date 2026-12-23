#!/usr/bin/env node
/**
 * Zero-install Headless Chrome CDP verifier for AegisDroid desktop UI shell.
 * Uses Node 22 built-in WebSocket + in-process HTTP server on 127.0.0.1:0.
 * Verifies all 13 scenarios from spec_miner_survey_2/handoff.md §5.
 *
 * Usage:
 *   node scripts/verify-ui.mjs [--dist apps/desktop/dist] [--json-out path/to/metrics.json]
 */

import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "..");

const MIME_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".wasm": "application/wasm",
  ".ico": "image/x-icon",
};

function parseArgs(argv) {
  const opts = {
    distDir: path.join(REPO_ROOT, "apps/desktop/dist"),
    jsonOut: null,
  };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--dist" && argv[i + 1]) {
      opts.distDir = path.resolve(argv[++i]);
    } else if (argv[i] === "--json-out" && argv[i + 1]) {
      opts.jsonOut = path.resolve(argv[++i]);
    }
  }
  return opts;
}

function findChromeBinary() {
  const candidates = [
    process.env.CHROME,
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ].filter(Boolean);
  for (const bin of candidates) {
    if (fs.existsSync(bin)) return bin;
  }
  throw new Error(`No Chrome/Chromium binary found. Checked: ${candidates.join(", ")}`);
}

function startStaticServer(rootDir) {
  if (!fs.existsSync(path.join(rootDir, "index.html"))) {
    throw new Error(`Built UI not found at ${rootDir}/index.html. Run: cd apps/desktop && bun run build`);
  }
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const reqUrl = new URL(req.url || "/", "http://127.0.0.1");
      let relPath = decodeURIComponent(reqUrl.pathname);
      if (relPath === "/") relPath = "/index.html";
      const filePath = path.resolve(rootDir, "." + relPath);
      if (!filePath.startsWith(rootDir)) {
        res.writeHead(403);
        res.end("Forbidden");
        return;
      }
      fs.readFile(filePath, (err, data) => {
        if (err) {
          if (relPath !== "/index.html" && !path.extname(relPath)) {
            fs.readFile(path.join(rootDir, "index.html"), (e2, html) => {
              if (e2) {
                res.writeHead(404);
                res.end("Not found");
                return;
              }
              res.writeHead(200, { "Content-Type": MIME_TYPES[".html"] });
              res.end(html);
            });
            return;
          }
          res.writeHead(404);
          res.end("Not found");
          return;
        }
        const ext = path.extname(filePath).toLowerCase();
        res.writeHead(200, { "Content-Type": MIME_TYPES[ext] || "application/octet-stream" });
        res.end(data);
      });
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, port: addr.port, url: `http://127.0.0.1:${addr.port}/` });
    });
  });
}

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function launchChrome(chromeBin, userDataDir) {
  const args = [
    "--headless=new",
    "--no-sandbox",
    "--disable-gpu-sandbox",
    "--disable-dev-shm-usage",
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--disable-background-timer-throttling",
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    `--user-data-dir=${userDataDir}`,
    "--remote-debugging-port=0",
    "about:blank",
  ];
  const proc = spawn(chromeBin, args, { stdio: ["ignore", "pipe", "pipe"] });
  const wsUrl = await new Promise((resolve, reject) => {
    let stderr = "";
    const timer = setTimeout(() => {
      reject(new Error(`Timed out waiting for Chrome DevTools WS URL. stderr:\n${stderr}`));
    }, 15000);
    proc.stderr.on("data", (chunk) => {
      stderr += chunk.toString("utf8");
      const m = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m) {
        clearTimeout(timer);
        resolve(m[1]);
      }
    });
    proc.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`Chrome exited early with code ${code}. stderr:\n${stderr}`));
    });
  });
  return { proc, wsUrl };
}

class CdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
    this.ws = null;
  }

  async connect() {
    this.ws = new WebSocket(this.wsUrl);
    await new Promise((resolve, reject) => {
      this.ws.addEventListener("open", resolve, { once: true });
      this.ws.addEventListener("error", (ev) => reject(ev.error || new Error("WebSocket error")), { once: true });
    });
    this.ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(typeof ev.data === "string" ? ev.data : ev.data.toString());
      if (msg.id && this.pending.has(msg.id)) {
        const entry = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) entry.reject(new Error(`CDP ${entry.method}: ${msg.error.message}`));
        else entry.resolve(msg.result);
      } else if (msg.method) {
        const fns = this.listeners.get(msg.method);
        if (fns) {
          for (const fn of fns) fn(msg.params, msg.sessionId);
        }
      }
    });
  }

  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }

  send(method, params = {}, sessionId = undefined) {
    const id = this.nextId++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { method, resolve, reject });
      this.ws.send(JSON.stringify(payload));
    });
  }

  async eval(sessionId, expression, awaitPromise = true) {
    const res = await this.send(
      "Runtime.evaluate",
      {
        expression,
        returnByValue: true,
        awaitPromise,
      },
      sessionId,
    );
    if (res.exceptionDetails) {
      const desc = res.exceptionDetails.exception?.description || res.exceptionDetails.text;
      throw new Error(`Eval error: ${desc}`);
    }
    return res.result?.value;
  }

  close() {
    try {
      this.ws?.close();
    } catch {
      // ignore close errors
    }
  }
}

async function cleanupDir(dirPath) {
  for (let attempt = 0; attempt < 10; attempt++) {
    try {
      fs.rmSync(dirPath, { recursive: true, force: true });
      return;
    } catch {
      await sleep(150);
    }
  }
}

async function killProcess(proc) {
  if (!proc || proc.exitCode !== null) return;
  try {
    proc.kill("SIGTERM");
  } catch {
    return;
  }
  const exited = await Promise.race([
    new Promise((r) => proc.once("exit", () => r(true))),
    sleep(2500).then(() => false),
  ]);
  if (!exited) {
    try {
      proc.kill("SIGKILL");
    } catch {
      // ignore
    }
    await new Promise((r) => proc.once("exit", () => r(true))).catch(() => {});
  }
}

function assert(cond, message) {
  if (!cond) throw new Error(message);
}

function percentile(values, p) {
  if (!values.length) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const chromeBin = findChromeBinary();
  const profileDir = fs.mkdtempSync(path.join(os.tmpdir(), "aegis-verify-ui-"));
  const { server, port, url } = await startStaticServer(opts.distDir);

  let chromeProc = null;
  let cdp = null;
  const results = [];
  const exceptions = [];
  const consoleErrors = [];
  const extRequests = [];
  const metrics = {
    schemaVersion: "1.0.0",
    generatedAt: new Date().toISOString(),
    chromeBinary: chromeBin,
    chromeVersion: null,
    viewportPrimary: "1280x800",
    viewportCompact: "900x700",
    jsHeapUsedMb: null,
    sendBtnRendersBefore: null,
    sendBtnRendersAfter: null,
    sendBtnRendersDelta: null,
    sidebarDragFrameP95Ms: null,
    liquidGlassDefaultTier: null,
    liquidGlassFallbackTier: null,
    liquidGlassBudgetCapMs: 1.5,
    uncaughtExceptions: 0,
    consoleErrors: 0,
    externalRequests: 0,
    scenariosPassed: 0,
    scenariosTotal: 13,
    scenarios: [],
  };

  async function runScenario(id, name, fn) {
    const t0 = Date.now();
    try {
      const detail = await fn();
      results.push({ id, name, pass: true, durationMs: Date.now() - t0, detail: detail ?? "ok" });
      console.log(`PASS [${id}/13] ${name}`);
    } catch (err) {
      results.push({ id, name, pass: false, durationMs: Date.now() - t0, error: err.message });
      console.error(`FAIL [${id}/13] ${name}: ${err.message}`);
    }
  }

  try {
    const launched = await launchChrome(chromeBin, profileDir);
    chromeProc = launched.proc;
    cdp = new CdpClient(launched.wsUrl);
    await cdp.connect();

    const ver = await cdp.send("Browser.getVersion");
    metrics.chromeVersion = ver.product;

    const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });

    await cdp.send("Page.enable", {}, sessionId);
    await cdp.send("Runtime.enable", {}, sessionId);
    await cdp.send("Log.enable", {}, sessionId);
    await cdp.send("Network.enable", {}, sessionId);
    await cdp.send("Performance.enable", {}, sessionId);

    cdp.on("Runtime.exceptionThrown", (params) => {
      exceptions.push(params.exceptionDetails?.exception?.description || params.exceptionDetails?.text || "exception");
    });
    cdp.on("Log.entryAdded", (params) => {
      if (params.entry?.level === "error") consoleErrors.push(params.entry.text);
    });
    cdp.on("Runtime.consoleAPICalled", (params) => {
      if (params.type === "error") {
        consoleErrors.push((params.args || []).map((a) => a.value ?? a.description ?? "").join(" "));
      }
    });
    cdp.on("Network.requestWillBeSent", (params) => {
      const reqUrl = params.request?.url || "";
      if (
        !reqUrl.startsWith(`http://127.0.0.1:${port}`) &&
        !reqUrl.startsWith("data:") &&
        !reqUrl.startsWith("blob:") &&
        reqUrl !== "about:blank"
      ) {
        extRequests.push(reqUrl);
      }
    });

    await cdp.send(
      "Emulation.setDeviceMetricsOverride",
      { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false },
      sessionId,
    );

    await cdp.send("Page.navigate", { url }, sessionId);
    await sleep(600);
    await cdp.eval(sessionId, "document.fonts.ready.then(() => true)");
    await sleep(200);

    // Scenario 1: Sidebar drag, rubber-band, 50% snap & reopen
    await runScenario(1, "Sidebar drag, rubber-band, 50% snap & reopen", async () => {
      const info = await cdp.eval(
        sessionId,
        `(() => {
          const handle = document.querySelector('[data-testid="sidebar-drag-handle"]');
          const drawer = document.querySelector('[data-testid="sidebar-drawer"]');
          const rail = document.querySelector('nav[aria-label="Primary sections"]');
          if (!handle || !drawer || !rail) return null;
          const hRect = handle.getBoundingClientRect();
          const dRect = drawer.getBoundingClientRect();
          const rRect = rail.getBoundingClientRect();
          return {
            cursor: getComputedStyle(handle).cursor,
            handleX: hRect.left + hRect.width / 2,
            handleY: 320,
            drawerWidth: dRect.width,
            railWidth: rRect.width,
          };
        })()`,
      );
      assert(info, "Sidebar elements missing");
      assert(info.cursor === "ew-resize", `Expected ew-resize cursor, got ${info.cursor}`);
      assert(Math.abs(info.railWidth - 52) <= 1, `Expected 52px rail, got ${info.railWidth}`);
      assert(Math.abs(info.drawerWidth - 236) <= 2, `Expected 236px drawer, got ${info.drawerWidth}`);

      // Hover seam
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: info.handleX, y: info.handleY }, sessionId);
      // Start rAF frame sampler in page for sidebar drag p95
      await cdp.eval(
        sessionId,
        `(() => {
          window.__dragFrameDeltas = [];
          window.__dragSampleActive = true;
          let last = performance.now();
          function tick(now) {
            if (!window.__dragSampleActive) return;
            window.__dragFrameDeltas.push(now - last);
            last = now;
            requestAnimationFrame(tick);
          }
          requestAnimationFrame(tick);
        })()`,
      );

      // Drag right to rubber-band limit (x=360 -> raw overshoot > 280)
      await cdp.send(
        "Input.dispatchMouseEvent",
        { type: "mousePressed", x: info.handleX, y: info.handleY, button: "left", clickCount: 1 },
        sessionId,
      );
      for (const x of [310, 340, 370, 410]) {
        await cdp.send(
          "Input.dispatchMouseEvent",
          { type: "mouseMoved", x, y: info.handleY, button: "left", buttons: 1 },
          sessionId,
        );
        await sleep(16);
      }
      const rubberWidth = await cdp.eval(
        sessionId,
        `document.querySelector('[data-testid="sidebar-drawer"]').getBoundingClientRect().width`,
      );
      assert(rubberWidth > 236 && rubberWidth <= 280.5, `Rubber-band width out of bounds: ${rubberWidth}`);

      // Drag to mid-width (~140px drawer) and verify zero label wrap
      for (const x of [310, 260, 220, 192]) {
        await cdp.send(
          "Input.dispatchMouseEvent",
          { type: "mouseMoved", x, y: info.handleY, button: "left", buttons: 1 },
          sessionId,
        );
        await sleep(16);
      }
      const wrappedLabels = await cdp.eval(
        sessionId,
        `(() => {
          const drawer = document.querySelector('[data-testid="sidebar-drawer"]');
          const spans = Array.from(drawer.querySelectorAll('span')).filter((s) => {
            const txt = (s.textContent || "").trim();
            return txt.length > 0 && s.children.length === 0;
          });
          return spans.filter((s) => s.getClientRects().length > 1).map((s) => s.textContent.trim());
        })()`,
      );
      assert(wrappedLabels.length === 0, `Wrapped labels at mid-drag: ${wrappedLabels.join(", ")}`);

      // Drag below 50% threshold (x=130 -> drawer ~78px < 118px) and release
      for (const x of [165, 130]) {
        await cdp.send(
          "Input.dispatchMouseEvent",
          { type: "mouseMoved", x, y: info.handleY, button: "left", buttons: 1 },
          sessionId,
        );
        await sleep(16);
      }
      const frameDeltas = await cdp.eval(
        sessionId,
        `(() => { window.__dragSampleActive = false; return window.__dragFrameDeltas || []; })()`,
      );
      metrics.sidebarDragFrameP95Ms = Number(percentile(frameDeltas, 95).toFixed(2));

      await cdp.send(
        "Input.dispatchMouseEvent",
        { type: "mouseReleased", x: 130, y: info.handleY, button: "left", clickCount: 1 },
        sessionId,
      );

      let collapsed = null;
      const collapseDeadline = Date.now() + 3500;
      while (Date.now() < collapseDeadline) {
        await sleep(120);
        collapsed = await cdp.eval(
          sessionId,
          `({
            drawerWidth: document.querySelector('[data-testid="sidebar-drawer"]').getBoundingClientRect().width,
            railWidth: document.querySelector('nav[aria-label="Primary sections"]').getBoundingClientRect().width,
            handleX: (() => {
              const r = document.querySelector('[data-testid="sidebar-drag-handle"]').getBoundingClientRect();
              return r.left + r.width / 2;
            })(),
          })`,
        );
        if (collapsed.drawerWidth <= 1) break;
      }
      assert(collapsed.drawerWidth <= 1, `Expected collapsed drawer <=1px, got ${collapsed.drawerWidth}`);
      assert(Math.abs(collapsed.railWidth - 52) <= 1, `Expected rail 52px when collapsed, got ${collapsed.railWidth}`);

      // Drag rail edge rightward to reopen past 50% (x=250 -> drawer ~198px)
      await cdp.send(
        "Input.dispatchMouseEvent",
        { type: "mousePressed", x: collapsed.handleX, y: info.handleY, button: "left", clickCount: 1 },
        sessionId,
      );
      for (const x of [100, 150, 200, 250]) {
        await cdp.send(
          "Input.dispatchMouseEvent",
          { type: "mouseMoved", x, y: info.handleY, button: "left", buttons: 1 },
          sessionId,
        );
        await sleep(16);
      }
      await cdp.send(
        "Input.dispatchMouseEvent",
        { type: "mouseReleased", x: 250, y: info.handleY, button: "left", clickCount: 1 },
        sessionId,
      );

      let reopenedWidth = 0;
      const reopenDeadline = Date.now() + 3500;
      while (Date.now() < reopenDeadline) {
        await sleep(120);
        reopenedWidth = await cdp.eval(
          sessionId,
          `document.querySelector('[data-testid="sidebar-drawer"]').getBoundingClientRect().width`,
        );
        if (Math.abs(reopenedWidth - 236) <= 2) break;
      }
      assert(Math.abs(reopenedWidth - 236) <= 2, `Expected reopened drawer 236px +/-2, got ${reopenedWidth}`);
      return {
        rubberWidth: Number(rubberWidth.toFixed(1)),
        reopenedWidth: Number(reopenedWidth.toFixed(1)),
        dragFrameP95Ms: metrics.sidebarDragFrameP95Ms,
      };
    });

    // Scenario 2: AI bar Ctrl+Space collapse & expand + capsule styles
    await runScenario(2, "AI bar Ctrl+Space collapse & expand + capsule styles", async () => {
      const dispatchCtrlSpace = async () => {
        await cdp.send(
          "Input.dispatchKeyEvent",
          { type: "keyDown", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 },
          sessionId,
        );
        await cdp.send(
          "Input.dispatchKeyEvent",
          { type: "keyUp", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 },
          sessionId,
        );
      };

      await dispatchCtrlSpace();
      await sleep(120);
      const collapsed = await cdp.eval(
        sessionId,
        `({
          barPresent: Boolean(document.querySelector('[data-testid="ai-prompt-bar"]')),
          pillPresent: Boolean(document.querySelector('[data-testid="ai-bar-restore-pill"]')),
        })`,
      );
      assert(!collapsed.barPresent && collapsed.pillPresent, `AI bar failed to collapse: ${JSON.stringify(collapsed)}`);

      await dispatchCtrlSpace();
      await sleep(120);
      const expanded = await cdp.eval(
        sessionId,
        `(() => {
          const bar = document.querySelector('[data-testid="ai-prompt-bar"]');
          const input = document.querySelector('[data-testid="ai-prompt-input"]');
          if (!bar || !input) return null;
          const cs = getComputedStyle(bar);
          return {
            focused: document.activeElement === input,
            bg: cs.backgroundColor,
            radius: cs.borderRadius,
            backdrop: cs.backdropFilter || cs.webkitBackdropFilter,
            borderColor: cs.borderColor,
            borderWidth: cs.borderWidth,
          };
        })()`,
      );
      assert(expanded, "AI bar did not re-expand");
      assert(expanded.focused, "AI prompt input not focused after Ctrl+Space expand");
      assert(expanded.bg === "rgba(16, 18, 22, 0.86)", `Unexpected capsule bg: ${expanded.bg}`);
      assert(expanded.radius === "24px", `Unexpected capsule radius: ${expanded.radius}`);
      assert(
        expanded.backdrop.includes("blur(20px)") && expanded.backdrop.includes("saturate(1.6)"),
        `Unexpected capsule backdrop-filter: ${expanded.backdrop}`,
      );
      return expanded;
    });

    // Scenario 3: MetallicGlassSendButton pointer tracking & zero React re-renders
    await runScenario(3, "MetallicGlassSendButton tracking & zero React re-renders", async () => {
      const init = await cdp.eval(
        sessionId,
        `(() => {
          const btn = document.querySelector('[data-testid="metallic-send-button"]');
          const core = btn?.querySelector('.aegis-send-btn-core');
          if (!btn || !core) return null;
          const r = btn.getBoundingClientRect();
          const c = core.getBoundingClientRect();
          return {
            renders: window.__sendBtnRenders,
            w: r.width,
            h: r.height,
            cx: r.left + r.width / 2,
            cy: r.top + r.height / 2,
            coreW: c.width,
            coreH: c.height,
            coreBg: getComputedStyle(core).backgroundColor,
          };
        })()`,
      );
      assert(init, "MetallicGlassSendButton missing");
      assert(Math.abs(init.w - 40) <= 0.5 && Math.abs(init.h - 40) <= 0.5, `Expected 40x40 outer, got ${init.w}x${init.h}`);
      assert(Math.abs(init.coreW - 35) <= 0.5 && Math.abs(init.coreH - 35) <= 0.5, `Expected 35x35 core, got ${init.coreW}x${init.coreH}`);
      assert(init.coreBg === "rgb(9, 10, 13)", `Expected core rgb(9, 10, 13), got ${init.coreBg}`);

      const angles = new Set();
      const bezelBgs = new Set();
      let maxHalo = 0;
      const steps = 42;
      for (let i = 0; i < steps; i++) {
        const theta = (i / steps) * Math.PI * 2;
        const x = init.cx + Math.cos(theta) * 80;
        const y = init.cy + Math.sin(theta) * 80;
        await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }, sessionId);
        if (i % 4 === 0) {
          await sleep(18);
          const s = await cdp.eval(
            sessionId,
            `(() => {
              const btn = document.querySelector('[data-testid="metallic-send-button"]');
              const bezel = btn.querySelector('.aegis-send-btn-bezel');
              const halo = btn.querySelector('.aegis-send-btn-halo');
              const bezelCs = getComputedStyle(bezel);
              const haloCs = getComputedStyle(halo);
              return {
                angle: bezelCs.getPropertyValue('--btn-angle').trim(),
                bezelBg: bezelCs.backgroundImage,
                halo: parseFloat(haloCs.opacity || '0'),
              };
            })()`,
          );
          if (s.angle) angles.add(s.angle);
          if (s.bezelBg) bezelBgs.add(s.bezelBg);
          if (s.halo > maxHalo) maxHalo = s.halo;
        }
      }
      assert(angles.size >= 6, `Expected inherited --btn-angle rotation on bezel, got ${angles.size} unique values`);
      assert(bezelBgs.size >= 6, `Expected bezel background-image rotation across sweep, got ${bezelBgs.size} unique values`);
      assert(maxHalo > 0.12, `Expected computed halo opacity peak near close pointer, got ${maxHalo}`);

      // Far pointer dist=280px -> wait for spring settle -> halo drops to ~0
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: init.cx - 280, y: init.cy }, sessionId);
      await sleep(550);
      const farHalo = await cdp.eval(
        sessionId,
        `parseFloat(getComputedStyle(document.querySelector('[data-testid="metallic-send-button"] .aegis-send-btn-halo')).opacity || '0')`,
      );
      assert(farHalo <= 0.02, `Expected computed halo ~0 at dist=280px, got ${farHalo}`);

      // Hover center -> arrow nudges -1.5px Y
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: init.cx, y: init.cy }, sessionId);
      await sleep(360);
      const hoverState = await cdp.eval(
        sessionId,
        `(() => {
          const btn = document.querySelector('[data-testid="metallic-send-button"]');
          const arrow = btn.querySelector('.aegis-send-btn-arrow');
          const tr = getComputedStyle(arrow).transform;
          const mat = tr && tr !== 'none' ? new DOMMatrixReadOnly(tr) : { m42: 0 };
          return {
            hovered: btn.dataset.hovered,
            transform: tr,
            translateY: Number(mat.m42.toFixed(4)),
            rendersAfter: window.__sendBtnRenders,
          };
        })()`,
      );
      assert(hoverState.hovered === "true", "Expected data-hovered='true' over send button center");
      assert(
        Math.abs(hoverState.translateY - (-1.5)) <= 0.05,
        `Expected arrow Y nudge -1.5px (+/-0.05) on hover, got ${hoverState.translateY} (${hoverState.transform})`,
      );
      assert(
        hoverState.rendersAfter === init.renders,
        `React re-render leak detected: ${init.renders} -> ${hoverState.rendersAfter}`,
      );
      metrics.sendBtnRendersBefore = init.renders;
      metrics.sendBtnRendersAfter = hoverState.rendersAfter;
      metrics.sendBtnRendersDelta = hoverState.rendersAfter - init.renders;
      return {
        outer: `${init.w}x${init.h}`,
        core: `${init.coreW}x${init.coreH}`,
        uniqueAngles: angles.size,
        maxHalo: Number(maxHalo.toFixed(3)),
        farHalo: Number(farHalo.toFixed(4)),
        rendersDelta: metrics.sendBtnRendersDelta,
      };
    });

    // Scenario 4: Living Glow Voice Bar RMS/FFT + mode pill cycling
    await runScenario(4, "Living Glow Voice Bar RMS/FFT & mode selector cycling", async () => {
      const measureBand = async (val) => {
        await cdp.eval(sessionId, `window.__setVoiceBands(new Array(24).fill(${val}))`);
        await sleep(120);
        return await cdp.eval(
          sessionId,
          `(() => {
            const c = document.querySelector('[data-testid="living-glow-wave"]');
            const ctx = c.getContext('2d');
            const img = ctx.getImageData(0, 0, c.width, c.height).data;
            let nonZero = 0;
            let alphaSum = 0;
            for (let i = 3; i < img.length; i += 4) {
              if (img[i] > 0) {
                nonZero++;
                alphaSum += img[i];
              }
            }
            return { rms: parseFloat(c.dataset.rms || '0'), nonZero, alphaSum };
          })()`,
        );
      };

      const silent = await measureBand(0.0);
      const mid = await measureBand(0.55);
      const peak = await measureBand(0.95);
      await cdp.eval(sessionId, `window.__setVoiceBands(null)`);

      assert(silent.rms <= 0.01 && silent.nonZero === 0, `Expected silent glow cleared, got ${JSON.stringify(silent)}`);
      assert(mid.rms >= 0.5 && mid.alphaSum > silent.alphaSum, `Mid glow did not activate: ${JSON.stringify(mid)}`);
      assert(peak.rms >= 0.9 && peak.alphaSum > mid.alphaSum, `Peak glow not stronger than mid: ${JSON.stringify(peak)}`);

      const expectedModes = ["Local GGUF", "Vision Agent", "Fast Macro", "Auto"];
      const observedModes = [];
      for (const mode of expectedModes) {
        await cdp.eval(sessionId, `document.querySelector('[data-testid="ai-mode-pill"]').click()`);
        await sleep(60);
        await cdp.eval(
          sessionId,
          `(() => {
            const opt = Array.from(document.querySelectorAll('[role="option"]')).find(o => o.textContent.trim() === ${JSON.stringify(mode)});
            if (!opt) throw new Error('Mode option missing: ' + ${JSON.stringify(mode)});
            opt.click();
          })()`,
        );
        await sleep(60);
        const label = await cdp.eval(sessionId, `document.querySelector('[data-testid="ai-mode-pill"]').textContent.trim()`);
        observedModes.push(label);
      }
      assert(
        JSON.stringify(observedModes) === JSON.stringify(expectedModes),
        `Mode cycling mismatch: ${JSON.stringify(observedModes)}`,
      );
      return { silent, mid, peak, observedModes };
    });

    // Scenario 5: Liquid Glass fallback & <= 1.5ms/frame budget guard
    await runScenario(5, "Liquid Glass fallback & <= 1.5ms/frame budget guard", async () => {
      const before = await cdp.eval(sessionId, `document.documentElement.getAttribute('data-glass-tier')`);
      metrics.liquidGlassDefaultTier = before;
      // Trigger twice if webgpu to confirm full ladder demotion to flat
      await cdp.eval(sessionId, `window.__triggerGlassBudgetOverrun(3.5, 3)`);
      await sleep(80);
      let after = await cdp.eval(sessionId, `document.documentElement.getAttribute('data-glass-tier')`);
      if (after === "css") {
        await cdp.eval(sessionId, `window.__triggerGlassBudgetOverrun(3.5, 3)`);
        await sleep(80);
        after = await cdp.eval(sessionId, `document.documentElement.getAttribute('data-glass-tier')`);
      }
      const panelState = await cdp.eval(
        sessionId,
        `(() => {
          const p = document.querySelector('[data-testid="viewport-stage"]');
          const cs = getComputedStyle(p);
          return { tier: p.getAttribute('data-glass-tier'), backdrop: cs.backdropFilter || cs.webkitBackdropFilter, radius: cs.borderRadius };
        })()`,
      );
      assert(after === "flat" && panelState.tier === "flat", `Expected flat fallback tier, got ${after} / ${panelState.tier}`);
      assert(panelState.backdrop === "none", `Expected backdrop-filter none in flat tier, got ${panelState.backdrop}`);
      metrics.liquidGlassFallbackTier = after;
      await cdp.eval(sessionId, `window.__resetGlassBudget()`);
      await sleep(60);
      const restored = await cdp.eval(sessionId, `document.documentElement.getAttribute('data-glass-tier')`);
      assert(restored === "css", `Expected reset tier css, got ${restored}`);
      return { before, after, restored };
    });

    // Scenario 6: Sakuga VFX subtle-on & prefers-reduced-motion bypass
    await runScenario(6, "Sakuga VFX subtle-on & prefers-reduced-motion bypass", async () => {
      const activeCheck = await cdp.eval(
        sessionId,
        `(() => {
          const c = document.querySelector('canvas.sakuga-fx');
          const fx = window.SakugaFX;
          if (!c || !fx) return null;
          fx.setMode('subtle');
          fx.paused = true;
          fx.auraSwirl(640, 400, { radius: 28, color: '#C49BFF' });
          fx.kutsunaBolt(640, 400, { length: 30, color: '#00FF88' });
          fx.lines(640, 400, { count: 6, length: 24 });
          fx.kira(640, 400, { radius: 16 });
          for (let i = 0; i < 4; i++) fx.advance(1 / 60);
          const ctx = c.getContext('2d');
          const d = ctx.getImageData(580, 340, 120, 120).data;
          let drawn = 0;
          for (let i = 3; i < d.length; i += 4) if (d[i] > 0) drawn++;
          return {
            version: fx.version,
            pointerEvents: getComputedStyle(c).pointerEvents,
            calm: fx.calm,
            activeCount: fx.activeCount,
            drawnPixels: drawn,
          };
        })()`,
      );
      assert(activeCheck, "SakugaFX overlay missing");
      assert(activeCheck.version === 2, `Expected SakugaFX.version 2, got ${activeCheck.version}`);
      assert(activeCheck.pointerEvents === "none", `Expected pointer-events none, got ${activeCheck.pointerEvents}`);
      assert(activeCheck.calm === false && activeCheck.drawnPixels > 0, `Expected drawn pixels in subtle mode: ${JSON.stringify(activeCheck)}`);

      // Enable prefers-reduced-motion: reduce and wait for matchMedia change propagation
      await cdp.send(
        "Emulation.setEmulatedMedia",
        { features: [{ name: "prefers-reduced-motion", value: "reduce" }] },
        sessionId,
      );
      let reducedCheck = null;
      const mqDeadline = Date.now() + 1500;
      while (Date.now() < mqDeadline) {
        await sleep(100);
        reducedCheck = await cdp.eval(
          sessionId,
          `(() => ({
            mqMatches: matchMedia('(prefers-reduced-motion: reduce)').matches,
            calm: window.SakugaFX.calm,
            activeCount: window.SakugaFX.activeCount,
          }))()`,
        );
        if (reducedCheck.mqMatches && reducedCheck.calm) break;
      }
      reducedCheck = await cdp.eval(
        sessionId,
        `(() => {
          const fx = window.SakugaFX;
          fx.auraSwirl(640, 400, { radius: 28 });
          fx.kira(640, 400, { radius: 16 });
          fx.advance(1 / 60);
          return {
            mqMatches: matchMedia('(prefers-reduced-motion: reduce)').matches,
            calm: fx.calm,
            activeCount: fx.activeCount,
          };
        })()`,
      );
      assert(reducedCheck.calm === true, `Expected calm=true under reduced motion, got ${JSON.stringify(reducedCheck)}`);
      assert(reducedCheck.activeCount === 0, `Expected 0 active particles under reduced motion, got ${reducedCheck.activeCount}`);

      // Verify UI state still updates synchronously under reduced motion
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);
      await sleep(60);
      const hudPressed = await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').getAttribute('aria-pressed')`);
      assert(hudPressed === "true", "UI state did not update under reduced motion");
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);

      await cdp.send(
        "Emulation.setEmulatedMedia",
        { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] },
        sessionId,
      );
      await cdp.eval(sessionId, `window.SakugaFX.paused = false; window.SakugaFX.advance(2);`);
      return { activeCheck, reducedCheck };
    });

    // Scenario 7: Adaptive Light Theme
    await runScenario(7, "Adaptive Light Theme contrast & tokens", async () => {
      await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Settings"]').click()`);
      await sleep(120);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="theme-light-btn"]').click()`);
      await sleep(120);
      const lightInfo = await cdp.eval(
        sessionId,
        `(() => {
          const root = document.documentElement;
          const cs = getComputedStyle(root);
          const bodyBg = getComputedStyle(document.body).backgroundColor;
          const ink = cs.getPropertyValue('--ink-primary').trim();
          const base = cs.getPropertyValue('--bg-base').trim();
          const skCard = cs.getPropertyValue('--sk-card').trim();
          function lum(hex) {
            const c = hex.replace('#', '');
            const rgb = [0, 2, 4].map((i) => parseInt(c.slice(i, i + 2), 16) / 255)
              .map((v) => (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)));
            return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
          }
          const l1 = lum(ink);
          const l2 = lum(base);
          const contrast = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
          return { theme: root.getAttribute('data-theme'), bodyBg, ink, base, skCard, contrast: Number(contrast.toFixed(2)) };
        })()`,
      );
      assert(lightInfo.theme === "light", `Expected data-theme="light", got ${lightInfo.theme}`);
      assert(lightInfo.contrast >= 4.5, `Light theme contrast too low: ${lightInfo.contrast}`);
      assert(lightInfo.skCard.toLowerCase() === "#f5f8fd", `Expected light --sk-card #f5f8fd, got ${lightInfo.skCard}`);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="theme-dark-btn"]').click()`);
      await sleep(80);
      return lightInfo;
    });

    // Scenario 8: First-run Guest Image Onboarding modal
    await runScenario(8, "First-run Guest Image dual-manifest modal", async () => {
      await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Instances"]').click()`);
      await sleep(100);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="open-onboarding-btn"]').click()`);
      await sleep(120);
      const text = await cdp.eval(sessionId, `document.querySelector('[data-testid="first-run-modal"]')?.textContent || ''`);
      assert(text.includes("dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip"), "Missing AOSP URL");
      assert(text.includes("sourceforge.net/projects/blissos-x86"), "Missing Bliss OS URL");
      assert(text.includes("WHPX"), "Missing WHPX status note");
      assert(text.includes("SHA-256") || text.includes("SHA-1"), "Missing checksum notes");
      await cdp.eval(sessionId, `document.querySelector('[data-testid="dismiss-onboarding-btn"]').click()`);
      await sleep(80);
      const gone = await cdp.eval(sessionId, `!document.querySelector('[data-testid="first-run-modal"]')`);
      assert(gone, "Onboarding modal did not dismiss");
      return "Dual manifest URLs, checksum notes, WHPX note, and dismissal verified";
    });

    // Scenario 9: ARM Bridge opt-in slot
    await runScenario(9, "ARM Bridge empty opt-in slot & invalid SHA-256 guard", async () => {
      await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Settings"]').click()`);
      await sleep(80);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="settings-tab-arm"]').click()`);
      await sleep(100);
      const state = await cdp.eval(
        sessionId,
        `(() => {
          const panel = document.querySelector('[data-testid="arm-bridge-panel"]');
          const urlVal = document.querySelector('[data-testid="arm-url-input"]').value;
          const allText = document.body.textContent.toLowerCase();
          return {
            text: panel.textContent,
            urlVal,
            hasPropRef: allText.includes('libhoudini') || allText.includes('libndk_translation'),
          };
        })()`,
      );
      assert(state.urlVal === "", `ARM URL input must start empty, got ${state.urlVal}`);
      assert(state.text.includes("Empty slot"), "Expected Empty slot badge");
      assert(!state.hasPropRef, "Found forbidden proprietary ARM blob reference in DOM");

      await cdp.eval(
        sessionId,
        `(() => {
          function setInput(sel, val) {
            const el = document.querySelector(sel);
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            setter.call(el, val);
            el.dispatchEvent(new Event('input', { bubbles: true }));
          }
          setInput('[data-testid="arm-url-input"]', 'https://example.invalid/arm-bridge.zip');
          setInput('[data-testid="arm-sha-input"]', 'deadbeef');
          document.querySelector('[data-testid="arm-validate-btn"]').click();
        })()`,
      );
      await sleep(100);
      const errText = await cdp.eval(sessionId, `document.querySelector('[data-testid="arm-bridge-error"]')?.textContent || ''`);
      assert(errText.includes("64-character") || errText.includes("SHA-256"), `Expected SHA-256 validation error, got: ${errText}`);
      return { errText };
    });

    // Scenario 10: AI Settings, idle unload presets & Sleep AI
    await runScenario(10, "AI Settings endpoints, idle presets & Sleep AI", async () => {
      await cdp.eval(sessionId, `document.querySelector('[data-testid="settings-tab-ai"]').click()`);
      await sleep(100);
      const aiCheck = await cdp.eval(
        sessionId,
        `(() => {
          const select = document.querySelector('[data-testid="idle-unload-select"]');
          const opts = Array.from(select.options).map((o) => ({ value: o.value, label: o.textContent.trim() }));
          return {
            body: document.body.textContent,
            defaultValue: select.value,
            opts,
          };
        })()`,
      );
      assert(aiCheck.defaultValue === "15", `Expected default idle unload 15 min, got ${aiCheck.defaultValue}`);
      const vals = aiCheck.opts.map((o) => o.value);
      assert(JSON.stringify(vals) === JSON.stringify(["5", "15", "30", "60", "240"]), `Unexpected presets: ${JSON.stringify(vals)}`);
      for (const token of ["Ollama", "LM Studio", "Jan", "llama-server", "b13642", "whisper.cpp", "b4938"]) {
        assert(aiCheck.body.includes(token), `Missing expected AI settings label: ${token}`);
      }
      await cdp.eval(sessionId, `document.querySelector('[data-testid="sleep-ai-btn"]').click()`);
      await sleep(120);
      const badge = await cdp.eval(sessionId, `document.querySelector('[data-testid="ai-status-badge"]').textContent.trim()`);
      assert(badge.includes("Sleeping (~0 MB)"), `Expected Sleeping (~0 MB), got ${badge}`);
      return { defaultValue: aiCheck.defaultValue, presets: vals, badge };
    });

    // Scenario 11: APK/XAPK/APKM drag-and-drop indicator & .txt rejection toast
    await runScenario(11, "APK/XAPK/APKM dropzone indicator & invalid .txt error toast", async () => {
      await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Instances"]').click()`);
      await sleep(100);
      await cdp.eval(
        sessionId,
        `(() => {
          const dz = document.querySelector('[data-testid="apk-dropzone"]');
          const dt = new DataTransfer();
          dt.items.add(new File(['apkbytes'], 'sample.apk', { type: 'application/vnd.android.package-archive' }));
          dz.dispatchEvent(new DragEvent('dragenter', { bubbles: true, cancelable: true, dataTransfer: dt }));
          dz.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: dt }));
        })()`,
      );
      await sleep(80);
      const overlayText = await cdp.eval(sessionId, `document.querySelector('[data-testid="apk-dropzone-overlay"]')?.textContent || ''`);
      assert(overlayText.includes(".apk") && overlayText.includes(".xapk") && overlayText.includes(".apkm"), `Drop overlay missing formats: ${overlayText}`);

      await cdp.eval(
        sessionId,
        `(() => {
          const dz = document.querySelector('[data-testid="apk-dropzone"]');
          dz.dispatchEvent(new DragEvent('dragleave', { bubbles: true, cancelable: true }));
        })()`,
      );
      await sleep(80);
      const cleared = await cdp.eval(sessionId, `!document.querySelector('[data-testid="apk-dropzone-overlay"]')`);
      assert(cleared, "Drop overlay did not clear on dragleave");

      await cdp.eval(
        sessionId,
        `(() => {
          const dz = document.querySelector('[data-testid="apk-dropzone"]');
          const dt = new DataTransfer();
          dt.items.add(new File(['bad'], 'notes.txt', { type: 'text/plain' }));
          dz.dispatchEvent(new DragEvent('dragenter', { bubbles: true, cancelable: true, dataTransfer: dt }));
          dz.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt }));
        })()`,
      );
      await sleep(100);
      const toastText = await cdp.eval(
        sessionId,
        `Array.from(document.querySelectorAll('[role="status"]')).map(el => el.textContent).join(' | ')`,
      );
      assert(toastText.includes("Unsupported file format") && toastText.includes("notes.txt"), `Missing .txt error toast: ${toastText}`);
      return { overlayText: overlayText.trim(), toastText: toastText.trim() };
    });

    // Scenario 12: Keymap HUD overlay & OCR/Translation overlay
    await runScenario(12, "Keymap HUD overlay, opacity slider & OCR overlay", async () => {
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-ocr-btn"]').click()`);
      await sleep(100);
      const res = await cdp.eval(
        sessionId,
        `(() => {
          const hud = document.querySelector('[data-testid="keymap-hud-overlay"]');
          const ocr = document.querySelector('[data-testid="ocr-translator-overlay"]');
          const slider = hud?.querySelector('input[type="range"]');
          const pins = hud ? hud.querySelectorAll('[data-testid^="keymap-pin-"]').length : 0;
          if (slider) {
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            setter.call(slider, '0.45');
            slider.dispatchEvent(new Event('input', { bubbles: true }));
            slider.dispatchEvent(new Event('change', { bubbles: true }));
          }
          const firstPin = hud?.querySelector('[data-testid^="keymap-pin-"]');
          return {
            hasHud: Boolean(hud),
            hasOcr: Boolean(ocr),
            ocrText: ocr?.textContent.trim(),
            pins,
            pinOpacity: firstPin ? firstPin.style.opacity : null,
          };
        })()`,
      );
      assert(res.hasHud && res.pins >= 1, `Keymap HUD pins missing: ${JSON.stringify(res)}`);
      assert(res.hasOcr && res.ocrText.includes("awaiting live guest frame"), `OCR overlay invalid: ${JSON.stringify(res)}`);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);
      await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-ocr-btn"]').click()`);
      return res;
    });

    // Scenario 13: Console/layout/offline hygiene at 1280x800 and 900x700
    await runScenario(13, "Console/layout/offline hygiene at 1280x800 & 900x700", async () => {
      const checkOverflow = async (w, h) => {
        await cdp.send(
          "Emulation.setDeviceMetricsOverride",
          { width: w, height: h, deviceScaleFactor: 1, mobile: false },
          sessionId,
        );
        await sleep(120);
        return await cdp.eval(
          sessionId,
          `({ scrollWidth: document.documentElement.scrollWidth, innerWidth: window.innerWidth })`,
        );
      };
      const vp1 = await checkOverflow(1280, 800);
      const vp2 = await checkOverflow(900, 700);
      assert(vp1.scrollWidth <= vp1.innerWidth, `Horizontal overflow at 1280x800: ${JSON.stringify(vp1)}`);
      assert(vp2.scrollWidth <= vp2.innerWidth, `Horizontal overflow at 900x700: ${JSON.stringify(vp2)}`);

      const perf = await cdp.send("Performance.getMetrics", {}, sessionId);
      const heapMetric = perf.metrics.find((m) => m.name === "JSHeapUsedSize");
      metrics.jsHeapUsedMb = heapMetric ? Number((heapMetric.value / (1024 * 1024)).toFixed(2)) : null;

      metrics.uncaughtExceptions = exceptions.length;
      metrics.consoleErrors = consoleErrors.length;
      metrics.externalRequests = extRequests.length;

      assert(exceptions.length === 0, `Uncaught exceptions: ${exceptions.join("; ")}`);
      assert(consoleErrors.length === 0, `Console/log errors: ${consoleErrors.join("; ")}`);
      assert(extRequests.length === 0, `External network requests detected: ${extRequests.join("; ")}`);
      return { vp1, vp2, jsHeapUsedMb: metrics.jsHeapUsedMb };
    });
  } finally {
    if (cdp) cdp.close();
    await killProcess(chromeProc);
    server.close();
    await cleanupDir(profileDir);
  }

  metrics.scenarios = results;
  metrics.scenariosPassed = results.filter((r) => r.pass).length;

  if (opts.jsonOut) {
    fs.mkdirSync(path.dirname(opts.jsonOut), { recursive: true });
    fs.writeFileSync(opts.jsonOut, JSON.stringify(metrics, null, 2) + "\n", "utf8");
    console.log(`Wrote metrics JSON: ${opts.jsonOut}`);
  }

  console.log(`\nSummary: ${metrics.scenariosPassed}/${metrics.scenariosTotal} scenarios passed | JS heap: ${metrics.jsHeapUsedMb} MB | sendBtn delta: ${metrics.sendBtnRendersDelta} | drag p95: ${metrics.sidebarDragFrameP95Ms} ms`);
  if (metrics.scenariosPassed !== metrics.scenariosTotal) {
    process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error("FATAL:", err);
  process.exit(1);
});
