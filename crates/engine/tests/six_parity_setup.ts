// Records every call the TypeScript SIX tests make to a SIX reader (the page, the other arguments, what it
// read or why it refused, and the rows it left out), so tests/six_parity.rs can run the Rust reader on the very
// same pages, the recorded ones and every one the tests change the way SIX would. Loaded by
// six_parity.vitest.mts; writes JSON lines to $SIX_PARITY_OUT.
import { createHash } from "node:crypto";
import { appendFileSync } from "node:fs";
import { vi } from "vitest";
import { Skipped } from "../../../src/engine/sources/skipped";

const out = process.env.SIX_PARITY_OUT;
const pages = new Set<string>();
const calls = new Set<string>();

function outcome(run: () => unknown): { ok: unknown } | { error: string } {
  try {
    return { ok: run() };
  } catch (error) {
    const known = error as { kind?: string; message?: string };
    return { error: known?.kind ? `${known.kind}: ${known.message}` : `throw: ${String(error)}` };
  }
}

/** Notes one reading of `html` by `reader` with `args`; `run` reads it with fresh skipped rows. */
function note(reader: string, html: unknown, args: unknown[], run: (skipped: Skipped) => unknown): void {
  if (!out || typeof html !== "string") return;
  const page = createHash("sha1").update(html).digest("hex");
  const key = `${reader}|${page}|${JSON.stringify(args)}`;
  if (calls.has(key)) return;
  calls.add(key);
  const skipped = new Skipped();
  const result = outcome(() => run(skipped));
  const line = { reader, page, args, ...result, skipped: skipped.rows, ...(pages.has(page) ? {} : { html }) };
  pages.add(page);
  appendFileSync(out, `${JSON.stringify(line)}\n`);
}

/** `fn`, noting each call it gets with (html, ...args, skipped?) as `reader`. */
function wrap<F extends (...args: never[]) => unknown>(reader: string, fn: F, arity: number, plain: (value: unknown) => unknown = (v) => v): F {
  return ((...args: unknown[]) => {
    const [html, ...rest] = args;
    const extra = rest.slice(0, arity);
    note(reader, html, extra, (skipped) => plain((fn as (...a: unknown[]) => unknown)(html, ...extra, skipped)));
    return (fn as (...a: unknown[]) => unknown)(...args);
  }) as F;
}

vi.mock("../../../src/engine/sources/six/status", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/status")>();
  return {
    ...m,
    readNim: wrap("nim", m.readNim, 0),
    readStatusPage: wrap("status", m.readStatusPage, 1, (value) => {
      const page = value as { tableChanged: { message: string } | null };
      return { ...page, tableChanged: page.tableChanged?.message ?? null };
    }),
  };
});
vi.mock("../../../src/engine/sources/six/timetable", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/timetable")>();
  return {
    ...m,
    readTimetable: wrap("timetable", m.readTimetable, 1),
    // Within a two-month read: noted as a page read alone.
    readMonth: (html: string, requested: string, list: unknown) => {
      note("timetable", html, [requested], (skipped) => m.readTimetable(html, requested, skipped));
      return m.readMonth(html, requested, list as never);
    },
  };
});
vi.mock("../../../src/engine/sources/six/check-in", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/check-in")>();
  return {
    ...m,
    showsCheckIn: (html: string) => {
      note("checkIn", html, [], () => m.showsCheckIn(html));
      return m.showsCheckIn(html);
    },
  };
});
vi.mock("../../../src/engine/sources/six/readers/transcript", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/transcript")>();
  return { ...m, readTranscript: wrap("transcript", m.readTranscript, 1) };
});
vi.mock("../../../src/engine/sources/six/readers/progress", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/progress")>();
  return { ...m, readProgress: wrap("progress", m.readProgress, 0) };
});
vi.mock("../../../src/engine/sources/six/readers/krs", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/krs")>();
  return { ...m, readKrs: wrap("krs", m.readKrs, 0) };
});
vi.mock("../../../src/engine/sources/six/readers/bills", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/bills")>();
  return { ...m, readBills: wrap("bills", m.readBills, 0) };
});
vi.mock("../../../src/engine/sources/six/readers/curriculum-list", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/curriculum-list")>();
  return { ...m, readCurriculumList: wrap("curriculumList", m.readCurriculumList, 0) };
});
vi.mock("../../../src/engine/sources/six/readers/curriculum-structure", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/curriculum-structure")>();
  return {
    ...m,
    readCurriculumStructure: wrap("curriculumStructure", m.readCurriculumStructure, 0),
    // The feed reads it in turns from the page it parsed: noted from the page's text when there is one.
    readCurriculumStructureInTurns: (html: unknown, skipped: Skipped | undefined, breathe: () => Promise<void>) => {
      if (typeof html !== "string" && html && typeof (html as { html?: unknown }).html === "function") {
        const text = (html as { html: () => string }).html();
        note("curriculumStructure", text, [], (fresh) => m.readCurriculumStructure(text, fresh));
      }
      return m.readCurriculumStructureInTurns(html as never, skipped, breathe);
    },
  };
});
vi.mock("../../../src/engine/sources/six/readers/schemes", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/schemes")>();
  return { ...m, readSchemes: wrap("schemes", m.readSchemes, 0) };
});
vi.mock("../../../src/engine/sources/six/readers/syllabus", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/six/readers/syllabus")>();
  return { ...m, readSyllabus: wrap("syllabus", m.readSyllabus, 1) };
});
