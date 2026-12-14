// Every line Kilas shows, in English: each one a plain function of the facts, so it can be read and tested without
// a screen. "SKS" and "IPK" stay as they are. A Line is a sentence whose strong parts (a course code, a count) are
// marked, for the page to set in bold.
import type { DayPart, Recap, RecapBadge, RecapType } from "../core/recap";
import { DAY_PARTS, RECAP_TYPES } from "../core/recap-names";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export type Line = readonly (string | { readonly b: string })[];
export const b = (text: string | number) => ({ b: String(text) });
/** A line as plain text. */
export const plain = (line: Line): string => line.map((part) => (typeof part === "string" ? part : part.b)).join("");

/** "task" or "tasks": the word alone, and with its count ("1 task", "3 tasks"). */
export const word = (n: number, one: string) => (n === 1 ? one : `${one}s`);
export const count = (n: number, one: string) => `${n} ${word(n, one)}`;
const p2 = (n: number) => String(n).padStart(2, "0");
export const clock = (hour: number, minute: number) => `${p2(hour)}:${p2(minute)}`;

const PART = ["Morning", "Afternoon", "Evening", "Late night"] as const;
// The hours of each part come from the calculator, so the words can't drift from what was counted.
const PART_HOURS = DAY_PARTS.map(([from, to]) => `${p2(from)}–${p2(to)}`);
const PART_RANGE = DAY_PARTS.map(([from, to]) => [clock(from, 0), clock(to, 0)] as const);
const MONTH = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTH_LONG = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/**
 * "2 days / 13 hours", "2 hours / 14 min", "47 / minutes": the usual gap before a deadline, as two poster lines.
 * Less than a minute is "Under a / minute": never a whole minute that wasn't there.
 */
export function gapLines(ms: number): [string, string] {
  const d = Math.floor(ms / DAY);
  const h = Math.floor((ms % DAY) / HOUR);
  const m = Math.floor((ms % HOUR) / MINUTE);
  if (d >= 1) return h ? [count(d, "day"), count(h, "hour")] : [String(d), word(d, "day")];
  if (h >= 1) return m ? [count(h, "hour"), `${m} min`] : [String(h), word(h, "hour")];
  return m < 1 ? ["Under a", "minute"] : [String(m), word(m, "minute")];
}

const TYPE_NAME: Record<RecapType, string> = {
  night: "The Midnight Sprinter",
  racer: "The Deadline Racer",
  early: "The Early Finisher",
  regular: "The Regular",
  steady: "The Finisher",
  "own-pace": "The Own-Pacer",
};

/** A badge's coin: the big figure, the small word under it, and the line below the coin. */
export function badge(badge: RecapBadge): { big: string; small: string; label: string } {
  switch (badge.kind) {
    case "allOnTime":
      return { big: `${badge.count}/${badge.count}`, small: "on time", label: "Not one task was late" };
    case "closeCall": {
      const seconds = Math.floor(badge.leadMs / 1000);
      if (badge.leadMs < MINUTE) return { big: `0:${p2(seconds)}`, small: "to spare", label: `Made it with ${count(seconds, "second")} left` };
      const minutes = Math.floor(badge.leadMs / MINUTE);
      return { big: `${minutes}:${p2(seconds % 60)}`, small: "to spare", label: `Made it with ${count(minutes, "minute")} left` };
    }
    case "neverMissed":
      return badge.courses.length === 1
        ? { big: "100%", small: badge.courses[0], label: `Never missed ${badge.courses[0]}` }
        : { big: "100%", small: `${badge.courses.length} courses`, label: `Never missed a class in ${badge.courses.length} courses` };
    case "firstSks":
      return { big: String(badge.sks), small: "SKS", label: "Your first SKS at ITB" };
    case "graduationSks":
      // This Term's SKS are counted before their grades are in, so the words don't call them passed yet.
      return { big: String(badge.sks), small: "SKS", label: "On track for enough SKS to graduate" };
    case "sksMark":
      return { big: String(badge.mark), small: "SKS", label: `On track to pass ${badge.mark} SKS` };
    case "early":
      return { big: count(badge.days, "day"), small: "early", label: "Usually done well before the deadline" };
    case "lateNight":
      return { big: `${badge.count}×`, small: "late night", label: `${count(badge.count, "task")} went in after 22:00` };
    case "busyMonth":
      return { big: String(badge.count), small: MONTH_LONG[badge.month - 1], label: `${count(badge.count, "task")} in a single month` };
    case "nearlyAlways":
      return { big: `${badge.percent}%`, small: "present", label: "Hardly missed a class" };
  }
}

