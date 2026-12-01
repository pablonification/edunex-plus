// Every row of docs/scenarios.md has a scenario (./scenarios.ts) or a reason no engine run shows it, every scenario
// has its golden files, and every recorded report page in test/fixtures is read by one.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { goldenPath, requestsPath } from "./goldens";
import { NOT_AN_ENGINE_RUN, SCENARIOS } from "./scenarios";

/** The first cell of every table row under a heading, header and separator rows left out. */
function scenarioRows(markdown: string): string[] {
  const rows: string[] = [];
  for (const line of markdown.split("\n")) {
    if (!line.startsWith("|") || /^\|\s*-/.test(line)) continue;
    const first = line.split("|")[1].trim();
    if (first === "State or event" || first === "State" || first === "Event" || first === "Breakage") continue;
    rows.push(first);
  }
  return rows;
}

describe("the scenarios", () => {
  const rows = scenarioRows(readFileSync("docs/scenarios.md", "utf8"));
  const covered = new Set(SCENARIOS.flatMap((s) => s.rows));

  it("cover every row of docs/scenarios.md, or say why no engine run shows it", () => {
    expect(rows.length).toBeGreaterThan(80);
    expect(rows.filter((row) => !covered.has(row) && !(row in NOT_AN_ENGINE_RUN))).toEqual([]);
  });

  it("name only rows that exist, or a fixture that does", () => {
    const stray = [...covered].filter((row) => !rows.includes(row) && !(row.startsWith("fixture ") && existsSync(`test/fixtures/${row.slice(8)}`)));
    expect(stray).toEqual(["Edunex signed in, SIX not (the demo's edunex-only)", "SIX asks for Pengkinian Data Induk first (#278)"]);
  });

  it("read every recorded report page in test/fixtures", () => {
    const pages = readdirSync("test/fixtures/six").filter((f) => f.startsWith("report-"));
    expect(pages.filter((page) => !covered.has(`fixture six/${page}`))).toEqual([]);
  });

  it("each have their golden files, and no golden is left without a scenario", () => {
    expect(SCENARIOS.filter((s) => !existsSync(goldenPath(s.id)) || !existsSync(requestsPath(s.id))).map((s) => s.id)).toEqual([]);
    const ids = new Set(SCENARIOS.map((s) => s.id));
    expect(readdirSync("test/differential/golden").filter((f) => !ids.has(f.replace(/(\.requests)?\.json$/, "")))).toEqual([]);
    expect(new Set(SCENARIOS.map((s) => s.id)).size).toBe(SCENARIOS.length);
  });
});
