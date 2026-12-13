// Kilas, the semester recap: a Student's term in numbers, worked out on their own device from what the app
// already keeps (Tasks with the moment each answer went in, SIX's attendance counts and SKS, the records).
// This is the arithmetic only: no words and no screen. Each chapter says whether there is enough to show, so a
// thin semester is told short and never padded. Hours and months are ITB's (WIB), whatever the device's clock.
import type { SixCourse, Task } from "./models";
import { submittedAt } from "./tasks";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const WIB = 7 * HOUR;

/** The chapters of the story, in the order they are told. A Student gets only the ones with enough behind them. */
export const RECAP_CHAPTERS = ["cover", "tasks", "top", "months", "habit", "guess", "close", "attendance", "badges", "sks", "type", "share"] as const;
export type RecapChapter = (typeof RECAP_CHAPTERS)[number];

/** The six types, most telling first: the first whose sign shows wins, and the last fits everyone. */
export const RECAP_TYPES = ["night", "racer", "early", "regular", "steady", "own-pace"] as const;
export type RecapType = (typeof RECAP_TYPES)[number];

/**
 * The parts of the day an answer can go in, each from its first hour up to (not including) its last: morning,
 * afternoon, evening, late night. Morning starts at 04:00, so an answer sent on waking early isn't read as a
 * night that never ended.
 */
export const DAY_PARTS = [
  [4, 12],
  [12, 18],
  [18, 22],
  [22, 4],
] as const;
export type DayPart = 0 | 1 | 2 | 3;

/**
 * Something the Student earned this term. Only what happened: a badge is never handed out to fill a row. The
 * three SKS badges count this Term's SKS as passed, so until the grades are in their words say "once passed".
 */
export type RecapBadge =
  /** Every Task with a deadline went in on time (none late, none missed, none at a time Edunex didn't give). */
  | { kind: "allOnTime"; count: number }
  /** The closest hand-in had under ten minutes left. */
  | { kind: "closeCall"; leadMs: number }
  /** Present at every Class session of these courses, each with five sessions or more counted. */
  | { kind: "neverMissed"; courses: string[] }
  /** The first SKS of a Student with none passed yet. */
  | { kind: "firstSks"; sks: number }
  /** This term's SKS reach what graduation needs. */
  | { kind: "graduationSks"; sks: number }
  /** This term's SKS carry the Student past 50 or 100 passed. */
  | { kind: "sksMark"; mark: number }
  /** Answers usually went in three days or more before the deadline, and few were late. */
  | { kind: "early"; days: number }
  /** Two in five answers or more went in late at night (22:00 to 04:00). */
  | { kind: "lateNight"; count: number }
  /** Eight Tasks or more due in one month (1 to 12). */
  | { kind: "busyMonth"; month: number; count: number }
  /** Present at 95% or more, short of every session, with no course to name for never missing. */
  | { kind: "nearlyAlways"; percent: number };

export interface RecapInput {
  /** SIX's Term code: "2026-1". */
  term: string;
  now: number;
  /** This Term's courses as SIX lists them. */
  courses: readonly Pick<SixCourse, "code" | "sks" | "attendance">[];
  /** This Term's Tasks with the Student's answers. */
  tasks: readonly Pick<Task, "courseCode" | "title" | "dueAt" | "answer" | "group">[];
  /** SKS passed before this Term, and what graduation needs (Curriculum); null where SIX gives none. */
  sksPassed: number | null;
  graduationSks: number | null;
  /**
   * The SKS this Term adds once passed, when the caller can tell: a course passed before and taken again adds
   * none. Null: each of this Term's courses counts once.
   *
   * The two move together. Once this Term's grades are in, SIX counts them as passed and the planner counts
   * nothing in progress any more: the caller still gives what was passed before the Term and what the Term
   * added, never the two figures as they stand that day.
   */
  sksNew: number | null;
}

export interface RecapHandIn {
  courseCode: string;
  title: string;
  dueAt: number;
  sentAt: number;
}

