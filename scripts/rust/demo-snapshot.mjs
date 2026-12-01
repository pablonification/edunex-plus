// The demo's snapshot for the Rust UI bake-off (crates/bakeoff-slint; GPUI's twin was deleted after the bake-off): the real
// engine signs in to the pretend Edunex, SIX and ITB exactly as `npm run demo` does (test/pretend/demo.ts),
// then everything it publishes (every dataset, both sources' status, the settings) and the demo's
// clock are written once as JSON. Made-up student data only; nothing leaves the machine.
//
//   node scripts/rust/demo-snapshot.mjs [out]   (default: scripts/rust/demo-snapshot.json)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "esbuild";

/** The words the bake-off's slice shows (shell, Beranda, the data status), copied exactly from src/core/strings. */
const STRING_KEYS = [
  // The sidebar and the top bar.
  "nav.menu",
  "nav.home",
  "nav.tasks",
  "nav.schedule",
  "nav.presence",
  "nav.grades",
  "nav.plan",
  "nav.courses",
  "nav.courseColors",
  "nav.settings",
  "search.open",
  "alerts.title",
  // The data status and its panel.
  "sync.title",
  "sync.refreshNow",
  "status.updated",
  "status.neverUpdated",
  "status.live",
  "status.offline",
  "status.connecting",
  "status.expired",
  "source.edunex",
  "source.six",
  "source.itb",
  "time.justNow",
  // Beranda.
  "time.greeting.morning",
  "time.greeting.midday",
  "time.greeting.afternoon",
  "time.greeting.evening",
  "time.today",
  "time.tomorrow",
  "home.utsIn",
  "home.utsStarts",
  "home.now",
  "home.now.live",
  "home.now.sixStep",
  "home.now.sixWaiting",
  "home.now.openSix",
  "home.now.edunexStep",
  "home.need.presence.closes",
  "presence.open.record",
  "home.now.recordLabel",
  "home.today",
  "home.today.changed",
  "home.today.overlap",
  "home.today.mustAttend",
  "home.today.out",
  "home.today.notInSix",
  "home.today.joinLabel",
  "home.needs",
  "home.need.exam",
  "snooze.action",
  "home.changes",
  "home.changes.all",
  "home.changes.none",
  "home.changes.shown",
  "alert.newMaterial",
  "home.coursesThisTerm",
  "presence.bar.label",
  "presence.bar.left",
  "presence.bar.noneLeft",
  "presence.bar.over",
  "presence.bar.a11y",
  "presence.bar.a11yFull",
  "presence.bar.a11yOver",
  // The bake-off's own controls (the sign-in window, a PDF, theme and language), in the app's existing words.
  "action.signInTo",
  "file.open",
  "settings.theme",
  "settings.theme.light",
  "settings.theme.dark",
  "settings.language",
];

const root = path.resolve(import.meta.dirname, "../..");
const out = path.resolve(process.argv[2] ?? path.join(root, "scripts/rust/demo-snapshot.json"));

