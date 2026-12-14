// Kilas, the semester recap (src/core/recap.ts): what it counts, what it leaves out, and which chapters a
// Student gets. Every Student here is made up. Times are written on ITB's clock (WIB).
import { describe, expect, it } from "vitest";
import type { SixCourse, Task } from "../../src/core/models";
import { type RecapInput, recap } from "../../src/core/recap";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const at = (wib: string) => Date.parse(`${wib}:00+07:00`);
const NOW = at("2026-12-14T09:00");

type RecapTask = RecapInput["tasks"][number];
type Answer = NonNullable<Task["answer"]>;

const answer = (fields: Partial<Answer>): Answer => ({
  id: 1,
  sent: true,
  text: null,
  files: [],
  createdAt: null,
  updatedAt: null,
  sentAt: null,
  reviewedAt: null,
  ...fields,
});

/** A Task due at `due` (WIB), handed in `lead` ms before it (after it, below zero). */
const handedIn = (courseCode: string, due: string, lead: number, title = "Tugas"): RecapTask => ({
  courseCode,
  title,
  dueAt: at(due),
  answer: answer({ sentAt: at(due) - lead }),
});
const notHandedIn = (courseCode: string, due: string | null, more: Partial<RecapTask> = {}): RecapTask => ({
  courseCode,
  title: "Tugas",
  dueAt: due === null ? null : at(due),
  answer: null,
  ...more,
});
const course = (code: string, sks: number | null, attended?: number, held?: number): Pick<SixCourse, "code" | "sks" | "attendance"> => ({
  code,
  sks,
  attendance: attended === undefined || held === undefined ? null : { attended, held },
});

const student = (fields: Partial<RecapInput>): RecapInput => ({
  term: "2026-1",
  now: NOW,
  courses: [],
  tasks: [],
  sksPassed: null,
  graduationSks: null,
  sksNew: null,
  ...fields,
});

/** `count` Tasks of one course, one a week from 7 September, each due at `time` and handed in `lead` before. */
const weekly = (courseCode: string, count: number, time: string, lead: number | ((i: number) => number)): RecapTask[] =>
  Array.from({ length: count }, (_, i) => {
    const due = at("2026-09-07T00:00") + i * 7 * DAY;
    const day = new Date(due + 7 * HOUR).toISOString().slice(0, 10);
    return handedIn(courseCode, `${day}T${time}`, typeof lead === "number" ? lead : lead(i));
  });

