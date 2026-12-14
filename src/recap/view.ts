// What the chapters read: the story as handed in, plus the few things that are only about how it is drawn
// (a course's hue, the hand-ins split into on time and late for the dots). No count is worked out again here.
import type { Recap } from "../core/recap";
import { hash } from "./seeded";
import type { RecapStory } from "./story";

const HOUR = 3_600_000;
const WIB = 7 * HOUR;

export interface CourseLook {
  code: string;
  name: string;
  hue: number;
  materials?: number;
}

export interface View {
  story: RecapStory;
  facts: Recap;
  /** The Term's courses in SIX's order, each with its hue. */
  courses: CourseLook[];
  /** A course by its code; one the story has no name for goes by its code. */
  course(code: string): CourseLook;
  /** Tasks handed in that had a deadline. */
  withDue: number;
  /** How long before the deadline each on-time answer went in (ms), shortest first; and how long after, for the late ones. */
  onTimeLeads: number[];
  lateBy: number[];
  /** The usual gap before a deadline, and the closest call's; 0 where there is none. */
  median: number;
  lead: number;
}

export function viewOf(story: RecapStory): View {
  const { facts } = story;
  const look = (c: { code: string; name: string; materials?: number; hue?: number }): CourseLook => ({
    code: c.code,
    name: c.name,
    hue: c.hue ?? hash(c.code) % 360,
    materials: c.materials,
  });
  const courses = story.courses.map(look);
  const { leads, closest, medianLead, onTime, late } = facts.deadlines;
  return {
    story,
    facts,
    courses,
    course: (code) => courses.find((c) => c.code === code) ?? look({ code, name: code }),
    withDue: onTime + late,
    onTimeLeads: leads.filter((lead) => lead >= 0),
    lateBy: leads.filter((lead) => lead < 0).map((lead) => -lead),
    median: medianLead ?? 0,
    lead: closest ? closest.dueAt - closest.sentAt : 0,
  };
}

/** A moment on ITB's clock (WIB), whatever the device's. */
export function wibClock(ms: number): { hour: number; minute: number; second: number } {
  const t = new Date(ms + WIB);
  return { hour: t.getUTCHours(), minute: t.getUTCMinutes(), second: t.getUTCSeconds() };
}
