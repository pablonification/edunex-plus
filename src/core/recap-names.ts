// Kilas's own names: its chapters, its types and its parts of the day, with nothing else of the app behind them.
// The calculator (./recap.ts) hands them on, and the page (src/recap) takes them from here, so the document a
// phone carries holds the page and not the app.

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

/** The part of the day an hour (0 to 23) falls in. */
export const dayPartOf = (hour: number): DayPart => {
  const part = DAY_PARTS.findIndex(([from, to]) => (from < to ? hour >= from && hour < to : hour >= from || hour < to));
  return part as DayPart;
};
