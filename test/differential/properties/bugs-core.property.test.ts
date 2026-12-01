// Bug-ledger rules (docs/rust/bugs.toml) whose code is still TS-only in src/core: held here as properties until
// crates/core has the function (each row's `rust_test` is owed). Each `it` title is the row's `test`.
import { beforeAll, describe, expect, it } from "vitest";
import { courseMeetings, wibDay } from "../../../src/core/course-meetings";
import { dueOn, mergeExams } from "../../../src/core/exams";
import type { ClassSession, Course, PresenceSession, SixCourse, Task } from "../../../src/core/models";
import { type HomeWorld, type NeedDraft, needsRange, nowCard } from "../../../src/core/needs";
import { studentRecord } from "../../../src/core/planner";
import { snoozable, snoozeChoices } from "../../../src/core/snooze";
import { termCourses } from "../../../src/core/term-courses";
import { type Records, records } from "../../engine/grades-records";
import { startHome } from "../../engine/needs-harness";
import { gen, holds } from "./check";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
/** 2026-10-08 00:00 WIB. */
const MIDNIGHT = Date.parse("2026-10-08T00:00:00+07:00");

describe("a Presence and its class (bugs.toml 5a0480af)", () => {
  // A day's classes of one course (a lab, a lecture, a tutorial), apart, in any order SIX lists them; one Presence.
  const day = gen.tuple(
    gen.array(gen.tuple(gen.integer({ min: 0, max: 5 }), gen.integer({ min: 50, max: 170 })), { minLength: 1, maxLength: 3 }),
    gen.integer({ min: 5 * 60, max: 20 * 60 }),
    gen.integer({ min: 15, max: 300 }),
    gen.integer({ min: 0, max: 5 }),
  );
  const overlap = (a: { start: number; end: number }, b: { start: number; end: number }) => Math.min(a.end, b.end) - Math.max(a.start, b.start);

  it("a Presence pairs with the class of its day it overlaps most, never a later class it stays open into", () => {
    holds("presence pairing", day, ([slots, from, minutes, shuffle]) => {
      // Classes in two-hour slots from 06:00, so none overlap; SIX's order shuffled.
      const taken = [...new Set(slots.map(([slot]) => slot))];
      const classes: ClassSession[] = taken.map(
        (slot, i) =>
          ({
            id: `s${i}`,
            courseCode: "II4091",
            start: MIDNIGHT + (6 * 60 + slot * 120) * MINUTE,
            end: MIDNIGHT + (6 * 60 + slot * 120 + (slots.find(([s]) => s === slot)![1] % 110) + 10) * MINUTE,
          }) as unknown as ClassSession,
      );
      const listed = [...classes.slice(shuffle % classes.length), ...classes.slice(0, shuffle % classes.length)];
      const presence = { id: 1, start: MIDNIGHT + from * MINUTE, end: MIDNIGHT + (from + minutes) * MINUTE } as unknown as PresenceSession;
      const meetings = courseMeetings("II4091", [presence], listed, []);
      const paired = meetings.find((m) => m.presence)!;
      const best = Math.max(...classes.map((c) => overlap(presence, c)));
      if (classes.length === 1) {
        // One class that day: the day alone pairs them.
        expect(paired.six?.id).toBe(classes[0]!.id);
      } else if (best > 0) {
        // It joins a class it overlaps most, never one it overlaps less (the later one it stays open into).
        expect(paired.six).not.toBeNull();
        expect(overlap(presence, paired.six!)).toBe(best);
      } else {
        expect(paired.six).toBeNull();
      }
      // Every class shows, once.
      expect(
        meetings
          .filter((m) => m.six)
          .map((m) => m.six!.id)
          .sort(),
      ).toEqual(classes.map((c) => c.id).sort());
      expect(wibDay(paired.start)).toBe("2026-10-08");
    });
  });
});

