// Kilas from what the app keeps (src/core/recap-story.ts): which Tasks and courses are this Term's, the SKS before and
// after the Term's grades land, the IPK behind "Sembunyikan nilai", and when there is no story. Every Student here is
// made up.
import { describe, expect, it } from "vitest";
import type { Course, Progress, ProgressCourse, Task, Transcript, TranscriptCourse } from "../../src/core/models";
import { type StudentRecord, studentRecord } from "../../src/core/planner";
import { type RecapSources, recapInput, recapSks, recapStory, recapTells } from "../../src/core/recap-story";
import { aTask } from "../kit/tasks";

const at = (wib: string) => Date.parse(`${wib}:00+07:00`);
const NOW = at("2026-12-14T09:00");
const TERM = "2026-1";
const DAY = 24 * 3_600_000;

const index = (six: number | null = null) => ({ six, sixSks: null, computed: six, points: 0, sks: 0, agrees: true });
const row = (code: string, sks: number, grade: string | null, more: Partial<TranscriptCourse> = {}): TranscriptCourse => ({
  code,
  curriculumYear: 2024,
  name: `Kuliah ${code}`,
  sks,
  grade,
  curriculumSemester: null,
  onTranscript: true,
  standing: grade === null ? "pending" : "counted",
  attempt: 1,
  ...more,
});
const transcript = (terms: Record<string, TranscriptCourse[]>, ipk: number | null = 3.42): Transcript => ({
  terms: Object.entries(terms).map(([term, courses]) => ({ term, courses, sks: null, ip: index() })),
  sksTaken: null,
  ipk: index(ipk),
});
const placed = (code: string, sks: number, status: ProgressCourse["status"], grade: string | null, term: string | null): ProgressCourse => ({
  code,
  curriculumYear: 2024,
  name: `Kuliah ${code}`,
  kind: "required",
  kindCode: "W",
  sks,
  status,
  grade,
  term,
  note: null,
});
const progress = (sksPassed: number | null, courses: ProgressCourse[]): Progress => ({
  entryTerm: "2025-1",
  ipk: null,
  sksPassed,
  sksIncomplete: null,
  sksByKind: [],
  stages: [{ name: "Tahap Sarjana", ip: index(), sksPassed: null, semesters: [{ semester: 3, courses }] }],
});
const recordOf = (t: Transcript, p?: Progress): StudentRecord => studentRecord({ transcript: t, progress: p, term: TERM });

/** A second-year Student: 36 SKS passed in two Terms, three courses (3 + 3 + 2 SKS) this Term. */
const EARLIER = { "2025-1": [row("MA1101", 4, "A"), row("FI1101", 4, "B"), row("KU1001", 10, "AB")], "2025-2": [row("MA1201", 18, "B")] };
const earlierRows = [
  placed("MA1101", 4, "graded", "A", "2025-1"),
  placed("FI1101", 4, "graded", "B", "2025-1"),
  placed("KU1001", 10, "graded", "AB", "2025-1"),
  placed("MA1201", 18, "graded", "B", "2025-2"),
];

