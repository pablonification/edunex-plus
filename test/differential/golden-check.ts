// The staleness check behind ./golden-*.test.ts: each scenario played by the TS engine now must give the golden
// files' text exactly. Split over files so vitest runs the halves on two workers.
import { describe, expect, it } from "vitest";
import { goldenPath, goldenTexts, readIfThere, requestsPath } from "./goldens";
import { SCENARIOS } from "./scenarios";

const HINT = "stale golden: run `node_modules/.bin/jiti test/differential/regenerate.ts <id>` and read the diff before committing it";

export function checkGoldens(shard: number, of: number): void {
  describe(`goldens, part ${shard + 1} of ${of}`, () => {
    for (const scenario of SCENARIOS.filter((_, at) => at % of === shard))
      it(scenario.id, async () => {
        const texts = await goldenTexts(scenario);
        expect(texts.golden === readIfThere(goldenPath(scenario.id)), `${scenario.id}.json: ${HINT}`).toBe(true);
        expect(texts.requests === readIfThere(requestsPath(scenario.id)), `${scenario.id}.requests.json: ${HINT}`).toBe(true);
      });
  });
}
