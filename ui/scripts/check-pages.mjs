// Opens every page in headless Edge with made-up data and checks it: `npm run check:pages` (after `npm run build`).
// axe-core in light and dark, nothing cut off or outside the window, also the smallest one and at 150% text, and every control reached with Tab.
// Pictures go to target/check-pages. Nothing of CopyHare's core or the real data is used.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";

const EDGE = process.env.EDGE_PATH ?? "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe";
const here = fileURLToPath(new URL(".", import.meta.url));
const dist = join(here, "../dist");
const out = join(here, "../../target/check-pages");
const axe = readFileSync(join(here, "../node_modules/axe-core/axe.min.js"), "utf8");
const only = process.argv[2];

// ----- Made-up data -----
const pc = (path) => ({ kind: "pc", path });
const onDevice = (path) => ({ kind: "device", deviceId: "d", path });
const at = (hours) => new Date(Date.now() - hours * 36e5).toISOString();
const job = (id, name, more = {}) => ({
  id, leftOut: [], code: `TRF-${id}`, direction: "pcToDevice", status: "completed", mode: "copy", policy: "resume", verifyMode: "size", pausing: false, sources: [pc(`D:\\Games\\${name}`)], destination: onDevice("/sdcard/Library/games"),
  deviceName: "Handheld", goesFirst: false, speedLimit: 0, sentBytes: 165e8, sentFiles: 48162, totalBytes: 165e8, totalFiles: 48162, alreadyThereFiles: 0, skippedFiles: 0, failedFiles: 0, removedOriginals: 0, keptOriginals: 0,
  createdAt: at(1), finishedAt: at(1), durationMs: 738000, averageSpeed: 224e5, ...more,
});
const samples = Array.from({ length: 120 }, (_, i) => ({ second: i * 2, bytesPerSecond: 2e7 + Math.sin(i / 4) * 8e6, filesPerSecond: 60, bottleneck: "deviceStorage" }));
const running = job("1", "A game with a rather long name", { status: "running", sentBytes: 62e8, sentFiles: 18000, finishedAt: undefined, goesFirst: true, speedLimit: 2e7 });
const waiting = job("2", "Photos", { status: "paused", errorCode: "DEVICE_RETURNED", sentBytes: 5e9, sentFiles: 900, finishedAt: undefined });
const progress = (j) => ({ ...j, jobId: j.id, currentSpeed: 31e6, filesPerSecond: 40, eta: 300, currentItem: "Content/Actor/Pack/Body.model", bottleneck: "link", lanes: [1, 2, 3].map((index) => ({ index, sentBytes: index * 1e8, totalBytes: 5e8, sentFiles: 50, totalFiles: 200, state: "running" })) });
const ended = [job("3", "Racing"), job("4", "Saves", { status: "completedWithIssues", skippedFiles: 2, finishedAt: at(3) }), job("5", "Music", { status: "cancelled", finishedAt: at(30) }), job("6", "Videos", { status: "failed", errorCode: "DESTINATION_FULL", finishedAt: at(31) })];
const report = { jobId: "4", status: "completedWithIssues", mode: "copy", sentFiles: 48160, sentBytes: 165e8, alreadyThereFiles: 0, durationMs: 738000, averageSpeed: 224e5, peakSpeed: 52e6, filesPerSecond: 65, bottleneck: "deviceStorage", limits: { link: 133000, pcReads: 44000, pcWrites: 0, deviceStorage: 561000 }, resumes: 2, verifyMode: "size", issues: [{ path: "Save/slot 1.bin", code: "FILE_LOCKED" }], moreIssues: 0, speedSamples: samples, removedOriginals: 0, keptOriginals: 0 };
const root = (path, label, more = {}) => ({ path, label, totalBytes: 1e12, freeBytes: 4e11, isRemovable: false, isRestricted: false, fileSystem: "f2fs", ...more });
const device = (id, kind, state, displayName, more = {}) => ({ id, serial: `SERIAL0${id}`, kind, state, model: displayName, brand: "Maker", displayName, linkSpeed: kind === "localDrive" ? "unknown" : "usb3SuperSpeed", storageRoots: [root("/sdcard", "Internal storage")], ...more });
const devices = [device("d", "androidDevice", "connected", "Handheld"), device("e", "androidDevice", "unauthorized", "Phone", { problem: "DEVICE_UNAUTHORIZED", storageRoots: [] }), device("f", "localDrive", "connected", "Data (D:)", { storageRoots: [root("D:\\", "Data (D:)", { fileSystem: "NTFS" })] })];
const entries = ["Games", "Music", "Pictures"].map((name) => ({ name, path: `/${name}`, isFolder: true, size: 0, modifiedAt: at(50), isHidden: false, isReadOnly: false })).concat(["notes.txt", "a very long file name that does not fit in its column.mp4"].map((name) => ({ name, path: `/${name}`, isFolder: false, size: 123456, modifiedAt: at(9), isHidden: false, isReadOnly: false })));
const defaults = { whenDeviceReturns: "resume", keepAwake: true, photoMode: true, speedLimit: 0, historyDays: 0, showEmulators: false, verifyMode: "size", copiesAtOnce: 3, lanes: 3, lookForUpdates: true, installUpdates: false };
const paste = (j, more = {}) => ({ id: `p${j.id}`, state: "started", mode: "copy", sources: j.sources, destination: j.destination, deviceName: j.deviceName, job: j, ...more });
const all = [running, waiting, ...ended];
const adb = { ready: true, installing: false, path: "C:\\Android\\platform-tools\\adb.exe", version: "37.0.1", source: "sdk", serverState: "running" };
const plan = { planId: "p", totalFiles: 312, totalBytes: 5e9, alreadyThereFiles: 12, alreadyThereBytes: 1e6, freeBytes: 4e11, shortfallBytes: 0, tooLargeFiles: [], skipped: [], renamedCount: 0, targetBytes: 1e12, lanes: 3, destinationExists: false, replaceRemoves: true };
const items = Array.from({ length: 40 }, (_, i) => ({ path: `Games/${["Racing", "A game with a rather long name that goes on", "Saves"][i % 3]} ${40 - i}`, bytes: (40 - i) * 1e9, files: 300, isFolder: i % 4 !== 0, canStore: true, fits: i > 19 }));
const tight = {
  ...plan, totalFiles: 12000, totalBytes: 82e10, freeBytes: 2.2e11, targetBytes: 2.56e11, shortfallBytes: 60e10, policy: "resume",
  whatFits: { roomBytes: 2.19e11, items: [{ path: "Games/film.iso", bytes: 0, files: 0, isFolder: false, canStore: false, fits: false }, ...items], otherItems: 0, otherBytes: 0 },
};
const taken = {
  entries: ["Films", "Old backups", "Windows", "Photos", "setup.exe"].map((name, i) => ({ name, location: pc(`E:\\${name}`), bytes: 9e10 / (i + 1), isFolder: i < 4, canDelete: name !== "Windows" })),
  otherBytes: 3e9, partial: true,
};
const wantsSheet = { mode: "copy", sources: [pc("D:\\Games")], missing: 0, destination: pc("E:\\Backup") };
const REPLIES = {
  get_app_info: { name: "CopyHare", version: "1.0.0", dataDir: "C:\\Users\\me\\AppData\\Local\\CopyHare", logDir: "C:\\Users\\me\\AppData\\Local\\CopyHare\\logs" },
  check_health: { database: { ok: true }, adb: { ok: true, version: "37.0.1" }, dataDir: { ok: true } },
  list_devices: devices, get_device_details: { ...devices[0], androidVersion: "13", lastDestinations: ["/sdcard/Library/games"], lastSeenAt: at(0) }, get_adb_status: adb,
  list_storage_roots: [{ location: onDevice("/sdcard"), label: "Internal storage", totalBytes: 1e12, freeBytes: 4e11, isRemovable: false, isRestricted: false }],
  list_folder: { location: pc("D:\\"), entries, isRestricted: false }, list_bookmarks: [{ id: "b", location: pc("D:\\Games"), label: "Games" }], get_free_space: { totalBytes: 1e12, freeBytes: 4e11 },
  get_queue: [running, waiting], plan_transfer: plan, list_presets: [{ id: "s", deviceId: "d", label: "My games", destinationPath: "/sdcard/Library/games", contentHint: "switch", useCount: 2 }],
  list_history: { items: ended, page: 1, pageSize: 50, totalItems: 4, totalPages: 1 }, get_explorer_paste: { state: "on" }, take_open_request: null,
  get_update_state: { lastLookAt: at(0), ready: { version: "1.0.1", notes: "Copies to a USB stick go on after it was pulled out." } },
  get_settings: { ...defaults, defaults }, count_old_history: 0,
};
const JOBS = Object.fromEntries(all.map((j) => [j.id, { job: j, samples, progress: j === running ? progress(j) : undefined, report: ended.includes(j) ? { ...report, jobId: j.id, status: j.status } : undefined }]));