describe("a day with something due (bugs.toml 157c8f77)", () => {
  const task = (id: number, dueAt: number | null, state: number): Task =>
    ({
      id,
      courseCode: "II4091",
      title: `Tugas ${id}`,
      kind: "task",
      dueAt,
      opensAt: null,
      closed: state === 3,
      lateAllowed: true,
      score: null,
      // 0: not started, 1: a draft, 2: handed in, 3: closed
      answer: state === 0 || state === 3 ? null : { sent: state === 2, reviewedAt: null, handedBack: null },
    }) as unknown as Task;
  const world = (now: number, tasks: Task[], needsAhead: number): HomeWorld => ({
    now,
    term: "2026-1",
    courses: [],
    tasks,
    presence: {},
    materials: {},
    announcements: {},
    schedule: null,
    calendar: undefined,
    needsAhead,
  });

  it("a day with something due is never called free", () => {
    const run = gen.tuple(
      gen.integer({ min: 0, max: 24 * 6 }),
      gen.array(gen.tuple(gen.integer({ min: -48, max: 24 * 20 }), gen.integer({ min: 0, max: 3 })), { maxLength: 6 }),
      gen.integer({ min: 0, max: 14 }),
    );
    holds("something due", run, ([hour, due, ahead]) => {
      const now = MIDNIGHT + hour * HOUR;
      const tasks = due.map(([h, state], i) => task(i + 1, now + h * HOUR + 1, state));
      const range = needsRange(world(now, tasks, ahead));
      // Still to hand in, and due between now and the range's end: the soonest is what the range says is next.
      const open = tasks.filter((t, i) => (due[i]![1] === 0 || due[i]![1] === 1) && t.dueAt! > now && t.dueAt! < range.until).map((t) => t.dueAt!);
      expect(range.next).toBe(open.length ? Math.min(...open) : null);
      // The range covers today and `ahead` whole days more, so a deadline late on its last day is in.
      expect(range.until).toBeGreaterThan(now);
      expect(range.until - now).toBeLessThanOrEqual((ahead + 1) * DAY);
    });
  });
});

describe("this term's courses when SIX's list changed (bugs.toml 38cf6907)", () => {
  const codes = ["II4091", "PL3032", "DK4073", "KU5014", "PL3002", "MA1101"];
  const course = (code: string, term: string): Course =>
    ({ code, classNo: "01", name: `Edunex ${code}`, term, edunex: { courseId: 1, classId: 1, relatedCourseIds: [] } }) as unknown as Course;
  const six = (code: string): SixCourse => ({ code, name: `SIX ${code}`, classNo: "01", sks: 3, attendance: null }) as unknown as SixCourse;

  it("a SIX course list that changed or left a row out never drops this term's Edunex courses", () => {
    const run = gen.tuple(
      gen.array(gen.tuple(gen.constantFrom(...codes), gen.boolean()), { maxLength: 6 }),
      gen.array(gen.constantFrom(...codes), { maxLength: 5 }),
      gen.constantFrom("changed", "incomplete", "whole"),
    );
    holds("course list", run, ([edunex, listed, how]) => {
      const courses = edunex.map(([code, thisTerm]) => course(code, thisTerm ? "2026-1" : "2025-2"));
      const sixList =
        how === "changed" ? { term: "2026-1", courses: null } : { term: "2026-1", courses: [...new Set(listed)].map(six), incomplete: how === "incomplete" };
      const shown = new Set((termCourses({ edunex: courses, catalog: undefined, six: sixList }) ?? []).map((c) => c.code));
      const thisTerm = courses.filter((c) => c.term === "2026-1").map((c) => c.code);
      // A list SIX changed, or one that lost a row: every one of this term's Edunex courses still shows.
      if (how !== "whole") for (const code of thisTerm) expect(shown.has(code)).toBe(true);
      // Whatever SIX listed shows; another term's Edunex course never does unless SIX lists it.
      if (sixList.courses) for (const c of sixList.courses) expect(shown.has(c.code)).toBe(true);
      for (const c of courses.filter((c) => c.term !== "2026-1"))
        if (!thisTerm.includes(c.code) && !listed.includes(c.code)) expect(shown.has(c.code)).toBe(false);
    });
  });
});