// The engine and the pretend world are TypeScript with extensionless imports: bundle them once for Node.
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "demo-snapshot-"));
const bundle = path.join(dir, "run.mjs");
await build({
  stdin: {
    contents: `
      export { startEngine } from "./test/engine/harness";
      export { demoOptions, demoRun } from "./test/pretend/demo";
      export { snapshotHomeWorld, snapshotTermCourses } from "./src/core/home-world";
      export { homeContext, nowCard, todayPlan, attention, recentChanges, needsRange } from "./src/core/needs";
      export { legacyAutomatic, resolveCourseColors } from "./src/core/course-colors";
      export { todoList, todoCount, todoUrgent } from "./src/core/todo";
      export { mergeExams } from "./src/core/exams";
      export { krsNeedsStudent, krsOverlaps, billNeedsStudent } from "./src/core/academic";
      export { openWindows } from "./src/core/attendance";
      export { checkingIn } from "./src/core/check-in";
      export { STRINGS } from "./src/core/strings";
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

try {
  const core = await import(pathToFileURL(bundle).href);
  const { startEngine, demoOptions, demoRun } = core;
  // The default demo: both systems connected, synced, on Beranda (EDUNEX_DEMO=signed-in).
  const run = demoRun(demoOptions({ EDUNEX_DEMO: "signed-in" }));
  const { engine } = await startEngine({ world: run.world, start: false });
  await run.prepare(engine);
  const snapshot = engine.snapshot();
  engine.stop();
  const now = run.world.clock.now();
  const json = {
    about: "Made-up demo data from scripts/rust/demo-snapshot.mjs (the pretend world in test/pretend). Never real data.",
    now,
    nowIso: new Date(now).toISOString(),
    ...snapshot,
    derived: beranda(core, snapshot, now),
    strings: Object.fromEntries(STRING_KEYS.map((key) => [key, core.STRINGS[key] ?? missing(key)])),
  };
  fs.writeFileSync(out, `${JSON.stringify(json, plain, 1)}\n`);
  console.log(`${path.relative(root, out)}: ${snapshot.datasets.length} datasets at ${json.nowIso}`);
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
/**
 * Beranda's reasoning at `now`, by the TS core itself (src/core/needs.ts): what's on now, the day's plan, what needs
 * the Student, what changed, each course's attendance health. The bake-off's slices only lay these out; the reasoning
 * moves to crates/core (another child's), so the slices don't reimplement it. Sets and Maps become arrays/objects.
 */
function beranda(core, snapshot, now) {
  const world = core.snapshotHomeWorld(snapshot, now);
  const context = core.homeContext(world);
  const card = core.nowCard(context);
  const plan = core.todayPlan(context);
  return {
    termCourses: core.snapshotTermCourses(snapshot),
    nowCard: card,
    todayPlan: plan,
    needs: core.attention(context, card, plan),
    needsRange: core.needsRange(context),
    // The alert history (app.alerts) starts empty in a fresh demo profile: what changed comes from the datasets.
    changes: core.recentChanges(context, []),
    health: context.health,
    // Nothing saved in a fresh profile: each course's automatic color, as the window resolves it (src/app/course-colors.ts).
    courseColors: courseColors(
      core,
      world.courses.map((course) => course.code),
    ),
    badges: badges(core, snapshot, context, now),
  };
}

/**
 * The sidebar's counts, as src/app/shell/badges.ts works them out with nothing put off or marked handled (a fresh
 * profile): Tugas & Ujian (todoCount), Presensi (Tandai Hadir open, Edunex windows open; no class result waits on a
 * fresh profile), Rencana studi (bills due, the KRS to send, else its clashes still to come).
 */
function badges(core, snapshot, context, now) {
  const value = (name) => snapshot.datasets.find((dataset) => dataset.name === name)?.value;
  const schedule = value("six.schedule") ?? [];
  const exams = core.mergeExams({
    schedule,
    edunexExams: value("edunex.exams"),
    tasks: value("edunex.tasks"),
    outline: value("edunex.outline"),
    calendar: value("itb.calendar"),
    term: value("six.student")?.term,
    courses: context.courses.map((course) => course.code),
    now,
  });
  const todo = core.todoList({ tasks: value("edunex.tasks") ?? [], exams, now });
  const checkIns = value("six.checkIn") ?? {};
  const open = schedule.filter((session) => checkIns[session.id]?.state === "open" && core.checkingIn(session, now)).length;
  const krs = value("six.krs");
  const bills = (value("six.bills") ?? []).filter((bill) => core.billNeedsStudent(bill, now)).length;
  const krsBadge = !krs
    ? null
    : core.krsNeedsStudent(krs, value("itb.calendar"), now)
      ? { value: 1, tone: "warning" }
      : {
          value: core
            .krsOverlaps(
              krs.courses.map((c) => c.code),
              schedule,
              now,
            )
            .filter((o) => o.upcoming).length,
          tone: "neutral",
        };
  return {
    tasks: { value: core.todoCount(todo), tone: core.todoUrgent(todo, now) ? "warning" : "neutral" },
    presence: { value: open + core.openWindows(value("edunex.presence") ?? {}, now).length, tone: "warning" },
    plan: bills > 0 ? { value: bills, tone: "warning" } : krsBadge,
  };
}

function courseColors(core, codes) {
  const { colors } = core.resolveCourseColors(codes, { picks: {}, automatic: core.legacyAutomatic(codes) });
  return Object.fromEntries([...colors].map(([code, color]) => [code, color.id]));
}

function missing(key) {
  throw new Error(`No string "${key}" in src/core/strings`);
}

function plain(_key, value) {
  return value instanceof Map ? Object.fromEntries(value) : value instanceof Set ? [...value] : value;
}

// The pretend clock's real-time timer is unref'd, but the engine may hold others: the work is done.
process.exit(0);