// ----- Pages: address, and what to press before looking -----
const MAIN = { width: 1280, height: 860 };
const PAGES = {
  home: { url: "/" },
  devices: { url: "/devices" },
  device: { url: "/devices/d" },
  guide: { url: "/setup" },
  browse: { url: "/browse" },
  transfers: { url: "/transfers" },
  transfer: { url: "/transfers/1" },
  history: { url: "/history" },
  report: { url: "/history/4" },
  settings: { url: "/settings", run: "document.querySelector('details')?.setAttribute('open','')" },
  shortcuts: { url: "/settings", run: "window.dispatchEvent(new KeyboardEvent('keydown',{key:'F1'}))" },
  sheet: { url: "/", run: "window.dispatchEvent(new KeyboardEvent('keydown',{key:'n',ctrlKey:true}))" },
  fits: { url: "/", replies: { take_open_request: wantsSheet, plan_transfer: tight } },
  taken: { url: "/", replies: { take_open_request: wantsSheet, plan_transfer: tight, measure_folder: taken }, run: "[...document.querySelectorAll('button')].find((b) => b.textContent.includes('takes up space')).click()" },
  copyNoSpace: { url: "/copy", width: 460, height: 216, pastes: [paste(running, { state: "needsChoice", job: undefined, plan: tight })] },
  copySmall: { url: "/copy", width: 460, height: 216, pastes: [paste(running)] },
  copyThere: { url: "/copy", width: 460, height: 216, pastes: [paste(running, { state: "needsChoice", job: undefined, plan: { ...plan, destinationExists: true } })] },
  copyAllThere: { url: "/copy", width: 460, height: 216, pastes: [paste(running, { state: "needsChoice", job: undefined, plan: { ...plan, totalFiles: 0, destinationExists: true } })] },
  copyAsks: { url: "/copy", width: 460, height: 216, pastes: [paste(waiting)] },
  copyClassic: { url: "/copy", width: 460, height: 216, pastes: [paste(running)], saved: { "copyhare.barStyle": "classic" } },
  copyLarge: { url: "/copy", width: 540, height: 448, pastes: [paste(running)], saved: { "copyhare.copyView": "large" } },
  copyLargeAsks: { url: "/copy", width: 540, height: 448, pastes: [paste(running, { state: "needsChoice", job: undefined, plan: { ...plan, destinationExists: true } })], saved: { "copyhare.copyView": "large" } },
  copyLargeDone: { url: "/copy", width: 540, height: 448, pastes: [paste(ended[0])], saved: { "copyhare.copyView": "large" } },
  copyLargeClassic: { url: "/copy", width: 540, height: 448, pastes: [paste(running)], saved: { "copyhare.copyView": "large", "copyhare.barStyle": "classic" } },
  copyLanes: { url: "/copy", width: 500, height: 350, pastes: [paste(running), paste(waiting)] },
};
const SMALLEST = { width: 720, height: 600 };
// The smallest window has this much room when the text is at 150%.
const LARGE_TEXT = { width: 480, height: 400 };
const LOOKS = { light: {}, dark: { theme: "dark" }, small: { small: true }, large: { large: true }, contrast: { contrast: true } };

