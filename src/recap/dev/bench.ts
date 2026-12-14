// The workbench's panel: every chapter of the story, whether this Student gets it, and why not when they don't.
// The reasons mirror the calculator's own rules (src/core/recap.ts); they are for reading, not for deciding.
import type { Recap, RecapChapter } from "../../core/recap";
import { RECAP_CHAPTERS } from "../../core/recap";
import { say } from "../words";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

export interface PlanRow {
  id: RecapChapter;
  label: string;
  show: boolean;
  /** Why it is left out. */
  why: string;
  /** Which of its looks this Student gets. */
  variant: string;
}

export function planOf(facts: Recap): PlanRow[] {
  const { deadlines, hours, attendance, sks, badges, handedIn } = facts;
  const lead = deadlines.closest ? deadlines.closest.dueAt - deadlines.closest.sentAt : null;
  const median = deadlines.medianLead;
  const percent = attendance.percent ?? 0;
  const rows: Record<RecapChapter, [label: string, why?: string, variant?: string]> = {
    cover: ["Cover"],
    tasks: ["Task count", "fewer than 3 tasks handed in", handedIn >= 30 ? "many" : handedIn >= 10 ? "some" : "few"],
    top: ["Busiest course", "too few tasks for a clear winner"],
    months: ["Month by month", "tasks don't spread over 3 months"],
    habit: [
      "Hand-in habit",
      "fewer than 8 tasks with a deadline",
      median === null ? "" : median < 6 * HOUR ? "last minute" : median < 48 * HOUR ? "in between" : "early",
    ],
    guess: ["Guess the time", handedIn < 8 ? "fewer than 8 tasks" : "no time of day clearly wins", say.guess.part(hours.part).toLowerCase()],
    close: ["Closest call", "even the closest one had over 6 hours left", lead === null ? "" : lead < MINUTE ? "seconds" : lead < HOUR ? "minutes" : "hours"],
    attendance: ["Attendance", "SIX has no attendance count yet", percent >= 90 ? "high" : percent >= 75 ? "middling" : "low"],
    badges: ["Badges", `only ${badges.length} ${badges.length === 1 ? "badge" : "badges"}`, `${badges.length} badges`],
    sks: [
      "SKS and IPK",
      "no curriculum yet (SKS needed to graduate)",
      sks.passed === 0 ? "just started" : sks.left !== null && sks.left <= sks.now ? "nearly done" : "midway",
    ],
    type: ["Type card", "", say.type.name(facts.type)],
    share: ["Share"],
  };
  return RECAP_CHAPTERS.map((id) => {
    const [label, why = "", variant = ""] = rows[id];
    return { id, label, show: facts.chapters.includes(id), why, variant };
  });
}
