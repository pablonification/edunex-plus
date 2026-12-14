// @vitest-environment jsdom
// Kilas, the page (src/recap): mounted for made-up Students, it tells exactly the chapters the calculator gave,
// each with its own numbers, and leaves nothing behind when it is taken away. Every Student here is made up.
import { readFileSync } from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RECAP_CHAPTERS, type RecapChapter } from "../../src/core/recap";
import { shareParts } from "../../src/recap/chapters/share";
import { taskColumns } from "../../src/recap/chapters/tasks";
import { traits } from "../../src/recap/chapters/type";
import { EDGE_STUDENTS, type MadeUpStudent, STUDENTS, storyOf } from "../../src/recap/dev/students";
import { mountRecap } from "../../src/recap/index";
import { openRecap, type RecapPlayer } from "../../src/recap/page";
import type { RecapHost, RecapStory } from "../../src/recap/story";
import { viewOf } from "../../src/recap/view";

const EVERYONE = [...STUDENTS, ...EDGE_STUDENTS];
const student = (key: string): MadeUpStudent => {
  const found = EVERYONE.find((s) => s.key === key);
  if (!found) throw new Error(`no made-up student ${key}`);
  return found;
};

let root: HTMLElement;
let player: RecapPlayer | null = null;
/** The page as a picture of it would show: every chapter answered and opened. */
function open(story: RecapStory, host?: RecapHost, options: { still?: boolean } = { still: true }): RecapPlayer {
  root = document.body.appendChild(document.createElement("div"));
  player = openRecap(root, story, host, options);
  return player;
}
afterEach(() => {
  player?.remove();
  player = null;
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

const chapter = (id: RecapChapter) => root.querySelector<HTMLElement>(`.slide[data-id="${id}"]`);
/** The words of one part of a chapter, as read. */
const text = (id: RecapChapter, selector: string) => (chapter(id)?.querySelector(selector)?.textContent ?? "").replace(/\s+/g, " ").trim();
const texts = (id: RecapChapter, selector: string) =>
  [...(chapter(id)?.querySelectorAll(selector) ?? [])].map((el) => (el.textContent ?? "").replace(/\s+/g, " ").trim());
const key = (name: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key: name }));

describe("the made-up students come out of the calculator as they were drawn", () => {
  // The numbers the first sketch of this page showed for the same seeds: a change here means the seeded stream moved.
  it.each([
    ["raka", 52, 52, 0, "night", 12],
    ["nadia", 25, 25, 0, "early", 10],
    ["bima", 31, 26, 5, "racer", 11],
    ["sari", 6, 6, 0, "own-pace", 8],
    ["dito", 17, 13, 4, "racer", 11],
    ["many", 80, 75, 5, "night", 12],
    ["nine", 56, 34, 22, "own-pace", 11],
    ["alllate", 10, 0, 10, "own-pace", 9],
  ])("%s", (who, handedIn, onTime, late, type, chapters) => {
    const { facts } = storyOf(student(who));
    expect([facts.handedIn, facts.deadlines.onTime, facts.deadlines.late, facts.type, facts.chapters.length]).toEqual([handedIn, onTime, late, type, chapters]);
  });
});

describe("the story has the chapters the calculator gave", () => {
  it.each(EVERYONE.map((s) => [s.key, s] as const))("%s gets exactly those, in order", (_key, who) => {
    const story = storyOf(who);
    const opened = open(story);
    const shown = [...root.querySelectorAll<HTMLElement>(".slide")].map((el) => el.dataset.id);
    expect(shown).toEqual(story.facts.chapters);
    expect(opened.chapters).toEqual(story.facts.chapters);
    // One bar per chapter over the card.
    expect(root.querySelectorAll(".bars i")).toHaveLength(story.facts.chapters.length);
  });

  it("never shows the class-hours chapter, sound or a song", () => {
    open(storyOf(student("raka")));
    expect(RECAP_CHAPTERS).not.toContain("hours");
    expect(root.querySelector("audio, .eqz, #sound")).toBeNull();
    expect(root.textContent).not.toMatch(/Pelita|music|Class hours|hours of class/i);
  });
});

describe("nothing on screen reads as a missing value", () => {
  it.each(EVERYONE.map((s) => [s.key, s] as const))("%s", (_key, who) => {
    open(storyOf(who));
    expect(root.textContent).not.toMatch(/undefined|NaN|null/);
    // Sizes and places are written into the markup too.
    expect(root.innerHTML).not.toMatch(/undefined|NaN/);
  });

  it("holds for every type's card", () => {
    for (const type of ["night", "racer", "early", "regular", "steady", "own-pace"] as const) {
      open(storyOf(student("dito"), type));
      expect(root.textContent).not.toMatch(/undefined|NaN|null/);
      player?.remove();
    }
  });
});

