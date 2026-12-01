// The Electron baseline for Hill 4 (smooth): frame intervals during each motion, from the renderer's own
// requestAnimationFrame callbacks (what the screen got), on the demo's made-up data, under the same headless
// Wayland compositor as the Rust app (1280×800, 60 Hz):
//
//   WAYLAND_DISPLAY=wayland-1 sg render -c "node bench/frames/electron.mjs [--runs 3]"
//
// Per motion: p95 frame interval (ms) and frames over 50 ms; median over runs of each. Prints one JSON line.
import { createRequire } from "node:module";
import path from "node:path";
import { parseArgs } from "node:util";
import { _electron } from "playwright-core";

const { values } = parseArgs({ options: { runs: { type: "string", default: "3" } } });
const root = path.resolve(import.meta.dirname, "..", "..");
const electronBinary = createRequire(import.meta.url)("electron");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function launch() {
  const env = { ...process.env, EDUNEX_DEMO: "signed-in" };
  delete env.ELECTRON_RUN_AS_NODE;
  const app = await _electron.launch({
    executablePath: electronBinary,
    args: ["--ozone-platform=wayland", path.join(root, "dist/desktop/demo-main.cjs")],
    env,
    timeout: 180_000,
  });
  const page = await app.firstWindow({ timeout: 180_000 });
  await page.waitForFunction(() => (document.getElementById("root")?.children.length ?? 0) > 0, null, { timeout: 180_000 });
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setContentSize(1280, 800));
  await wait(8000);
  return { app, page };
}

/** Records rAF intervals while `act` runs (plus a short tail for the motion to finish). */
async function frames(page, act, tailMs = 600) {
  await page.evaluate(() => {
    const w = window;
    w.__frames = [];
    w.__recording = true;
    let last = performance.now();
    const tick = (now) => {
      w.__frames.push(now - last);
      last = now;
      if (w.__recording) requestAnimationFrame(tick);
    };
    requestAnimationFrame((now) => {
      last = now;
      requestAnimationFrame(tick);
    });
  });
  await act();
  await wait(tailMs);
  const intervals = await page.evaluate(() => {
    window.__recording = false;
    return window.__frames;
  });
  const sorted = [...intervals].sort((a, b) => a - b);
  const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? 0;
  return { n: intervals.length, p95: Math.round(p95 * 10) / 10, over50: intervals.filter((x) => x > 50).length };
}

const nav = (page, label) => page.locator("aside nav button").filter({ hasText: label }).first().click();

async function oneRun() {
  const { app, page } = await launch();
  const r = {};
  r.sidebarSwitch = await frames(page, async () => {
    for (const label of ["Tugas", "Jadwal", "Presensi", "Nilai", "Rencana", "Beranda"]) {
      await nav(page, label);
      await wait(400);
    }
  });
  await nav(page, "Tugas");
  await wait(1000);
  r.scrollTugas = await frames(page, async () => {
    await page.mouse.move(800, 450);
    for (let i = 0; i < 20; i++) {
      await page.mouse.wheel(0, i < 10 ? 120 : -120);
      await wait(50);
    }
  });
  await nav(page, "Jadwal");
  await wait(1000);
  r.scrollJadwal = await frames(page, async () => {
    await page.mouse.move(800, 450);
    for (let i = 0; i < 20; i++) {
      await page.mouse.wheel(0, i < 10 ? 120 : -120);
      await wait(50);
    }
  });
  await nav(page, "Beranda");
  await wait(1000);
  // A dialog: the search palette (Ctrl+K), opened and closed.
  r.dialogOpen = await frames(page, async () => {
    await page.keyboard.press("Control+k");
    await wait(500);
    await page.keyboard.press("Escape");
  });
  r.themeSwitch = await frames(page, async () => {
    await page.evaluate(() => window.edunexPlus.invoke("settings.update", { theme: "dark" }));
    await page.emulateMedia({ colorScheme: "dark" });
    await wait(500);
    await page.evaluate(() => window.edunexPlus.invoke("settings.update", { theme: "light" }));
    await page.emulateMedia({ colorScheme: "light" });
  });
  // Idle with the countdowns/clock running: what the app draws on its own.
  r.idleMotion = await frames(page, () => wait(3000), 0);
  await app.close();
  return r;
}

const runs = [];
for (let i = 0; i < Number(values.runs); i++) runs.push(await oneRun());
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
const summary = {};
for (const motion of Object.keys(runs[0])) {
  summary[motion] = {
    p95: median(runs.map((r) => r[motion].p95)),
    over50: median(runs.map((r) => r[motion].over50)),
    frames: median(runs.map((r) => r[motion].n)),
  };
}
console.log(JSON.stringify({ what: "electron-demo-frames", when: new Date().toISOString(), runs: runs.length, summary }));