describe("what counts as handed in", () => {
  it("counts an answer Edunex marks sent, never a draft, and tells a missed Task from one still open", () => {
    const facts = recap(
      student({
        tasks: [
          handedIn("II3160", "2026-10-01T23:59", 2 * HOUR),
          { courseCode: "II3160", title: "Draf", dueAt: at("2026-10-08T23:59"), answer: answer({ sent: false, updatedAt: at("2026-10-08T20:00") }) },
          notHandedIn("II3160", "2026-10-15T23:59"),
          notHandedIn("II3160", "2026-12-20T23:59"),
        ],
      }),
    );
    expect(facts.handedIn).toBe(1);
    // The draft and the one never touched are both past their deadline with nothing handed in. The one due next week isn't.
    expect(facts.deadlines).toMatchObject({ onTime: 1, late: 0, missed: 2 });
  });

  it("doesn't call a group's Task missed: the group hands it in on pages the app doesn't copy", () => {
    const facts = recap(student({ tasks: [notHandedIn("II3160", "2026-10-15T23:59", { group: true })] }));
    expect(facts.deadlines.missed).toBe(0);
  });

  it("doesn't call a Task missed when its answer went in at a time Edunex didn't give", () => {
    const facts = recap(student({ tasks: [{ courseCode: "II3160", title: "Kuis", dueAt: at("2026-10-01T23:59"), answer: answer({ sentAt: null }) }] }));
    // It was handed in, so it counts; with no time it can't be placed on a chart or set against its deadline.
    expect(facts.handedIn).toBe(1);
    expect(facts.perCourse).toEqual([{ code: "II3160", count: 1 }]);
    expect(facts.deadlines).toMatchObject({ onTime: 0, late: 0, missed: 0, untimed: 1, leads: [] });
    expect(facts.hours.byHour.every((n) => n === 0)).toBe(true);
    // The same for one the lecturer handed back, whose first hand-in time Edunex didn't keep.
    const back = {
      courseCode: "II3160",
      title: "Laporan",
      dueAt: at("2026-10-01T23:59"),
      answer: answer({ sent: false, handedBack: { at: at("2026-10-03T10:00"), sentAt: null } }),
    };
    expect(recap(student({ tasks: [back] })).deadlines.missed).toBe(0);
  });

  it("counts an answer the lecturer handed back, at the time it was first handed in", () => {
    const first = at("2026-10-01T21:00");
    const facts = recap(
      student({
        tasks: [
          {
            courseCode: "II3160",
            title: "Laporan",
            dueAt: at("2026-10-01T23:59"),
            answer: answer({ sent: false, handedBack: { at: at("2026-10-03T10:00"), sentAt: first } }),
          },
        ],
      }),
    );
    expect(facts.handedIn).toBe(1);
    expect(facts.deadlines.closest).toMatchObject({ title: "Laporan", sentAt: first });
  });

  it("counts a Task with no deadline as handed in, but sets nothing against a deadline it doesn't have", () => {
    const facts = recap(
      student({
        tasks: [
          { courseCode: "II3160", title: "Refleksi", dueAt: null, answer: answer({ sentAt: at("2026-10-01T10:00") }) },
          handedIn("II3160", "2026-10-01T23:59", HOUR),
        ],
      }),
    );
    expect(facts.handedIn).toBe(2);
    expect(facts.perCourse).toEqual([{ code: "II3160", count: 2 }]);
    expect(facts.deadlines.leads).toEqual([HOUR]);
    expect(facts.hours.byHour[10]).toBe(1);
  });

  it("ranks courses by answers handed in, and by code when two tie", () => {
    const facts = recap(
      student({ tasks: [...weekly("II3160", 2, "23:59", HOUR), ...weekly("II3130", 2, "23:59", HOUR), ...weekly("KU2071", 3, "23:59", HOUR)] }),
    );
    expect(facts.perCourse).toEqual([
      { code: "KU2071", count: 3 },
      { code: "II3130", count: 2 },
      { code: "II3160", count: 2 },
    ]);
  });
});

describe("deadlines", () => {
  it("lists every answer by how long before its deadline it went in, a late one below zero", () => {
    const facts = recap(
      student({
        tasks: [
          handedIn("II3160", "2026-10-01T23:59", 3 * DAY),
          handedIn("II3160", "2026-10-08T23:59", 38_000, "Tugas Besar 2"),
          handedIn("II3160", "2026-10-15T23:59", -2 * HOUR),
        ],
      }),
    );
    expect(facts.deadlines.leads).toEqual([-2 * HOUR, 38_000, 3 * DAY]);
    expect(facts.deadlines).toMatchObject({ onTime: 2, late: 1 });
    // The closest call is the on-time one with the least left. A late answer isn't a close call.
    expect(facts.deadlines.closest).toMatchObject({ title: "Tugas Besar 2", dueAt: at("2026-10-08T23:59"), sentAt: at("2026-10-08T23:59") - 38_000 });
  });

  it("takes the usual lead from the on-time answers only: the middle one, or between the middle two", () => {
    const three = recap(student({ tasks: [1, 5, 9].map((h, i) => handedIn("II3160", `2026-10-0${i + 1}T23:59`, h * HOUR)) }));
    expect(three.deadlines.medianLead).toBe(5 * HOUR);
    const four = recap(student({ tasks: [1, 5, 9, -30].map((h, i) => handedIn("II3160", `2026-10-0${i + 1}T23:59`, h * HOUR)) }));
    expect(four.deadlines.medianLead).toBe(5 * HOUR);
    const two = recap(student({ tasks: [2, 6].map((h, i) => handedIn("II3160", `2026-10-0${i + 1}T23:59`, h * HOUR)) }));
    expect(two.deadlines.medianLead).toBe(4 * HOUR);
    expect(recap(student({})).deadlines).toMatchObject({ medianLead: null, closest: null, leads: [] });
  });
});