describe("each chapter tells its own number", () => {
  it("Raka: a full semester, at night", () => {
    open(storyOf(student("raka")));
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex and SIX.");
    expect(text("cover", ".pill")).toBe("Odd 2026/27");
    // The name's two lines grow to the card's width only up to a size: a narrower face can't push the greeting into the covers.
    expect([...(chapter("cover")?.querySelectorAll<HTMLElement>(".cover-t [data-fit]") ?? [])].map((el) => el.dataset.max)).toEqual(["138", "152"]);
    expect(text("tasks", ".tease h3")).toBe("You’ve been busy this semester.");
    expect(text("tasks", ".big")).toBe("52");
    expect(text("tasks", ".n")).toBe("Across 7 courses. Most came from IF3170: 11 tasks.");
    expect(text("top", ".title")).toBe("Inteligensi Artifisial");
    expect(texts("top", ".tbl div")).toEqual(["Tasks11", "Materials24", "Present14/14"]);
    expect(texts("top", ".row small")).toEqual(["IF3110 · 9 tasks", "IF3130 · 8 tasks"]);
    // A course that shared the top of its month is named with how many shared it.
    expect(texts("months", ".mrow")).toEqual([
      "AugIF3110+41 task each",
      "SepIF3140+13 tasks each",
      "OctIF3151+13 tasks each",
      "NovIF3110+23 tasks each",
      "DecIF3110+31 task each",
    ]);
    expect(text("habit", ".stack")).toBe("1 hour 13 min before the deadline.");
    expect(text("guess", ".clock .big")).toBe("23:00");
    expect(text("guess", ".verdict")).toBe("Spot on. You know yourself.");
    expect(text("guess", ".ans .n")).toBe("32 of your 52 tasks went in between 22:00 and 04:00.");
    expect(texts("close", ".stamp span")).toEqual(["23", "59", "22"]);
    expect(text("close", ".badge")).toBe("38 seconds left");
    expect(text("close", ".t5")).toBe("Tugas Besar 2");
    expect(text("close", ".m")).toBe("IF3110 · closed at 00:00");
    expect(text("attendance", ".say")).toBe("Present at 89 of 93 sessions.");
    expect(text("attendance", ".pad > .n")).toBe("You never missed a class in 3 courses.");
    expect(text("attendance", ".sticker")).toBe("96%present");
    expect(text("badges", ".h34")).toBe("Four, and all yours.");
    expect(texts("badges", ".coin p")).toEqual([
      "Not one task was late",
      "Made it with 38 seconds left",
      "Never missed a class in 3 courses",
      "On track to pass 100 SKS",
    ]);
    expect(text("sks", ".h20")).toBe("20 SKS");
    expect(texts("sks", ".lv .x")).toEqual(["44 to go", "+20 under way", "80 SKS passed"]);
    expect(text("type", ".pcard h2")).toBe("The Midnight Sprinter");
    expect(text("type", ".pcard .no")).toBe("Type 1 of 6Kilas ’26");
    expect(texts("type", ".traits div")).toEqual(["23:00go-to hour", "52/52on time", "96%attendance"]);
    expect(text("share", ".poster h3")).toBe("The Midnight Sprinter");
  });

  it("Bima: last minute, some late", () => {
    open(storyOf(student("bima")));
    expect(text("habit", ".stack")).toBe("57 minutes before the deadline.");
    expect(text("habit", ".pad > .n")).toBe("One dot, one task. The closest one nearly touched the line. 5 of them crossed it.");
    // A dot per answer with a deadline: the late ones hollow, past the line, and one that glows.
    expect(chapter("habit")?.querySelectorAll(".swarm .d")).toHaveLength(31);
    expect(chapter("habit")?.querySelectorAll(".swarm .d.late")).toHaveLength(5);
    expect(chapter("habit")?.querySelectorAll(".swarm .d.hot")).toHaveLength(1);
    expect(text("close", ".tease h3")).toBe("26 of the 31 tasks you handed in went in on time.");
    expect(texts("close", ".stamp span")).toEqual(["16", "59", "48"]);
    expect(text("close", ".badge")).toBe("12 seconds left");
    expect(text("attendance", ".pad > .n")).toBe("Most present in TI3002: 12 of 14 sessions.");
    expect(text("type", ".pcard h2")).toBe("The Deadline Racer");
    expect(chapter("guess")).toBeNull();
  });

  it("Nadia: a first year, early, with no SKS chapter", () => {
    open(storyOf(student("nadia")));
    expect(text("habit", ".stack")).toBe("3 days 10 hours before the deadline.");
    expect(texts("badges", ".coin .face")).toEqual(["25/25on time", "100%5 courses", "18SKS", "3 daysearly"]);
    expect(text("type", ".pcard h2")).toBe("The Early Finisher");
    expect(chapter("sks")).toBeNull();
    expect(chapter("close")).toBeNull();
    // No grades to show: the poster has no IPK to switch on.
    expect(texts("share", ".pick")).toEqual(["Type", "Tasks", "SKS", "Attendance"]);
  });

  it("Dito: under 75% present, so the best course leads and the sticker stays away", () => {
    open(storyOf(student("dito")));
    expect(text("attendance", ".say")).toBe("Most present in KU2061: 10 of 12.");
    expect(text("attendance", ".pad > .n")).toBe("In all, you were at 40 of 67 sessions.");
    expect(chapter("attendance")?.querySelector(".sticker")?.hasAttribute("hidden")).toBe(true);
    expect(text("guess", ".clock .big")).toBe("12–18");
    expect(text("close", ".badge")).toBe("32 minutes left");
  });

  it("Sari: a final year with a handful of tasks", () => {
    open(storyOf(student("sari")));
    expect(text("tasks", ".tease h3")).toBe("Not many tasks this semester.");
    expect(text("tasks", ".big")).toBe("6");
    expect(texts("tasks", ".eq .c")).toEqual(["3FA4012", "2KU4078", "1FA4041"]);
    expect(text("sks", ".tease h3")).toBe("Graduation is in sight.");
    expect(texts("sks", ".lv .x")).toEqual(["4 to go", "+10 under way", "130 SKS passed"]);
    expect(text("type", ".pcard h2")).toBe("The Own-Pacer");
    // Six answers are too few to name a go-to part of the day.
    expect(texts("type", ".traits div")).toEqual(["6/6on time", "87%attendance", "6tasks"]);
  });

  it("a closest call with hours left is written as hours and minutes", () => {
    open(storyOf(student("nine")));
    expect(text("close", ".badge")).toBe("1:37 hours left");
    expect(text("close", ".pad > .n")).toBe("Even your closest call had over 1 hour to spare.");
  });

  it("one course alone gets all the words", () => {
    open(storyOf(student("three")));
    expect(text("tasks", ".n")).toBe("All of them for FF1001.");
    expect(texts("type", ".traits div")).toEqual(["94%attendance", "3tasks", "6SKS"]);
  });
});

