// What an engine run dumps (RawDump: the TS runner's, or the Rust runner's in the same JSON) and the golden form both
// are compared in. The golden form:
// - every object's keys sorted, at every depth; arrays keep their order;
// - datasets keyed by name (so in name order), statuses in source order;
// - the engine's own clock stamps (a dataset's `fetchedAt`, a status's `updatedAt`, a request's `at`) as whole
//   milliseconds after the run's start (t0), so a diff reads "fetched 2000 ms in"; everything inside a dataset's
//   value stays as the engine wrote it, so its `hash` (src/engine/store/datasets.ts hashOf) still holds;
// - requests as method, host, path with its query, status, and ms after t0, in time order, and requests started in the
//   same millisecond by method, host and path: those were in flight together, and which of them reached the world
//   first is the network's doing (over loopback HTTP, each on its own connection), not the engine's.

export interface RawRequest {
  at: number;
  method: string;
  url: string;
  status: number | "network-error";
}

export interface RawDump {
  scenario: string;
  /** The world's clock when the run started (ms since the epoch). */
  t0: number;
  /** ...and when it ended. */
  now: number;
  datasets: { name: string; value: unknown; fetchedAt: number; hash: string }[];
  statuses: { source: string; updatedAt: number | null; [field: string]: unknown }[];
  settings: unknown;
  /** Sign-ins, refreshes and the Student's actions, in order: what each returned or the error kind it threw. */
  actions: { name: string; result: { ok: true; value: unknown } | { ok: false; kind: string; message: string } }[];
  requests: RawRequest[];
}

export interface GoldenRequest {
  at: number;
  method: string;
  host: string;
  path: string;
  status: number | "network-error";
}

export interface Golden {
  scenario: string;
  t0: string;
  endsAt: number;
  /** `value` left out: the same as the baseline golden's (goldens.ts, leaveToBaseline). */
  datasets: Record<string, { fetchedAt: number; hash: string; value?: unknown }>;
  statuses: Record<string, unknown>[];
  settings: unknown;
  actions: RawDump["actions"];
}

/** Keys sorted at every depth; arrays keep their order. */
export function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortKeys);
  if (value && typeof value === "object" && !(value instanceof Uint8Array))
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .filter((k) => (value as Record<string, unknown>)[k] !== undefined)
        .map((k) => [k, sortKeys((value as Record<string, unknown>)[k])]),
    );
  return value;
}

const wib = (ms: number) => new Date(ms + 7 * 3_600_000).toISOString().replace("Z", "+07:00").replace(".000", "");

export function normalise(dump: RawDump): { golden: Golden; requests: GoldenRequest[] } {
  const since = (ms: number | null) => (ms === null ? null : ms - dump.t0);
  const datasets: Golden["datasets"] = {};
  for (const d of [...dump.datasets].sort((a, b) => (a.name < b.name ? -1 : 1)))
    datasets[d.name] = { fetchedAt: since(d.fetchedAt)!, hash: d.hash, value: d.value };
  const golden: Golden = {
    scenario: dump.scenario,
    t0: wib(dump.t0),
    endsAt: dump.now - dump.t0,
    datasets,
    statuses: [...dump.statuses].sort((a, b) => (a.source < b.source ? -1 : 1)).map((s) => ({ ...s, updatedAt: since(s.updatedAt) })),
    settings: dump.settings,
    actions: dump.actions,
  };
  const key = (r: GoldenRequest) => `${r.method} ${r.host}${r.path} ${r.status}`;
  const requests = dump.requests
    .map((r): GoldenRequest => {
      const url = new URL(r.url);
      return { at: r.at - dump.t0, method: r.method, host: url.host, path: `${url.pathname}${url.search}`, status: r.status };
    })
    .sort((a, b) => a.at - b.at || (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0));
  return { golden: sortKeys(JSON.parse(JSON.stringify(golden))) as Golden, requests: sortKeys(requests) as GoldenRequest[] };
}

/**
 * The text a golden file holds: sorted keys, two-space indents down to a dataset's value's items (a Task, a course, a
 * meeting), each of those on one line, so a diff names the item that moved without the file being megabytes.
 */
export const goldenText = (value: unknown) => `${print(sortKeys(value), 0)}\n`;

const PRETTY_DEPTH = 5;
function print(value: unknown, depth: number): string {
  if (depth >= PRETTY_DEPTH || value === null || typeof value !== "object") return JSON.stringify(value);
  const pad = "  ".repeat(depth + 1);
  const end = "  ".repeat(depth);
  if (Array.isArray(value)) return value.length === 0 ? "[]" : `[\n${value.map((v) => pad + print(v, depth + 1)).join(",\n")}\n${end}]`;
  const entries = Object.entries(value);
  return entries.length === 0 ? "{}" : `{\n${entries.map(([k, v]) => `${pad}${JSON.stringify(k)}: ${print(v, depth + 1)}`).join(",\n")}\n${end}}`;
}

/** A request log's text: one request a line, so a diff shows which ones moved. */
export const requestsText = (requests: readonly GoldenRequest[]) =>
  requests.length === 0 ? "[]\n" : `[\n${requests.map((r) => `  ${JSON.stringify(sortKeys(r))}`).join(",\n")}\n]\n`;