describe("the SKS before the Term and what it adds", () => {
  it("before any grade is in: SIX's passed figure, and every course still without a grade", () => {
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null), row("IF2120", 3, null), row("KU2071", 2, null)] }),
      progress(36, earlierRows),
    );
    expect(recapSks(record)).toEqual({ passed: 36, added: 8, target: null });
    expect(recapSks(record).added).toBe(record.inProgressSks);
  });

  it("says the same once the grades are in, when SIX's figure already counts the Term", () => {
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "A"), row("IF2120", 3, "B"), row("KU2071", 2, "AB")] }),
      progress(44, [
        ...earlierRows,
        placed("IF2110", 3, "graded", "A", TERM),
        placed("IF2120", 3, "graded", "B", TERM),
        placed("KU2071", 2, "graded", "AB", TERM),
      ]),
    );
    expect(record.inProgressSks).toBe(0);
    expect(recapSks(record)).toEqual({ passed: 36, added: 8, target: null });
  });

  it("says the same halfway, with one grade in and two to come", () => {
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "A"), row("IF2120", 3, null), row("KU2071", 2, null)] }),
      progress(39, [...earlierRows, placed("IF2110", 3, "graded", "A", TERM), placed("IF2120", 3, "in-progress", null, TERM)]),
    );
    expect(recapSks(record)).toEqual({ passed: 36, added: 8, target: null });
  });

  it("keeps a course in what the Term adds while the progress page hasn't caught up with the transcript", () => {
    // The transcript shows the A; the progress page (where the passed figure comes from) still says in progress: 36.
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "A"), row("IF2120", 3, null), row("KU2071", 2, null)] }),
      progress(36, [...earlierRows, placed("IF2110", 3, "in-progress", null, TERM)]),
    );
    expect(recapSks(record)).toEqual({ passed: 36, added: 8, target: null });
  });

  it("without the progress page, reads the Term's part of the app's own sum from the transcript", () => {
    const before = recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null), row("IF2120", 3, null), row("KU2071", 2, null)] }));
    const after = recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "A"), row("IF2120", 3, "D"), row("KU2071", 2, "AB")] }));
    expect(recapSks(before)).toEqual({ passed: 36, added: 8, target: null });
    expect(recapSks(after)).toEqual({ passed: 36, added: 8, target: null });
  });

  it("a failed course adds none, and takes nothing from before", () => {
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "E"), row("IF2120", 3, "B"), row("KU2071", 2, "AB")] }),
      progress(41, [
        ...earlierRows,
        placed("IF2110", 3, "graded", "E", TERM),
        placed("IF2120", 3, "graded", "B", TERM),
        placed("KU2071", 2, "graded", "AB", TERM),
      ]),
    );
    expect(recapSks(record)).toEqual({ passed: 36, added: 5, target: null });
  });

  it("a course passed before and taken again adds none, graded or not", () => {
    const retake = (grade: string | null) =>
      recordOf(
        transcript({
          "2025-1": [row("MA1101", 4, "A"), row("FI1101", 4, "C", grade ? { standing: "replaced" } : {}), row("KU1001", 10, "AB")],
          "2025-2": [row("MA1201", 18, "B")],
          [TERM]: [row("FI1101", 4, grade, { attempt: 2 }), row("IF2110", 3, grade)],
        }),
        progress(grade ? 39 : 36, [
          ...earlierRows.filter((r) => r.code !== "FI1101"),
          placed("FI1101", 4, "graded", grade ?? "C", grade ? TERM : "2025-1"),
          placed("IF2110", 3, grade ? "graded" : "in-progress", grade, TERM),
        ]),
      );
    expect(recapSks(retake(null))).toEqual({ passed: 36, added: 3, target: null });
    expect(recapSks(retake("A"))).toEqual({ passed: 36, added: 3, target: null });
  });

  it("gives no figure where the saved data can't tell", () => {
    // SIX's passed figure can't be read.
    const unread = recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null)] }), progress(null, earlierRows));
    expect(recapSks(unread)).toEqual({ passed: null, added: null, target: null });
    // Passed on the transcript, and the progress page doesn't list the course: in its figure or not, nobody can say.
    const unlisted = recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, "A")] }), progress(39, earlierRows));
    expect(recapSks(unlisted)).toEqual({ passed: null, added: null, target: null });
    expect(recapSks(undefined)).toEqual({ passed: null, added: null, target: null });
  });

  it("gives no figure when a course of the Term has an SKS nobody could read: the sum would be short by it", () => {
    const record = recordOf(
      transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null), row("IF2120", 3, null, { sks: null }), row("KU2071", 2, null)] }),
      progress(36, earlierRows),
    );
    expect(record.thisTerm.map((c) => c.code)).toEqual(["IF2110", "KU2071"]);
    expect(recapSks(record)).toEqual({ passed: null, added: null, target: null });
  });

  it("gives no figure for another Term than the story's, or before the Term's courses are read", () => {
    const record = recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null)] }), progress(36, earlierRows));
    expect(recapSks(record, TERM)).toEqual({ passed: 36, added: 3, target: null });
    // The record has moved on to the next Term: its "passed" may count the Term the story is of.
    expect(recapSks(record, "2025-2")).toEqual({ passed: null, added: null, target: null });
    // The transcript is read, the Term's courses aren't yet: "adds 0" would be a guess.
    const bare = recordOf(transcript(EARLIER), progress(36, earlierRows));
    expect(bare.thisTerm).toEqual([]);
    expect(recapSks(bare, TERM)).toEqual({ passed: null, added: null, target: null });
  });
});

