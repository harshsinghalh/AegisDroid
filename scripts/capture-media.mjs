#!/usr/bin/env node
/**
 * Captures verified desktop-shell UI screenshots and contact sheets from apps/desktop/dist/
 * via headless Google Chrome CDP. All outputs are strictly prefixed `ui-shell-` because no
 * Windows WHPX Android guest is running in this capture environment.
 *
 * Optional: attempts a real `ui-shell-interaction.webm` recording via Python Playwright if
 * available and skips gracefully if video codecs/libvpx are unsupported.
 */

import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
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
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".wasm": "application/wasm",
};

function parseArgs(argv) {
  const opts = {
    distDir: path.join(REPO_ROOT, "apps/desktop/dist"),
    outDir: path.join(REPO_ROOT, "docs/media"),
    skipVideo: false,
  };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--dist" && argv[i + 1]) opts.distDir = path.resolve(argv[++i]);
    else if (argv[i] === "--out-dir" && argv[i + 1]) opts.outDir = path.resolve(argv[++i]);
    else if (argv[i] === "--skip-video") opts.skipVideo = true;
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
  throw new Error(`Chrome binary not found. Checked: ${candidates.join(", ")}`);
}

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function startStaticServer(rootDir) {
  if (!fs.existsSync(path.join(rootDir, "index.html"))) {
    throw new Error(`Built UI missing at ${rootDir}/index.html`);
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
    "--no-first-run",
    "--no-default-browser-check",
    `--user-data-dir=${userDataDir}`,
    "--remote-debugging-port=0",
    "about:blank",
  ];
  const proc = spawn(chromeBin, args, { stdio: ["ignore", "pipe", "pipe"] });
  const wsUrl = await new Promise((resolve, reject) => {
    let stderr = "";
    const timer = setTimeout(() => reject(new Error(`Chrome launch timeout:\n${stderr}`)), 15000);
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
      reject(new Error(`Chrome exited ${code}:\n${stderr}`));
    });
  });
  return { proc, wsUrl };
}

class CdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.ws = null;
  }
  async connect() {
    this.ws = new WebSocket(this.wsUrl);
    await new Promise((resolve, reject) => {
      this.ws.addEventListener("open", resolve, { once: true });
      this.ws.addEventListener("error", (ev) => reject(ev.error || new Error("WS error")), { once: true });
    });
    this.ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(typeof ev.data === "string" ? ev.data : ev.data.toString());
      if (msg.id && this.pending.has(msg.id)) {
        const entry = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) entry.reject(new Error(msg.error.message));
        else entry.resolve(msg.result);
      }
    });
  }
  send(method, params = {}, sessionId = undefined) {
    const id = this.nextId++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify(payload));
    });
  }
  async eval(sessionId, expression, awaitPromise = true) {
    const res = await this.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise }, sessionId);
    if (res.exceptionDetails) {
      throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text);
    }
    return res.result?.value;
  }
  async shot(sessionId, clip = undefined) {
    const params = { format: "png" };
    if (clip) params.clip = { ...clip, scale: clip.scale ?? 1 };
    const { data } = await this.send("Page.captureScreenshot", params, sessionId);
    return data;
  }
  close() {
    try {
      this.ws?.close();
    } catch {
      // ignore
    }
  }
}

async function stitchPanelsInPage(cdp, sessionId, panels, title) {
  const dataUrl = await cdp.eval(
    sessionId,
    `(async () => {
      const items = ${JSON.stringify(panels)};
      const title = ${JSON.stringify(title)};
      const imgs = await Promise.all(items.map((item) => new Promise((res, rej) => {
        const img = new Image();
        img.onload = () => res({ img, label: item.label });
        img.onerror = rej;
        img.src = 'data:image/png;base64,' + item.b64;
      })));
      const pad = 16;
      const headerH = 44;
      const labelH = 26;
      const cellW = Math.max(...imgs.map((x) => x.img.width));
      const cellH = Math.max(...imgs.map((x) => x.img.height));
      const canvas = document.createElement('canvas');
      canvas.width = pad + imgs.length * (cellW + pad);
      canvas.height = headerH + cellH + labelH + pad;
      const ctx = canvas.getContext('2d');
      ctx.fillStyle = '#050A14';
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.fillStyle = '#E8EDF5';
      ctx.font = '600 15px "Inter Variable", system-ui, sans-serif';
      ctx.fillText(title, pad, 27);
      ctx.fillStyle = '#7F8CA1';
      ctx.font = '500 11px "JetBrains Mono", monospace';
      ctx.fillText('UI shell capture (Linux headless Chrome, no Android guest running)', pad + 420, 26);

      imgs.forEach(({ img, label }, idx) => {
        const x = pad + idx * (cellW + pad);
        const y = headerH;
        ctx.fillStyle = '#0B0E14';
        ctx.fillRect(x, y, cellW, cellH);
        const ox = x + Math.round((cellW - img.width) / 2);
        const oy = y + Math.round((cellH - img.height) / 2);
        ctx.drawImage(img, ox, oy);
        ctx.strokeStyle = 'rgba(255,255,255,0.14)';
        ctx.lineWidth = 1;
        ctx.strokeRect(x + 0.5, y + 0.5, cellW - 1, cellH - 1);
        ctx.fillStyle = '#A4B0C2';
        ctx.font = '500 12px "JetBrains Mono", monospace';
        ctx.fillText(label, x + 6, y + cellH + 18);
      });
      return canvas.toDataURL('image/png').split(',')[1];
    })()`,
  );
  return Buffer.from(dataUrl, "base64");
}