export interface Recap {
  term: string;
  /** Tasks handed in, and how many per course, most first. Counts an answer whose time Edunex didn't give. */
  handedIn: number;
  perCourse: { code: string; count: number }[];
  deadlines: {
    /** Of the Tasks handed in that had a deadline. */
    onTime: number;
    late: number;
    /** Past their deadline with nothing handed in. A group's Task isn't counted: the group hands it in elsewhere. */
    missed: number;
    /** Handed in, deadline set, but at a time Edunex didn't give: on time or late, nobody can say. */
    untimed: number;
    /** How long before its deadline each answer went in (ms), shortest first; a late one is below zero. */
    leads: number[];
    /** The usual gap before a deadline, over the answers that were on time (the middle one). */
    medianLead: number | null;
    /** The on-time answer with the least time left. */
    closest: RecapHandIn | null;
  };
  hours: {
    /** Answers by the hour they went in (0 to 23) and by part of the day, of those with a time. */
    byHour: number[];
    byPart: [number, number, number, number];
    /** The part with the most, and whether it wins clearly enough to ask the Student to guess it. */
    part: DayPart;
    clearPart: boolean;
    /** The single hour with the most, and whether it stands alone. */
    peak: number;
    clearPeak: boolean;
  };
  /**
   * The latest months with a deadline in them (five at most, oldest first) and the course that asked the most
   * in each: null in a month with no Task. `tied` is how many other courses asked just as much that month (the
   * one named is then the first by code), so the words can say it wasn't alone.
   */
  months: { year: number; month: number; count: number; top: { code: string; count: number; tied: number } | null }[];
  attendance: {
    /** A row per course SIX has a count for. Which Class session was missed isn't known, so nothing here says. */
    rows: { code: string; attended: number; held: number }[];
    attended: number;
    held: number;
    /** Whole percent. Never 100 with a session missed, never 0 with one attended. */
    percent: number | null;
    /**
     * The course with the best share (the one with more sessions when two tie), and the courses with every
     * session attended. Both only among courses with five sessions or more counted: one of one says little.
     */
    best: { code: string; attended: number; held: number } | null;
    perfect: string[];
  };
  sks: {
    /** SKS taken this Term, as far as SIX gives each course's. */
    now: number;
    /** What this Term adds to the SKS passed; null when a course's SKS can't be read and the caller gave no count. */
    added: number | null;
    /** Passed before this Term, and needed to graduate. */
    passed: number | null;
    target: number | null;
    /** Passed once this Term's count, and what is still to take after it. */
    after: number | null;
    left: number | null;
  };
  type: RecapType;
  /** Four at most. */
  badges: RecapBadge[];
  /** The chapters this Student gets, in order. */
  chapters: RecapChapter[];
}

const wibParts = (ms: number) => {
  const t = new Date(ms + WIB);
  return { year: t.getUTCFullYear(), month: t.getUTCMonth() + 1, hour: t.getUTCHours() };
};

/** By course code, the same on every device whatever its language. */
const byCode = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** The part of the day an hour (0 to 23) falls in. */
export const dayPartOf = (hour: number): DayPart => {
  const part = DAY_PARTS.findIndex(([from, to]) => (from < to ? hour >= from && hour < to : hour >= from || hour < to));
  return part as DayPart;
};

/** A share as a whole percent that never rounds a miss away (223 of 224 is 99, not 100) or a presence to nothing. */
const wholePercent = (part: number, whole: number) => (part === whole ? 100 : part === 0 ? 0 : Math.min(99, Math.max(1, Math.round((100 * part) / whole))));

/** A lead under this is a close call worth its own chapter. */
const CLOSE_CALL = 6 * HOUR;
/** An "early" Student's usual lead. */
const EARLY = 72 * HOUR;

/**
 * When an answer went in: Edunex's hand-in time, or the first hand-in's time for an answer the lecturer handed
 * back (it was handed in, whatever happens to it next). Null for a draft. Edunex keeps one hand-in time per
 * answer, so one handed back and handed in again may carry the later time.
 */
function sentAt(task: Pick<Task, "answer">): number | null {
  return submittedAt(task) ?? task.answer?.handedBack?.sentAt ?? null;
}

