// Writes the golden files again from the TS engine: every scenario, or the ids given.
//   node_modules/.bin/jiti test/differential/regenerate.ts [id…]
import { BASELINE, writeGolden } from "./goldens";
import { SCENARIOS } from "./scenarios";

process.env.TZ = "Asia/Jakarta";
const wanted = process.argv.slice(2);
// The baseline first: the others leave their unchanged datasets to it.
const order = [...SCENARIOS].sort((a, b) => Number(b.id === BASELINE) - Number(a.id === BASELINE));
for (const scenario of order.filter((s) => wanted.length === 0 || wanted.includes(s.id))) {
  const started = performance.now();
  await writeGolden(scenario);
  console.log(`${scenario.id}: ${Math.round(performance.now() - started)} ms`);
}
