// Kilas from what the app keeps: turns the saved datasets (Edunex's Tasks, SIX's courses of the Term, the Student's
// record) into the story the page tells (src/recap/story.ts). Pure, and the same on the phone and the desktop: the
// numbers are src/core/recap.ts's, this only gathers what goes into them and what the page shows beside them.
import type { RecapStory } from "../recap/story";
import { COURSE_PALETTE, type PaletteId } from "./course-colors";
import { type Course, isLetterGrade, type Task } from "./models";
import { passedSks, type StudentRecord } from "./planner";
import { type Recap, type RecapInput, recap } from "./recap";
import type { TermCourseBase } from "./term-courses";

/** What the story is made from: each as the app has it now, undefined while it has none. */
export interface RecapSources {
  now: number;
  /** Someone is signed in to Edunex or SIX. */
  signedIn: boolean;
  /** SIX's Term code, as the app says it (src/core/term-courses.ts `termOf`). */
  term: string | undefined;
  /** The Term's courses as the Student sees them (`termCourses`), each with its color's name when it has one. */
  courses: readonly (Pick<TermCourseBase, "code" | "name" | "sks" | "attendance" | "edunex" | "inSix"> & { colorId?: PaletteId })[] | undefined;
  /** SIX's list of the Term's courses may be missing one (`sixListIncomplete`): their SKS aren't the Term's whole load. */
  coursesIncomplete?: boolean;
  /** Edunex's courses ("edunex.courses"): which Term each Edunex course page belongs to. */
  edunex: readonly Course[] | undefined;
  /** "edunex.tasks". */
  tasks: readonly Task[] | undefined;
  /** "edunex.materials": by course code. */
  materials: Readonly<Record<string, readonly unknown[]>> | undefined;
  /** SIX's own record, without the Student's what-ifs. */
  record: StudentRecord | undefined;
  /** The Student's first name. */
  name: string | undefined;
  /** "Sembunyikan nilai" is on: the story carries no IPK. */
  gradesHidden: boolean;
}

/**
 * The story, or why there is none: nobody signed in, nothing read yet (the Term or its courses), or a Term with
 * too little behind it to tell (only the cover, the type and the share card would be left).
 */
export type RecapStoryResult = { kind: "story"; story: RecapStory } | { kind: "none"; why: "signed-out" | "not-synced" | "nothing" };

/** The chapters every Student gets, whatever happened: a story of only these says nothing. */
const ALWAYS = new Set<string>(["cover", "type", "share"]);

/** Whether the numbers leave something to tell. */
export const recapTells = (facts: Pick<Recap, "chapters">): boolean => facts.chapters.some((chapter) => !ALWAYS.has(chapter));

/** A grade SIX counts as passed: any letter but E (a D too, whatever the Student's program asks: SIX's count has it). */
const passes = (grade: string | null): boolean => isLetterGrade(grade) && grade !== "E";

/**
 * The SKS passed before this Term, what the Term adds once passed, and what graduation needs: the three the
 * calculator asks for (`RecapInput.sksPassed`, `sksNew`, `graduationSks`).
 *
 * Before the Term's grades are in, "before" is SIX's passed figure and "added" is every course of the Term still
 * without a grade (one passed before adds none). Once a grade is in, SIX's figure already counts that course: it is
 * taken out of "before" and stays in "added", so the story says the same on both days. Which courses SIX's figure
 * counts is read from the page the figure came from (its graduation progress; without it the figure is the app's own
 * sum of the transcript, so from the transcript). A failed course adds none. Null where the saved data can't tell: no
 * passed figure, no Term, a record that is of another Term than the story (`storyTerm`) or has none of the Term's
 * courses yet (its "passed" may already count them), a course of the Term whose SKS can't be read, or a course the transcript shows passed this Term that the
 * progress page doesn't list.
 */