describe("the hour answers went in", () => {
  it("reads the hour on ITB's clock, whatever the device's", () => {
    // 17:30 UTC on the 1st is 00:30 on the 2nd in Bandung.
    const facts = recap(
      student({
        tasks: [
          { courseCode: "II3160", title: "Tugas", dueAt: Date.parse("2026-10-02T05:00:00Z"), answer: answer({ sentAt: Date.parse("2026-10-01T17:30:00Z") }) },
        ],
      }),
    );
    expect(facts.hours.byHour[0]).toBe(1);
    expect(facts.hours.byPart).toEqual([0, 0, 0, 1]);
  });

  it("asks for a guess only when one part of the day clearly wins", () => {
    // Twelve answers a little before a 23:59 deadline: late night, no contest.
    const night = recap(student({ tasks: weekly("II3160", 12, "23:59", 40 * MINUTE) }));
    expect(night.hours).toMatchObject({ part: 3, clearPart: true, peak: 23, clearPeak: true });
    // Four in the morning, four in the afternoon: nobody could guess that.
    const split = recap(student({ tasks: [...weekly("II3160", 4, "10:00", HOUR), ...weekly("II3130", 4, "15:00", HOUR)] }));
    expect(split.hours.clearPart).toBe(false);
    expect(split.hours.clearPeak).toBe(false);
    // A clear winner over too few answers isn't a habit yet.
    expect(recap(student({ tasks: weekly("II3160", 5, "23:59", 40 * MINUTE) })).hours.clearPart).toBe(false);
  });
});

describe("month by month", () => {
  it("names the course that asked the most each month, counting Tasks never handed in, and keeps a quiet month in between", () => {
    const facts = recap(
      student({
        tasks: [
          handedIn("II3160", "2026-08-28T23:59", HOUR),
          handedIn("II3130", "2026-10-05T23:59", HOUR),
          handedIn("II3130", "2026-10-12T23:59", HOUR),
          notHandedIn("II3160", "2026-10-19T23:59"),
          notHandedIn("KU2071", null),
        ],
      }),
    );
    expect(facts.months).toEqual([
      { year: 2026, month: 8, count: 1, top: { code: "II3160", count: 1, tied: 0 } },
      { year: 2026, month: 9, count: 0, top: null },
      { year: 2026, month: 10, count: 3, top: { code: "II3130", count: 2, tied: 0 } },
    ]);
  });

  it("stops at this month: a deadline set far ahead doesn't push the real months out", () => {
    const due = ["2026-09-10", "2026-10-10", "2026-11-10", "2026-12-10"];
    const tasks = [...due.map((day) => handedIn("II3160", `${day}T23:59`, HOUR)), notHandedIn("II3160", "2027-06-30T23:59")];
    expect(recap(student({ tasks })).months.map((m) => `${m.year}-${m.month}`)).toEqual(["2026-9", "2026-10", "2026-11", "2026-12"]);
  });

  it("puts a deadline in its month on ITB's clock, half an hour into the first", () => {
    // 00:30 on 1 November in Bandung is still 31 October in UTC.
    const facts = recap(student({ tasks: [handedIn("II3160", "2026-11-01T00:30", HOUR)] }));
    expect(facts.months.map((m) => m.month)).toEqual([11]);
    // And half an hour into December, a December deadline is no longer a month still to come.
    const december = recap(student({ now: at("2026-12-01T00:30"), tasks: [notHandedIn("II3160", "2026-12-20T23:59")] }));
    expect(december.months.map((m) => m.month)).toEqual([12]);
  });

  it("says when the course it names for a month wasn't alone at the top", () => {
    const tasks = [handedIn("II3160", "2026-10-05T23:59", HOUR), handedIn("II3130", "2026-10-06T23:59", HOUR), handedIn("KU2071", "2026-10-07T23:59", HOUR)];
    // Three courses with one Task each: the first by code is named, with the two that asked as much.
    expect(recap(student({ tasks })).months).toEqual([{ year: 2026, month: 10, count: 3, top: { code: "II3130", count: 1, tied: 2 } }]);
  });

  it("keeps the five latest months, across a new year", () => {
    const due = ["2026-07-10", "2026-08-10", "2026-09-10", "2026-10-10", "2026-11-10", "2026-12-10", "2027-01-10"];
    const facts = recap(student({ now: at("2027-01-20T09:00"), tasks: due.map((day) => handedIn("II3160", `${day}T23:59`, HOUR)) }));
    expect(facts.months.map((m) => `${m.year}-${m.month}`)).toEqual(["2026-9", "2026-10", "2026-11", "2026-12", "2027-1"]);
  });
});

