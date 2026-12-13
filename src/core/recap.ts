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

/** The parts of the day an answer can go in: morning 06–12, afternoon 12–18, evening 18–22, late night 22–06. */
export type DayPart = 0 | 1 | 2 | 3;

/** Something the Student earned this term. Only what happened: a badge is never handed out to fill a row. */
export type RecapBadge =
  /** Every Task with a deadline went in on time. */
  | { kind: "allOnTime"; count: number }
  /** The closest hand-in had under ten minutes left. */
  | { kind: "closeCall"; leadMs: number }
  /** Present at every Class session of these courses. */
  | { kind: "neverMissed"; courses: string[] }
  /** The first SKS of a Student with none passed yet. */
  | { kind: "firstSks"; sks: number }
  /** This term's SKS reach what graduation needs. */
  | { kind: "graduationSks"; sks: number }
  /** This term's SKS carry the Student past 50 or 100 passed. */
  | { kind: "sksMark"; mark: number }
  /** Answers usually went in three days or more before the deadline. */
  | { kind: "early"; days: number }
  /** Two in five answers or more went in after 22:00. */
  | { kind: "lateNight"; count: number }
  /** Eight Tasks or more due in one month (1 to 12). */
  | { kind: "busyMonth"; month: number; count: number }
  /** Present at 95% or more, with no course at a full count. */
  | { kind: "nearlyAlways"; percent: number };