// ------------------------------------------------------------ the story

const edunexCourse = (code: string, courseId: number, term = TERM, related: number[] = []): Course => ({
  code,
  name: `Course ${code}`,
  classNo: "01",
  term,
  edunex: { courseId, classId: courseId * 10, relatedCourseIds: related },
});
const termCourse = (code: string, courseId: number | null, more: Partial<NonNullable<RecapSources["courses"]>[number]> = {}) => ({
  code,
  name: `Kuliah ${code}`,
  sks: 3,
  attendance: { attended: 13, held: 14 },
  edunex: courseId === null ? null : { courseId, classId: courseId * 10, relatedCourseIds: [] },
  inSix: true,
  ...more,
});
let nextId = 1;
/** A Task handed in two days before it was due, one a week from 7 September. */
const handedIn = (courseCode: string, courseId: number, week: number, title = "Tugas"): Task => {
  const dueAt = at("2026-09-07T23:59") + week * 7 * DAY;
  return aTask({
    id: nextId++,
    courseCode,
    courseId,
    title,
    status: "submitted",
    dueAt,
    answer: { id: nextId, sent: true, text: null, files: [], createdAt: null, updatedAt: null, sentAt: dueAt - 2 * DAY, reviewedAt: null },
  });
};
const sources = (more: Partial<RecapSources> = {}): RecapSources => ({
  now: NOW,
  signedIn: true,
  term: TERM,
  courses: [termCourse("IF2110", 11, { colorId: "indigo" }), termCourse("IF2120", 12), termCourse("KU2071", null, { sks: 2 })],
  edunex: [edunexCourse("IF2110", 11, TERM, [111]), edunexCourse("IF2120", 12), edunexCourse("IF2120", 7, "2025-2")],
  tasks: [...Array.from({ length: 6 }, (_, i) => handedIn("IF2110", i % 2 ? 111 : 11, i)), ...Array.from({ length: 3 }, (_, i) => handedIn("IF2120", 12, i))],
  materials: { IF2110: Array(9).fill({}), IF2120: [] },
  record: recordOf(transcript({ ...EARLIER, [TERM]: [row("IF2110", 3, null), row("IF2120", 3, null), row("KU2071", 2, null)] }), progress(36, earlierRows)),
  name: "Raka",
  gradesHidden: false,
  ...more,
});