describe("attendance", () => {
  it("adds up SIX's counts, and leaves out a course SIX has no count for", () => {
    const facts = recap(student({ courses: [course("II3160", 3, 13, 14), course("II3130", 3, 14, 14), course("KU2071", 2), course("II3150", 3, 0, 0)] }));
    expect(facts.attendance).toEqual({
      rows: [
        { code: "II3160", attended: 13, held: 14 },
        { code: "II3130", attended: 14, held: 14 },
      ],
      attended: 27,
      held: 28,
      percent: 96,
      best: { code: "II3130", attended: 14, held: 14 },
      perfect: ["II3130"],
    });
  });

  it("calls the course with more sessions the best when two share the same rate", () => {
    const facts = recap(student({ courses: [course("KU2071", 2, 9, 9), course("II3160", 3, 14, 14)] }));
    expect(facts.attendance.best?.code).toBe("II3160");
  });

  it("names a course as the best only with five sessions or more counted", () => {
    const facts = recap(student({ courses: [course("KU2071", 2, 1, 1), course("II3160", 3, 13, 14)] }));
    expect(facts.attendance).toMatchObject({ attended: 14, held: 15, best: { code: "II3160", attended: 13, held: 14 }, perfect: [] });
  });

  it("never rounds a missed session away", () => {
    expect(recap(student({ courses: [course("II3160", 3, 223, 224)] })).attendance.percent).toBe(99);
    expect(recap(student({ courses: [course("II3160", 3, 1, 300)] })).attendance.percent).toBe(1);
  });

  it("has no percentage while SIX has counted nothing", () => {
    expect(recap(student({ courses: [course("II3160", 3)] })).attendance).toMatchObject({ rows: [], held: 0, percent: null, best: null, perfect: [] });
  });
});

describe("SKS", () => {
  const courses = [course("II3160", 3), course("II3130", 3), course("KU2071", 2)];

  it("adds this Term's SKS to what was passed, and says what is left after it", () => {
    expect(recap(student({ courses, sksPassed: 80, graduationSks: 144 })).sks).toEqual({
      now: 8,
      known: true,
      added: 8,
      passed: 80,
      target: 144,
      after: 88,
      left: 56,
    });
    // Nothing is left once the target is reached, never a figure below zero.
    expect(recap(student({ courses, sksPassed: 140, graduationSks: 144 })).sks.left).toBe(0);
  });

  it("counts a course taken again once: it is in this Term's load, and adds nothing to what was passed", () => {
    // KU2071 (2 SKS) was passed before and is taken again: 8 SKS this Term, 6 of them new.
    expect(recap(student({ courses, sksPassed: 80, graduationSks: 144, sksNew: 6 })).sks).toEqual({
      now: 8,
      known: true,
      added: 6,
      passed: 80,
      target: 144,
      after: 86,
      left: 58,
    });
  });

  it("claims nothing it can't know: a first-year program has no curriculum yet", () => {
    expect(recap(student({ courses, sksPassed: 0, graduationSks: null })).sks).toEqual({
      now: 8,
      known: true,
      added: 8,
      passed: 0,
      target: null,
      after: 8,
      left: null,
    });
    expect(recap(student({ courses, sksPassed: null, graduationSks: 144 })).sks).toEqual({
      now: 8,
      known: true,
      added: 8,
      passed: null,
      target: 144,
      after: null,
      left: null,
    });
  });

  it("adds nothing up on a guess when SIX gives one course no SKS", () => {
    const facts = recap(student({ courses: [...courses, course("II3150", null)], sksPassed: 46, graduationSks: 144 }));
    expect(facts.sks).toEqual({ now: 8, known: false, added: null, passed: 46, target: 144, after: null, left: null });
    // Otherwise 46 + 8 would have earned the 50 SKS badge, on a sum that might be short.
    expect(facts.badges).toEqual([]);
    expect(facts.chapters).not.toContain("sks");
    // With the caller's own count of what is new, the sum is sound again; this Term's load still isn't, so no chapter.
    const counted = recap(student({ courses: [...courses, course("II3150", null)], sksPassed: 46, graduationSks: 144, sksNew: 11 }));
    expect(counted.sks).toMatchObject({ added: 11, after: 57, left: 87 });
    expect(counted.badges).toEqual([{ kind: "sksMark", mark: 50 }]);
    expect(counted.chapters).not.toContain("sks");
  });
});

