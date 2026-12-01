// Plays one scenario (./scenarios.ts) through the TS engine and dumps what it published: every dataset, every
// source's status, the settings, what each action returned, and every request the world saw. The world is either in
// memory (the goldens) or behind the loopback server (./world-server.ts, the road the Rust engine takes).

import { AppLog } from "../../src/engine/app-log";
import type { Clock } from "../../src/engine/clock";
import { createEngine, type Engine } from "../../src/engine/engine";
import { isEngineError } from "../../src/engine/errors";
import type { Transport } from "../../src/engine/http/transport";
import { PRETEND_TOKEN } from "../pretend/edunex";
import { MemoryStorage, MemoryVault } from "../pretend/memory";
import { PRETEND_SIX_COOKIE } from "../pretend/six";
import { PretendWorld } from "../pretend/world";
import type { RawDump, RawRequest } from "./normalise";
import { DEFAULT_NOW, type Memo, type Scenario } from "./scenarios";

/** The world a run reads, wherever it lives. */
export interface WorldHandle {
  transport: Transport;
  clock: Clock & { advance(ms: number): Promise<void> };
  /** Runs the scenario's `change` on the world. */
  change(): Promise<void>;
  log(): Promise<RawRequest[]>;
}

/** The world in this process: the engine shares its clock, as test/engine/harness.ts does. */
export function inMemoryWorld(scenario: Scenario): WorldHandle {
  const world = new PretendWorld({ now: scenario.now ?? DEFAULT_NOW });
  const memo: Memo = {};
  scenario.before?.(world, memo);
  return {
    transport: world,
    clock: world.clock,
    change: async () => scenario.change?.(world, memo),
    log: async () => world.log.map((r) => ({ at: r.at, method: r.method, url: r.url, status: r.status })),
  };
}

/** Lets the clock run a second at a time until `work` is done (SIX is read 2 s a page), at most ten minutes. */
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

/** An action's result as the bridge would carry it: the value, or the error's kind (never its stack). */
async function settled(work: () => Promise<unknown>): Promise<{ ok: true; value: unknown } | { ok: false; kind: string; message: string }> {
  try {
    return { ok: true, value: (await work()) ?? null };
  } catch (error) {
    if (isEngineError(error)) return { ok: false, kind: error.kind, message: error.message };
    return { ok: false, kind: "Thrown", message: error instanceof Error ? error.message : String(error) };
  }
}

/** The engine as test/engine/harness.ts builds it: in-memory disk and keychain, Bahasa Indonesia, fixed randomness. */
export async function startTsEngine(
  world: Pick<WorldHandle, "transport" | "clock">,
  options: { checkForUpdates?: boolean; storage?: MemoryStorage; vault?: MemoryVault; startDueOnly?: boolean; quickRefresh?: boolean } = {},
) {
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
    ...(options.startDueOnly ? { startDueOnly: true } : {}),
    ...(options.quickRefresh ? { quickRefresh: true } : {}),
  });
  const firstStart = (await storage.read("state.json")) === null;
  await engine.load();
  if (firstStart) await engine.updateSettings({ lang: "id" });
  engine.start();
  return { engine, storage, vault };
}

/** The first full read: Edunex, then SIX, then five seconds for ITB's calendar and what's left. */
export async function firstRead(engine: Engine, clock: WorldHandle["clock"], scenario: Pick<Scenario, "edunex" | "six">, actions: RawDump["actions"]) {
  if (scenario.edunex !== false)
    actions.push({ name: "signIn edunex", result: await settled(() => until(clock, engine.signIn("edunex", { token: PRETEND_TOKEN }))) });
  if (scenario.six !== false)
    actions.push({ name: "signIn six", result: await settled(() => until(clock, engine.signIn("six", { cookie: PRETEND_SIX_COOKIE }))) });
  await clock.advance(5_000);
}

export async function runScenario(scenario: Scenario, world: WorldHandle): Promise<RawDump> {
  const t0 = world.clock.now();
  const { engine } = await startTsEngine(world, { checkForUpdates: scenario.checkForUpdates });
  const actions: RawDump["actions"] = [];
  try {
    await firstRead(engine, world.clock, scenario, actions);
    if (scenario.change) {
      await world.change();
      actions.push({ name: `refresh ${scenario.refresh ?? "all"}`, result: await settled(() => until(world.clock, engine.refresh(scenario.refresh))) });
      await world.clock.advance(5_000);
    }
    for (const step of scenario.act?.(engine) ?? []) actions.push({ name: step.name, result: await settled(() => until(world.clock, step.run())) });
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