describe("a Student whose SKS isn't known whole (no SIX, or a course unread)", () => {
  const withoutSks = (): RecapStory => {
    const story = storyOf(student("raka"));
    return { ...story, facts: { ...story.facts, sks: { ...story.facts.sks, now: 0, known: false } } };
  };

  it('has no SKS figure on the picture or the type card: never "0 SKS this semester"', () => {
    const view = viewOf(withoutSks());
    expect(shareParts(view).map((part) => part.id)).not.toContain("sks");
    expect(traits(view).map(([, label]) => label)).not.toContain("SKS");
    open(withoutSks());
    expect(root.querySelector('[data-id="share"] [data-part="sks"]')).toBeNull();
    expect(root.querySelector(".slide[data-id=share]")?.textContent).not.toContain("SKS");
  });

  it("and a Student with it known still has both", () => {
    const view = viewOf(storyOf(student("sari")));
    expect(shareParts(view).find((part) => part.id === "sks")?.value).toBe(String(view.facts.sks.now));
    expect(view.facts.sks.known).toBe(true);
  });
});

describe("the type card's three facts", () => {
  const withFacts = (change: (facts: RecapStory["facts"]) => Partial<RecapStory["facts"]>): RecapStory => {
    const story = storyOf(student("raka"));
    return { ...story, facts: { ...story.facts, ...change(story.facts) } };
  };
  const labels = (story: RecapStory) => traits(viewOf(story)).map(([value, label]) => `${value} ${label}`);

  it("name a go-to hour or part of the day only when one stands out", () => {
    const tied = withFacts((f) => ({ hours: { ...f.hours, clearPeak: false, clearPart: false } }));
    expect(labels(tied).join(" | ")).not.toMatch(/go-to/);
    const part = withFacts((f) => ({ hours: { ...f.hours, clearPeak: false, clearPart: true } }));
    expect(labels(part)[0]).toMatch(/your go-to$/);
    const hour = withFacts((f) => ({ hours: { ...f.hours, clearPeak: true } }));
    expect(labels(hour)[0]).toMatch(/^\d\d:00 go-to hour$/);
  });

  it('count the Tasks never handed in under "on time", and say no fraction with an answer whose time isn\'t known', () => {
    const clean = withFacts((f) => ({ deadlines: { ...f.deadlines, onTime: 20, late: 0, missed: 0, untimed: 0 } }));
    expect(labels(clean)).toContain("20/20 on time");
    const missed = withFacts((f) => ({ deadlines: { ...f.deadlines, onTime: 20, late: 0, missed: 1, untimed: 0 } }));
    expect(labels(missed)).toContain("20/21 on time");
    const manyMissed = withFacts((f) => ({ deadlines: { ...f.deadlines, onTime: 9, late: 0, missed: 4, untimed: 0 } }));
    expect(labels(manyMissed).join(" | ")).not.toMatch(/on time/);
    const untimed = withFacts((f) => ({ deadlines: { ...f.deadlines, onTime: 20, late: 0, missed: 0, untimed: 3 } }));
    expect(labels(untimed).join(" | ")).not.toMatch(/on time/);
  });
});

