// Compares an engine run with a golden, dataset by dataset, and prints the smallest diff that says what moved:
//   node_modules/.bin/jiti test/differential/compare.ts <golden.json> <actual.json> [<golden.requests.json> <actual.requests.json>]
// `actual` is a RawDump (./normalise.ts: what an engine run dumps) or a file already in the golden form. Exits 1 when
// anything differs. A golden's datasets without a value take it from first-sync.json beside it (./goldens.ts).
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { withBaseline } from "./goldens";
import { type Golden, type GoldenRequest, normalise, type RawDump, sortKeys } from "./normalise";

/** Where two values first part, at most `limit` leaves: `path: golden → actual`. */
export function leafDiffs(golden: unknown, actual: unknown, path = "", limit = 8, out: string[] = []): string[] {
  if (out.length >= limit) return out;
  if (JSON.stringify(golden) === JSON.stringify(actual)) return out;
  const isObj = (v: unknown) => v !== null && typeof v === "object";
  if (Array.isArray(golden) && Array.isArray(actual)) {
    if (golden.length !== actual.length) out.push(`${path || "."}: ${golden.length} items → ${actual.length} items`);
    for (let i = 0; i < Math.min(golden.length, actual.length) && out.length < limit; i++) leafDiffs(golden[i], actual[i], `${path}[${i}]`, limit, out);
    return out;
  }
  if (isObj(golden) && isObj(actual) && !Array.isArray(golden) && !Array.isArray(actual)) {
    const g = golden as Record<string, unknown>;
    const a = actual as Record<string, unknown>;
    for (const key of [...new Set([...Object.keys(g), ...Object.keys(a)])].sort()) {
      if (out.length >= limit) break;
      if (!(key in a)) out.push(`${path}.${key}: ${short(g[key])} → (missing)`);
      else if (!(key in g)) out.push(`${path}.${key}: (missing) → ${short(a[key])}`);
      else leafDiffs(g[key], a[key], `${path}.${key}`, limit, out);
    }
    return out;
  }
  out.push(`${path || "."}: ${short(golden)} → ${short(actual)}`);
  return out;
}

const short = (value: unknown) => {
  const text = JSON.stringify(value) ?? "undefined";
  return text.length > 120 ? `${text.slice(0, 117)}...` : text;
};

const asGolden = (value: Golden | RawDump): Golden =>
  "t0" in value && typeof value.t0 === "number" ? normalise(value as RawDump).golden : (sortKeys(value) as Golden);

/** Every difference between a golden and a run, as lines; empty when they match. */
export function compareGoldens(golden: Golden, actual: Golden): string[] {
  const lines: string[] = [];
  const names = [...new Set([...Object.keys(golden.datasets), ...Object.keys(actual.datasets)])].sort();
  for (const name of names) {
    const g = golden.datasets[name];
    const a = actual.datasets[name];
    if (!a) lines.push(`dataset ${name}: missing from the run`);
    else if (!g) lines.push(`dataset ${name}: not in the golden (hash ${a.hash})`);
    else {
      const parts: string[] = [];
      if (g.fetchedAt !== a.fetchedAt) parts.push(`  fetchedAt: ${g.fetchedAt} ms → ${a.fetchedAt} ms`);
      if (g.hash !== a.hash) parts.push(`  hash: ${g.hash} → ${a.hash}`);
      if (g.hash !== a.hash || "value" in a) for (const leaf of leafDiffs(g.value, a.value, "value")) parts.push(`  ${leaf}`);
      if (parts.length) lines.push(`dataset ${name}:`, ...parts);
    }
  }
  const statuses = leafDiffs(golden.statuses, actual.statuses, "statuses", 12);
  const settings = leafDiffs(golden.settings, actual.settings, "settings");
  const actions = leafDiffs(golden.actions, actual.actions, "actions");
  for (const leaf of [...statuses, ...settings, ...actions]) lines.push(leaf);
  return lines;
}

/** Request logs: count, order and pace (each request's ms after the start). */
export function compareRequests(golden: GoldenRequest[], actual: GoldenRequest[], limit = 12): string[] {
  const lines: string[] = [];
  if (golden.length !== actual.length) lines.push(`requests: ${golden.length} → ${actual.length}`);
  const key = (r: GoldenRequest) => `${r.method} ${r.host}${r.path} ${r.status}`;
  for (let i = 0; i < Math.max(golden.length, actual.length) && lines.length < limit; i++) {
    const g = golden[i];
    const a = actual[i];
    if (!g || !a) lines.push(`request ${i}: ${g ? `${g.at} ms ${key(g)}` : "(none)"} → ${a ? `${a.at} ms ${key(a)}` : "(none)"}`);
    else if (key(g) !== key(a)) lines.push(`request ${i}: ${key(g)} → ${key(a)}`);
    else if (g.at !== a.at) lines.push(`request ${i} (${key(g)}): at ${g.at} ms → ${a.at} ms`);
  }
  return lines;
}

const read = (path: string) => JSON.parse(readFileSync(path, "utf8"));

function main(argv: string[]): number {
  const [goldenFile, actualFile, goldenRequests, actualRequests] = argv;
  if (!goldenFile || !actualFile) {
    console.error("compare.ts <golden.json> <actual.json> [<golden.requests.json> <actual.requests.json>]");
    return 2;
  }
  const baselinePath = join(dirname(goldenFile), "first-sync.json");
  const baseline = (() => {
    try {
      return read(baselinePath) as Golden;
    } catch {
      return null;
    }
  })();
  const actualRaw = read(actualFile) as Golden | RawDump;
  const golden = withBaseline(read(goldenFile) as Golden, baseline);
  const actual = withBaseline(asGolden(actualRaw), baseline);
  const lines = compareGoldens(golden, actual);
  if (goldenRequests) {
    // A raw dump carries its requests; a golden-form actual needs its own file.
    const actualLog = actualRequests ? (read(actualRequests) as GoldenRequest[]) : "requests" in actualRaw ? normalise(actualRaw as RawDump).requests : [];
    lines.push(...compareRequests(read(goldenRequests) as GoldenRequest[], actualLog));
  }
  console.log(lines.length ? lines.join("\n") : "same");
  return lines.length ? 1 : 0;
}

if (process.argv[1] && /compare\.ts$/.test(process.argv[1])) process.exitCode = main(process.argv.slice(2));
