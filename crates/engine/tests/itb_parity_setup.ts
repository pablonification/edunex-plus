// Records every call the TypeScript ITB tests make to an ITB reader (the page or feed text, the other
// arguments, what it read or why it refused), so tests/itb_parity.rs can run the Rust reader on the very same
// text, the recorded pages and every one the tests change the way SIX or ITB would. Loaded by
// itb_parity.vitest.mts; writes JSON lines to $ITB_PARITY_OUT.
import { createHash } from "node:crypto";
import { appendFileSync } from "node:fs";
import { vi } from "vitest";

const out = process.env.ITB_PARITY_OUT;
const pages = new Set<string>();
const calls = new Set<string>();

type Outcome = { ok: unknown } | { error: string };

function failure(error: unknown): { error: string } {
  const known = error as { kind?: string; message?: string };
  return { error: known?.kind ? `${known.kind}: ${known.message}` : `throw: ${known?.message ?? String(error)}` };
}

function outcome(run: () => unknown): Outcome {
  try {
    return { ok: run() };
  } catch (error) {
    return failure(error);
  }
}

/** A new call worth noting (its key not seen yet), with the line to write once its outcome is known. */
function fresh(reader: string, text: unknown, args: unknown[]): ((result: Outcome) => void) | null {
  if (!out || typeof text !== "string") return null;
  const page = createHash("sha1").update(text).digest("hex");
  const key = `${reader}|${page}|${JSON.stringify(args)}`;
  if (calls.has(key)) return null;
  calls.add(key);
  return (result) => {
    const line = { reader, page, args, ...result, ...(pages.has(page) ? {} : { html: text }) };
    pages.add(page);
    appendFileSync(out, `${JSON.stringify(line)}\n`);
  };
}

function note(reader: string, text: unknown, args: unknown[], run: () => unknown): void {
  fresh(reader, text, args)?.(outcome(run));
}

vi.mock("../../../src/engine/sources/itb/catalog-pages", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/itb/catalog-pages")>();
  return {
    ...m,
    readProgramList: (html: string) => {
      note("programList", html, [], () => m.readProgramList(html));
      return m.readProgramList(html);
    },
    // Async (read in slices): noted once its reading settles, before the feed sees it.
    readProgramPage: (html: string, pause?: () => Promise<void>) => {
      const done = fresh("programPage", html, []);
      const reading = m.readProgramPage(html, pause);
      if (!done) return reading;
      return reading.then(
        (page) => {
          done({ ok: page });
          return page;
        },
        (error) => {
          done(failure(error));
          throw error;
        },
      );
    },
  };
});

/** The calendar module as it is, once it's loaded (set by its mock below). */
let calendarModule: typeof import("../../../src/engine/sources/itb/calendar") | null = null;
/** Inside that whole reading, which calls parseIcs again. */
let reading = false;

vi.mock("../../../src/engine/sources/itb/ics", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/itb/ics")>();
  const both = (text: string) => {
    if (reading) return;
    note("ics", text, [], () => m.parseIcs(text));
    // The whole reading, at a fixed check time: the calendar's own functions call parseIcs inside their module.
    const calendar = calendarModule;
    if (!calendar) return;
    reading = true;
    try {
      note("calendar", text, [1], () => calendar.readCalendar(text, 1));
      // Each title's kind and term, as the reading works them out inside its module.
      let titles: string[] = [];
      try {
        titles = m.parseIcs(text).map((e) => e.summary);
      } catch {
        // Not a calendar: no titles.
      }
      for (const title of titles) {
        note("kind", title, [], () => calendar.kindOf(title));
        note("term", title, [], () => calendar.termOf(title));
      }
    } finally {
      reading = false;
    }
  };
  return {
    ...m,
    parseIcs: (text: string) => {
      both(text);
      return m.parseIcs(text);
    },
    parseIcsInSlices: (text: string, breathe: () => Promise<void>) => {
      both(text);
      return m.parseIcsInSlices(text, breathe);
    },
  };
});

vi.mock("../../../src/engine/sources/itb/calendar", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/itb/calendar")>();
  calendarModule = m;
  return {
    ...m,
    kindOf: (title: string) => {
      note("kind", title, [], () => m.kindOf(title));
      return m.kindOf(title);
    },
    termOf: (title: string) => {
      note("term", title, [], () => m.termOf(title));
      return m.termOf(title);
    },
  };
});