describe("the story from what the app keeps", () => {
  it("tells the Term's Tasks, courses and SKS, with each course's name, color and materials", () => {
    const told = recapStory(sources());
    if (told.kind !== "story") throw new Error("expected a story");
    const { story } = told;
    expect(story.name).toBe("Raka");
    expect(story.facts.term).toBe(TERM);
    expect(story.facts.handedIn).toBe(9);
    expect(story.facts.perCourse).toEqual([
      { code: "IF2110", count: 6 },
      { code: "IF2120", count: 3 },
    ]);
    expect(story.facts.attendance).toMatchObject({ attended: 39, held: 42 });
    expect(story.facts.sks).toMatchObject({ now: 8, passed: 36, added: 8, after: 44 });
    expect(story.courses).toEqual([
      { code: "IF2110", name: "Kuliah IF2110", materials: 9, hue: 285 },
      { code: "IF2120", name: "Kuliah IF2120", materials: 0 },
      { code: "KU2071", name: "Kuliah KU2071" },
    ]);
    expect(story.ipk).toBe(3.42);
  });

  it("leaves out a Task on an earlier Term's page of a course taken again", () => {
    const old = Array.from({ length: 5 }, (_, i) => handedIn("IF2120", 7, i, "Tugas lama"));
    const input = recapInput(sources({ tasks: [...(sources().tasks ?? []), ...old] }));
    expect(input?.tasks).toHaveLength(9);
    expect(input?.tasks.some((task) => task.title === "Tugas lama")).toBe(false);
  });

  it("before SIX is connected, tells only the Edunex courses of this Term, once each", () => {
    const fromEdunex = (code: string, courseId: number) => termCourse(code, courseId, { sks: null, attendance: null, inSix: false });
    const input = recapInput(sources({ courses: [fromEdunex("IF2110", 11), fromEdunex("IF2120", 12), fromEdunex("IF2120", 7)], record: undefined }));
    expect(input?.courses).toEqual([
      { code: "IF2110", sks: null, attendance: null },
      { code: "IF2120", sks: null, attendance: null },
    ]);
    expect(input).toMatchObject({ sksPassed: null, sksNew: null, graduationSks: null });
  });

  it("keeps this Term's page of a course taken again, wherever the earlier Term's sits in the list", () => {
    const fromEdunex = (code: string, courseId: number) => termCourse(code, courseId, { sks: null, attendance: null, inSix: false });
    const input = recapInput(sources({ courses: [fromEdunex("IF2120", 7), fromEdunex("IF2110", 11), fromEdunex("IF2120", 12)], record: undefined }));
    expect(input?.courses.map((c) => c.code)).toEqual(["IF2110", "IF2120"]);
  });

  it("names a course taken again as this Term's page does, not the earlier Term's", () => {
    const fromEdunex = (code: string, courseId: number, name: string) => termCourse(code, courseId, { name, sks: null, attendance: null, inSix: false });
    const told = recapStory(
      sources({
        courses: [fromEdunex("IF2120", 7, "Nama lama"), fromEdunex("IF2110", 11, "Kuliah IF2110"), fromEdunex("IF2120", 12, "Nama sekarang")],
        record: undefined,
      }),
    );
    expect(told.kind === "story" && told.story.courses.map((c) => c.name)).toEqual(["Kuliah IF2110", "Nama sekarang"]);
  });

  it("doesn't call the SKS the Term's whole load while SIX's course list may be missing a course", () => {
    const whole = recapStory(sources());
    expect(whole.kind === "story" && whole.story.facts.sks.known).toBe(true);
    const partial = recapStory(sources({ coursesIncomplete: true }));
    expect(partial.kind === "story" && partial.story.facts.sks).toMatchObject({ now: 8, known: false });
  });

  it("carries no IPK while grades are hidden, or when SIX has none", () => {
    const hidden = recapStory(sources({ gradesHidden: true }));
    expect(hidden.kind === "story" && hidden.story.ipk).toBe(null);
    const none = recapStory(sources({ record: recordOf(transcript({ [TERM]: [row("IF2110", 3, null)] }, null)) }));
    expect(none.kind === "story" && none.story.ipk).toBe(null);
    const noRecord = recapStory(sources({ record: undefined }));
    expect(noRecord.kind === "story" && noRecord.story.ipk).toBe(null);
  });

  it("says why there is no story: nobody signed in, nothing read yet, or nothing to tell", () => {
    expect(recapStory(sources({ signedIn: false }))).toEqual({ kind: "none", why: "signed-out" });
    expect(recapStory(sources({ term: undefined }))).toEqual({ kind: "none", why: "not-synced" });
    expect(recapStory(sources({ courses: undefined }))).toEqual({ kind: "none", why: "not-synced" });
    // A Term just begun: two Tasks, no attendance count, no SKS figure.
    const thin = sources({
      courses: [termCourse("IF2110", 11, { attendance: null, sks: null })],
      tasks: (sources().tasks ?? []).slice(0, 2),
      record: undefined,
    });
    expect(recapStory(thin)).toEqual({ kind: "none", why: "nothing" });
  });

  it("a story of only the cover, the type and the share card says nothing", () => {
    expect(recapTells({ chapters: ["cover", "type", "share"] })).toBe(false);
    expect(recapTells({ chapters: ["cover", "attendance", "type", "share"] })).toBe(true);
  });

  it("a lecturer's words pass through as they are, for the page to put on screen as text", () => {
    const title = `</script><img src=x onerror="alert(1)">`;
    const told = recapStory(sources({ tasks: Array.from({ length: 6 }, (_, i) => handedIn("IF2110", 11, i, title)) }));
    expect(told.kind === "story" && told.story.facts.deadlines.closest?.title).toBe(title);
  });
});