describe("whether the Term's SKS is a figure to show", () => {
  it("is, when every course's SKS is read", () => {
    const facts = recap(student({ courses: [course("II3160", 3), course("II3130", 4)] }));
    expect([facts.sks.now, facts.sks.known]).toEqual([7, true]);
  });

  it("isn't for a Student without SIX (no course has one), nor with one course unread: the sum would be too small", () => {
    const none = recap(student({ courses: [course("II3160", null), course("II3130", null)] }));
    expect([none.sks.now, none.sks.known]).toEqual([0, false]);
    const one = recap(student({ courses: [course("II3160", 3), course("II3130", null)] }));
    expect([one.sks.now, one.sks.known]).toEqual([3, false]);
    expect(recap(student({ courses: [] })).sks.known).toBe(false);
  });
});

describe("the type", () => {
  const typeOf = (fields: Partial<RecapInput>) => recap(student(fields)).type;

  it("is the first sign that shows, most telling first", () => {
    // Two in five answers after 22:00.
    expect(typeOf({ tasks: weekly("II3160", 10, "23:59", 40 * MINUTE) })).toBe("night");
    // Usually under six hours before the deadline, in daylight.
    expect(typeOf({ tasks: weekly("II3160", 10, "17:00", 2 * HOUR) })).toBe("racer");
    // Usually three days or more before it.
    expect(typeOf({ tasks: weekly("II3160", 10, "17:00", 4 * DAY) })).toBe("early");
    // Nothing telling about the Tasks, but nearly always in class.
    expect(typeOf({ tasks: weekly("II3160", 4, "17:00", DAY), courses: [course("II3160", 3, 14, 14), course("II3130", 3, 13, 14)] })).toBe("regular");
    // Ten or more, none late, none missed.
    expect(typeOf({ tasks: weekly("II3160", 10, "17:00", DAY) })).toBe("steady");
  });

  it("doesn't call a Student early on a few early answers among many late ones", () => {
    const early = weekly("II3160", 5, "17:00", 4 * DAY);
    const late = weekly("II3130", 7, "17:00", -2 * HOUR);
    const facts = recap(student({ tasks: [...early, ...late] }));
    expect(facts.type).toBe("own-pace");
    expect(facts.badges.map((b) => b.kind)).not.toContain("early");
    // One late answer in ten doesn't take it away.
    expect(typeOf({ tasks: [...weekly("II3160", 9, "17:00", 4 * DAY), handedIn("II3130", "2026-11-20T17:00", -HOUR)] })).toBe("early");
  });

  it("draws the line at three on time for each one that wasn't", () => {
    const early = (n: number) => weekly("II3160", n, "17:00", 4 * DAY);
    const late = [handedIn("II3130", "2026-11-19T17:00", -HOUR), handedIn("II3130", "2026-11-20T17:00", -HOUR)];
    expect(typeOf({ tasks: [...early(6), ...late] })).toBe("early");
    expect(typeOf({ tasks: [...early(5), ...late] })).toBe("own-pace");
    // A Task never handed in counts against it like a late one, and so does an answer sent nobody knows when.
    const missed = [notHandedIn("II3130", "2026-11-19T17:00"), notHandedIn("II3130", "2026-11-20T17:00")];
    expect(typeOf({ tasks: [...early(6), ...missed] })).toBe("early");
    expect(typeOf({ tasks: [...early(5), ...missed] })).toBe("own-pace");
    const untimed = ["2026-11-19T17:00", "2026-11-20T17:00"].map((due) => ({
      courseCode: "II3130",
      title: "Kuis",
      dueAt: at(due),
      answer: answer({ sentAt: null }),
    }));
    expect(typeOf({ tasks: [...early(5), ...untimed] })).toBe("own-pace");
  });

  it("doesn't call a Student who is mostly late a deadline racer", () => {
    const close = weekly("II3160", 5, "17:00", 2 * HOUR);
    expect(typeOf({ tasks: [...close, ...weekly("II3130", 4, "17:00", -2 * DAY)] })).toBe("racer");
    expect(typeOf({ tasks: [...close, ...weekly("II3130", 5, "17:00", -2 * DAY)] })).toBe("own-pace");
  });

  it("calls nobody steady on answers that had no deadline, or with one sent nobody knows when", () => {
    const undated = Array.from({ length: 10 }, () => ({
      courseCode: "II3160",
      title: "Refleksi",
      dueAt: null,
      answer: answer({ sentAt: at("2026-10-01T10:00") }),
    }));
    expect(typeOf({ tasks: undated })).toBe("own-pace");
    const untimed = { courseCode: "II3160", title: "Kuis", dueAt: at("2026-11-20T17:00"), answer: answer({ sentAt: null }) };
    expect(typeOf({ tasks: [...weekly("II3160", 10, "17:00", DAY), untimed] })).toBe("own-pace");
  });

  it("is a night type only when late night is the part of the day that leads", () => {
    // Four in ten after 22:00, but six in the evening: the chart would show evening ahead.
    const facts = recap(student({ tasks: [...weekly("II3160", 6, "23:59", 3 * HOUR + 29 * MINUTE), ...weekly("II3130", 4, "23:59", 40 * MINUTE)] }));
    expect(facts.hours.byPart).toEqual([0, 0, 6, 4]);
    expect(facts.type).not.toBe("night");
  });

  it("changes part of the day on the hour: 04:00, 12:00, 18:00 and 22:00", () => {
    const sentAtHour = (time: string) => ({ courseCode: "II3160", title: "Tugas", dueAt: null, answer: answer({ sentAt: at(`2026-10-01T${time}`) }) });
    const parts = (...times: string[]) => recap(student({ tasks: times.map(sentAtHour) })).hours.byPart;
    expect(parts("03:59", "22:00", "00:00")).toEqual([0, 0, 0, 3]);
    expect(parts("04:00", "11:59")).toEqual([2, 0, 0, 0]);
    expect(parts("12:00", "17:59")).toEqual([0, 2, 0, 0]);
    expect(parts("18:00", "21:59")).toEqual([0, 0, 2, 0]);
  });

  it("reads an answer sent at dawn as a morning one, not as a late night", () => {
    const facts = recap(student({ tasks: weekly("II3160", 8, "09:00", 3 * HOUR + 30 * MINUTE) }));
    expect(facts.hours.byPart).toEqual([8, 0, 0, 0]);
    expect(facts.type).not.toBe("night");
    // 03:30 is still the night before.
    expect(typeOf({ tasks: weekly("II3160", 8, "09:00", 5 * HOUR + 30 * MINUTE) })).toBe("night");
  });

  it("asks for 95 in 100 sessions in full, not a figure rounded up to it", () => {
    const tasks = weekly("II3160", 4, "17:00", DAY);
    // 35 of 37 is 94.6%, which prints as 95%.
    expect(typeOf({ tasks, courses: [course("II3160", 3, 18, 19), course("II3130", 3, 17, 18)] })).toBe("own-pace");
    expect(typeOf({ tasks, courses: [course("II3160", 3, 19, 20), course("II3130", 3, 19, 20)] })).toBe("regular");
  });

  it("falls back to a type that fits anyone, and reads as no mark against them", () => {
    expect(typeOf({})).toBe("own-pace");
    expect(typeOf({ tasks: [...weekly("II3160", 9, "17:00", DAY), handedIn("II3160", "2026-11-20T17:00", -DAY)] })).toBe("own-pace");
    expect(typeOf({ tasks: weekly("II3160", 10, "17:00", DAY), courses: [course("II3160", 3, 7, 14)] })).toBe("steady");
  });
});