describe("putting a Beranda row off (bugs.toml 6c71c526)", () => {
  it("every Beranda row, today's deadlines too, can be put off, never past when it turns urgent", () => {
    // A Task due some hours from now (today's too), its band as needs.ts puts it: "now" within a day.
    const run = gen.tuple(gen.integer({ min: 0, max: 24 * 60 - 1 }), gen.integer({ min: 4 * 60, max: 10 * 24 * 60 }), gen.boolean());
    holds("snooze a row", run, ([minute, minutesLeft, group]) => {
      const now = MIDNIGHT + minute * MINUTE;
      const dueAt = now + minutesLeft * MINUTE;
      const band = dueAt - now <= DAY ? "now" : dueAt - now <= 3 * DAY ? "soon" : "later";
      const need = {
        kind: "task",
        id: "task:1",
        band,
        reason: "due",
        at: dueAt,
        task: { id: 1, dueAt, lateAllowed: true, closed: false, group, editedAt: null, answer: null },
      } as unknown as NeedDraft;
      const choices = snoozeChoices(snoozable(need, now), now);
      // Never past when it turns urgent (a day before it's due), nor within three hours of the deadline.
      const urgent = band === "now" ? Number.POSITIVE_INFINITY : dueAt - DAY;
      for (const choice of choices) {
        expect(choice.until).toBeLessThanOrEqual(Math.min(urgent, dueAt - 3 * HOUR));
        expect(choice.until).toBeGreaterThan(now);
      }
      // Today's deadline can be put off too, while there's room before it: "in three hours" at least.
      if (band === "now" && dueAt >= now + 6 * HOUR) expect(choices.length).toBeGreaterThan(0);
      if (band !== "now" && dueAt >= now + DAY + 3 * HOUR) expect(choices.length).toBeGreaterThan(0);
    });
  });
});

describe("a take-home beside an exam's sitting (bugs.toml fa6de4ff)", () => {
  it("a take-home due on another day than the exam's sitting is a second part, never a date conflict", () => {
    const run = gen.tuple(
      gen.integer({ min: 7, max: 15 }),
      gen.boolean(),
      gen.array(gen.tuple(gen.integer({ min: -3, max: 10 }), gen.integer({ min: 0, max: 23 })), { minLength: 1, maxLength: 3 }),
    );
    holds("take-home apart", run, ([hour, edunexToo, dues]) => {
      const sitting = MIDNIGHT + hour * HOUR;
      const schedule = [
        { id: "u1", courseCode: "DK4073", courseName: "Komunikasi", start: sitting, end: sitting + 2 * HOUR, activity: "UTS", room: "9009" },
      ] as unknown as ClassSession[];
      // Edunex's own UTS sitting, when it lists one, is on SIX's day: the two agree.
      const edunexExams = edunexToo ? { DK4073: [{ id: 9, title: "UTS", start: sitting, end: sitting + 2 * HOUR }] } : {};
      const tasks = dues.map(
        ([day, h], i) =>
          ({
            id: i + 1,
            courseCode: "DK4073",
            kind: "uts",
            title: `Take-home ${i + 1}`,
            dueAt: MIDNIGHT + day * DAY + h * HOUR,
            answer: null,
            closed: false,
            lateAllowed: true,
          }) as unknown as Task,
      );
      const exams = mergeExams({ schedule, edunexExams: edunexExams as never, tasks, now: MIDNIGHT - 7 * DAY });
      const exam = exams.find((e) => e.id === "DK4073-UTS")!;
      expect(exam.tasks).toHaveLength(tasks.length);
      // A deadline is never compared with a sitting: no conflict, whatever day it's due.
      expect(exam.disagree).toBe(false);
      // A take-home due on another day is the exam's second part: the soonest such deadline.
      const sixDays = new Set([wibDay(sitting)]);
      const apart = tasks
        .map((t) => t.dueAt!)
        .filter((t) => !dueOn(t, sixDays))
        .sort((a, b) => a - b);
      expect(exam.takeHomeApart).toBe(apart[0] ?? null);
    });
  });
});

