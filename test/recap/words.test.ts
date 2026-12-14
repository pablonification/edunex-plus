// Kilas's words (src/recap/words.ts): each line reads right for one and for many, and a badge says what was earned.
import { describe, expect, it } from "vitest";
import type { Recap } from "../../src/core/recap";
import { badge, gapLines, plain, say } from "../../src/recap/words";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

describe("counts read right for one and for many", () => {
  it("says 1 task and 2 tasks", () => {
    const per = (first: number, second: number): Recap["perCourse"] => [
      { code: "IF3170", count: first },
      { code: "IF3110", count: second },
    ];
    expect(plain(say.tasks.across(per(1, 0)))).toBe("Across 2 courses. Most came from IF3170: 1 task.");
    expect(plain(say.tasks.across(per(2, 1)))).toBe("Across 2 courses. Most came from IF3170: 2 tasks.");
    expect(plain(say.tasks.across(per(1, 1)))).toBe("Across 2 courses. IF3170 and IF3110 tied at 1 task.");
    expect(plain(say.tasks.across([{ code: "IF3170", count: 5 }]))).toBe("All of them for IF3170.");
    expect(say.top.tasksOf(1)).toBe("1 task");
    expect(say.months.tasksOf(3)).toBe("3 tasks");
  });

  it("says 1 day, 1 hour and 1 minute", () => {
    expect(gapLines(DAY)).toEqual(["1", "day"]);
    expect(gapLines(2 * DAY)).toEqual(["2", "days"]);
    expect(gapLines(DAY + HOUR)).toEqual(["1 day", "1 hour"]);
    expect(gapLines(3 * DAY + 10 * HOUR)).toEqual(["3 days", "10 hours"]);
    expect(gapLines(HOUR)).toEqual(["1", "hour"]);
    expect(gapLines(HOUR + 13 * MINUTE)).toEqual(["1 hour", "13 min"]);
    expect(gapLines(MINUTE)).toEqual(["1", "minute"]);
    expect(gapLines(57 * MINUTE)).toEqual(["57", "minutes"]);
    expect(gapLines(MINUTE + 59_000)).toEqual(["1", "minute"]);
    // Under a minute says so: it is never rounded up to a minute that wasn't there.
    expect(gapLines(20_000)).toEqual(["Under a", "minute"]);
    expect(gapLines(0)).toEqual(["Under a", "minute"]);
  });

  it("says what was left on the closest call", () => {
    expect(say.close.left(1_000)).toBe("second left");
    expect(say.close.left(38_000)).toBe("seconds left");
    expect(say.close.left(MINUTE)).toBe("minute left");
    expect(say.close.left(22 * MINUTE)).toBe("minutes left");
    expect(say.close.left(2 * HOUR)).toBe("hours left");
    expect(say.close.note(HOUR + 37 * MINUTE)).toBe("Even your closest call had over 1 hour to spare.");
    // "Over" only when it was over: five hours to the second is five hours.
    expect(say.close.note(5 * HOUR)).toBe("Even your closest call had 5 hours to spare.");
    expect(say.close.note(HOUR)).toBe("Even your closest call had 1 hour to spare.");
    expect(say.close.note(5 * HOUR + 1_000)).toBe("Even your closest call had over 5 hours to spare.");
  });

  it("says 1 course on the type card", () => {
    expect(say.type.trait.courses(1)).toBe("course");
    expect(say.type.trait.courses(7)).toBe("courses");
    expect(say.type.trait.tasks(1)).toBe("task");
  });
});

describe("a badge says what was earned", () => {
  it("counts the seconds or minutes to spare", () => {
    expect(badge({ kind: "closeCall", leadMs: 1_000 })).toEqual({ big: "0:01", small: "to spare", label: "Made it with 1 second left" });
    expect(badge({ kind: "closeCall", leadMs: 38_000 })).toEqual({ big: "0:38", small: "to spare", label: "Made it with 38 seconds left" });
    expect(badge({ kind: "closeCall", leadMs: MINUTE + 5_000 })).toEqual({ big: "1:05", small: "to spare", label: "Made it with 1 minute left" });
    expect(badge({ kind: "closeCall", leadMs: 9 * MINUTE })).toMatchObject({ big: "9:00", label: "Made it with 9 minutes left" });
  });

  it("names the one course never missed, or counts them", () => {
    expect(badge({ kind: "neverMissed", courses: ["IF3170"] })).toEqual({ big: "100%", small: "IF3170", label: "Never missed IF3170" });
    expect(badge({ kind: "neverMissed", courses: ["IF3170", "IF3140"] })).toMatchObject({ small: "2 courses", label: "Never missed a class in 2 courses" });
  });

  it("reads right for every other kind", () => {
    expect(badge({ kind: "allOnTime", count: 52 })).toEqual({ big: "52/52", small: "on time", label: "Not one task was late" });
    expect(badge({ kind: "firstSks", sks: 18 })).toMatchObject({ big: "18", small: "SKS", label: "Your first SKS at ITB" });
    expect(badge({ kind: "graduationSks", sks: 144 })).toMatchObject({ big: "144", label: "On track for enough SKS to graduate" });
    expect(badge({ kind: "sksMark", mark: 100 })).toMatchObject({ big: "100", label: "On track to pass 100 SKS" });
    expect(badge({ kind: "early", days: 3 })).toMatchObject({ big: "3 days", small: "early" });
    expect(badge({ kind: "early", days: 1 })).toMatchObject({ big: "1 day" });
    expect(badge({ kind: "lateNight", count: 32 })).toMatchObject({ big: "32×", label: "32 tasks went in after 22:00" });
    expect(badge({ kind: "busyMonth", month: 10, count: 10 })).toMatchObject({ big: "10", small: "October", label: "10 tasks in a single month" });
    expect(badge({ kind: "nearlyAlways", percent: 96 })).toMatchObject({ big: "96%", small: "present" });
  });

  it("counts the badges in words", () => {
    expect(say.badges.headline(2)).toBe("Two, and all yours.");
    expect(say.badges.headline(4)).toBe("Four, and all yours.");
  });
});