describe("facts that reached the page as data", () => {
  it("build nothing for a chapter name that isn't one, and the rest of the story still shows", () => {
    const story = storyOf(student("raka"));
    const odd = { ...story, facts: { ...story.facts, chapters: ["cover", "constructor", "toString", "tasks"] as unknown as RecapChapter[] } };
    expect(open(odd).chapters).toEqual(["cover", "tasks"]);
  });
});

describe("the bricks of the task chart", () => {
  it("gives every course a column up to seven", () => {
    const view = viewOf(storyOf(student("raka")));
    expect(taskColumns(view).map((c) => c.label)).toEqual(["IF3170", "IF3110", "IF3130", "IF3140", "IF3151", "IF3141", "KU2071"]);
  });

  it.each(["many", "nine"])("%s: past seven courses the rest share a +N column, and the counts still add up", (who) => {
    const story = storyOf(student(who));
    open(story);
    const columns = taskColumns(viewOf(story));
    const courses = story.facts.perCourse.length;
    expect(columns).toHaveLength(7);
    expect(columns[6].label).toBe(`+${courses - 6}`);
    expect(columns.reduce((sum, c) => sum + c.count, 0)).toBe(story.facts.handedIn);
    // On the page: a brick per Task, and the figures over the columns add up to the big number.
    expect(chapter("tasks")?.querySelectorAll(".eq u")).toHaveLength(story.facts.handedIn);
    expect(texts("tasks", ".eq .cn").reduce((sum, n) => sum + Number(n), 0)).toBe(Number(text("tasks", ".big")));
    expect(texts("tasks", ".eq em").at(-1)).toBe(`+${courses - 6}`);
  });
});

describe("a very tall column of Tasks", () => {
  /** A made-up Student with `count` Tasks, all for one course. */
  const oneColumn = (count: number): RecapStory => {
    const story = storyOf(student("raka"));
    return { ...story, facts: { ...story.facts, handedIn: count, perCourse: [{ code: story.facts.perCourse[0].code, count }] } };
  };
  const stack = () => {
    const eq = chapter("tasks")?.querySelector<HTMLElement>(".eq");
    const px = (name: string) => Number.parseFloat(eq?.style.getPropertyValue(name) ?? "");
    const bricks = eq?.querySelectorAll("u").length ?? 0;
    return { bricks, brick: px("--bh"), gap: px("--gap"), tall: bricks * px("--bh") + (bricks - 1) * px("--gap") };
  };

  it("fits the chart's room with a brick per Task: a hundred of them, a pixel each", () => {
    open(oneColumn(100));
    expect(stack()).toEqual({ bricks: 100, brick: 1, gap: 1, tall: 199 });
    expect(texts("tasks", ".eq .cn")).toEqual(["100"]);
  });

  it("draws only the bricks that fit past that, under the exact number", () => {
    open(oneColumn(300));
    expect(stack().bricks).toBeLessThan(300);
    expect(stack().tall).toBeLessThanOrEqual(250);
    expect(texts("tasks", ".eq .cn")).toEqual(["300"]);
    expect(text("tasks", ".big")).toBe("300");
  });
});

describe("attendance draws a mark per Class session", () => {
  it("fills the ones attended and leaves the rest hollow", () => {
    const story = storyOf(student("bima"));
    open(story);
    const { attended, held } = story.facts.attendance;
    expect(chapter("attendance")?.querySelectorAll(".dots i")).toHaveLength(held);
    expect(chapter("attendance")?.querySelectorAll(".dots i:not(.ab)")).toHaveLength(attended);
  });

  it("sets few courses in roomy rows and many in compact ones", () => {
    open(storyOf(student("sari")));
    expect(chapter("attendance")?.querySelector(".arows")?.classList.contains("roomy")).toBe(true);
    player?.remove();
    open(storyOf(student("nine")));
    expect(chapter("attendance")?.querySelector(".arows")?.classList.contains("roomy")).toBe(false);
  });
});