export const say = {
  /** "Kilas ’26", from the Term's year. */
  brand: (term: string) => `Kilas ’${term.slice(2, 4)}`,
  /** "Odd 2026/27", from SIX's Term code "2026-1". */
  term(term: string): string {
    const year = Number(term.slice(0, 4));
    const years = `${year}/${String(year + 1).slice(2)}`;
    const half = { "1": "Odd", "2": "Even", "3": "Short" }[term.slice(5)];
    return half ? `${half} ${years}` : years;
  },
  app: "Edunex Plus",
  partner: "Ganesa Space",

  foot: {
    start: "Start",
    next: "Next",
    share: "Share this story",
    close: "Close",
    previous: "Previous",
    keys: "↑ ↓ or scroll to move",
  },

  cover: {
    /** Names only where the story came from: `edunex` for its Tasks, `six` for its attendance or SKS. */
    hello: (name: string, edunex: boolean, six: boolean) =>
      `${name.trim() ? `Hi, ${name.trim()}. ` : ""}Here’s your semester, summed up from ${edunex && six ? "Edunex and SIX" : six ? "SIX" : "Edunex"}.`,
  },

  tasks: {
    tease: (handedIn: number) =>
      handedIn >= 30 ? "You’ve been busy this semester." : handedIn >= 10 ? "There was always something to do." : "Not many tasks this semester.",
    teaseSub: (handedIn: number) => (handedIn >= 10 ? "We kept count." : "We counted them anyway."),
    lead: "This semester you handed in",
    unit: "tasks",
    across(perCourse: Recap["perCourse"]): Line {
      const [first, second] = perCourse;
      if (!second) return ["All of them for ", b(first.code), "."];
      const courses = perCourse.length;
      if (second.count === first.count)
        return [`Across ${courses} courses. `, b(first.code), " and ", b(second.code), ` tied at ${count(first.count, "task")}.`];
      return [`Across ${courses} courses. Most came from `, b(first.code), `: ${count(first.count, "task")}.`];
    },
  },

  top: {
    tease: "Your number one course…",
    lead: "The course that kept you busiest",
    tasks: "Tasks",
    materials: "Materials",
    present: "Present",
    next: "Followed by",
    tasksOf: (n: number) => count(n, "task"),
  },

  months: {
    lead: "What took most of your time, month by month",
    quiet: "quiet",
    /** 1 to 12. */
    name: (month: number) => MONTH[month - 1],
    /** After the course's code, when others asked as much that month: "+2". */
    others: (tied: number) => `+${tied}`,
    tasksOf: (n: number, tied = 0) => (tied ? `${count(n, "task")} each` : count(n, "task")),
  },

  habit: {
    tease: "Early bird, or last minute?",
    teaseSub: "The data can’t lie.",
    lead: "Your work usually went in",
    tail: "before the deadline.",
    deadline: "Deadline",
    late: "late",
    /** The left end of the scale: "7 days", or "30+ days" when an answer went in earlier than the scale reaches. */
    scale: (days: number, beyond: boolean) => `${days}${beyond ? "+" : ""} days`,
    hour: "1 hour",
    day: "1 day",
    /** Under the dots: what they are, and where most of them sit. */
    note(median: number, closestLead: number, late: number, mostEarly: boolean): string {
      // "Most" is said of all the dots, the late ones too: `mostEarly` is whether over half of them were two days early.
      const base =
        median >= 48 * HOUR && mostEarly
          ? "One dot, one task. Most were done well before the line."
          : median >= 6 * HOUR && !late
            ? "One dot, one task. Not too early, not too close."
            : closestLead < 10 * MINUTE
              ? "One dot, one task. The closest one nearly touched the line."
              : "One dot, one task. The further right, the closer the call.";
      return late ? `${base} ${late} of them crossed it.` : base;
    },
  },

  guess: {
    lead: "Take a guess",
    question: "When did you hand in most often?",
    part: (part: DayPart) => PART[part],
    hours: (part: DayPart) => PART_HOURS[part],
    right: "Spot on. You know yourself.",
    wrong: (part: DayPart) => `Not quite. It was the ${PART[part].toLowerCase()}.`,
    /** The middle of the dial: the one hour that stands out, or the part of the day. */
    big: (hours: Recap["hours"]) => (hours.clearPeak ? clock(hours.peak, 0) : PART_HOURS[hours.part]),
    cap: "most often",
    ring: (part: DayPart) => ["a true early riser", "team broad daylight", "team after dusk", "a true night owl"][part],
    /** Counted over the answers whose time is known, and said so when that isn't every Task handed in. */
    note(hours: Recap["hours"], handedIn: number): string {
      const [from, to] = PART_RANGE[hours.part];
      const timed = hours.byHour.reduce((sum, n) => sum + n, 0);
      const of = timed < handedIn ? `the ${timed} tasks with a time` : `your ${handedIn} tasks`;
      return `${hours.byPart[hours.part]} of ${of} went in between ${from} and ${to}.`;
    },
  },

  close: {
    /**
     * "All on time", and "N of the M you handed in", only when those are all of them. `handedIn` also counts answers that
     * can't be on time or late (a Task with no deadline, an answer with no time): with any of those, only the two counts
     * are said. Never "your M tasks": a Task not handed in (a group's, one not due yet) is the Student's too.
     */
    tease(onTime: number, late: number, missed: number, handedIn: number): string {
      const every = onTime + late === handedIn;
      if (!late) return every && !missed ? `${count(onTime, "task")}, all on time.` : `${count(onTime, "task")} went in on time.`;
      if (!every) return `${count(onTime, "task")} went in on time, ${late} late.`;
      return `${onTime} of the ${handedIn} tasks you handed in went in on time.`;
    },
    teaseSub: (lead: number, late: number) =>
      lead >= HOUR ? "Even the closest one was safe." : late ? "And this one nearly joined the late ones…" : "But one was really close…",
    lead: "Your closest call went in at",
    /** Under the ring: what the figure in it counts. */
    left: (lead: number) =>
      lead < MINUTE ? `${word(Math.floor(lead / 1000), "second")} left` : lead < HOUR ? `${word(Math.floor(lead / MINUTE), "minute")} left` : "hours left",
    closed: (code: string, hour: number, minute: number) => `${code} · closed at ${clock(hour, minute)}`,
    note: (lead: number) =>
      lead < MINUTE
        ? "It made it. You can breathe now."
        : lead < HOUR
          ? "Still made it. Close, but made it."
          : `Even your closest call had ${lead % HOUR ? "over " : ""}${count(Math.floor(lead / HOUR), "hour")} to spare.`,
  },

  attendance: {
    tease: (percent: number) => (percent >= 90 ? "And you actually showed up." : "About showing up to class…"),
    teaseSub: (percent: number) =>
      percent === 100
        ? "Every single time."
        : percent >= 90
          ? "Nearly every time."
          : percent >= 75
            ? "More often than not."
            : "One class was clearly your favourite.",
    lead: "Your attendance this semester",
    sticker: "present",
    /** The big sentence: the whole count, or the best course when the whole isn't one to lead with. */
    headline(att: Recap["attendance"]): Line {
      const { attended, held, best, percent } = att;
      if ((percent ?? 0) >= 75 || !best) return ["Present at ", b(attended), " of ", b(held), " sessions."];
      return ["Most present in ", b(best.code), ": ", b(best.attended), " of ", b(best.held), "."];
    },
    note(att: Recap["attendance"]): Line {
      const { attended, held, best, perfect, percent } = att;
      if ((percent ?? 0) < 75) return [`In all, you were at ${attended} of ${held} sessions.`];
      if (perfect.length === 1) return ["You never missed ", b(perfect[0]), "."];
      if (perfect.length > 1) return ["You never missed a class in ", b(`${perfect.length} courses`), "."];
      return best ? ["Most present in ", b(best.code), `: ${best.attended} of ${best.held} sessions.`] : [];
    },
  },

  badges: {
    tease: "Some things are worth celebrating.",
    teaseSub: "*clink, clink*",
    lead: "This semester’s badges",
    /** Two to four badges. */
    headline: (n: number) => `${["Two", "Three", "Four"][n - 2] ?? n}, and all yours.`,
  },

  sks: {
    tease: (sks: Recap["sks"]) =>
      sks.passed === 0 ? "Your journey has just begun." : (sks.left ?? 0) <= sks.now ? "Graduation is in sight." : "Graduation is getting closer.",
    teaseSub: "Let’s measure it.",
    lead: "This semester you took",
    unit: "SKS",
    rest: (left: number) => (left ? `${left} to go` : "All done"),
    restSub: (left: number) => (left ? "until graduation, after this semester" : "enough SKS to graduate after this semester"),
    graduation: (target: number) => `${target} · Graduation`,
    /** What this Term adds, of the SKS taken: fewer when a course is taken again. */
    now: (added: number, taken: number) => (added === taken ? `+${added} under way` : `+${added} new under way`),
    done: (passed: number) => `${passed} SKS passed`,
    ipk: "IPK",
    ipkValue: (ipk: number) => ipk.toFixed(2),
    show: "Tap to show",
    hide: "Tap to hide",
    private: "Grades are yours alone. Never shared unless you choose to.",
  },

  type: {
    packLead: "One more thing. There’s a card for you.",
    tear: "✂ tear here",
    inside: "1 card inside",
    packHint: "Tap the pack to open it",
    lead: "This semester you were…",
    number: (type: RecapType) => `Type ${RECAP_TYPES.indexOf(type) + 1} of ${RECAP_TYPES.length}`,
    name: (type: RecapType) => TYPE_NAME[type],
    /** One line under the name. The night type's says "always across the line" only when every Task went in on time: none late, none missed, none without a time. */
    about(type: RecapType, notOnTime: number): string {
      switch (type) {
        case "night":
          return notOnTime ? "Fastest when campus is asleep." : "Fastest when campus is asleep, and always across the line.";
        case "racer":
          return "A deadline isn’t a threat. It’s the starting gun.";
        case "early":
          return "Done first, relaxed after.";
        case "regular":
          return "Your seat in class was almost never empty.";
        case "steady":
          return "No fuss, nothing late. All of it done.";
        case "own-pace":
          return "Not one to follow the crowd. You keep your own pace.";
      }
    },
    cardHint: "Move the card around",
    /** The three small facts at the foot of the card. */
    trait: {
      hour: "go-to hour",
      part: "your go-to",
      onTime: "on time",
      attendance: "attendance",
      tasks: (n: number) => word(n, "task"),
      sks: "SKS",
      courses: (n: number) => word(n, "course"),
    },
  },

  share: {
    bye: "That was your semester.",
    lead: "Choose what you share.",
    save: "Save image",
    share: "Share",
    /** Shown when the window or phone app around the page gave it no way to share. */
    nothing: "Sharing isn’t ready yet.",
    /** What can go on the picture: the name of its switch, and the caption under its figure. */
    pick: { type: "Type", tasks: "Tasks", sks: "SKS", attendance: "Attendance", ipk: "IPK" },
    caption: { tasks: "tasks handed in", sks: "SKS this semester", attendance: "attendance", ipk: "IPK" },
    /** Under the count of Tasks: "1 task handed in". */
    tasksCaption: (n: number) => `${word(n, "task")} handed in`,
  },
} as const;
