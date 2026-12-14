// When Kilas is offered: the one rule for the way in (Beranda's card on the phone, its row in the window), for both sides. A recap is a look
// back, so it waits until there is a Term to look back on, and it goes when the next one begins.
import { DAY, nextTerm, wibDayStart } from "./academic";
import type { AcademicCalendar } from "./models";

const WEEK = 7 * DAY;
/** Without ITB's dates: how old a Term must be. */
const OLD_ENOUGH = 12 * WEEK;
/** Without the next Term's first day: how long after the last lecture Kilas stays (the longest break between Terms). */
const LONGEST_BREAK = 16 * WEEK;

export interface RecapSeasonInput {
  /** SIX's Term code: the Term the recap is of. */
  term: string | undefined;
  /** ITB's academic calendar ("itb.calendar"). */
  calendar: AcademicCalendar | undefined;
  now: number;
  /** When this Term's first Task was posted (or opened, or due): how old the Term is when the calendar doesn't say. */
  firstTaskAt?: number | null;
}

/**
 * Whether Kilas is offered now. By ITB's calendar: from the last week of lectures (six days before the Term's last
 * lecture day) until the next Term's first lecture day at the latest (`term` is SIX's current Term, so the way in
 * goes as soon as SIX moves on to the next one); without that day, for sixteen weeks after the last lecture.
 * Where the calendar has no last lecture day for the Term: once the Term is twelve weeks old, counted from its first
 * lecture day, else from its first Task, and until the same end (the next Term's first lecture day, else sixteen
 * weeks on). With none of these, not yet. Whether there is anything to tell is another
 * question (src/core/recap-story.ts `recapTells`): the way in asks both.
 */
export function recapInSeason({ term, calendar, now, firstTaskAt }: RecapSeasonInput): boolean {
  if (!term) return false;
  const events = calendar?.events ?? [];
  const lastLecture = events.find((e) => e.kind === "lecture-end" && e.term === term);
  if (lastLecture) {
    const opens = wibDayStart(lastLecture.lastDay) - 6 * DAY;
    const nextStart = events.find((e) => e.kind === "lecture-start" && e.term === nextTerm(term));
    const closes = nextStart ? wibDayStart(nextStart.firstDay) : wibDayStart(lastLecture.lastDay) + LONGEST_BREAK;
    return now >= opens && now < closes;
  }
  const firstLecture = events.find((e) => e.kind === "lecture-start" && e.term === term);
  const began = firstLecture ? wibDayStart(firstLecture.firstDay) : (firstTaskAt ?? null);
  if (began === null) return false;
  const nextStart = events.find((e) => e.kind === "lecture-start" && e.term === nextTerm(term));
  const closes = nextStart ? wibDayStart(nextStart.firstDay) : began + OLD_ENOUGH + LONGEST_BREAK;
  return now >= began + OLD_ENOUGH && now < closes;
}
