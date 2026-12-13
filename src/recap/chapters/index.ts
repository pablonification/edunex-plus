// The chapters this Student gets, built in the order the story is told.
import type { RecapChapter } from "../../core/recap";
import type { View } from "../view";
import { attendance } from "./attendance";
import { badges } from "./badges";
import type { Chapter } from "./chapter";
import { close } from "./close";
import { cover } from "./cover";
import { guess } from "./guess";
import { habit } from "./habit";
import { months } from "./months";
import { share } from "./share";
import { sks } from "./sks";
import { tasks } from "./tasks";
import { top } from "./top";
import { type } from "./type";

export type { Chapter } from "./chapter";

/**
 * A chapter, or null when the facts don't hold what it draws from. `facts.chapters` only lists chapters that have
 * enough behind them, so null means the facts were put together by something other than the calculator.
 */
const BUILD: Record<RecapChapter, (v: View) => Chapter | null> = {
  cover,
  tasks: (v) => (v.facts.perCourse.length ? tasks(v) : null),
  top: (v) => (v.facts.perCourse.length ? top(v) : null),
  months: (v) => (v.facts.months.length ? months(v) : null),
  habit: (v) => (v.withDue ? habit(v) : null),
  guess,
  close: (v) => (v.facts.deadlines.closest ? close(v, v.facts.deadlines.closest) : null),
  attendance: (v) => (v.facts.attendance.rows.length ? attendance(v) : null),
  badges,
  sks(v) {
    const { added, passed, target, left } = v.facts.sks;
    return added !== null && passed !== null && target !== null && left !== null ? sks(v, added, passed, target, left) : null;
  },
  type,
  share,
};

/** Looked up by name in a list of its own: a name that isn't a chapter's (the facts reached the page as data) builds nothing. */
const BUILDERS = new Map(Object.entries(BUILD));

export const chaptersOf = (v: View): Chapter[] => v.facts.chapters.flatMap((id) => BUILDERS.get(id)?.(v) ?? []);
