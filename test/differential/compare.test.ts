// compare.ts finds what moved between a golden and a run, and nothing when they match: a dataset's value, a status, a
// request that came later or not at all.
import { describe, expect, it } from "vitest";
import { compareGoldens, compareRequests } from "./compare";
import { normalise, type RawDump } from "./normalise";

const T0 = Date.parse("2026-10-08T08:12:00+07:00");
const dump = (patch: Partial<RawDump> = {}): RawDump => ({
  scenario: "x",
  t0: T0,
  now: T0 + 10_000,
  datasets: [{ name: "edunex.tasks", value: [{ id: 1, title: "Tugas 1" }], fetchedAt: T0, hash: "a" }],
  statuses: [{ source: "edunex", state: "live", updatedAt: T0, detail: null }],
  settings: { lang: "id" },
  actions: [{ name: "signIn edunex", result: { ok: true, value: null } }],
  requests: [
    { at: T0, method: "GET", url: "https://api-edunex.cognisia.id/login/me", status: 200 },
    { at: T0 + 2000, method: "GET", url: "https://six.itb.ac.id/home", status: 200 },
  ],
  ...patch,
});

describe("compare", () => {
  it("says nothing when the run is the golden", () => {
    const { golden, requests } = normalise(dump());
    expect(compareGoldens(golden, golden)).toEqual([]);
    expect(compareRequests(requests, requests)).toEqual([]);
  });

  it("names the dataset, the field and both values that differ", () => {
    const golden = normalise(dump()).golden;
    const run = normalise(dump({ datasets: [{ name: "edunex.tasks", value: [{ id: 1, title: "Tugas 2" }], fetchedAt: T0 + 2000, hash: "b" }] })).golden;
    expect(compareGoldens(golden, run)).toEqual([
      "dataset edunex.tasks:",
      "  fetchedAt: 0 ms → 2000 ms",
      "  hash: a → b",
      '  value[0].title: "Tugas 1" → "Tugas 2"',
    ]);
  });

  it("names a missing dataset, a changed status and a failed action", () => {
    const golden = normalise(dump()).golden;
    const run = normalise(
      dump({
        datasets: [],
        statuses: [{ source: "edunex", state: "offline", updatedAt: null, detail: "Edunex is unreachable" }],
        actions: [{ name: "signIn edunex", result: { ok: false, kind: "Offline", message: "x" } }],
      }),
    ).golden;
    const lines = compareGoldens(golden, run);
    expect(lines[0]).toBe("dataset edunex.tasks: missing from the run");
    expect(lines).toContain('statuses[0].state: "live" → "offline"');
    expect(lines).toContain("actions[0].result.ok: true → false");
  });

  it("names a request that came at another time, and one that never came", () => {
    const golden = normalise(dump()).requests;
    const later = normalise(dump({ requests: [dump().requests[0], { ...dump().requests[1], at: T0 + 1000 }] })).requests;
    expect(compareRequests(golden, later)).toEqual(["request 1 (GET six.itb.ac.id/home 200): at 2000 ms → 1000 ms"]);
    const fewer = normalise(dump({ requests: [dump().requests[0]] })).requests;
    expect(compareRequests(golden, fewer)).toEqual(["requests: 2 → 1", "request 1: 2000 ms GET six.itb.ac.id/home 200 → (none)"]);
  });

  it("doesn't count the order of requests started in the same millisecond", () => {
    const together = [
      { at: T0, method: "GET", url: "https://api-edunex.cognisia.id/b", status: 200 as const },
      { at: T0, method: "GET", url: "https://api-edunex.cognisia.id/a", status: 200 as const },
    ];
    const one = normalise(dump({ requests: together })).requests;
    const other = normalise(dump({ requests: [...together].reverse() })).requests;
    expect(compareRequests(one, other)).toEqual([]);
  });
});