describe("badges", () => {
  const kinds = (fields: Partial<RecapInput>) => recap(student(fields)).badges.map((b) => b.kind);

  it("gives only what was earned", () => {
    expect(kinds({})).toEqual([]);
    expect(kinds({ tasks: weekly("II3160", 5, "17:00", DAY) })).toEqual(["allOnTime"]);
    // One late answer, or one Task missed, and it isn't "all on time".
    expect(kinds({ tasks: [...weekly("II3160", 5, "17:00", DAY), handedIn("II3160", "2026-11-20T17:00", -HOUR)] })).toEqual([]);
    expect(kinds({ tasks: [...weekly("II3160", 5, "17:00", DAY), notHandedIn("II3160", "2026-11-20T17:00")] })).toEqual([]);
    // Nor when one went in at a time Edunex didn't give: on time or not, nobody can say.
    const untimed = { courseCode: "II3160", title: "Kuis", dueAt: at("2026-11-20T17:00"), answer: answer({ sentAt: null }) };
    expect(kinds({ tasks: [...weekly("II3160", 5, "17:00", DAY), untimed] })).toEqual([]);
  });

  it("carries the figure each badge shows", () => {
    const facts = recap(
      student({
        tasks: [...weekly("II3160", 9, "23:59", 40 * MINUTE), handedIn("II3160", "2026-11-13T23:59", 38_000)],
        courses: [course("II3160", 3, 14, 14), course("II3130", 3, 13, 14)],
        sksPassed: 96,
        graduationSks: 144,
      }),
    );
    expect(facts.badges).toEqual([
      { kind: "allOnTime", count: 10 },
      { kind: "closeCall", leadMs: 38_000 },
      { kind: "neverMissed", courses: ["II3160"] },
      { kind: "sksMark", mark: 100 },
    ]);
  });

  it("marks the first SKS, 50 and 100 passed, and the SKS graduation needs", () => {
    const courses = [course("II3160", 3), course("II3130", 3)];
    expect(kinds({ courses, sksPassed: 0 })).toEqual(["firstSks"]);
    expect(kinds({ courses, sksPassed: 46 })).toEqual(["sksMark"]);
    expect(kinds({ courses, sksPassed: 60 })).toEqual([]);
    expect(recap(student({ courses, sksPassed: 138, graduationSks: 144 })).badges).toEqual([{ kind: "graduationSks", sks: 144 }]);
  });

  it("marks an SKS figure only in the Term that reaches it", () => {
    const courses = [course("II3160", 3), course("II3130", 3)];
    // Enough SKS to graduate were passed in an earlier Term: nothing new to mark now.
    expect(kinds({ courses, sksPassed: 150, graduationSks: 144 })).toEqual([]);
    // One of the two is taken again, so 46 only becomes 49.
    expect(kinds({ courses, sksPassed: 46, sksNew: 3 })).toEqual([]);
    // A Term that adds nothing new marks nothing.
    expect(kinds({ courses, sksPassed: 0, sksNew: 0 })).toEqual([]);
  });

  it("marks attendance only once SIX has counted enough sessions to mean something", () => {
    expect(kinds({ courses: [course("II3160", 3, 3, 3)] })).toEqual([]);
    expect(kinds({ courses: [course("II3160", 3, 14, 14)] })).toEqual(["neverMissed"]);
    // One session of one, beside a course half missed: the course with a single session isn't named.
    expect(kinds({ courses: [course("KU2071", 2, 1, 1), course("II3160", 3, 5, 9)] })).toEqual([]);
    expect(recap(student({ courses: [course("KU2071", 2, 1, 1), course("II3160", 3, 14, 14)] })).badges).toEqual([
      { kind: "neverMissed", courses: ["II3160"] },
    ]);
    // Every session attended, in courses too short to name: no "nearly always" for someone who was always there.
    expect(kinds({ courses: [course("II3160", 3, 4, 4), course("II3130", 3, 4, 4), course("KU2071", 2, 4, 4)] })).toEqual([]);
    // 95 in 100 with no course at full marks; 35 of 37 only prints as 95%.
    expect(recap(student({ courses: [course("II3160", 3, 19, 20), course("II3130", 3, 19, 20)] })).badges).toEqual([{ kind: "nearlyAlways", percent: 95 }]);
    expect(kinds({ courses: [course("II3160", 3, 18, 19), course("II3130", 3, 17, 18)] })).toEqual([]);
  });

  it("shows four at most", () => {
    const facts = recap(
      student({
        tasks: [
          ...weekly("II3160", 9, "23:59", 4 * DAY),
          handedIn("II3160", "2026-11-13T23:59", 4 * DAY - 23 * HOUR),
          handedIn("II3130", "2026-11-14T23:59", 38_000),
        ],
        courses: [course("II3160", 3, 14, 14)],
        sksPassed: 0,
      }),
    );
    // Six were earned (early and late night come after these): the first four in the fixed order stay.
    expect(facts.badges.map((b) => b.kind)).toEqual(["allOnTime", "closeCall", "neverMissed", "firstSks"]);
  });
});

