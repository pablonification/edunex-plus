// The Rust side of Hill 2 (RAM), Hill 3 (cold start) and Hill 4 (frame times), measured the way
// bench/ram/electron.mjs measures Electron: same headless Wayland compositor, 1280×800, demo data, PSS + SwapPss
// over the whole process tree (webview helpers included), at the same priority.
//
//   bench/tools/hiprio.sh node bench/ram/rust.mjs <app-binary> [--runs 3] [--idle-long 600]
//
// (hiprio.sh: `sudo nice -n -15 ionice -c2 -n0` back to this user with the render group and WAYLAND_DISPLAY set, as
// Electron's run had; the app inherits it.)
//
// Points, as Electron's: 60 s idle on Beranda; after visiting every sidebar place; after opening and closing the
// PDF (and the sign-in window) in their on-demand webview windows; after a long idle. The tour and the webview
// points come from the app's own script (BAKEOFF_SCRIPT=1), sampled every 100 ms: "tour" is the highest sample
// before the PDF opens, "after webviews" the last sample before the app exits (its webview processes gone).
// Cold start: process start to the first frame drawn (the app's frame log), with the demo data loaded before it.
// Frames: the app's own per-frame draw times over the scripted run; the median of the runs' p95. Prints one JSON line.
import { spawn } from "node:child_process";
import { parseArgs } from "node:util";
import { treeMemory } from "./tree.mjs";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { runs: { type: "string", default: "3" }, "idle-long": { type: "string", default: "600" }, "idle-short": { type: "string", default: "60" } },
});
const binary = positionals[0];
if (!binary) throw new Error("usage: rust.mjs <app-binary>");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor((xs.length - 1) / 2)];

function launch(env) {
  const started = performance.now();
  const child = spawn(binary, [], {
    env: { ...process.env, BAKEOFF_FRAME_LOG: "1", ...env },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let firstFrameMs = null;
  let summary = null;
  const draws = [];
  let buffer = "";
  let tail = "";
  child.stderr.on("data", (chunk) => {
    buffer += chunk;
    tail = (tail + chunk).slice(-2000);
    let i;
    while ((i = buffer.indexOf("\n")) >= 0) {
      const line = buffer.slice(0, i);
      buffer = buffer.slice(i + 1);
      const frame = line.match(/^frame (\d+) draw ([\d.]+)/);
      if (frame) {
        if (firstFrameMs === null) firstFrameMs = performance.now() - started;
        draws.push(Number(frame[2]));
      } else if (/^frames \d+ draw/.test(line)) summary = line;
    }
  });
  let gone = null;
  const exited = new Promise((r) =>
    child.on("exit", (code, signal) => {
      gone = { code, signal, tail };
      r();
    }),
  );
  child.on("error", (error) => {
    gone = { error: String(error) };
  });
  return { child, exited, started, frames: () => ({ firstFrameMs, draws, summary }), gone: () => gone };
}

const p95 = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  return s.length ? s[Math.round((s.length - 1) * 0.95)] : null;
};

const out = { what: binary.split("/").pop(), when: new Date().toISOString(), size: { width: 1280, height: 800 } };

// Cold start + 60 s idle, N fresh launches.
const cold = [];
const idle = [];
for (let i = 0; i < Number(values.runs); i++) {
  const run = launch({});
  while (run.frames().firstFrameMs === null) {
    if (run.gone()) throw new Error(`the app ended before its first frame: ${JSON.stringify(run.gone())}`);
    await wait(5);
  }
  cold.push(Math.round(run.frames().firstFrameMs));
  await wait(Number(values["idle-short"]) * 1000);
  idle.push(treeMemory(run.child.pid).mib);
  run.child.kill("SIGTERM");
  await run.exited;
}
out.coldStartMs = { median: median(cold), runs: cold };
out.idleMib = { median: median(idle), runs: idle };

// The scripted tour, N runs: RAM samples and frame times.
const tours = [];
for (let i = 0; i < Number(values.runs); i++) {
  const run = launch({ BAKEOFF_SCRIPT: "1" });
  const samples = [];
  let done = false;
  run.exited.then(() => (done = true));
  while (!done) {
    const m = treeMemory(run.child.pid);
    if (m.processes.length) samples.push({ t: Math.round(performance.now() - run.started), mib: m.mib, procs: m.processes.length });
    await wait(100);
  }
  // The PDF window is the first moment the tree grows past the app's own process(es).
  const base = samples[0]?.procs ?? 1;
  const pdfAt = samples.findIndex((s) => s.procs > base);
  const beforePdf = pdfAt > 0 ? samples.slice(0, pdfAt) : samples;
  const last = samples.filter((s) => s.procs <= base).at(-1);
  const f = run.frames();
  tours.push({
    tourMib: Math.max(...beforePdf.map((s) => s.mib)),
    peakWithWebviewMib: Math.max(...samples.map((s) => s.mib)),
    afterWebviewsMib: last?.mib ?? null,
    frames: f.draws.length,
    p95DrawMs: p95(f.draws),
    over50: f.draws.filter((d) => d > 50).length,
    summary: f.summary,
  });
}
const pick = (k) => median(tours.map((t) => t[k]));
out.tourMib = pick("tourMib");
out.afterWebviewsMib = pick("afterWebviewsMib");
out.peakWithWebviewMib = pick("peakWithWebviewMib");
out.frames = {
  p95DrawMs: pick("p95DrawMs"),
  over50: pick("over50"),
  runs: tours.map(({ p95DrawMs, over50, frames, summary }) => ({ p95DrawMs, over50, frames, summary })),
};

// The long idle, once.
if (Number(values["idle-long"]) > 0) {
  const run = launch({});
  await wait(Number(values["idle-long"]) * 1000);
  out.longIdleMib = treeMemory(run.child.pid).mib;
  run.child.kill("SIGTERM");
  await run.exited;
}

console.log(JSON.stringify(out));