async function cleanupDir(dirPath) {
  for (let i = 0; i < 10; i++) {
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
  }
}

async function tryPlaywrightWebm(url, outDir, chromeBin) {
  const pyCheck = spawnSync("python3", ["-c", "import playwright"], { encoding: "utf8" });
  if (pyCheck.status !== 0) {
    console.log("Skipping WebM video: Python playwright not installed.");
    return false;
  }
  const tmpVidDir = fs.mkdtempSync(path.join(os.tmpdir(), "aegis-webm-"));
  const targetWebm = path.join(outDir, "ui-shell-interaction.webm");
  const pyCode = `
import os, sys, glob, math, shutil
from playwright.sync_api import sync_playwright

url, out_dir, vid_file, chrome_bin = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
with sync_playwright() as p:
    browser = p.chromium.launch(
        executable_path=chrome_bin,
        headless=True,
        args=["--no-sandbox", "--disable-gpu-sandbox", "--disable-dev-shm-usage", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    )
    context = browser.new_context(viewport={"width": 1280, "height": 800}, record_video_dir=out_dir, record_video_size={"width": 1280, "height": 800})
    page = context.new_page()
    page.goto(url, wait_until="load")
    page.wait_for_timeout(500)
    # Sweep around MetallicGlassSendButton
    btn = page.locator('[data-testid="metallic-send-button"]').bounding_box()
    if btn:
        cx, cy = btn["x"] + btn["width"]/2, btn["y"] + btn["height"]/2
        for i in range(16):
            ang = (i / 16.0) * math.tau
            page.mouse.move(cx + math.cos(ang) * 80, cy + math.sin(ang) * 80)
            page.wait_for_timeout(40)
    # Voice wave pulse
    page.evaluate("window.__setVoiceBands && window.__setVoiceBands([0.3,0.6,0.9,0.7,0.5,0.85,0.95,0.6,0.4,0.75,0.9,0.65,0.5,0.8,0.92,0.7,0.45,0.75,0.88,0.6,0.4,0.7,0.5,0.25])")
    page.wait_for_timeout(550)
    page.evaluate("window.__setVoiceBands && window.__setVoiceBands(null)")
    # Toggle Keymap HUD
    page.locator('[data-testid="toggle-keymap-hud-btn"]').click()
    page.wait_for_timeout(500)
    page.locator('[data-testid="toggle-keymap-hud-btn"]').click()
    # Collapse and expand sidebar via drag
    page.mouse.move(288, 320)
    page.mouse.down()
    for x in [240, 180, 120, 80]:
        page.mouse.move(x, 320)
        page.wait_for_timeout(35)
    page.mouse.up()
    page.wait_for_timeout(900)
    page.mouse.move(52, 320)
    page.mouse.down()
    for x in [120, 190, 260]:
        page.mouse.move(x, 320)
        page.wait_for_timeout(35)
    page.mouse.up()
    page.wait_for_timeout(900)
    # Light theme preview
    page.locator('nav button[aria-label="Settings"]').click()
    page.wait_for_timeout(300)
    page.locator('[data-testid="theme-light-btn"]').click()
    page.wait_for_timeout(600)
    context.close()
    browser.close()

webms = glob.glob(os.path.join(out_dir, "*.webm"))
if not webms:
    sys.exit(2)
src = webms[0]
if os.path.getsize(src) < 1024:
    sys.exit(3)
shutil.move(src, vid_file)
print("OK", os.path.getsize(vid_file))
`;
  try {
    const result = await new Promise((resolve) => {
      const child = spawn("python3", ["-c", pyCode, url, tmpVidDir, targetWebm, chromeBin], {
        stdio: ["ignore", "pipe", "pipe"],
      });
      let stdout = "";
      let stderr = "";
      const timer = setTimeout(() => {
        try {
          child.kill("SIGKILL");
        } catch {
          // ignore
        }
        resolve({ status: -1, stdout, stderr: "timeout after 60s" });
      }, 60000);
      child.stdout.on("data", (d) => (stdout += d.toString("utf8")));
      child.stderr.on("data", (d) => (stderr += d.toString("utf8")));
      child.once("exit", (code) => {
        clearTimeout(timer);
        resolve({ status: code, stdout, stderr });
      });
    });
    if (result.status === 0 && fs.existsSync(targetWebm) && fs.statSync(targetWebm).size >= 1024) {
      console.log(`Saved ui-shell-interaction.webm (${(fs.statSync(targetWebm).size / 1024).toFixed(1)} KB)`);
      return true;
    }
    console.log(`Skipped ui-shell-interaction.webm gracefully (exit ${result.status}): ${(result.stderr || result.stdout || "").trim().slice(0, 300)}`);
    return false;
  } finally {
    fs.rmSync(tmpVidDir, { recursive: true, force: true });
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  fs.mkdirSync(opts.outDir, { recursive: true });
  const chromeBin = findChromeBinary();
  const profileDir = fs.mkdtempSync(path.join(os.tmpdir(), "aegis-capture-media-"));
  const { server, url } = await startStaticServer(opts.distDir);

  let chromeProc = null;
  let cdp = null;
  const saved = [];

  function writePng(fileName, b64OrBuf) {
    if (!fileName.startsWith("ui-shell-")) {
      throw new Error(`Honest labeling rule violation: non-WHPX capture must start with ui-shell- (${fileName})`);
    }
    const buf = Buffer.isBuffer(b64OrBuf) ? b64OrBuf : Buffer.from(b64OrBuf, "base64");
    const full = path.join(opts.outDir, fileName);
    fs.writeFileSync(full, buf);
    saved.push({ fileName, bytes: buf.length });
    console.log(`Captured ${fileName} (${(buf.length / 1024).toFixed(1)} KB)`);
  }

  try {
    const launched = await launchChrome(chromeBin, profileDir);
    chromeProc = launched.proc;
    cdp = new CdpClient(launched.wsUrl);
    await cdp.connect();

    const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
    await cdp.send("Page.enable", {}, sessionId);
    await cdp.send("Runtime.enable", {}, sessionId);

    await cdp.send(
      "Emulation.setDeviceMetricsOverride",
      { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false },
      sessionId,
    );
    await cdp.send("Page.navigate", { url }, sessionId);
    await sleep(600);
    await cdp.eval(sessionId, "document.fonts.ready.then(() => true)");
    await sleep(250);

    // 1. Default obsidian home
    writePng("ui-shell-obsidian-home.png", await cdp.shot(sessionId));

    // 2. Onboarding modal
    await cdp.eval(sessionId, `document.querySelector('[data-testid="open-onboarding-btn"]').click()`);
    await sleep(160);
    writePng("ui-shell-onboarding.png", await cdp.shot(sessionId));
    await cdp.eval(sessionId, `document.querySelector('[data-testid="dismiss-onboarding-btn"]').click()`);
    await sleep(120);

    // 3. Keymap HUD + OCR overlay state
    await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);
    await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-ocr-btn"]').click()`);
    await sleep(180);
    writePng("ui-shell-keymap-hud.png", await cdp.shot(sessionId));
    await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-keymap-hud-btn"]').click()`);
    await cdp.eval(sessionId, `document.querySelector('[data-testid="toggle-ocr-btn"]').click()`);
    await sleep(100);

    // 4. AI Bar Living Glow (active vs silent stacked comparison)
    const barRect = await cdp.eval(
      sessionId,
      `(() => {
        const r = document.querySelector('[data-testid="ai-prompt-bar"]').getBoundingClientRect();
        return { x: Math.max(0, Math.floor(r.left - 24)), y: Math.max(0, Math.floor(r.top - 24)), width: Math.ceil(r.width + 48), height: Math.ceil(r.height + 40) };
      })()`,
    );
    await cdp.eval(sessionId, `window.__setVoiceBands(new Array(24).fill(0))`);
    await sleep(140);
    const silentBarB64 = await cdp.shot(sessionId, barRect);

    await cdp.eval(sessionId, `window.__setVoiceBands([0.28,0.45,0.68,0.85,0.92,0.78,0.64,0.88,0.96,0.82,0.72,0.6,0.76,0.94,0.86,0.7,0.58,0.8,0.9,0.74,0.62,0.5,0.38,0.22])`);
    await sleep(160);
    const activeBarB64 = await cdp.shot(sessionId, barRect);
    const glowSheet = await stitchPanelsInPage(
      cdp,
      sessionId,
      [
        { label: "Silent (RMS 0.00 -> dark obsidian core)", b64: silentBarB64 },
        { label: "Active FFT Bands (spectral edge aurora)", b64: activeBarB64 },
      ],
      "AegisDroid Living Glow Voice Bar",
    );
    writePng("ui-shell-ai-bar-living-glow.png", glowSheet);
    await cdp.eval(sessionId, `window.__setVoiceBands(null)`);
    await sleep(450);

    // 5. MetallicGlassSendButton multi-angle close-up filmstrip
    const btnInfo = await cdp.eval(
      sessionId,
      `(() => {
        const b = document.querySelector('[data-testid="metallic-send-button"]').getBoundingClientRect();
        return { cx: b.left + b.width / 2, cy: b.top + b.height / 2, clip: { x: Math.floor(b.left - 24), y: Math.floor(b.top - 24), width: Math.ceil(b.width + 48), height: Math.ceil(b.height + 48), scale: 2 } };
      })()`,
    );
    const angleSpecs = [
      { label: "0 deg", deg: 0, dist: 56, targetDeg: 90 },
      { label: "90 deg", deg: 90, dist: 56, targetDeg: 180 },
      { label: "180 deg", deg: 180, dist: 56, targetDeg: 270 },
      { label: "270 deg", deg: 270, dist: 56, targetDeg: 0 },
      { label: "Hover", deg: 0, dist: 0, targetDeg: null },
      { label: "Far 280px", deg: 180, dist: 280, targetDeg: null },
    ];
    const anglePanels = [];
    for (const spec of angleSpecs) {
      const rad = (spec.deg * Math.PI) / 180;
      const mx = btnInfo.cx + Math.cos(rad) * spec.dist;
      const my = btnInfo.cy + Math.sin(rad) * spec.dist;
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: mx, y: my }, sessionId);
      const deadline = Date.now() + (spec.dist === 280 ? 1800 : 1400);
      while (Date.now() < deadline) {
        await sleep(90);
        if (spec.targetDeg !== null) {
          const cur = await cdp.eval(sessionId, `parseFloat(document.querySelector('[data-testid="metallic-send-button"]').style.getPropertyValue('--btn-angle') || '0')`);
          const diff = Math.abs((((cur - spec.targetDeg) + 540) % 360) - 180);
          if (diff < 8) break;
        } else if (spec.dist === 280) {
          const h = await cdp.eval(sessionId, `parseFloat(document.querySelector('[data-testid="metallic-send-button"]').style.getPropertyValue('--btn-halo-opacity') || '1')`);
          if (h <= 0.015) break;
        } else {
          await sleep(250);
          break;
        }
      }
      const b64 = await cdp.shot(sessionId, btnInfo.clip);
      const rVal = await cdp.eval(sessionId, `window.__sendBtnRenders`);
      anglePanels.push({ label: `${spec.label} [renders=${rVal}]`, b64 });
    }
    const sendSheet = await stitchPanelsInPage(
      cdp,
      sessionId,
      anglePanels,
      "MetallicGlassSendButton Cursor Tracking",
    );
    writePng("ui-shell-metallic-send-angles.png", sendSheet);

    // 6. Sidebar drag 3-panel contact sheet (expanded 236px / mid-drag / collapsed 52px rail)
    const sbClip = { x: 0, y: 0, width: 390, height: 800, scale: 1 };
    const sbExpanded = await cdp.shot(sessionId, sbClip);

    await cdp.send("Input.dispatchMouseEvent", { type: "mousePressed", x: 288, y: 320, button: "left", clickCount: 1 }, sessionId);
    for (const x of [240, 200]) {
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: 320, button: "left", buttons: 1 }, sessionId);
      await sleep(40);
    }
    const sbMid = await cdp.shot(sessionId, sbClip);

    for (const x of [160, 120, 90]) {
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: 320, button: "left", buttons: 1 }, sessionId);
      await sleep(30);
    }
    await cdp.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: 90, y: 320, button: "left", clickCount: 1 }, sessionId);
    for (let i = 0; i < 25; i++) {
      await sleep(120);
      const w = await cdp.eval(sessionId, `document.querySelector('[data-testid="sidebar-drawer"]').getBoundingClientRect().width`);
      if (w <= 1) break;
    }
    const sbCollapsed = await cdp.shot(sessionId, sbClip);

    const sidebarSheet = await stitchPanelsInPage(
      cdp,
      sessionId,
      [
        { label: "Expanded (52px rail + 236px drawer)", b64: sbExpanded },
        { label: "Mid-drag (1:1 tracking, zero wrap)", b64: sbMid },
        { label: "Collapsed (<50% snap -> 52px rail)", b64: sbCollapsed },
      ],
      "Kites Motion Collapsing Sidebar",
    );
    writePng("ui-shell-sidebar-drag-states.png", sidebarSheet);

    // Reopen sidebar via drag
    await cdp.send("Input.dispatchMouseEvent", { type: "mousePressed", x: 52, y: 320, button: "left", clickCount: 1 }, sessionId);
    for (const x of [120, 190, 260]) {
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: 320, button: "left", buttons: 1 }, sessionId);
      await sleep(25);
    }
    await cdp.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: 260, y: 320, button: "left", clickCount: 1 }, sessionId);
    for (let i = 0; i < 25; i++) {
      await sleep(120);
      const w = await cdp.eval(sessionId, `document.querySelector('[data-testid="sidebar-drawer"]').getBoundingClientRect().width`);
      if (Math.abs(w - 236) <= 2) break;
    }

    // 7. Settings AI + ARM Bridge opt-in composite screenshot (collapse AI bar briefly so bottom cards stay visible)
    await cdp.send("Input.dispatchKeyEvent", { type: "keyDown", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 }, sessionId);
    await cdp.send("Input.dispatchKeyEvent", { type: "keyUp", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 }, sessionId);
    await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Settings"]').click()`);
    await sleep(140);
    await cdp.eval(sessionId, `document.querySelector('[data-testid="settings-tab-ai"]').click()`);
    await sleep(160);
    const aiSettingsB64 = await cdp.shot(sessionId, { x: 288, y: 0, width: 992, height: 800, scale: 1 });
    await cdp.eval(sessionId, `document.querySelector('[data-testid="settings-tab-arm"]').click()`);
    await sleep(160);
    const armSettingsB64 = await cdp.shot(sessionId, { x: 288, y: 0, width: 992, height: 800, scale: 1 });
    const settingsSheet = await stitchPanelsInPage(
      cdp,
      sessionId,
      [
        { label: "Local AI (endpoints, 15m idle, Sleep AI)", b64: aiSettingsB64 },
        { label: "ARM Bridge Opt-In Slot (empty by default)", b64: armSettingsB64 },
      ],
      "Settings: Local AI & ARM Bridge",
    );
    writePng("ui-shell-settings-ai-arm.png", settingsSheet);
    await cdp.send("Input.dispatchKeyEvent", { type: "keyDown", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 }, sessionId);
    await cdp.send("Input.dispatchKeyEvent", { type: "keyUp", modifiers: 2, key: " ", code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 }, sessionId);

    // 8. Adaptive Light Theme (Settings Appearance -> Light, plus Viewport)
    await cdp.eval(sessionId, `document.querySelector('[data-testid="settings-tab-appearance"]').click()`);
    await sleep(100);
    await cdp.eval(sessionId, `document.querySelector('[data-testid="theme-light-btn"]').click()`);
    await sleep(150);
    await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Instances"]').click()`);
    await sleep(180);
    writePng("ui-shell-light-theme.png", await cdp.shot(sessionId));

    // Switch back to dark for reduced motion shot
    await cdp.eval(sessionId, `document.querySelector('nav button[aria-label="Settings"]').click()`);
    await sleep(100);
    await cdp.eval(sessionId, `document.querySelector('[data-testid="theme-dark-btn"]').click()`);
    await sleep(100);

    // 9. Reduced Motion mode (emulated prefers-reduced-motion: reduce)
    await cdp.send(
      "Emulation.setEmulatedMedia",
      { features: [{ name: "prefers-reduced-motion", value: "reduce" }] },
      sessionId,
    );
    await sleep(180);
    writePng("ui-shell-reduced-motion.png", await cdp.shot(sessionId));
    await cdp.send(
      "Emulation.setEmulatedMedia",
      { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] },
      sessionId,
    );
  } finally {
    if (cdp) cdp.close();
    await killProcess(chromeProc);
    server.close();
    await cleanupDir(profileDir);
  }

  // Optional real WebM recording via Python Playwright
  if (!opts.skipVideo) {
    const { server: s2, url: u2 } = await startStaticServer(opts.distDir);
    try {
      await tryPlaywrightWebm(u2, opts.outDir, chromeBin);
    } finally {
      s2.close();
    }
  }

  console.log(`\nCaptured ${saved.length} PNG artifact(s) into ${opts.outDir}`);
}

main().catch((err) => {
  console.error("FATAL:", err);
  process.exit(1);
});
