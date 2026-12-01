// Records what Edunex's TypeScript readers are given and what they make of it, during the TypeScript tests that
// read Edunex, so tests/edunex_parity.rs can give the Rust readers the very same inputs: every answer Edunex's client
// took (its path, status and body, and the schema it was read against), and every call of the pure readers the
// source imports (toTask, the time readers, instructionsText, cleanAnswer, answerWords, readSignInToken, nextEdits,
// taskStatus, takesAnswers, read). Loaded by edunex_parity.vitest.mts; writes JSON lines to $EDUNEX_PARITY_OUT.
import { createHash } from "node:crypto";
import { appendFileSync } from "node:fs";
import { vi } from "vitest";

const out = process.env.EDUNEX_PARITY_OUT;
const seen = new Set<string>();

function outcome(run: () => unknown): { ok: unknown } | { error: string } {
  try {
    const value = run();
    return { ok: value === undefined ? null : value };
  } catch (error) {
    const known = error as { kind?: string; message?: string };
    return { error: known?.kind ? `${known.kind}: ${known.message}` : `throw: ${String(error)}` };
  }
}

/** Notes one call of `reader` with `args` (JSON) and what it gave, once per distinct call. */
function note(reader: string, args: unknown[], result: { ok: unknown } | { error: string }): void {
  if (!out) return;
  const text = JSON.stringify(args);
  const key = createHash("sha1").update(`${reader}|${text}`).digest("hex");
  if (seen.has(key)) return;
  seen.add(key);
  appendFileSync(out, `${JSON.stringify({ reader, args, ...result })}\n`);
}

/** `fn`, noting each call as `reader` (its first `arity` arguments). */
function wrap<F extends (...args: never[]) => unknown>(reader: string, fn: F, arity: number): F {
  return ((...args: unknown[]) => {
    const kept = args.slice(0, arity);
    note(
      reader,
      kept,
      outcome(() => (fn as (...a: unknown[]) => unknown)(...args)),
    );
    return (fn as (...a: unknown[]) => unknown)(...args);
  }) as F;
}

vi.mock("../../../src/engine/sources/edunex/client", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/edunex/client")>();
  const schemas = await import("../../../src/engine/sources/edunex/schemas");
  const records = await import("../../../src/engine/sources/edunex/task-records");
  const threads = await import("../../../src/engine/sources/edunex/task-threads");
  const course = await import("../../../src/engine/sources/edunex/course-page");
  const named = new Map<unknown, string>([
    [schemas.LoginMe, "LoginMe"],
    [schemas.CoursePairs, "CoursePairs"],
    [schemas.NotificationFeed, "NotificationFeed"],
    [records.CourseTasks, "CourseTasks"],
    [threads.Comments, "Comments"],
    [course.CourseDetail, "CourseDetail"],
    [course.Contents, "Contents"],
    [course.Presences, "Presences"],
    [course.Announcements, "Announcements"],
    [course.Exams, "Exams"],
    [course.Gradebook, "Gradebook"],
  ]);
  /** The schemas no module exports, told apart by the path they read. */
  const schemaName = (schema: unknown, path: string, query: Record<string, unknown>) =>
    named.get(schema) ??
    (/^\/course\/courses\/\d+$/.test(path)
      ? "include" in query
        ? "CourseOutline"
        : "CourseRecord"
      : /^\/course\/modules\//.test(path)
        ? "ModuleRecord"
        : "unknown");
  type Answer = { status: number; body: string; url: string };
  const answers = new Map<string, Answer>();
  const recording = (transport: { request(r: { url: string }): Promise<Answer> }) => ({
    async request(r: { url: string }) {
      const response = await transport.request(r);
      answers.set(r.url, { status: response.status, body: response.body, url: response.url });
      return response;
    },
  });
  class Noted extends m.EdunexClient {
    constructor(transport: never, ...rest: never[]) {
      super(recording(transport) as never, ...(rest as [never, never]));
    }
    for(read: never) {
      return Object.setPrototypeOf(super.for(read), Noted.prototype);
    }
    async get(path: string, query: Record<string, string | number>, schema: never, place?: never) {
      const url = new URL(path, m.EDUNEX_API);
      for (const [key, value] of Object.entries(query)) url.searchParams.set(key, String(value));
      const noteIt = (result: { ok: unknown } | { error: string }) => {
        const answer = answers.get(url.toString());
        if (answer) note("get", [path, url.toString(), schemaName(schema, path, query), answer], result);
      };
      try {
        const value = await super.get(path, query, schema, place);
        noteIt({ ok: value === undefined ? null : value });
        return value;
      } catch (error) {
        noteIt(
          outcome(() => {
            throw error;
          }),
        );
        throw error;
      }
    }
  }
  return {
    ...m,
    EdunexClient: Noted,
    read: (answer: { path: string; status: number; body: string }, schema: unknown) => {
      note(
        "read",
        [answer],
        outcome(() => m.read(answer, schema as never)),
      );
      return m.read(answer, schema as never);
    },
  };
});

vi.mock("../../../src/engine/sources/edunex/task-records", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/edunex/task-records")>();
  return { ...m, toTask: wrap("toTask", m.toTask, 4), edunexTime: wrap("edunexTime", m.edunexTime, 1), wibTime: wrap("wibTime", m.wibTime, 1) };
});
vi.mock("../../../src/engine/sources/edunex/instructions-text", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/edunex/instructions-text")>();
  return { ...m, instructionsText: wrap("instructionsText", m.instructionsText, 1) };
});
vi.mock("../../../src/engine/sources/edunex/answer-html", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/edunex/answer-html")>();
  return { ...m, cleanAnswer: wrap("cleanAnswer", m.cleanAnswer, 1), answerWords: wrap("answerWords", m.answerWords, 1) };
});
vi.mock("../../../src/engine/sources/edunex/signin", async (original) => {
  const m = await original<typeof import("../../../src/engine/sources/edunex/signin")>();
  return { ...m, readSignInToken: wrap("readSignInToken", m.readSignInToken, 1) };
});
vi.mock("../../../src/core/task-edits", async (original) => {
  const m = await original<typeof import("../../../src/core/task-edits")>();
  return {
    ...m,
    // Always given instructionsText as the reader of the instructions (task-records.ts).
    nextEdits: (...args: Parameters<typeof m.nextEdits>) => {
      note(
        "nextEdits",
        args.slice(0, 4),
        outcome(() => m.nextEdits(...args)),
      );
      return m.nextEdits(...args);
    },
  };
});
vi.mock("../../../src/core/tasks", async (original) => {
  const m = await original<typeof import("../../../src/core/tasks")>();
  return { ...m, taskStatus: wrap("taskStatus", m.taskStatus, 2), takesAnswers: wrap("takesAnswers", m.takesAnswers, 2) };
});
