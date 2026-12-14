// When Kilas is offered (src/core/recap-season.ts): from the last week of lectures until the next Term starts, by
// ITB's calendar; without its dates, once the Term is twelve weeks old.
import { describe, expect, it } from "vitest";
import type { AcademicCalendar, CalendarEvent } from "../../src/core/models";
import { recapInSeason } from "../../src/core/recap-season";

const at = (wib: string) => Date.parse(`${wib}:00+07:00`);
const DAY = 24 * 3_600_000;
const event = (kind: CalendarEvent["kind"], term: string | null, day: string): CalendarEvent => ({
  id: `${kind}-${day}`,
  title: kind,
  kind,
  term,
  start: at(`${day}T00:00`),
  end: at(`${day}T00:00`) + DAY,
  allDay: true,
  firstDay: day,
  lastDay: day,
});
const calendar = (...events: CalendarEvent[]): AcademicCalendar => ({ checkedAt: 0, events });
/** Odd semester 2026/2027: lectures from 24 August to 4 December; the even one starts 18 January. */
const ITB = calendar(
  event("lecture-start", "2026-1", "2026-08-24"),
  event("lecture-end", "2026-1", "2026-12-04"),
  event("uas", "2026-1", "2026-12-07"),
  event("lecture-start", "2026-2", "2027-01-18"),
  event("lecture-end", "2026-2", "2027-05-14"),
);
const open = (now: string, more: Partial<Parameters<typeof recapInSeason>[0]> = {}) => recapInSeason({ term: "2026-1", calendar: ITB, now: at(now), ...more });

describe("by ITB's calendar", () => {
  it("opens with the last week of lectures", () => {
    expect(open("2026-11-27T23:59")).toBe(false);
    expect(open("2026-11-28T00:00")).toBe(true);
    expect(open("2026-12-04T12:00")).toBe(true);
  });

  it("stays through the exams and the break, until the next Term's first lecture day", () => {
    expect(open("2026-12-14T09:00")).toBe(true);
    expect(open("2027-01-17T23:59")).toBe(true);
    expect(open("2027-01-18T00:00")).toBe(false);
  });

  it("is about the Term asked for: the next Term's own season comes with its own last week", () => {
    expect(open("2027-02-01T09:00", { term: "2026-2" })).toBe(false);
    expect(open("2027-05-08T00:00", { term: "2026-2" })).toBe(true);
  });

  it("without the next Term's first day, stays sixteen weeks after the last lecture", () => {
    const alone = calendar(event("lecture-end", "2026-1", "2026-12-04"));
    expect(open("2027-03-25T00:00", { calendar: alone })).toBe(true);
    expect(open("2027-03-26T00:00", { calendar: alone })).toBe(false);
  });
});

describe("without the Term's last lecture day", () => {
  it("opens once the Term is twelve weeks old, from its first lecture day", () => {
    const started = calendar(event("lecture-start", "2026-1", "2026-08-24"));
    expect(open("2026-11-15T23:59", { calendar: started })).toBe(false);
    expect(open("2026-11-16T00:00", { calendar: started })).toBe(true);
  });

  it("goes when the next Term's lectures begin, as it does by the calendar's last lecture day", () => {
    const started = calendar(event("lecture-start", "2026-1", "2026-08-24"), event("lecture-start", "2026-2", "2027-01-18"));
    expect(open("2027-01-17T23:59", { calendar: started })).toBe(true);
    expect(open("2027-01-18T00:00", { calendar: started })).toBe(false);
    expect(open("2027-02-01T09:00", { calendar: started })).toBe(false);
  });

  it("with no calendar, counts from the Term's first Task", () => {
    const firstTaskAt = at("2026-08-31T08:00");
    expect(open("2026-11-23T07:59", { calendar: undefined, firstTaskAt })).toBe(false);
    expect(open("2026-11-23T08:00", { calendar: undefined, firstTaskAt })).toBe(true);
    // And not for ever: a Term long over isn't offered again.
    expect(open("2027-06-01T08:00", { calendar: undefined, firstTaskAt })).toBe(false);
  });

  it("with nothing to date the Term by, or no Term, isn't offered", () => {
    expect(open("2026-12-14T09:00", { calendar: undefined })).toBe(false);
    expect(open("2026-12-14T09:00", { calendar: calendar(), firstTaskAt: null })).toBe(false);
    expect(open("2026-12-14T09:00", { term: undefined })).toBe(false);
  });
});
