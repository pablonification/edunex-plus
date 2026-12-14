// Kilas from a whole read: the real engine reads the pretend Edunex, SIX and ITB (the demo's made-up Student), and the
// story is built from what it saved, the way the screens' hook does it (src/app/recap.ts), with ITB's own calendar
// deciding when the way in shows.
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DatasetName, DatasetValue } from "../../src/core/models";
import { studentRecord } from "../../src/core/planner";
import { recapInSeason } from "../../src/core/recap-season";
import { firstTaskAt, recapStory, termTasks } from "../../src/core/recap-story";
import { sixList, termCourses, termOf } from "../../src/core/term-courses";
import type { Engine } from "../../src/engine/engine";
import { storyJson } from "../../src/recap/document";
import { demoOptions, demoRun } from "../pretend/demo";
import { MemoryStorage } from "../pretend/memory";
import { startEngine } from "./harness";

const engines: Engine[] = [];
const intervals: ReturnType<typeof setInterval>[] = [];
const realSetInterval = globalThis.setInterval;
afterEach(() => {
  for (const engine of engines.splice(0)) engine.stop();
  for (const interval of intervals.splice(0)) clearInterval(interval);
  vi.restoreAllMocks();
});

/** What the engine saved after the demo's first read, started at `now`. */
async function saved(now: string) {
  vi.spyOn(globalThis, "setInterval").mockImplementation(((fn: () => void, ms?: number) => {
    const interval = realSetInterval(fn, ms);
    intervals.push(interval);
    return interval;
  }) as typeof setInterval);
  const run = demoRun(demoOptions({ EDUNEX_DEMO: "signed-in", EDUNEX_DEMO_NOW: now }));
  const { engine } = await startEngine({ world: run.world, storage: new MemoryStorage(), start: false });
  engines.push(engine);
  await run.prepare(engine);
  const datasets = new Map(engine.snapshot().datasets.map((payload) => [payload.name, payload.value]));
  return { get: <N extends DatasetName>(name: N) => datasets.get(name) as DatasetValue<N> | undefined, now: run.world.clock.now() };
}

/** As src/app/recap.ts puts the story's sources together, without React. */
function sourcesOf({ get, now }: Awaited<ReturnType<typeof saved>>) {
  const student = get("six.student");
  const edunex = get("edunex.courses");
  const term = termOf(student, edunex);
  const six = sixList({ student, courses: get("six.courses"), skipped: get("six.skipped"), status: undefined });
  const transcript = get("six.transcript");
  const record = transcript
    ? studentRecord({
        transcript,
        progress: get("six.progress"),
        curriculum: get("six.curriculum") ?? undefined,
        catalog: get("itb.catalog"),
        term: student?.term ?? null,
      })
    : undefined;
  return {
    now,
    signedIn: true,
    term,
    courses: termCourses({ edunex, catalog: get("itb.catalog"), six }),
    edunex,
    tasks: get("edunex.tasks"),
    materials: get("edunex.materials"),
    record,
    name: "Dimas",
    gradesHidden: false,
  };
}

describe("from what the engine saved", () => {
  it("in the Term's last weeks: in season by ITB's calendar, and a story (or an honest none) from the saved data", async () => {
    const data = await saved("2026-12-01T10:00:00+07:00");
    const sources = sourcesOf(data);
    const tasks = termTasks(sources);
    expect(sources.term).toBe("2026-1");
    expect(tasks.length).toBeGreaterThan(0);
    expect(recapInSeason({ term: sources.term, calendar: data.get("itb.calendar"), now: data.now, firstTaskAt: firstTaskAt(tasks) })).toBe(true);
    const told = recapStory(sources);
    expect(told.kind === "story" ? told.story.facts.chapters : told.why).toMatchSnapshot();
    if (told.kind === "story") {
      expect(told.story.facts.term).toBe("2026-1");
      expect(told.story.courses.every((course) => course.name.length > 0)).toBe(true);
      // And it goes into the document whole.
      expect(JSON.parse(storyJson(told.story))).toEqual(JSON.parse(JSON.stringify(told.story)));
    }
  }, 60_000);

  it("in the middle of the Term: not offered yet", async () => {
    const data = await saved("2026-10-08T08:07:00+07:00");
    const sources = sourcesOf(data);
    expect(recapInSeason({ term: sources.term, calendar: data.get("itb.calendar"), now: data.now, firstTaskAt: firstTaskAt(termTasks(sources)) })).toBe(false);
  }, 60_000);
});