describe("a D in a program that needs a C (bugs.toml issue 344)", () => {
  let data: Records;
  let codes: string[];
  beforeAll(async () => {
    data = await records();
    // Required courses SIX graded, on both the transcript and the progress page.
    const record = studentRecord({ ...data, term: "2026-1" });
    const onTranscript = new Set(data.transcript.terms.flatMap((t) => t.courses.map((c) => c.code)));
    codes = [...record.slots.entries()].filter(([code, slot]) => slot.status === "passed" && onTranscript.has(code)).map(([code]) => code);
    // Reading the recorded pages takes a while on a busy machine.
  }, 120_000);

  it("in a program that needs a C, a D counts as not passed in Kurikulum and the plan", () => {
    const run = gen.tuple(gen.integer({ min: 0, max: 1_000 }), gen.constantFrom("A", "AB", "B", "BC", "C", "D", "E"), gen.boolean());
    holds(
      "a D in a C program",
      run,
      ([pick, grade, dFails]) => {
        const code = codes[pick % codes.length]!;
        const transcript = structuredClone(data.transcript);
        for (const c of transcript.terms.flatMap((t) => t.courses)) if (c.code === code) c.grade = grade as never;
        const progress = structuredClone(data.progress);
        for (const c of progress.stages.flatMap((st) => st.semesters.flatMap((sem) => sem.courses))) if (c.code === code) c.grade = grade as never;
        const record = studentRecord({ ...data, transcript, progress, term: "2026-1", dFails });
        const fails = grade === "E" || (dFails && grade === "D");
        // Passed, or to take again, by the program's rule; and Kurikulum's courses left say the same.
        expect(record.slots.get(code)).toMatchObject({ status: fails ? "failed" : "passed", grade });
        expect(record.requiredLeft.some((c) => c.code === code)).toBe(fails);
      },
      40,
    );
  });
});

describe("an online class only Edunex announced (bugs.toml 49b1fb65)", () => {
  // The demo world: II4091's third meeting, Friday 9 Oct 15:00–17:00, is announced in Edunex text and not on SIX's timetable.
  const at = (iso: string) => Date.parse(`${iso}+07:00`);
  let world: HomeWorld;
  beforeAll(async () => {
    world = (await startHome({ now: "2026-10-09T15:10:00" })).home();
  }, 120_000);

  it("an online class on now shows on Beranda's card even when only Edunex announced it", () => {
    // Any moment of that meeting, with SIX classes of other courses that day before or after it.
    const run = gen.tuple(
      gen.integer({ min: 0, max: 119 }),
      gen.array(gen.tuple(gen.constantFrom(7, 9, 11, 13, 17, 19), gen.constantFrom("PL3002", "DK4073", "KU5014")), { maxLength: 3 }),
    );
    holds("edunex-only meeting", run, ([minute, classes]) => {
      const now = at("2026-10-09T15:00:00") + minute * MINUTE;
      const extra = [...new Map(classes.map(([hour, code]) => [hour, code])).entries()].map(
        ([hour, code]) =>
          ({
            id: `x${hour}`,
            courseCode: code,
            courseName: code,
            start: at(`2026-10-09T${String(hour).padStart(2, "0")}:00:00`),
            end: at(`2026-10-09T${String(hour + 1).padStart(2, "0")}:50:00`),
            activity: "Kuliah",
            room: null,
          }) as unknown as ClassSession,
      );
      const overlaps = extra.some((c) => c.start <= now && now < c.end);
      const card = nowCard({ ...world, now, schedule: [...(world.schedule ?? []), ...extra] });
      // Going on now, with no SIX class on at the same time: the card is that meeting.
      if (!overlaps) {
        expect(card).toMatchObject({ state: "live", class: null });
        expect(card?.meeting).toMatchObject({ code: "II4091", meeting: { start: at("2026-10-09T15:00:00") } });
      }
    });
  });
});
