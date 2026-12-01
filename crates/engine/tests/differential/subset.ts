// The TS engine with only the sources the Rust engine has so far, played over the loopback world exactly as
// test/differential/run.ts plays the whole engine: the goldens a Rust run with those sources must match to the
// millisecond, while the others are still being ported. Also the TS half of the sync bench for those sources.
//   node_modules/.bin/jiti crates/engine/tests/differential/subset.ts --port <p> --sources six --out <dir> [id…]
// Writes <dir>/<id>.json and <dir>/<id>.requests.json in the golden form (test/differential/normalise.ts).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { SourceId } from "../../../../src/core/models";
import { AppLog } from "../../../../src/engine/app-log";
import { createEngine, type Engine } from "../../../../src/engine/engine";
import { isEngineError } from "../../../../src/engine/errors";
import { SOURCES } from "../../../../src/engine/sources";
import { controlCall, loopbackWorld } from "../../../../test/differential/loopback";
import { goldenText, normalise, type RawDump, requestsText } from "../../../../test/differential/normalise";
import type { WorldHandle } from "../../../../test/differential/run";
import { PRETEND_TOKEN } from "../../../../test/pretend/edunex";
import { MemoryStorage, MemoryVault } from "../../../../test/pretend/memory";
import { PRETEND_SIX_COOKIE } from "../../../../test/pretend/six";

process.env.TZ = "Asia/Jakarta";

export interface Options {
  sources: readonly SourceId[];
  checkForUpdates?: boolean;
  storage?: MemoryStorage;
  vault?: MemoryVault;
  startDueOnly?: boolean;
  quickRefresh?: boolean;
}

/** startTsEngine (test/differential/run.ts) with only `sources`. */
export async function startEngine(world: Pick<WorldHandle, "transport" | "clock">, options: Options) {
  const storage = options.storage ?? new MemoryStorage();
  const vault = options.vault ?? new MemoryVault();
  const engine = createEngine({
    transport: world.transport,
    clock: world.clock,
    storage,
    vault,
    version: "2.0.0-test",
    checkForUpdates: options.checkForUpdates,
    emit: () => undefined,
    random: () => 0.5,
    log: new AppLog(() => world.clock.now()),
    relay: "",
    os: () => "macOS 15.3 (arm64)",
    sources: SOURCES.filter((source) => options.sources.includes(source.id)),
    ...(options.startDueOnly ? { startDueOnly: true } : {}),
    ...(options.quickRefresh ? { quickRefresh: true } : {}),
  });
  const firstStart = (await storage.read("state.json")) === null;
  await engine.load();
  if (firstStart) await engine.updateSettings({ lang: "id" });
  engine.start();
  return { engine, storage, vault };
}

async function until<T>(clock: WorldHandle["clock"], work: Promise<T>): Promise<T> {
  let outcome: { value: T } | { error: unknown } | null = null;
  void work.then(
    (value) => (outcome = { value }),
    (error: unknown) => (outcome = { error }),
  );
  for (let second = 0; second < 600 && !outcome; second++) await clock.advance(1_000);
  if (!outcome) throw new Error("still waiting after ten minutes");
  const done = outcome as { value: T } | { error: unknown };
  if ("error" in done) throw done.error;
  return done.value;
}

async function settled(work: () => Promise<unknown>): Promise<RawDump["actions"][number]["result"]> {
  try {
    return { ok: true, value: (await work()) ?? null };
  } catch (error) {
    if (isEngineError(error)) return { ok: false, kind: error.kind, message: error.message };
    return { ok: false, kind: "Thrown", message: error instanceof Error ? error.message : String(error) };
  }
}

/** firstRead with only the sources given: a source left out isn't signed in to. */
export async function firstRead(
  engine: Engine,
  clock: WorldHandle["clock"],
  sources: readonly SourceId[],
  edunex = true,
  six = true,
  actions: RawDump["actions"] = [],
) {
  if (edunex && sources.includes("edunex"))
    actions.push({ name: "signIn edunex", result: await settled(() => until(clock, engine.signIn("edunex", { token: PRETEND_TOKEN }))) });
  if (six && sources.includes("six"))
    actions.push({ name: "signIn six", result: await settled(() => until(clock, engine.signIn("six", { cookie: PRETEND_SIX_COOKIE }))) });
  await clock.advance(5_000);
}

interface ScenarioRow {
  id: string;
  edunex: boolean;
  six: boolean;
  checkForUpdates: boolean;
  change: boolean;
  refresh: SourceId | "all" | null;
  act: string | null;
  tailMs: number;
  inMemoryOnly: string | null;
}

async function runOne(port: number, scenario: ScenarioRow, sources: readonly SourceId[]): Promise<RawDump> {
  const world = await loopbackWorld(port, scenario.id);
  const t0 = world.clock.now();
  const { engine } = await startEngine(world, { sources, checkForUpdates: scenario.checkForUpdates });
  const actions: RawDump["actions"] = [];
  try {
    await firstRead(engine, world.clock, sources, scenario.edunex !== false, scenario.six !== false, actions);
    if (scenario.change) {
      await world.change();
      const refresh = scenario.refresh ?? "all";
      const only = refresh === "all" ? undefined : refresh;
      const result = await settled(() => until(world.clock, engine.refresh(only)));
      if (!only || sources.includes(only)) actions.push({ name: `refresh ${refresh}`, result });
      await world.clock.advance(5_000);
    }
    if (scenario.tailMs) await world.clock.advance(scenario.tailMs);
    const snapshot = engine.snapshot();
    return {
      scenario: scenario.id,
      t0,
      now: world.clock.now(),
      datasets: snapshot.datasets,
      statuses: snapshot.statuses,
      settings: snapshot.settings,
      actions,
      requests: await world.log(),
    };
  } finally {
    engine.stop();
  }
}

async function main() {
  const arg = (name: string) => {
    const at = process.argv.indexOf(`--${name}`);
    return at === -1 ? undefined : process.argv[at + 1];
  };
  const port = Number(arg("port"));
  const sources = (arg("sources") ?? "").split(",").filter(Boolean) as SourceId[];
  const out = arg("out")!;
  const flags = new Set(["--port", "--sources", "--out"]);
  const ids = process.argv.slice(2).filter((a, i, all) => !a.startsWith("--") && !flags.has(all[i - 1]!));
  mkdirSync(out, { recursive: true });
  const scenarios = await controlCall<ScenarioRow[]>(port, "scenarios");
  for (const scenario of scenarios) {
    if (ids.length && !ids.includes(scenario.id)) continue;
    if (scenario.inMemoryOnly || scenario.act) continue;
    const { golden, requests } = normalise(await runOne(port, scenario, sources));
    // The alerts aren't in the Rust engine yet (a later port): their history isn't compared.
    delete golden.datasets["app.alerts"];
    writeFileSync(join(out, `${scenario.id}.json`), goldenText(golden));
    writeFileSync(join(out, `${scenario.id}.requests.json`), requestsText(requests));
  }
}

if (process.argv[1] && /differential\/subset\.ts$/.test(process.argv[1])) await main();
