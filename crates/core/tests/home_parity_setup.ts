// Notes every call the TypeScript tests make to Beranda's reasoning (src/core/needs.ts): the world it was given and
// what it answered, so tests/home_parity.rs can work out the same in Rust and compare. Loaded by
// home_parity.vitest.mts; writes JSON lines to $HOME_PARITY_OUT. A call whose card or plan isn't the one the world
// itself gives (a test's own) is left out: Rust works those out from the world.
import { appendFileSync } from "node:fs";
import { vi } from "vitest";

const out = process.env.HOME_PARITY_OUT;
const seen = new Set<string>();

/** JSON as the Rust side reads it: Maps and Sets as objects and arrays, undefined dropped. */
const plain = (value: unknown) =>
  JSON.parse(
    JSON.stringify(value, (_key, v) => (v instanceof Map ? Object.fromEntries(v) : v instanceof Set ? [...v] : v)),
  ) as unknown;

/** The world without what homeContext adds. */
function worldOf(world: Record<string, unknown>) {
  const { health: _health, usesCalendar: _uses, ...rest } = world;
  return rest;
}

function note(fn: string, world: unknown, extra: Record<string, unknown>, result: unknown) {
  if (!out) return;
  const line = JSON.stringify({ fn, world: plain(worldOf(world as Record<string, unknown>)), ...plain(extra) as object, result: plain(result) });
  if (seen.has(line)) return;
  seen.add(line);
  appendFileSync(out, `${line}\n`);
}

const same = (a: unknown, b: unknown) => JSON.stringify(plain(a)) === JSON.stringify(plain(b));

vi.mock("../../../src/core/needs", async (original) => {
  const m = await original<typeof import("../../../src/core/needs")>();
  return {
    ...m,
    homeContext: (world: Parameters<typeof m.homeContext>[0]) => {
      const context = m.homeContext(world);
      note("health", world, {}, context.health);
      return context;
    },
    nowCard: (world: Parameters<typeof m.nowCard>[0]) => {
      const result = m.nowCard(world);
      note("nowCard", world, {}, result);
      return result;
    },
    todayPlan: (world: Parameters<typeof m.todayPlan>[0]) => {
      const result = m.todayPlan(world);
      note("todayPlan", world, {}, result);
      return result;
    },
    needsRange: (world: Parameters<typeof m.needsRange>[0]) => {
      const result = m.needsRange(world);
      note("needsRange", world, {}, result);
      return result;
    },
    needsYou: (world: Parameters<typeof m.needsYou>[0], providers?: Parameters<typeof m.needsYou>[1]) => {
      const result = m.needsYou(world, providers);
      if (!providers) note("needsYou", world, {}, result);
      return result;
    },
    attention: (world: Parameters<typeof m.attention>[0], card: Parameters<typeof m.attention>[1] = null, plan?: Parameters<typeof m.attention>[2]) => {
      const result = m.attention(world, card, plan);
      const ownCard = card === null ? "none" : same(card, m.nowCard(world)) ? "own" : null;
      const ownPlan = plan === undefined || same(plan, m.todayPlan(world));
      if (ownCard && ownPlan) note("attention", world, { card: ownCard }, result);
      return result;
    },
    attentionWithToday: (world: Parameters<typeof m.attentionWithToday>[0], card: Parameters<typeof m.attentionWithToday>[1] = null) => {
      const result = m.attentionWithToday(world, card);
      const ownCard = card === null ? "none" : same(card, m.nowCard(world)) ? "own" : null;
      if (ownCard) note("attentionWithToday", world, { card: ownCard }, result);
      return result;
    },
    dueItems: (world: Parameters<typeof m.dueItems>[0], plan: Parameters<typeof m.dueItems>[1]) => {
      const result = m.dueItems(world, plan);
      if (same(plan, m.todayPlan(world))) note("dueItems", world, {}, result);
      return result;
    },
    recentChanges: (world: Parameters<typeof m.recentChanges>[0], history: Parameters<typeof m.recentChanges>[1]) => {
      const result = m.recentChanges(world, history);
      note("recentChanges", world, { history }, result);
      return result;
    },
    alertFeed: (world: Parameters<typeof m.alertFeed>[0], history: Parameters<typeof m.alertFeed>[1]) => {
      const result = m.alertFeed(world, history);
      note("alertFeed", world, { history }, result);
      return result;
    },
  };
});