export function recap(input: RecapInput): Recap {
  // `handed`: the answers that can be set against a deadline. `sentTimes`: every answer with a time, deadline or not.
  const handed: RecapHandIn[] = [];
  const sentTimes: number[] = [];
  const tally = new Map<string, number>();
  let missed = 0;
  // Handed in before a deadline or after it, nobody can say: Edunex gave no time.
  let untimed = 0;
  const count = (code: string) => tally.set(code, (tally.get(code) ?? 0) + 1);
  for (const task of input.tasks) {
    const sent = sentAt(task);
    if (sent === null) {
      // Handed in, with a time Edunex didn't give: counted, but not an answer the charts can place.
      if (task.answer?.sent || task.answer?.handedBack) {
        count(task.courseCode);
        if (task.dueAt !== null) untimed++;
      } else if (task.dueAt !== null && task.dueAt < input.now && !task.group) missed++;
      continue;
    }
    sentTimes.push(sent);
    count(task.courseCode);
    if (task.dueAt !== null) handed.push({ courseCode: task.courseCode, title: task.title, dueAt: task.dueAt, sentAt: sent });
  }
  const timed = sentTimes.length;
  const perCourse = [...tally].map(([code, count]) => ({ code, count })).sort((a, b) => b.count - a.count || byCode(a.code, b.code));
  const handedIn = perCourse.reduce((sum, course) => sum + course.count, 0);

  const onTime = handed.filter((h) => h.sentAt <= h.dueAt);
  const late = handed.length - onTime.length;
  const leads = handed.map((h) => h.dueAt - h.sentAt).sort((a, b) => a - b);
  const onTimeLeads = leads.filter((lead) => lead >= 0);
  const medianLead = onTimeLeads.length ? (onTimeLeads[(onTimeLeads.length - 1) >> 1] + onTimeLeads[onTimeLeads.length >> 1]) / 2 : null;
  const closest = onTime.reduce<RecapHandIn | null>((best, h) => (best === null || h.dueAt - h.sentAt < best.dueAt - best.sentAt ? h : best), null);
  const closestLead = closest ? closest.dueAt - closest.sentAt : null;
  // A "usual" lead needs enough on-time answers to be usual, and more of them than late ones. "None late" needs
  // every answer's time known.
  const hasUsualLead = onTime.length >= 5 && onTime.length > late && medianLead !== null;
  const nothingLate = late === 0 && missed === 0 && untimed === 0;

  // When in the day the answers went in: four parts of the day, the hours after midnight counting as late night.
  const byHour: number[] = Array(24).fill(0);
  for (const sent of sentTimes) byHour[wibParts(sent).hour]++;
  const byPart: [number, number, number, number] = [0, 0, 0, 0];
  byHour.forEach((count, hour) => {
    byPart[dayPartOf(hour)] += count;
  });
  const part = byPart.indexOf(Math.max(...byPart)) as DayPart;
  const runnerUp = Math.max(...byPart.filter((_, i) => i !== part));
  const clearPart = timed >= 8 && byPart[part] / timed >= 0.38 && byPart[part] - runnerUp >= 2;
  const peak = byHour.indexOf(Math.max(...byHour));
  const clearPeak = byHour[peak] >= 3 && byHour.filter((count) => count === byHour[peak]).length === 1;

  // Month by month: every Task due in it, handed in or not, since this is about what the month asked for. A
  // deadline in a month still to come isn't part of the story yet.
  const today = wibParts(input.now);
  const thisMonth = today.year * 12 + today.month - 1;
  const byMonth = new Map<number, Map<string, number>>();
  for (const task of input.tasks) {
    if (task.dueAt === null) continue;
    const { year, month } = wibParts(task.dueAt);
    const key = year * 12 + month - 1;
    if (key > thisMonth) continue;
    const courses = byMonth.get(key) ?? new Map<string, number>();
    courses.set(task.courseCode, (courses.get(task.courseCode) ?? 0) + 1);
    byMonth.set(key, courses);
  }
  const months: Recap["months"] = [];
  const keys = [...byMonth.keys()].sort((a, b) => a - b);
  if (keys.length) {
    const last = keys[keys.length - 1];
    for (let key = Math.max(keys[0], last - 4); key <= last; key++) {
      const ranked = [...(byMonth.get(key) ?? [])].sort((a, b) => b[1] - a[1] || byCode(a[0], b[0]));
      months.push({
        year: Math.floor(key / 12),
        month: (key % 12) + 1,
        count: ranked.reduce((sum, [, count]) => sum + count, 0),
        top: ranked.length ? { code: ranked[0][0], count: ranked[0][1], tied: ranked.filter(([, count]) => count === ranked[0][1]).length - 1 } : null,
      });
    }
  }

  const rows = input.courses.flatMap((c) =>
    c.attendance && c.attendance.held > 0 ? [{ code: c.code, attended: c.attendance.attended, held: c.attendance.held }] : [],
  );
  const attended = rows.reduce((sum, row) => sum + row.attended, 0);
  const held = rows.reduce((sum, row) => sum + row.held, 0);
  const share = (row: { attended: number; held: number }) => row.attended / row.held;
  // One session attended out of one says little: a course is named only with enough sessions behind it.
  const counted = rows.filter((row) => row.held >= 5);
  const best = counted.reduce<(typeof rows)[number] | null>(
    (top, row) => (top === null || share(row) > share(top) || (share(row) === share(top) && row.held > top.held) ? row : top),
    null,
  );
  const attendance: Recap["attendance"] = {
    rows,
    attended,
    held,
    percent: held ? wholePercent(attended, held) : null,
    best,
    perfect: counted.filter((row) => row.attended === row.held).map((row) => row.code),
  };

  // An SKS SIX writes in a way the app can't read is no SKS: nothing is added up on a guess.
  const now = input.courses.reduce((sum, c) => sum + (c.sks ?? 0), 0);
  const everySksKnown = input.courses.every((c) => c.sks !== null);
  const { sksPassed: passed, graduationSks: target } = input;
  const added = input.sksNew ?? (everySksKnown ? now : null);
  const after = passed === null || added === null ? null : passed + added;
  const sks: Recap["sks"] = { now, added, passed, target, after, left: target === null || after === null ? null : Math.max(0, target - after) };
  const nearlyAlways = held >= 10 && attended / held >= 0.95;

  const lateNight = timed >= 8 && byPart[3] / timed >= 0.4;
  // Early is a compliment, so it isn't paid on a few early answers among many that were late, never handed in,
  // or sent nobody knows when: three in four on time.
  const earlyHabit = hasUsualLead && medianLead >= EARLY && onTime.length >= 3 * (late + missed + untimed);
  // A night type whose own chart shows another part of the day ahead would contradict itself.
  const type: RecapType =
    lateNight && part === 3
      ? "night"
      : hasUsualLead && medianLead < CLOSE_CALL
        ? "racer"
        : earlyHabit
          ? "early"
          : nearlyAlways
            ? "regular"
            : handed.length >= 10 && nothingLate
              ? "steady"
              : "own-pace";

  const badges: RecapBadge[] = [];
  if (handed.length >= 5 && nothingLate) badges.push({ kind: "allOnTime", count: handed.length });
  if (closestLead !== null && closestLead < 10 * MINUTE) badges.push({ kind: "closeCall", leadMs: closestLead });
  if (held >= 10 && attendance.perfect.length) badges.push({ kind: "neverMissed", courses: attendance.perfect });
  if (passed !== null && after !== null && after > passed) {
    const mark = [100, 50].find((m) => passed < m && after >= m);
    if (passed === 0) badges.push({ kind: "firstSks", sks: after });
    else if (target !== null && passed < target && after >= target) badges.push({ kind: "graduationSks", sks: target });
    else if (mark) badges.push({ kind: "sksMark", mark });
  }
  if (earlyHabit) badges.push({ kind: "early", days: Math.floor(medianLead / DAY) });
  if (lateNight) badges.push({ kind: "lateNight", count: byPart[3] });
  const busiest = months.reduce<Recap["months"][number] | null>((top, m) => (m.count > (top?.count ?? 0) ? m : top), null);
  if (busiest && busiest.count >= 8) badges.push({ kind: "busyMonth", month: busiest.month, count: busiest.count });
  if (nearlyAlways && attended < held && !attendance.perfect.length) badges.push({ kind: "nearlyAlways", percent: attendance.percent ?? 0 });

  const shown: Record<RecapChapter, boolean> = {
    cover: true,
    tasks: handedIn >= 3,
    // "The most" needs one course ahead of the rest.
    top: perCourse.length >= 2 && perCourse[0].count >= 3 && perCourse[0].count > perCourse[1].count,
    months: months.filter((m) => m.count > 0).length >= 3 && months.reduce((sum, m) => sum + m.count, 0) >= 8,
    habit: handed.length >= 8 && hasUsualLead,
    guess: clearPart,
    close: closestLead !== null && closestLead < CLOSE_CALL && handed.length >= 5,
    attendance: held >= 10,
    badges: badges.length >= 2,
    sks: now > 0 && everySksKnown && sks.left !== null,
    type: true,
    share: true,
  };

  return {
    term: input.term,
    handedIn,
    perCourse,
    deadlines: { onTime: onTime.length, late, missed, untimed, leads, medianLead, closest },
    hours: { byHour, byPart, part, clearPart, peak, clearPeak },
    months,
    attendance,
    sks,
    type,
    badges: badges.slice(0, 4),
    chapters: RECAP_CHAPTERS.filter((chapter) => shown[chapter]),
  };
}