describe("the Term reads as a label", () => {
  it("names the half and both years", () => {
    expect(say.term("2026-1")).toBe("Odd 2026/27");
    expect(say.term("2026-2")).toBe("Even 2026/27");
    expect(say.term("2025-3")).toBe("Short 2025/26");
    expect(say.brand("2026-1")).toBe("Kilas ’26");
  });
});

describe("no line claims more than the numbers say", () => {
  const hours = (byHour: number[], part: 0 | 1 | 2 | 3, byPart: number[]) =>
    ({ byHour, byPart, part, clearPart: true, peak: 23, clearPeak: true }) as unknown as Recap["hours"];

  it('says "all on time" only when every Task was: none late, none missed, none without a time', () => {
    expect(say.close.tease(9, 0, 0, 9)).toBe("9 tasks, all on time.");
    expect(say.close.tease(9, 0, 4, 9)).toBe("9 tasks went in on time.");
    expect(say.close.tease(1, 0, 0, 3)).toBe("1 task went in on time.");
    // Never "your 12 tasks": that would leave out one never handed in, a group's, or one not due yet.
    expect(say.close.tease(9, 3, 0, 12)).toBe("9 of the 12 tasks you handed in went in on time.");
    expect(say.close.tease(9, 3, 4, 12)).toBe("9 of the 12 tasks you handed in went in on time.");
    // An answer that can't be on time or late (no deadline, or no time from Edunex) is handed in all the same:
    // "9 of the 12 you handed in" would be short of the 15 the Tasks chapter counted.
    expect(say.close.tease(9, 3, 4, 15)).toBe("9 tasks went in on time, 3 late.");
    expect(say.close.tease(7, 2, 1, 12)).toBe("7 tasks went in on time, 2 late.");
  });

  it('calls the night type "always across the line" only then too', () => {
    expect(say.type.about("night", 0)).toBe("Fastest when campus is asleep, and always across the line.");
    expect(say.type.about("night", 4)).toBe("Fastest when campus is asleep.");
  });

  it("counts the hours over the answers that have a time, and says so when some have none", () => {
    const night = Array.from({ length: 24 }, (_, h) => (h === 23 ? 9 : 0));
    expect(say.guess.note(hours(night, 3, [0, 0, 0, 9]), 9)).toBe("9 of your 9 tasks went in between 22:00 and 04:00.");
    expect(say.guess.note(hours(night, 3, [0, 0, 0, 9]), 15)).toBe("9 of the 9 tasks with a time went in between 22:00 and 04:00.");
  });

  it("greets by name, and without one says no empty name", () => {
    expect(say.cover.hello("Dimas", true, true)).toBe("Hi, Dimas. Here’s your semester, summed up from Edunex and SIX.");
    expect(say.cover.hello("  ", true, true)).toBe("Here’s your semester, summed up from Edunex and SIX.");
    // Signed in to Edunex only: nothing in the story is SIX's. And the other way round.
    expect(say.cover.hello("Dimas", true, false)).toBe("Hi, Dimas. Here’s your semester, summed up from Edunex.");
    expect(say.cover.hello("Dimas", false, true)).toBe("Hi, Dimas. Here’s your semester, summed up from SIX.");
  });

  it('says "most were early" of all the dots, and names the closest one, not the one on the far right', () => {
    const HOURS = 60 * 60_000;
    expect(say.habit.note(72 * HOURS, 30 * HOURS, 0, true)).toBe("One dot, one task. Most were done well before the line.");
    // Five on time (three of them days early) and four late: three of nine isn't most.
    expect(say.habit.note(72 * HOURS, 30 * HOURS, 4, false)).toBe("One dot, one task. The further right, the closer the call. 4 of them crossed it.");
    expect(say.habit.note(2 * HOURS, 5 * 60_000, 2, false)).toBe("One dot, one task. The closest one nearly touched the line. 2 of them crossed it.");
  });

  it("says 1 task handed in under the picture's count", () => {
    expect(say.share.tasksCaption(1)).toBe("task handed in");
    expect(say.share.tasksCaption(5)).toBe("tasks handed in");
  });
});