function fakeCore({ REPLIES, JOBS, pastes, saved, theme }) {
  localStorage.clear();
  localStorage.setItem("copyhare.theme", theme);
  localStorage.setItem("copyhare.background", "still");
  for (const [key, value] of Object.entries(saved)) localStorage.setItem(key, value);
  const invoke = async (command, args) => {
    if (command === "get_transfer") return JOBS[args.id];
    if (command === "list_pastes") return pastes;
    if (command === "get_paste") return pastes.find((p) => p.id === args.id);
    return command in REPLIES ? REPLIES[command] : 1;
  };
  window.isTauri = true;
  window.__TAURI_INTERNALS__ = { transformCallback: () => 1, invoke, metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } } };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };
}

/** What sticks out of the window or is cut off without an ellipsis. */
function cutOff() {
  const found = [];
  const name = (e) => `${e.tagName.toLowerCase()} "${(e.getAttribute("aria-label") ?? e.textContent ?? "").trim().slice(0, 50)}"`;
  const scrolls = (e) => { for (let p = e.parentElement; p; p = p.parentElement) if (/auto|scroll/.test(getComputedStyle(p).overflowX)) return true; return false; };
  for (const e of document.querySelectorAll("button, a, input, select, h1, h2, h3, p, label, dt, dd, li")) {
    const box = e.getBoundingClientRect(), style = getComputedStyle(e);
    if (!box.width || !box.height || style.visibility === "hidden" || e.closest("[aria-hidden=true], [inert]") || e.classList.contains("sr-only") || box.width <= 1 || box.bottom < 0) continue;
    if ((box.left < -1 || box.right > innerWidth + 1) && !scrolls(e)) found.push(`outside: ${name(e)}`);
    const clips = style.overflowX === "hidden" && style.textOverflow !== "ellipsis" && style.webkitLineClamp === "none";
    if (clips && e.scrollWidth > e.clientWidth + 1) found.push(`cut off: ${name(e)}`);
  }
  for (const e of document.querySelectorAll("main, [role=dialog]")) if (e.scrollWidth > e.clientWidth + 1) if (getComputedStyle(e).overflowX !== "hidden" && !(location.hash === "#/copy")) found.push(`scrolls sideways: ${name(e).slice(0, 30)}`);
  if (location.hash === "#/copy" && document.querySelector("main").scrollHeight > innerHeight + 1) found.push("the window is too low");
  const plane = document.querySelector("[data-plane]")?.getBoundingClientRect();
  for (const e of plane ? document.querySelectorAll("p, h1, h2, span") : []) {
    if (e.children.length || !e.textContent.trim() || e.closest("[data-plane]")) continue;
    const text = document.createRange();
    text.selectNodeContents(e);
    const box = text.getBoundingClientRect();
    if (box.left < plane.right && box.right > plane.left && box.top < plane.bottom && box.bottom > plane.top) found.push(`the plane covers: ${name(e)}`);
  }
  return [...new Set(found)];
}

