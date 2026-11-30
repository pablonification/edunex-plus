// The golden files: what the TS engine published for each scenario (./scenarios.ts), in the golden form
// (./normalise.ts). `node_modules/.bin/jiti test/differential/regenerate.ts [id…]` writes them; ./golden-*.test.ts
// fails when one is stale.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type Golden, type GoldenRequest, goldenText, normalise, requestsText } from "./normalise";
import { inMemoryWorld, runScenario } from "./run";
import type { Scenario } from "./scenarios";

export const GOLDEN_DIR = join(import.meta.dirname, "golden");
export const goldenPath = (id: string) => join(GOLDEN_DIR, `${id}.json`);
export const requestsPath = (id: string) => join(GOLDEN_DIR, `${id}.requests.json`);

/** The scenario every other golden leaves its unchanged datasets' values to. */
export const BASELINE = "first-sync";

/**
 * A dataset whose hash is the baseline's keeps only `fetchedAt` and `hash`: same hash, same value (hashOf is over the
 * sorted JSON), so the value is in first-sync.json. That keeps ~70 goldens at a few KB each instead of 0.5 MB.
 */
export function leaveToBaseline(golden: Golden, baseline: Golden | null): Golden {
  if (!baseline || golden.scenario === BASELINE) return golden;
  const datasets: Golden["datasets"] = {};
  for (const [name, d] of Object.entries(golden.datasets))
    datasets[name] = baseline.datasets[name]?.hash === d.hash ? { fetchedAt: d.fetchedAt, hash: d.hash } : d;
  return { ...golden, datasets };
}

/** Fills in the values a golden left to the baseline (compare.ts, before diffing). */
export function withBaseline(golden: Golden, baseline: Golden | null): Golden {
  const datasets: Golden["datasets"] = {};
  for (const [name, d] of Object.entries(golden.datasets)) {
    const base = baseline?.datasets[name];
    const from = !("value" in d) && base?.hash === d.hash ? base : null;
    datasets[name] = from ? { ...d, value: from.value } : d;
  }
  return { ...golden, datasets };
}

export const readBaseline = (): Golden | null => {
  const text = readIfThere(goldenPath(BASELINE));
  return text ? (JSON.parse(text) as Golden) : null;
};

/** The two files' text for a scenario, as the TS engine plays it now. */
export async function goldenTexts(scenario: Scenario): Promise<{ golden: string; requests: string; full: Golden; log: GoldenRequest[] }> {
  const { golden, requests } = normalise(await runScenario(scenario, inMemoryWorld(scenario)));
  return { golden: goldenText(leaveToBaseline(golden, readBaseline())), requests: requestsText(requests), full: golden, log: requests };
}

export const readIfThere = (path: string) => (existsSync(path) ? readFileSync(path, "utf8") : null);

export async function writeGolden(scenario: Scenario): Promise<void> {
  const texts = await goldenTexts(scenario);
  writeFileSync(goldenPath(scenario.id), texts.golden);
  writeFileSync(requestsPath(scenario.id), texts.requests);
}