export interface RecapInput {
  /** SIX's Term code: "2026-1". */
  term: string;
  now: number;
  /** This Term's courses as SIX lists them. */
  courses: readonly Pick<SixCourse, "code" | "sks" | "attendance">[];
  /** This Term's Tasks with the Student's answers. */
  tasks: readonly Pick<Task, "courseCode" | "title" | "dueAt" | "answer" | "group">[];
  /**
   * SKS passed before this Term, and what graduation needs (Curriculum); null where SIX gives none. Once this
   * Term's grades are in, SIX's own "Lulus N SKS" counts them: the caller takes them out again.
   */
  sksPassed: number | null;
  graduationSks: number | null;
  /**
   * The SKS this Term adds once passed, when the caller can tell (the planner's count): a course passed before
   * and taken again adds none. Null: each of this Term's courses counts once.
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
  /** Tasks handed in, and how many per course, most first. */
  handedIn: number;
  perCourse: { code: string; count: number }[];
  deadlines: {
    /** Of the Tasks handed in that had a deadline. */
    onTime: number;
    late: number;
    /** Past their deadline with nothing handed in. A group's Task isn't counted: the group hands it in elsewhere. */
    missed: number;
    /** How long before its deadline each answer went in (ms), shortest first; a late one is below zero. */
    leads: number[];
    /** The usual gap before a deadline, over the answers that were on time. */
    medianLead: number | null;
    /** The on-time answer with the least time left. */
    closest: RecapHandIn | null;
  };
  hours: {
    /** Answers by the hour they went in (0 to 23) and by part of the day. */
    byHour: number[];
    byPart: [number, number, number, number];
    /** The part with the most, and whether it wins clearly enough to ask the Student to guess it. */
    part: DayPart;
    clearPart: boolean;
    /** The single hour with the most, and whether it stands alone. */
    peak: number;
    clearPeak: boolean;
  };
  /** The latest months with a deadline in them (five at most, oldest first) and the course that asked the most in each. */
  months: { year: number; month: number; count: number; top: { code: string; count: number } | null }[];
  attendance: {
    /** A row per course SIX has a count for. Which Class session was missed isn't known, so nothing here says. */
    rows: { code: string; attended: number; held: number }[];
    attended: number;
    held: number;
    percent: number | null;
    /** The course with the best share (the one with more sessions when two tie). */
    best: { code: string; attended: number; held: number } | null;
    /** Courses with every session attended. */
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

const partOf = (hour: number): DayPart => (hour >= 6 && hour < 12 ? 0 : hour >= 12 && hour < 18 ? 1 : hour >= 18 && hour < 22 ? 2 : 3);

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
  // `handed`: the answers that can be set against a deadline. `sentTimes`: every answer, deadline or not.
  const handed: RecapHandIn[] = [];
  const sentTimes: number[] = [];
  const tally = new Map<string, number>();
  let missed = 0;
  for (const task of input.tasks) {
    const sent = sentAt(task);
    if (sent === null) {
      // Handed in, with a time Edunex didn't give: not an answer the charts can place, and not a missed Task either.
      const handedInAnyway = task.answer?.sent || task.answer?.handedBack;
      if (!handedInAnyway && task.dueAt !== null && task.dueAt < input.now && !task.group) missed++;
      continue;
    }
    sentTimes.push(sent);
    tally.set(task.courseCode, (tally.get(task.courseCode) ?? 0) + 1);
    if (task.dueAt !== null) handed.push({ courseCode: task.courseCode, title: task.title, dueAt: task.dueAt, sentAt: sent });
  }
  const handedIn = sentTimes.length;
  const perCourse = [...tally].map(([code, count]) => ({ code, count })).sort((a, b) => b.count - a.count || a.code.localeCompare(b.code));

  const onTime = handed.filter((h) => h.sentAt <= h.dueAt);
  const late = handed.length - onTime.length;
  const leads = handed.map((h) => h.dueAt - h.sentAt).sort((a, b) => a - b);
  const onTimeLeads = leads.filter((lead) => lead >= 0);
  const medianLead = onTimeLeads.length ? (onTimeLeads[(onTimeLeads.length - 1) >> 1] + onTimeLeads[onTimeLeads.length >> 1]) / 2 : null;
  const closest = onTime.reduce<RecapHandIn | null>((best, h) => (best === null || h.dueAt - h.sentAt < best.dueAt - best.sentAt ? h : best), null);
  const closestLead = closest ? closest.dueAt - closest.sentAt : null;

  // When in the day the answers went in: four parts of the day, the small hours counting as late night.
  const byHour: number[] = Array(24).fill(0);
  for (const sent of sentTimes) byHour[wibParts(sent).hour]++;
  const byPart: [number, number, number, number] = [0, 0, 0, 0];
  byHour.forEach((count, hour) => {
    byPart[partOf(hour)] += count;
  });
  const part = byPart.indexOf(Math.max(...byPart)) as DayPart;
  const runnerUp = Math.max(...byPart.filter((_, i) => i !== part));
  const clearPart = handedIn >= 8 && byPart[part] / handedIn >= 0.38 && byPart[part] - runnerUp >= 2;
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
      const ranked = [...(byMonth.get(key) ?? [])].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
      months.push({
        year: Math.floor(key / 12),
        month: (key % 12) + 1,
        count: ranked.reduce((sum, [, count]) => sum + count, 0),
        top: ranked.length ? { code: ranked[0][0], count: ranked[0][1] } : null,
      });
    }
  }

  const rows = input.courses.flatMap((c) =>
    c.attendance && c.attendance.held > 0 ? [{ code: c.code, attended: c.attendance.attended, held: c.attendance.held }] : [],
  );
  const attended = rows.reduce((sum, row) => sum + row.attended, 0);
  const held = rows.reduce((sum, row) => sum + row.held, 0);
  const share = (row: { attended: number; held: number }) => row.attended / row.held;
  const best = rows.reduce<(typeof rows)[number] | null>(
    (top, row) => (top === null || share(row) > share(top) || (share(row) === share(top) && row.held > top.held) ? row : top),
    null,
  );
  const attendance: Recap["attendance"] = {
    rows,
    attended,
    held,
    percent: held ? Math.round((100 * attended) / held) : null,
    best,
    perfect: rows.filter((row) => row.attended === row.held).map((row) => row.code),
  };

  // An SKS SIX writes in a way the app can't read is no SKS: nothing is added up on a guess.
  const now = input.courses.reduce((sum, c) => sum + (c.sks ?? 0), 0);
  const everySksKnown = input.courses.every((c) => c.sks !== null);
  const { sksPassed: passed, graduationSks: target } = input;
  const added = input.sksNew ?? (everySksKnown ? now : null);
  const after = passed === null || added === null ? null : passed + added;
  const sks: Recap["sks"] = { now, added, passed, target, after, left: target === null || after === null ? null : Math.max(0, target - after) };
  const nearlyAlways = held >= 10 && attended / held >= 0.95;

  const lateNight = handedIn >= 8 && byPart[3] / handedIn >= 0.4;
  const earlyHabit = onTime.length >= 5 && medianLead !== null && medianLead >= EARLY;
  const type: RecapType = lateNight
    ? "night"
    : onTime.length >= 5 && medianLead !== null && medianLead < CLOSE_CALL
      ? "racer"
      : earlyHabit
        ? "early"
        : nearlyAlways
          ? "regular"
          : handedIn >= 10 && late === 0 && missed === 0
            ? "steady"
            : "own-pace";

  const badges: RecapBadge[] = [];
  if (handed.length >= 5 && late === 0 && missed === 0) badges.push({ kind: "allOnTime", count: handed.length });
  if (closestLead !== null && closestLead < 10 * MINUTE) badges.push({ kind: "closeCall", leadMs: closestLead });
  if (held >= 10 && attendance.perfect.length) badges.push({ kind: "neverMissed", courses: attendance.perfect });
  if (passed !== null && after !== null && after > passed) {
    const mark = [100, 50].find((m) => passed < m && after >= m);
    if (passed === 0) badges.push({ kind: "firstSks", sks: after });
    else if (target !== null && passed < target && after >= target) badges.push({ kind: "graduationSks", sks: target });
    else if (mark) badges.push({ kind: "sksMark", mark });
  }
  if (earlyHabit && medianLead !== null) badges.push({ kind: "early", days: Math.floor(medianLead / DAY) });
  if (lateNight) badges.push({ kind: "lateNight", count: byPart[3] });
  const busiest = months.reduce<Recap["months"][number] | null>((top, m) => (m.count > (top?.count ?? 0) ? m : top), null);
  if (busiest && busiest.count >= 8) badges.push({ kind: "busyMonth", month: busiest.month, count: busiest.count });
  if (nearlyAlways && !attendance.perfect.length) badges.push({ kind: "nearlyAlways", percent: attendance.percent ?? 0 });

  const shown: Record<RecapChapter, boolean> = {
    cover: true,
    tasks: handedIn >= 3,
    top: perCourse.length >= 2 && perCourse[0].count >= 3,
    months: months.filter((m) => m.count > 0).length >= 3 && input.tasks.length >= 8,
    habit: handed.length >= 8 && medianLead !== null,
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
    deadlines: { onTime: onTime.length, late, missed, leads, medianLead, closest },
    hours: { byHour, byPart, part, clearPart, peak, clearPeak },
    months,
    attendance,
    sks,
    type,
    badges: badges.slice(0, 4),
    chapters: RECAP_CHAPTERS.filter((chapter) => shown[chapter]),
  };
}
