#!/usr/bin/env node
// Beranda's reasoning by the TS core on the pretend world's datasets, for tests/home_parity.rs to work out again in
// Rust from the same datasets: the real engine syncs the pretend Edunex, SIX and ITB as `npm run demo` does, once per
// demo scenario (test/pretend/demo.ts), and each snapshot is reasoned about at several moments of the demo's week.
// Made-up data only; nothing leaves the machine.
//
//   node crates/core/tests/home_parity_scenarios.mjs <out.json>
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "esbuild";

const root = path.resolve(import.meta.dirname, "../../..");
const out = path.resolve(process.argv[2] ?? "home-parity-scenarios.json");
process.env.TZ = "Asia/Jakarta";

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "home-parity-"));
const bundle = path.join(dir, "run.mjs");
await build({
  stdin: {
    contents: `
      export { startEngine } from "./test/engine/harness";
      export { demoOptions, demoRun } from "./test/pretend/demo";
      export { snapshotHomeWorld, snapshotTermCourses } from "./src/core/home-world";
      export { homeContext, nowCard, todayPlan, attention, recentChanges, needsRange, dueItems } from "./src/core/needs";
      export { legacyAutomatic, resolveCourseColors } from "./src/core/course-colors";
    `,
    resolveDir: root,
    loader: "ts",
  },
  bundle: true,
  platform: "node",
  format: "esm",
  outfile: bundle,
  logLevel: "warning",
  define: { "import.meta.dirname": JSON.stringify(path.join(root, "test/kit")) },
  banner: { js: "import { createRequire as __cr } from 'node:module'; const require = __cr(import.meta.url);" },
});

/** Each scenario: the demo's options (EDUNEX_DEMO_*), as `npm run demo` takes them. */
const SCENARIOS = {
  "signed-in": { EDUNEX_DEMO: "signed-in" },
  "edunex-only": { EDUNEX_DEMO: "edunex-only" },
  "check-in-open": { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_CHECK_IN: "open" },
  quiz: { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_QUIZ: "1" },
  "after-class-absent": { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_AFTER_CLASS: "absent" },
  "handed-back": { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_HANDED_BACK: "1" },
  edit: { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_EDIT: "1" },
  sick: { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_SICK: "1" },
  "timetable-unread": { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_TIMETABLE: "unread" },
  "course-table-lost": { EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_COURSE_TABLE: "lost" },
};
const HOUR = 3_600_000;
/** Moments after the snapshot: the class on, between classes, the evening, the next mornings, later that week. */
const LATER = [0, 2 * HOUR, 7 * HOUR, 12 * HOUR, 23 * HOUR, 49 * HOUR, 4 * 24 * HOUR + 3 * HOUR, 9 * 24 * HOUR];

function plain(_key, value) {
  return value instanceof Map ? Object.fromEntries(value) : value instanceof Set ? [...value] : value;
}

const scenarios = [];
try {
  const core = await import(pathToFileURL(bundle).href);
  const only = process.env.HOME_PARITY_ONLY?.split(",");
  for (const [name, env] of Object.entries(SCENARIOS)) {
    if (only && !only.includes(name)) continue;
    const run = core.demoRun(core.demoOptions(env));
    const { engine } = await core.startEngine({ world: run.world, start: false });
    await run.prepare(engine);
    const snapshot = engine.snapshot();
    engine.stop();
    const start = run.world.clock.now();
    const termCourses = core.snapshotTermCourses(snapshot);
    const codes = termCourses?.map((c) => c.code) ?? [];
    const { colors } = core.resolveCourseColors(codes, { picks: {}, automatic: core.legacyAutomatic(codes) });
    const moments = LATER.map((after) => {
      const now = start + after;
      const world = core.snapshotHomeWorld(snapshot, now);
      if (!world) return { now, world: null };
      const context = core.homeContext(world);
      const card = core.nowCard(context);
      const plan = core.todayPlan(context);
      return {
        now,
        world: { ...world },
        health: context.health,
        nowCard: card,
        todayPlan: plan,
        attention: core.attention(context, card, plan),
        dueItems: core.dueItems(context, plan),
        needsRange: core.needsRange(context),
        changes: core.recentChanges(context, []),
      };
    });
    scenarios.push({
      name,
      datasets: snapshot.datasets,
      statuses: snapshot.statuses,
      settings: snapshot.settings,
      termCourses,
      courseColors: Object.fromEntries([...colors].map(([code, color]) => [code, color.id])),
      moments,
    });
    console.error(`home_parity_scenarios: ${name}: ${snapshot.datasets.length} datasets`);
  }
  fs.writeFileSync(out, JSON.stringify({ scenarios }, plain));
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
process.exit(0);