describe("which chapters a Student gets", () => {
  it("tells a full semester in full", () => {
    const facts = recap(
      student({
        tasks: [...weekly("II3160", 12, "23:59", 40 * MINUTE), ...weekly("II3130", 5, "23:59", 90 * MINUTE), ...weekly("KU2071", 3, "23:59", 5 * HOUR)],
        courses: [course("II3160", 3, 14, 14), course("II3130", 3, 13, 14), course("KU2071", 2, 9, 9)],
        sksPassed: 80,
        graduationSks: 144,
      }),
    );
    expect(facts.chapters).toEqual(["cover", "tasks", "top", "months", "habit", "guess", "close", "attendance", "badges", "sks", "type", "share"]);
  });

  it("tells a thin one short: a chapter with too little behind it is left out, never padded", () => {
    // Two Tasks, no curriculum, SIX hasn't counted attendance: the cover, the type, and the picture to share.
    const thin = recap(student({ tasks: weekly("II3160", 2, "17:00", DAY), courses: [course("II3160", 3)], sksPassed: 0 }));
    expect(thin.chapters).toEqual(["cover", "type", "share"]);
    // Nothing at all still opens and closes.
    expect(recap(student({})).chapters).toEqual(["cover", "type", "share"]);
  });

  it("leaves the close call out when even the closest answer had hours to spare", () => {
    const facts = recap(student({ tasks: weekly("II3160", 8, "17:00", 2 * DAY) }));
    expect(facts.chapters).toContain("habit");
    expect(facts.chapters).not.toContain("close");
  });

  it("leaves the hand-in habit out when every answer was late: there is no usual lead to show", () => {
    const facts = recap(student({ tasks: weekly("II3160", 8, "17:00", -2 * HOUR) }));
    expect(facts.deadlines.medianLead).toBeNull();
    expect(facts.chapters).not.toContain("habit");
    // One on-time answer among seven late ones is no habit either.
    const one = recap(student({ tasks: [...weekly("II3160", 7, "17:00", -2 * HOUR), handedIn("II3160", "2026-11-20T17:00", 5 * DAY)] }));
    expect(one.chapters).not.toContain("habit");
    // It takes five on time, and more on time than late.
    const habitOf = (onTime: number, late: number) =>
      recap(student({ tasks: [...weekly("II3160", onTime, "17:00", DAY), ...weekly("II3130", late, "17:00", -DAY)] })).chapters.includes("habit");
    expect(habitOf(5, 4)).toBe(true);
    expect(habitOf(4, 4)).toBe(false);
    expect(habitOf(5, 5)).toBe(false);
  });

  it("leaves the top course out when two courses tie for the most", () => {
    const tied = recap(student({ tasks: [...weekly("II3160", 3, "17:00", DAY), ...weekly("II3130", 3, "17:00", DAY)] }));
    expect(tied.chapters).toContain("tasks");
    expect(tied.chapters).not.toContain("top");
    expect(recap(student({ tasks: [...weekly("II3160", 4, "17:00", DAY), ...weekly("II3130", 3, "17:00", DAY)] })).chapters).toContain("top");
  });

  it("leaves the months out when too few Tasks had a deadline to chart", () => {
    const dated = ["2026-09-10", "2026-10-10", "2026-11-10"].map((day) => handedIn("II3160", `${day}T23:59`, HOUR));
    const undated = Array.from({ length: 5 }, () => notHandedIn("II3160", null));
    expect(recap(student({ tasks: [...dated, ...undated] })).chapters).not.toContain("months");
  });

  it("leaves SKS out for a Student whose program has no curriculum in force", () => {
    const courses = [course("II3160", 3, 14, 14)];
    expect(recap(student({ courses, sksPassed: 0, graduationSks: null })).chapters).not.toContain("sks");
    expect(recap(student({ courses, sksPassed: 0, graduationSks: 144 })).chapters).toContain("sks");
  });

  it("leaves SKS out, and calls no sum the Term's load, while SIX's course list may be missing a course", () => {
    const facts = recap(student({ courses: [course("II3160", 3, 14, 14)], coursesIncomplete: true, sksPassed: 0, graduationSks: 144 }));
    expect(facts.chapters).not.toContain("sks");
    expect(facts.sks).toMatchObject({ now: 3, known: false, added: null });
  });
});
