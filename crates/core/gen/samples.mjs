#!/usr/bin/env node
// Real-shaped JSON for the Rust crates' tests, made by the TypeScript engine itself: it signs in to the demo's
// pretend Edunex, SIX and ITB (test/pretend, made-up data only), syncs, and lives through a day, then this
// writes what it saved.
//
//   crates/core/tests/samples/datasets/<name>.json   each dataset's value (the models' round-trip tests)
//   crates/core/tests/samples/bridge.json            SourceStatus, Settings and the bridge's errors
//   crates/engine/tests/ts-store/datasets/<name>.json the store's files exactly as the TS store wrote them
//
// Datasets a sync never writes (the Student's own: plans, highlights, snoozes…) get a made-up value here,
// checked against its zod schema so it's a shape the app really saves.
//
//   node crates/core/gen/samples.mjs          (Node 22; bundles the TypeScript with esbuild)
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTs } from "./load-ts.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const { createEngine, Datasets, DEFAULT_SETTINGS, demoRun, MemoryStorage, MemoryVault } = await loadTs(
  root,
  "samples",
  [
    'export { createEngine } from "./src/engine/engine.ts";',
    'export { Datasets, DEFAULT_SETTINGS } from "./src/core/models.ts";',
    'export { demoRun } from "./test/pretend/demo.ts";',
    'export { MemoryStorage, MemoryVault } from "./test/pretend/memory.ts";',
  ].join("\n"),
  // The pretend world reads the scrubbed recordings beside test/kit/fixtures.ts.
  { dirname: "test/kit" },
);

const options = { scenario: "signed-in", afterClass: "absent", edit: true, handedBack: true, checkIn: "open", quiz: true, odd: true };
const run = demoRun(options);
const storage = new MemoryStorage();
const engine = createEngine({
  transport: run.world,
  clock: run.world.clock,
  storage,
  vault: new MemoryVault(),
  version: "0.0.0-samples",
  emit: () => {},
  random: () => 0.5,
  relay: "",
  os: () => "Linux (x64)",
});
await engine.load();
await run.prepare(engine);

const T = Date.parse("2026-10-08T09:00:00+07:00");
// What a Student keeps on this computer, which no sync writes: made up, then checked by its schema.
const local = {
  "local.courseWeights": {
    DK4073: {
      parts: [
        { id: "uts", name: "UTS", weight: 30, score: 81.5 },
        { id: "uas", name: "UAS", weight: 40, score: null },
        { id: "hadir", name: "Kehadiran", weight: 30, score: null, attendance: true },
      ],
      cutoffs: { A: 80, AB: 73, B: 65, BC: 57, C: 50, D: 40 },
    },
  },
  "local.plan": {
    terms: [{ term: "2027-1", courses: [{ code: "PL4001", name: "Studio Perencanaan", sks: 4, grade: "AB", retake: false }] }],
    expected: { PL3002: "A" },
    target: 3.5,
    minor: null,
    now: {
      term: "2026-1",
      added: [{ code: "KU4078", name: "Kuliah Pilihan", sks: 2, from: { term: "2025-2", grade: "C", retake: true } }],
      dropped: ["DK4073"],
    },
    hidden: { PL4099: { reason: "not-continuing", at: T } },
  },
  "local.curriculum": {
    slots: { a: { kind: "not-mine", at: T }, b: { kind: "counted-as", code: "PL2101", at: T }, c: { kind: "done", at: T } },
    dFails: true,
  },
  "local.snoozes": [{ id: "task:117001", facts: "due:1760288340000", until: T + 86_400_000, reason: "tomorrow" }],
  "local.done": [{ id: "bill:2026-1", facts: "5400000", at: T, how: "paid" }],
  "local.owner": { nim: "18223901" },
  "local.examMarks": [{ id: "edunex:88002", facts: "1760835600000", at: T }],
  "local.courseColors": { picks: { PL3002: { color: "teal", at: T } }, automatic: { DK4073: "amber", PL3002: "blue" } },
  "local.highlights": [
    {
      file: "a".repeat(64),
      at: T,
      highlights: [{ id: "h1", page: 2, start: 10, end: 42, color: "yellow", text: "Rencana tata ruang", at: T }],
      notes: [
        { page: 2, text: "Baca ulang sebelum UTS", at: T },
        { text: "Ringkasan bab", at: T + 1 },
      ],
    },
  ],
  "app.reports": {
    sent: [{ id: "r-1", at: T, feeds: ["six.bills"], how: "manual", issue: { number: 12, url: "https://github.com/example/issues/12" } }],
    asking: { feed: "six.schedule", kind: "skipped", rowsLeftOut: 1, datasets: ["six.schedule"], first: true, at: T },
  },
  "app.update": { version: "0.1.0-alpha.42", url: "https://github.com/example/releases/tag/v0.1.0-alpha.42" },
};

const samples = path.join(root, "crates/core/tests/samples/datasets");
const store = path.join(root, "crates/engine/tests/ts-store/datasets");
for (const dir of [samples, store]) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
}

for (const [name, value] of Object.entries(local)) {
  if (engine.snapshot().datasets.some((d) => d.name === name)) continue;
  Datasets[name].parse(value);
  // Through the real store, so its file is the TS store's own (app.* ones aren't the Student's to set: samples only).
  if (name.startsWith("local.")) await engine.setLocal(name, value);
}

const missing = [];
for (const name of Object.keys(Datasets)) {
  const text = await storage.read(`datasets/${name}.json`);
  const value = text === null ? local[name] : JSON.parse(text).value;
  if (value === undefined) {
    missing.push(name);
    continue;
  }
  Datasets[name].parse(value);
  writeFileSync(path.join(samples, `${name}.json`), `${JSON.stringify(value, null, 1)}\n`);
  if (text !== null) writeFileSync(path.join(store, `${name}.json`), text);
}

const snapshot = engine.snapshot();
const bridge = {
  statuses: snapshot.statuses,
  settings: [
    snapshot.settings,
    DEFAULT_SETTINGS,
    { ...DEFAULT_SETTINGS, phoneQuietHours: null, attendanceTargets: { PL3002: 75 }, openWith: { ".pdf": "/usr/bin/evince" } },
  ],
  errors: ["Offline", "Unauthorized", "VendorChanged", "Rejected", "Failed", "ActionNeeded", "ReadOnly"].map((kind) => ({ kind, message: `a ${kind} error` })),
};
writeFileSync(path.join(root, "crates/core/tests/samples/bridge.json"), `${JSON.stringify(bridge, null, 1)}\n`);
console.log(`samples: ${Object.keys(Datasets).length - missing.length} datasets${missing.length ? `; none for ${missing.join(", ")}` : ""}`);
process.exit(0);
