// Notes what the TypeScript report does while its tests run, for tests/report_parity.rs to do again in Rust:
// every report built (what was kept, the datasets it read, the statuses, the log, the seed) and the report it
// made; and the report's pure parts called on their own (scrubbing patterns, shapes, signatures, the relay's
// address). Loaded by report_parity.vitest.mts; writes JSON lines to $REPORT_PARITY_OUT.
import { appendFileSync } from "node:fs";
import { vi } from "vitest";

const out = process.env.REPORT_PARITY_OUT;

function write(line: unknown): void {
  if (out) appendFileSync(out, `${JSON.stringify(line)}\n`);
}

vi.mock("../../../src/engine/report/report", async (original) => {
  const m = await original<typeof import("../../../src/engine/report/report")>();
  return {
    ...m,
    buildReport: async (input: Parameters<typeof m.buildReport>[0]) => {
      const gets: Record<string, unknown> = {};
      const fetched: Record<string, number | null> = {};
      // Everything a report may read, noted before it runs (a read during it is of the same store).
      for (const name of [
        "six.student",
        "six.progress",
        "six.krs",
        "edunex.account",
        "edunex.outline",
        "six.schedule",
        "six.checkIn",
        "six.courses",
        "six.transcript",
        "six.curriculum",
        "six.bills",
      ])
        gets[name] = input.get(name as never) ?? null;
      const report = await m.buildReport({
        ...input,
        fetchedAt: (name) => {
          const at = input.fetchedAt(name);
          fetched[name] = at;
          return at;
        },
      });
      write({
        t: "report",
        input: {
          kept: input.kept.map((k) => ({ ...k, pages: k.pages.map(({ url, status, body, check }) => ({ url, status, body, checked: check !== undefined })) })),
          about: input.about,
          gets,
          fetched,
          statuses: input.statuses,
          log: input.log,
          version: input.version,
          now: input.now,
          seed: input.seed,
        },
        out: report,
      });
      return report;
    },
  };
});

vi.mock("../../../src/engine/report/scrub", async (original) => {
  const m = await original<typeof import("../../../src/engine/report/scrub")>();
  return {
    ...m,
    scrubPatterns: (text: string, shapes: InstanceType<typeof m.Shapes>) => {
      const before = { fileLinks: [...shapes.fileLinks], longNumbers: [...shapes.longNumbers] };
      const result = m.scrubPatterns(text, shapes);
      write({ t: "scrubPatterns", text, shapes: before, out: result });
      return result;
    },
    studentNumbers: (text: string) => {
      const result = m.studentNumbers(text);
      write({ t: "studentNumbers", text, out: result });
      return result;
    },
    nameForms: (real: string, fake: string) => {
      const result = m.nameForms(real, fake);
      write({ t: "nameForms", real, fake, out: result });
      return result;
    },
    peopleInEdunex: (value: unknown) => {
      const result = m.peopleInEdunex(value);
      write({ t: "peopleInEdunex", value, out: result });
      return result;
    },
    peopleOnSixPage: (html: string, path?: string) => {
      const result = m.peopleOnSixPage(html, path);
      write({ t: "peopleOnSixPage", html, path: path ?? "", out: result });
      return result;
    },
  };
});

vi.mock("../../../src/engine/report/json-shape", async (original) => {
  const m = await original<typeof import("../../../src/engine/report/json-shape")>();
  return {
    ...m,
    checkPath: (check: string) => {
      const result = m.checkPath(check);
      write({ t: "checkPath", check, out: result });
      return result;
    },
    itemShape: (body: string, path: readonly string[]) => {
      const result = m.itemShape(body, path);
      write({ t: "itemShape", body, path, out: result });
      return result;
    },
  };
});

vi.mock("../../../src/engine/report/outbox", async (original) => {
  const m = await original<typeof import("../../../src/engine/report/outbox")>();
  return {
    ...m,
    signatureOf: (kept: Parameters<typeof m.signatureOf>[0]) => {
      const result = m.signatureOf(kept);
      write({ t: "signatureOf", kept: { feed: kept.feed, kind: kept.kind, check: kept.check, rows: kept.rows }, out: result });
      return result;
    },
  };
});

vi.mock("../../../src/engine/report/relay", async (original) => {
  const m = await original<typeof import("../../../src/engine/report/relay")>();
  return {
    ...m,
    relayBase: (address: string) => {
      const result = m.relayBase(address);
      write({ t: "relayBase", address, out: result });
      return result;
    },
  };
});