// ----- Edge -----
mkdirSync(out, { recursive: true });
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
const server = http.createServer((request, response) => {
  const file = join(dist, request.url === "/" ? "index.html" : request.url.split("?")[0]);
  try {
    const body = readFileSync(file);
    response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
const origin = `http://127.0.0.1:${server.address().port}`;
const profile = mkdtempSync(join(out, "edge-"));
const edge = spawn(EDGE, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
const browserUrl = await new Promise((found, failed) => {
  let text = "";
  edge.stderr.on("data", (part) => { text += part; const at = /ws:\/\/\S+/.exec(text); if (at) found(at[0]); });
  edge.on("exit", () => failed(new Error(`Edge ended: ${text}`)));
});
const socket = new WebSocket(browserUrl);
await new Promise((ready) => (socket.onopen = ready));
let last = 0;
const open = new Map();
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  open.get(message.id)?.(message);
  open.delete(message.id);
};
const send = (method, params = {}, sessionId) => new Promise((done, failed) => {
  open.set(++last, ({ result, error }) => (error ? failed(new Error(`${method}: ${error.message}`)) : done(result)));
  socket.send(JSON.stringify({ id: last, method, params, sessionId }));
});

/** Every page has its own context, so their saved choices do not mix. */
async function check(name, page, lookName) {
  const look = LOOKS[lookName];
  const { browserContextId } = await send("Target.createBrowserContext");
  const { targetId } = await send("Target.createTarget", { url: "about:blank", browserContextId });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const tell = (method, params) => send(method, params, sessionId);
  const run = async (expression) => {
    const { result, exceptionDetails } = await tell("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${name}: ${exceptionDetails.exception?.description ?? exceptionDetails.text}`);
    return result.value;
  };
  const size = page.width ? { width: page.width, height: page.height } : look.large ? LARGE_TEXT : look.small ? SMALLEST : MAIN;
  await tell("Page.enable");
  await tell("Emulation.setFocusEmulationEnabled", { enabled: true });
  await tell("Emulation.setDeviceMetricsOverride", { ...size, deviceScaleFactor: look.large ? 1.5 : 1, mobile: false });
  const features = [{ name: "prefers-reduced-motion", value: "reduce" }];
  if (look.contrast) features.push({ name: "forced-colors", value: "active" }, { name: "prefers-color-scheme", value: "dark" });
  await tell("Emulation.setEmulatedMedia", { features });
  const data = JSON.stringify({ REPLIES: { ...REPLIES, ...page.replies }, JOBS, pastes: page.pastes ?? [], saved: page.saved ?? {}, theme: look.theme ?? "light" });
  await tell("Page.addScriptToEvaluateOnNewDocument", { source: `if (location.protocol === "http:") (${fakeCore})(${data})` });
  await tell("Page.navigate", { url: `${origin}/#${page.url}` });
  await run(`new Promise((done) => { const look = () => (document.querySelector("main") ? done() : setTimeout(look, 50)); look(); })`);
  await new Promise((r) => setTimeout(r, 1000));
  if (page.run) {
    await run(page.run);
    await new Promise((r) => setTimeout(r, 700));
  }
  const picture = await tell("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(out, `${name}-${lookName}.png`), Buffer.from(picture.data, "base64"));

  const problems = [];
  if (!look.contrast) problems.push(...(await run(`(${cutOff})()`)));
  if (lookName === "light" || lookName === "dark") {
    await run(axe);
    const { violations } = await run(`axe.run(document, { resultTypes: ["violations"] })`);
    for (const { id, impact, nodes } of violations) problems.push(`axe ${impact} ${id}: ${nodes.slice(0, 4).map((n) => `${n.target.join(" ")} (${(n.any[0]?.message ?? n.all[0]?.message ?? "").slice(0, 110)})`).join(" | ")}${nodes.length > 4 ? ` and ${nodes.length - 4} more` : ""}`);
  }
  if (lookName === "light") problems.push(...(await reachable(tell, run)));
  await send("Target.disposeBrowserContext", { browserContextId });
  return problems;
}

/** Presses Tab until the focus comes round, and names what it never reached. */
async function reachable(tell, run) {
  const list = `[...document.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex='0']")].filter((e) => { const b = e.getBoundingClientRect(); return b.width && e.checkVisibility() && !e.disabled && e.tabIndex >= 0 && !e.closest("[inert], [aria-hidden=true]") && getComputedStyle(e).visibility !== "hidden" && !(e.type === "radio" && !e.checked); })`;
  const dialog = `(document.querySelector("[role=dialog]") ?? document.body)`;
  const count = await run(`window.__seen = new Set(); ${list}.length`);
  const unseen = [];
  for (let i = 0; i < count + 6; i++) {
    for (const type of ["rawKeyDown", "keyUp"]) await tell("Input.dispatchKeyEvent", { type, key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
    const plain = await run(`{ const e = document.activeElement; __seen.add(e); const s = getComputedStyle(e), p = e.parentElement && getComputedStyle(e.parentElement); e === document.body || e.closest("[aria-hidden=true]") || s.outlineStyle !== "none" || p?.outlineStyle !== "none" ? "" : e.outerHTML.slice(0, 120) }`);
    if (plain) unseen.push(`no focus ring: ${plain}`);
  }
  const missed = await run(`${list}.filter((e) => ${dialog}.contains(e) && !__seen.has(e)).map((e) => "Tab never reaches: " + e.outerHTML.slice(0, 120))`);
  return [...new Set([...unseen, ...missed])];
}

const work = Object.entries(PAGES).filter(([name]) => !only || name === only).flatMap(([name, page]) => Object.keys(LOOKS).filter((look) => !(page.width && look === "small")).map((look) => ({ name, page, look })));
const results = [];
await Promise.all(Array.from({ length: 6 }, async () => {
  for (let next = work.shift(); next; next = work.shift()) {
    const from = Date.now();
    const late = new Promise((done) => setTimeout(done, 20_000, ["not checked: took over 20 s"]).unref());
    const problems = await Promise.race([late, check(next.name, next.page, next.look).catch((error) => [`not checked: ${error.message}`])]);
    results.push({ ...next, problems });
    if (process.env.TIMES) console.log(`${next.name} ${next.look} ${Date.now() - from} ms`);
  }
}));
// Edge may run on in another process than the one started here, so it is asked to close itself.
const closed = new Promise((done) => (socket.onclose = done));
send("Browser.close").catch(() => undefined);
await Promise.race([closed, new Promise((done) => setTimeout(done, 5_000))]);
edge.kill();
server.close();
try {
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
} catch {
  console.log(`Edge still uses ${profile}; delete it later.`);
}

const bad = results.filter((r) => r.problems.length).sort((a, b) => a.name.localeCompare(b.name));
for (const { name, look, problems } of bad) console.log(`${name} (${look})\n  ${problems.join("\n  ")}`);
console.log(`${results.length} checks, ${bad.length} with problems. Pictures: target/check-pages`);
process.exit(bad.length ? 1 : 0);