describe("what the Student can do on the page", () => {
  it("goes on with the keys: the answer first, then the next chapter", () => {
    vi.useFakeTimers();
    const opened = open(storyOf(student("raka")), undefined, {});
    expect(opened.current()).toBe("cover");
    key("ArrowDown");
    expect(opened.current()).toBe("tasks");
    // The teaser is up: the answer isn't shown yet.
    expect(chapter("tasks")?.classList.contains("go")).toBe(false);
    key("ArrowDown");
    expect(chapter("tasks")?.classList.contains("go")).toBe(true);
    key("ArrowDown");
    expect(opened.current()).toBe("top");
    key("ArrowUp");
    expect(opened.current()).toBe("tasks");
  });

  it("turns one chapter for one scroll, however the scroll is counted", () => {
    vi.useFakeTimers();
    const opened = open(storyOf(student("raka")));
    const wheel = (deltaY: number, deltaMode = 0) => root.dispatchEvent(new WheelEvent("wheel", { deltaY, deltaMode, bubbles: true }));
    // A trackpad: many small moves, none a step by itself, are one step together.
    for (let i = 0; i < 4; i++) wheel(5);
    expect(opened.current()).toBe("cover");
    wheel(5);
    expect(opened.current()).toBe("tasks");
    // The rest of the same scroll turns nothing more.
    for (let i = 0; i < 20; i++) wheel(5);
    expect(opened.current()).toBe("tasks");
    // After a pause, a mouse that counts in lines: one line back is a step.
    vi.advanceTimersByTime(200);
    wheel(-1, 1);
    expect(opened.current()).toBe("cover");
    // Small moves from one scroll aren't carried into the next.
    vi.advanceTimersByTime(200);
    for (let i = 0; i < 4; i++) wheel(5);
    vi.advanceTimersByTime(200);
    for (let i = 0; i < 4; i++) wheel(5);
    expect(opened.current()).toBe("cover");
    // A pinch (a scroll with Ctrl held) and a sideways swipe turn nothing.
    vi.advanceTimersByTime(200);
    for (let i = 0; i < 10; i++) root.dispatchEvent(new WheelEvent("wheel", { deltaY: 5, ctrlKey: true, bubbles: true }));
    for (let i = 0; i < 10; i++) root.dispatchEvent(new WheelEvent("wheel", { deltaY: 5, deltaX: 30, bubbles: true }));
    expect(opened.current()).toBe("cover");
  });

  it("takes a chapter that left the card out of reach at once: its buttons can't be tabbed to while it slides away", () => {
    const opened = open(storyOf(student("raka")));
    expect(chapter("cover")?.hasAttribute("inert")).toBe(false);
    opened.go("tasks");
    expect(chapter("cover")?.hasAttribute("inert")).toBe(true);
    expect(chapter("tasks")?.hasAttribute("inert")).toBe(false);
    opened.go("cover");
    expect(chapter("cover")?.hasAttribute("inert")).toBe(false);
    expect(chapter("tasks")?.hasAttribute("inert")).toBe(true);
  });

  it("names SIX on the cover when only its IPK is in the story", () => {
    const story = storyOf(student("raka"));
    const none = {
      chapters: ["cover"] as typeof story.facts.chapters,
      badges: [],
      sks: { ...story.facts.sks, known: false },
      attendance: { ...story.facts.attendance, rows: [], held: 0 },
    };
    const bare = { ...story, facts: { ...story.facts, ...none } };
    open({ ...bare, ipk: null });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex.");
    open({ ...bare, ipk: 3.42 });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex and SIX.");
  });

  it("names SIX on the cover when only a badge counted from its SKS is shown, and not for one the story leaves out", () => {
    const story = storyOf(student("raka"));
    const facts = {
      ...story.facts,
      chapters: ["cover", "badges"] as typeof story.facts.chapters,
      sks: { ...story.facts.sks, known: false },
      attendance: { ...story.facts.attendance, rows: [], held: 0 },
    };
    const onTime = { kind: "allOnTime", count: 9 } as const;
    open({ ...story, ipk: null, facts: { ...facts, badges: [onTime, { kind: "closeCall", leadMs: 38_000 }] } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex.");
    open({ ...story, ipk: null, facts: { ...facts, badges: [onTime, { kind: "firstSks", sks: 8 }] } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex and SIX.");
    // One badge alone gets no chapter, so nothing of SIX's is on any screen.
    open({ ...story, ipk: null, facts: { ...facts, chapters: ["cover"], badges: [{ kind: "firstSks", sks: 8 }] } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex.");
  });

  it("doesn't name SIX on the cover for attendance too thin to be told", () => {
    const story = storyOf(student("raka"));
    const facts = { ...story.facts, chapters: ["cover"] as typeof story.facts.chapters, badges: [], sks: { ...story.facts.sks, known: false } };
    open({ ...story, ipk: null, facts: { ...facts, attendance: { ...story.facts.attendance, held: 9 } } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex.");
    open({ ...story, ipk: null, facts: { ...facts, attendance: { ...story.facts.attendance, held: 10 } } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex and SIX.");
  });

  it("names Edunex on the cover for its Tasks, even when none was the Student's own to hand in", () => {
    const story = storyOf(student("raka"));
    const none = { ...story.facts, handedIn: 0, deadlines: { ...story.facts.deadlines, missed: 0 } };
    open({ ...story, facts: { ...none, chapters: ["cover"] } });
    expect(story.facts.months.some((m) => m.count > 0)).toBe(true);
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from Edunex and SIX.");
    open({ ...story, facts: { ...none, chapters: ["cover"], months: [] } });
    expect(text("cover", ".k")).toBe("Hi, Raka. Here’s your semester, summed up from SIX.");
  });

  it("leaves the type card in its pose under the pointer when the page is still", () => {
    const opened = open(storyOf(student("raka")));
    opened.go("type");
    const tilt = chapter("type")?.querySelector<HTMLElement>(".tilt");
    const pose = tilt?.style.getPropertyValue("--mx");
    expect(pose).toBe("0.720");
    root.querySelector(".stage")?.dispatchEvent(new MouseEvent("pointermove", { clientX: 10, clientY: 10, bubbles: true }));
    expect(tilt?.style.getPropertyValue("--mx")).toBe(pose);
  });

  it("shows the answer by itself once the teaser has had its time", () => {
    vi.useFakeTimers();
    const opened = open(storyOf(student("raka")), undefined, {});
    opened.go("tasks");
    expect(chapter("tasks")?.classList.contains("go")).toBe(false);
    vi.advanceTimersByTime(3300);
    expect(chapter("tasks")?.classList.contains("go")).toBe(true);
  });

  it("answers a guess, right or wrong", () => {
    open(storyOf(student("raka")), undefined, {});
    const pick = (part: number) => chapter("guess")?.querySelector<HTMLElement>(`[data-opt="${part}"]`)?.click();
    expect(chapter("guess")?.classList.contains("answered")).toBe(false);
    pick(0);
    expect(text("guess", ".verdict")).toBe("Not quite. It was the late night.");
    pick(3);
    expect(text("guess", ".verdict")).toBe("Spot on. You know yourself.");
    expect(chapter("guess")?.classList.contains("answered")).toBe(true);
  });

  it("keeps IPK blurred until tapped, and off the poster until chosen", () => {
    open(storyOf(student("raka")));
    const vault = chapter("sks")?.querySelector<HTMLElement>(".vault");
    expect(vault?.classList.contains("shown")).toBe(false);
    expect(text("sks", ".hint")).toBe("Tap to show");
    vault?.click();
    expect(vault?.classList.contains("shown")).toBe(true);
    expect(text("sks", ".hint")).toBe("Tap to hide");

    const onPoster = (part: string) => chapter("share")?.querySelector<HTMLElement>(`.poster .pg [data-part="${part}"]`);
    expect(onPoster("ipk")?.hidden).toBe(true);
    expect(onPoster("tasks")?.hidden).toBe(false);
    chapter("share")?.querySelector<HTMLElement>('[data-pick="ipk"]')?.click();
    expect(onPoster("ipk")?.hidden).toBe(false);
    expect(onPoster("ipk")?.textContent).toBe("3.71IPK");
    chapter("share")?.querySelector<HTMLElement>('[data-pick="tasks"]')?.click();
    expect(onPoster("tasks")?.hidden).toBe(true);
  });

  it("leaves attendance off the poster when it isn't a number to show off", () => {
    open(storyOf(student("dito")));
    expect(chapter("share")?.querySelector('[data-pick="attendance"]')?.getAttribute("aria-pressed")).toBe("false");
    player?.remove();
    open(storyOf(student("raka")));
    expect(chapter("share")?.querySelector('[data-pick="attendance"]')?.getAttribute("aria-pressed")).toBe("true");
  });

  it("opens the pack on a tap", () => {
    open(storyOf(student("raka")), undefined, {});
    expect(chapter("type")?.classList.contains("opened")).toBe(false);
    chapter("type")?.querySelector<HTMLElement>(".pack")?.click();
    expect(chapter("type")?.classList.contains("opened")).toBe(true);
  });
});

describe("what the page asks of its host", () => {
  it("hands sharing, saving and closing to the host", () => {
    const host = { close: vi.fn(), share: vi.fn(), savePicture: vi.fn() };
    const opened = open(storyOf(student("raka")), host);
    opened.go("months");
    root.querySelector<HTMLElement>(".shareb")?.click();
    expect(host.share).toHaveBeenLastCalledWith("months");
    opened.go("share");
    chapter("share")?.querySelector<HTMLElement>('[data-act="share"]')?.click();
    expect(host.share).toHaveBeenLastCalledWith("share");
    chapter("share")?.querySelector<HTMLElement>('[data-act="save"]')?.click();
    expect(host.savePicture).toHaveBeenCalledTimes(1);
    root.querySelector<HTMLElement>('[data-act="close"]')?.click();
    key("Escape");
    expect(host.close).toHaveBeenCalledTimes(2);
    expect(root.querySelector(".toast")?.classList.contains("on")).toBe(false);
  });

  it("keeps its keys to itself: one pressed in another part of the window (a search box over the story) is that part's", () => {
    const host = { close: vi.fn() };
    const opened = open(storyOf(student("raka")), host);
    const box = document.body.appendChild(document.createElement("input"));
    const press = (from: Element, name: string) => {
      const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
      from.dispatchEvent(event);
      return event;
    };
    expect(press(box, " ").defaultPrevented).toBe(false);
    press(box, "ArrowDown");
    press(box, "Escape");
    expect(opened.current()).toBe("cover");
    expect(host.close).not.toHaveBeenCalled();
    // From inside the page, and from nowhere in particular (the phone's web view), they are the page's.
    press(root, "ArrowDown");
    expect(opened.current()).not.toBe("cover");
    opened.go("cover");
    press(document.body, "ArrowDown");
    expect(opened.current()).not.toBe("cover");
    press(document.body, "Escape");
    expect(host.close).toHaveBeenCalledTimes(1);
  });

  it("leaves Space to a button it is pressed on, and shortcuts to the window", () => {
    const opened = open(storyOf(student("raka")), { close: vi.fn() });
    const press = (from: Element, init: KeyboardEventInit) => {
      const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
      from.dispatchEvent(event);
      return event;
    };
    const close = root.querySelector<HTMLElement>('[data-act="close"]');
    expect(close).not.toBeNull();
    // Space on the close button is the button's (the browser presses it): the chapter doesn't turn under it.
    expect(press(close as HTMLElement, { key: " " }).defaultPrevented).toBe(false);
    expect(opened.current()).toBe("cover");
    // ⌘, Ctrl or Alt with an arrow is somebody's shortcut.
    for (const held of [{ metaKey: true }, { ctrlKey: true }, { altKey: true }])
      expect(press(root, { key: "ArrowDown", ...held }).defaultPrevented).toBe(false);
    expect(opened.current()).toBe("cover");
    // On the card itself, Space still turns the chapter.
    press(root, { key: " " });
    expect(opened.current()).not.toBe("cover");
  });

  it("says nothing was shared when there is no host, and offers no way to close", () => {
    const opened = open(storyOf(student("raka")));
    expect(root.querySelector('[data-act="close"]')).toBeNull();
    opened.go("share");
    chapter("share")?.querySelector<HTMLElement>('[data-act="save"]')?.click();
    expect(root.querySelector(".toast")?.classList.contains("on")).toBe(true);
    expect(root.querySelector(".toast")?.textContent).toBe("Sharing isn’t ready yet.");
  });
});

describe("inside another page", () => {
  it("is a named group, not a second main part of the window", () => {
    open(storyOf(student("raka")));
    expect(root.querySelector("main")).toBeNull();
    const stage = root.querySelector(".stage");
    expect([stage?.getAttribute("role"), stage?.getAttribute("aria-roledescription"), stage?.getAttribute("aria-label")]).toEqual([
      "group",
      "carousel",
      "Kilas ’26",
    ]);
  });

  it("sets its own text, so the page around it can't resize a row or the picture that is shared", () => {
    const css = readFileSync(path.resolve(import.meta.dirname, "../../src/recap/page.css"), "utf8");
    const base = css.match(/\n\.recap \{([\s\S]*?)\n {2}\*,/)?.[1] ?? "";
    expect(base).toMatch(/font: 400 16px \/ normal var\(--recap-font\);/);
    for (const line of ["letter-spacing: normal;", "text-rendering: auto;"]) expect(base).toContain(line);
    // And what the app's base styles would otherwise decide for its buttons, pictures and boxes.
    const rule = (selector: string, from = css) => from.match(new RegExp(`\\n {2}${selector} \\{([^}]*)\\}`))?.[1] ?? "";
    expect(rule("button")).toContain("letter-spacing: normal;");
    expect(rule("svg,\\s+img")).toContain("vertical-align: baseline;");
    expect(rule("\\*,\\s+\\*::before,\\s+\\*::after")).toContain("box-sizing: border-box;");
    const cover = rule("\\.cover-t", readFileSync(path.resolve(import.meta.dirname, "../../src/recap/chapters/chapters.css"), "utf8"));
    for (const line of ["font-size: 32px;", "font-weight: 700;"]) expect(cover).toContain(line);
  });

  it("keeps what can't be seen out of the keyboard's way: an answer behind its teaser, and the foot faded with it", () => {
    const css = readFileSync(path.resolve(import.meta.dirname, "../../src/recap/page.css"), "utf8");
    const rule = (selector: string) => css.match(new RegExp(`\\n {2}${selector} \\{([^}]*)\\}`))?.[1] ?? "";
    expect(rule("\\.body")).toContain("visibility: hidden;");
    // Shown at once with the answer: only the opacity fades.
    expect(rule("\\.body")).toContain("transition: opacity 0.35s ease;");
    expect(rule("\\.slide\\.go \\.body")).toContain("visibility: visible;");
    expect(rule("\\.stage\\.teasing \\.foot")).toContain("visibility: hidden;");
    expect(rule("\\.foot")).not.toContain("visibility");
  });

  it("sways the type card only while that card is the chapter on show", () => {
    let asked = 0;
    const waiting = new Map<number, FrameRequestCallback>();
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((run) => {
      waiting.set(++asked, run);
      return asked;
    });
    const cancelled: number[] = [];
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation((id) => void cancelled.push(id));
    /** Frames go by, long after anything that only counts up has finished. */
    let now = 1e7;
    const frames = (count: number) => {
      for (let i = 0; i < count; i++) {
        const due = [...waiting.values()];
        waiting.clear();
        now += 1000;
        for (const run of due) run(now);
      }
    };
    const opened = open(storyOf(student("raka")), undefined, { still: false });
    // The cover counts nothing and sways nothing.
    expect(asked).toBe(0);
    opened.go("type");
    frames(20);
    // On its card the sway asks for the next frame, every frame.
    expect(waiting.size).toBe(1);
    opened.go("cover");
    frames(20);
    expect(waiting.size).toBe(0);
    // Back on the card it starts again, once.
    opened.go("type");
    frames(20);
    expect(waiting.size).toBe(1);
    const last = [...waiting.keys()][0];
    opened.remove();
    expect(cancelled).toContain(last);
  });
});

describe("taking the page away", () => {
  it("removes every listener it added, and what it put in its element", () => {
    const added: string[] = [];
    const removed: string[] = [];
    vi.spyOn(window, "addEventListener").mockImplementation((type) => void added.push(type));
    vi.spyOn(window, "removeEventListener").mockImplementation((type) => void removed.push(type));
    root = document.body.appendChild(document.createElement("div"));
    const unmount = mountRecap(root, storyOf(student("raka")));
    expect(added.length).toBeGreaterThan(0);
    expect(root.children.length).toBeGreaterThan(0);
    unmount();
    expect(removed.sort()).toEqual(added.sort());
    expect(root.children).toHaveLength(0);
    expect(root.className).toBe("");
    expect(root.getAttribute("style") ?? "").toBe("");
  });

  it("stops answering the keys and the host", () => {
    vi.useFakeTimers();
    const host = { close: vi.fn(), share: vi.fn() };
    const opened = open(storyOf(student("raka")), host, {});
    opened.remove();
    key("ArrowDown");
    key("Escape");
    vi.advanceTimersByTime(10_000);
    expect(host.close).not.toHaveBeenCalled();
    expect(root.children).toHaveLength(0);
  });
});

describe("fitting a phone's screen", () => {
  /** The page in an element of this size (the pretend browser lays nothing out, so the size is given). */
  function sized(width: number, height: number) {
    root = document.body.appendChild(document.createElement("div"));
    Object.defineProperty(root, "clientWidth", { value: width });
    Object.defineProperty(root, "clientHeight", { value: height });
    player = openRecap(root, storyOf(student("raka")), {}, { still: true });
    return { scale: Number(root.style.getPropertyValue("--s")), card: Number.parseFloat(root.style.getPropertyValue("--sh")) };
  }

  it("fills the width, the card as tall as the screen", () => {
    expect(sized(400, 712)).toEqual({ scale: 1, card: 712 });
    expect(sized(360, 760)).toMatchObject({ scale: 0.9 });
    expect(sized(412, 846).card).toBeCloseTo(846 / 1.03, 0);
    expect(root.classList.contains("phone")).toBe(true);
  });

  it("a short screen gets the shorter card, never under 640", () => {
    expect(sized(400, 640)).toEqual({ scale: 1, card: 640 });
  });

  it("a screen squatter than the shortest card shows it whole, scaled to its height", () => {
    const { scale, card } = sized(360, 568);
    expect(card).toBe(640);
    expect(scale).toBeCloseTo(568 / 640, 4);
    expect(400 * scale).toBeLessThanOrEqual(360);
    expect(card * scale).toBeLessThanOrEqual(568 + 0.01);
  });

  it("the cover's strip of covers moves out of the words' way on a shorter card", () => {
    sized(400, 640);
    const strip = root.querySelector<HTMLElement>(".slide[data-id=cover] .strip");
    expect(strip?.style.top).toBe("64px");
    expect(strip?.style.transform).toBe("rotate(-7deg) scale(0.800)");
  });
});