export function recapSks(
  record: StudentRecord | undefined,
  storyTerm: string | undefined = record?.term ?? undefined,
): { passed: number | null; added: number | null; target: number | null } {
  const target = record?.curriculum?.graduationSks ?? null;
  const total = record ? passedSks(record) : null;
  const term = record?.term ?? null;
  if (!record || total === null || term === null || term !== storyTerm || !record.thisTerm.length) return { passed: null, added: null, target };

  const passedEarlier = new Set(
    (record.transcript?.terms ?? []).filter((t) => t.term !== term).flatMap((t) => t.courses.filter((c) => passes(c.grade)).map((c) => c.code)),
  );
  // A course of the Term the record left out (its SKS can't be read): what the Term adds would be short by it.
  const counted = new Set(record.thisTerm.map((c) => c.code));
  const leftOut = (record.transcript?.terms.find((t) => t.term === term)?.courses ?? []).some(
    (c) => !counted.has(c.code) && record.unread.some((u) => u.code === c.code) && !passedEarlier.has(c.code) && !record.exempt.has(c.code),
  );
  if (leftOut) return { passed: null, added: null, target };
  const rows = record.progress ? record.progress.stages.flatMap((stage) => stage.semesters.flatMap((s) => s.courses)) : null;
  // Already in SIX's passed figure, and still to come.
  let landed = 0;
  let coming = 0;
  for (const course of record.thisTerm) {
    if (passedEarlier.has(course.code) || record.exempt.has(course.code)) continue;
    const row = rows?.find((r) => r.code === course.code);
    const inFigure = rows ? row?.term === term && row.status === "graded" && passes(row.grade) : passes(course.grade);
    if (inFigure) landed += course.sks;
    // Passed on the transcript, on a progress page that doesn't list the course: in SIX's figure or not, nobody can say.
    else if (rows && !row && passes(course.grade)) return { passed: null, added: null, target };
    else if (course.grade !== "E" && !(row?.term === term && row.status === "graded" && row.grade === "E")) coming += course.sks;
  }
  if (landed > total) return { passed: null, added: null, target };
  return { passed: total - landed, added: landed + coming, target };
}

/**
 * This Term's Tasks. Edunex keeps earlier Terms' course pages too (a course taken again has one per Term): a Task
 * counts when the page it sits on is this Term's.
 */
export function termTasks({ term, edunex, tasks }: Pick<RecapSources, "term" | "edunex" | "tasks">): Task[] {
  const pages = termPages(term, edunex);
  return (tasks ?? []).filter((task) => pages.has(task.courseId));
}

const termPages = (term: string | undefined, edunex: readonly Course[] | undefined) =>
  new Set((edunex ?? []).filter((c) => c.term === term).flatMap((c) => [c.edunex.courseId, ...c.edunex.relatedCourseIds]));

/** When the Term's first Task was posted (else opened, else due): how old the Term is, where ITB's calendar doesn't say. */
export function firstTaskAt(tasks: readonly Pick<Task, "postedAt" | "opensAt" | "dueAt">[]): number | null {
  const times = tasks.flatMap((task) => task.postedAt ?? task.opensAt ?? task.dueAt ?? []);
  return times.length ? Math.min(...times) : null;
}

/** A story a screen already shows, once grades are hidden: the same story without its IPK (itself when it has none). */
export const withoutGrades = (story: RecapStory): RecapStory => (story.ipk === null ? story : { ...story, ipk: null });

/** The Term's courses, once each. Its own first: an earlier Term's page of a course taken again never stands in for this Term's. */
function ownCourses(sources: RecapSources): NonNullable<RecapSources["courses"]> | null {
  const { term, courses } = sources;
  if (!term || !courses) return null;
  const pages = termPages(term, sources.edunex);
  return courses.filter((c) => c.inSix || !c.edunex || pages.has(c.edunex.courseId)).filter((c, i, all) => all.findIndex((o) => o.code === c.code) === i);
}

/** What goes into the calculator, from the same sources: apart so a test can read it. Null while the Term or its courses aren't known. */
export function recapInput(sources: RecapSources): RecapInput | null {
  const { term } = sources;
  const mine = ownCourses(sources);
  if (!term || !mine) return null;
  const sks = recapSks(sources.record, term);
  return {
    term,
    now: sources.now,
    courses: mine.map((c) => ({ code: c.code, sks: c.sks, attendance: c.attendance })),
    ...(sources.coursesIncomplete ? { coursesIncomplete: true } : {}),
    tasks: termTasks(sources),
    sksPassed: sks.passed,
    graduationSks: sks.target,
    sksNew: sks.added,
  };
}

export function recapStory(sources: RecapSources): RecapStoryResult {
  if (!sources.signedIn) return { kind: "none", why: "signed-out" };
  const input = recapInput(sources);
  const mine = ownCourses(sources);
  if (!input || !mine) return { kind: "none", why: "not-synced" };
  const facts = recap(input);
  if (!recapTells(facts)) return { kind: "none", why: "nothing" };
  const ipk = sources.record?.transcript?.ipk;
  return {
    kind: "story",
    story: {
      name: sources.name ?? "",
      facts,
      courses: input.courses.map(({ code }) => {
        // The same row the numbers came from: its name and colour, not an earlier Term's page of the same code.
        const course = mine.find((c) => c.code === code);
        const hue = COURSE_PALETTE.find((color) => color.id === course?.colorId)?.hue;
        const materials = sources.materials?.[code]?.length;
        return { code, name: course?.name ?? code, ...(materials === undefined ? {} : { materials }), ...(hue === undefined ? {} : { hue }) };
      }),
      // The IPK as Nilai shows it (SIX's, else the app's own), and none at all while grades are hidden.
      ipk: sources.gradesHidden || !ipk ? null : (ipk.six ?? ipk.computed),
    },
  };
}
