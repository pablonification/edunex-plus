// Every row of docs/scenarios.md, and every recorded page variant in test/fixtures a test reads, as a state of the
// pretend world the TS engine and the Rust engine both read. One scenario can stand for several rows (everything
// "recorded" is the first full sync); a row no engine run can show says why in NOT_AN_ENGINE_RUN.
//
// A scenario runs: a fresh world at `now`, `before` (as the lecturer, SIX staff or the network, before anything is
// read), sign in to Edunex then SIX and let the first full read finish, then `change` and a refresh, then `act` (what
// the Student does in the app). Only `before` and `change` touch the world, so the loopback server can run them too.
import type { Engine } from "../../src/engine/engine";
import { bodyText } from "../kit/fixtures";
import { wib } from "../pretend/edunex";
import type { PretendWorld } from "../pretend/world";

export const DEFAULT_NOW = "2026-10-08T08:12:00+07:00";
const MINUTE = 60_000;

/** Per-run memory between `before` and `change` (an id the world handed out). */
export type Memo = Record<string, number>;

export interface Scenario {
  id: string;
  /** The docs/scenarios.md rows it shows (their first cell), or the fixture it reads. */
  rows: string[];
  now?: string;
  /** Sign in to Edunex (default true). */
  edunex?: boolean;
  /** Sign in to SIX too (default true). */
  six?: boolean;
  /** Ask GitHub for a newer release as a packaged build does. */
  checkForUpdates?: boolean;
  before?(world: PretendWorld, memo: Memo): void;
  /** After the first full read; the engine then reads everything again (`refresh`). */
  change?(world: PretendWorld, memo: Memo): void;
  /** What to read again after `change` (default: every source). */
  refresh?: "edunex" | "six" | "itb";
  /** What the Student does in the app afterwards; each result goes in the golden's `actions`. */
  act?: (engine: Engine) => { name: string; run: () => Promise<unknown> }[];
  /** How long the clock runs on after everything else (after the usual 5 s): a scenario whose point comes later (SIX's 429 pause). */
  tailMs?: number;
  /** Runs in memory only: why the loopback server can't play it (the world's own clock decides it). */
  inMemoryOnly?: string;
}

/** Rows no engine run shows, and where they are held instead. */
export const NOT_AN_ENGINE_RUN: Record<string, string> = {
  'Sub-modules (Edunex "activities")': "needs a recording: every recorded module has none, and the pretend world has no builder for them",
  "Online exam on Edunex": "needs a recording: none on the account, and the pretend world has no builder for one",
  "Notification types `MESSAGE`, `COMMON`, `TASK`, `GROUP`, `COMMENT`": "needs a recording: the pretend world has no builder for these types",
  "Nothing to say": "first-scan logic over saved data (src/core/first-scan.ts), held by test/engine/first-scan.test.ts and parity.md, not an engine read",
  "A full term of data": "first-scan and search logic over saved data built in the test, not an engine read (parity.md: quick search)",
};

// SIX pages by path, as the engine tests name them.
const TRANSCRIPT = /\/transkrip\/historis\/\d+$/;
const TIMETABLE = /\/kelas\/jadwal\/mahasiswa\/\d+$/;
const STRUCTURE = /\/kurikulum\/kurikulum\/\d+\/struktur$/;
const CURRICULA = /\/kurikulum\/kurikulum\/list$/;
const PROGRESS = /\/transkrip\/kurikulum\/\d+$/;
const KRS = /\/registrasi\/rencanastudi\/\d+$/;
const HISTORY = /\/program-integrasi\/riwayat\/\d+$/;
const HOME = /^\/home$/;
const PRESENCE_LIST = /^\/course\/presences\/list$/;

// Edunex ids from the recordings.
const II4091 = 95326; // course "Final Project Proposal", class 87103
const TUGAS_01 = 117001; // II4091 Tugas 01 Bab I
const TUGAS_02 = 117003; // II4091 Tugas 02 Bab II: open, file required, late allowed, no answer yet

const swap = (path: RegExp, file: string) => (w: PretendWorld) => w.six.editPage(path, () => bodyText("six", file));
const handIn = (taskId: number, files: { name: string; url: string }[]) => ({ taskId, files, text: "<p>Berikut jawaban saya.</p>" });

export const SCENARIOS: Scenario[] = [
  {
    id: "first-sync",
    rows: [
      "Task open, not started",
      "Task submitted (`is_sent: 1`)",
      "Task past deadline, late allowed (`is_lateable`)",
      'Task past deadline, closed (`open_status: "overdue"`)',
      'Take-home exam Task (`domain: "uts"`; `"UAS"` as the lecturer\'s form stores it)',
      "Task required file (`file_required`)",
      "Presence window open, closed, upcoming",
      "Counted by viewing the course (default category)",
      "Counted by answering an assignment (`presentable: assignment`)",
      "More sessions than one page",
      "Class without Edunex Presence",
      "Material type `pdf`, `text`, `ms-teams`",
      "A module's contents (a lecturer's link written as a note, zip templates, PDF slides; the joint class's own copies)",
      "A course-wide note in both the class and its joint class (two different items)",
      "Parent and child class (info only in the parent)",
      "Meeting announced only in a text item",
      "Notification types `CONTENT`, `ASSIGNMENT`",
      'Gradebook unpublished (`total: 0`, `index: "E"`)',
      'Status page with attendance counts ("Hadir X dari Y pertemuan")',
      "Month timetable with rooms and UTS sessions",
      "Classes that overlap",
      "Other months of the timetable",
      "Transcript, curriculum position",
      "Course passed under an older code",
      "KRS sent, approved, changed (URS)",
      "Bills (paid, in instalments, not billed yet)",
      "Course questionnaire window",
      "Curriculum structure (required, specializations, minors)",
      "Public catalog index and program pages",
      "ITB academic calendar feed",
      "First full sync done: Edunex, then SIX at human pace, and ITB's calendar",
    ],
  },
  { id: "edunex-only", rows: ["Edunex signed in, SIX not (the demo's edunex-only)"], six: false },

  // ---------------------------------------------------------------- Edunex: Tasks and answers
  { id: "task-draft", rows: ["Task with a draft (answer saved, `is_sent: 0`)"], before: (w) => w.edunex.draftOnWebsite(TUGAS_02, "bab2-draf.pdf") },
  {
    id: "task-not-open-yet",
    rows: ['Task not open yet (`open_status: "closed"`, which the website reads as "you can answer from {start_at}")'],
    before: (w) => {
      w.edunex.postTask(95001, { start_at: "2026-10-09T08:00:00+07:00", end_at: "2026-10-16T23:59:00+07:00" });
    },
  },
  { id: "answer-in-review", rows: ["Answer in review"], before: (w) => w.edunex.reviewAnswer(TUGAS_01) },
  { id: "score-published", rows: ["Score published (`show_score: 1`)"], before: (w) => w.edunex.publishScore(TUGAS_01, 88) },
  {
    id: "task-posted",
    rows: ["New Task posted"],
    change: (w) => {
      w.edunex.postTask(93409);
    },
    refresh: "edunex",
  },
  {
    id: "deadline-moved",
    rows: ["Deadline extended or moved"],
    change: (w) => w.edunex.moveDeadline(TUGAS_02, "2026-10-13T23:59:00+07:00"),
    refresh: "edunex",
  },
  {
    id: "task-edited",
    rows: ["Instructions or files edited, before or after the Student submitted"],
    change: (w) => w.edunex.editTask(TUGAS_01, { end_at: "2026-10-12T23:59:00+07:00", description: "<p>Revisi Bab I memakai template baru.</p>" }),
    refresh: "edunex",
  },
  {
    id: "short-answer-window",
    rows: ["Short answer window (hours, posted during class)"],
    change: (w) => {
      w.edunex.postTask(92948, { start_at: wib(w.clock.now()), end_at: wib(w.clock.now() + 60 * MINUTE), is_lateable: false });
    },
    refresh: "edunex",
  },
  {
    id: "take-home-uas",
    rows: ['Take-home exam Task (`domain: "uts"`; `"UAS"` as the lecturer\'s form stores it)'],
    before: (w) => {
      w.edunex.postTask(95001, { domain: "UAS", end_at: "2026-12-14T23:59:00+07:00" });
    },
  },
  {
    id: "hand-in",
    rows: ["Draft save, file upload, submit from the app", "Second answer for the same Task"],
    act: (engine) => {
      const bytes = new TextEncoder().encode("%PDF-1.7 jawaban");
      const file = { name: "jawaban.pdf", url: "" };
      return [
        {
          name: "uploadFile",
          run: async () => {
            const uploaded = (await engine.act("edunex", "uploadFile", { taskId: TUGAS_02, name: file.name, contentType: "application/pdf", bytes })) as {
              url: string;
            };
            file.url = uploaded.url;
            return uploaded;
          },
        },
        { name: "saveDraft", run: () => engine.act("edunex", "saveDraft", handIn(TUGAS_02, [file])) },
        { name: "saveDraft again", run: () => engine.act("edunex", "saveDraft", handIn(TUGAS_02, [file])) },
        { name: "submit", run: () => engine.act("edunex", "submit", handIn(TUGAS_02, [file])) },
      ];
    },
  },
  {
    id: "hand-in-export-fails",
    rows: ["Clearing the lecturer's cached download fails"],
    before: (w) => w.edunex.fail(/\/export$/, 500),
    act: (engine) => [{ name: "submit", run: () => engine.act("edunex", "submit", { taskId: TUGAS_02, files: [], text: "<p>Jawaban.</p>" }) }],
  },
  {
    id: "group-task",
    rows: ['Group Task (`type: "GROUP"`)'],
    before: (w) => {
      w.edunex.postTask(95001, { type: "GROUP" });
    },
  },

  // ---------------------------------------------------------------- Edunex: Presence
  {
    id: "presence-several",
    rows: ["Counted by several things (a module and a Task; links joined with `;`)"],
    before: (w) => {
      w.edunex.schedulePresence(II4091, 87103, {
        start: "2026-10-08T15:00:00+07:00",
        end: "2026-10-08T23:59:00+07:00",
        patch: {
          presentable: [
            { presentable: "module", presentable_id: 450218 },
            { presentable: "assignment", presentable_id: "117010" },
          ],
          url: "https://edunex.itb.ac.id/courses/95326/preview/450218;https://edunex.itb.ac.id/courses/95326/preview/450222",
        },
      });
    },
  },
  {
    id: "presence-categories",
    rows: ["Read Module, Join Discussion, Do Exam, Join Vicon, CRS categories"],
    before: (w) => {
      for (const [at, kind] of ["module", "discussion", "exam", "vicon", "crs"].entries())
        w.edunex.schedulePresence(92948, 84725, {
          start: `2026-10-${String(9 + at).padStart(2, "0")}T13:00:00+07:00`,
          end: `2026-10-${String(9 + at).padStart(2, "0")}T14:30:00+07:00`,
          patch: { presentable: [{ presentable: kind, presentable_id: String(473251 + at) }] },
        });
    },
  },
  {
    id: "marked-present",
    rows: ["Student marked present", "The Student acts on the website (submits, opens material)"],
    before: (w, memo) => {
      memo.presence = w.edunex.schedulePresence(92948, 84725, { start: "2026-10-08T08:00:00+07:00", end: "2026-10-08T12:00:00+07:00" });
    },
    change: (w, memo) => {
      w.edunex.markPresent(memo.presence);
      w.edunex.submitOnWebsite(TUGAS_02);
    },
    refresh: "edunex",
  },

  // ---------------------------------------------------------------- Edunex: materials, announcements, exams, notifications, gradebook
  {
    id: "material-types",
    rows: ["Material type `video`, `audio`, `url`, `file`, `ppt`, `board`, `html`, `scorm`, `h5p`, `zoom`, `google-meet`, `webex`, `cloudx`"],
    before: (w) => {
      for (const type of ["video", "audio", "url", "file", "ppt", "board", "html", "scorm", "h5p", "zoom", "google-meet", "webex", "cloudx"])
        w.edunex.postMaterial(95001, { name: `A ${type}`, type, content: `https://example.org/${type}` });
    },
  },
  {
    id: "note-pictures",
    rows: ["A picture in a note: shown, its storage link expired, not a picture"],
    before: (w) => {
      const shown = "https://pretendstorage.blob.core.windows.net/edunex/fixture-papan.png";
      const expired = "https://pretendstorage.blob.core.windows.net/edunex/fixture-lama.png";
      w.putFile(shown, "\x89PNG pretend");
      w.blobStatus.set(new URL(expired).pathname, 403);
      w.edunex.postMaterial(95001, {
        name: "Catatan papan",
        type: "text",
        content: `<p>Papan:</p><img src="${shown}"><img src="${expired}"><img src="https://example.org/bukan-gambar.txt">`,
      });
    },
  },
  {
    id: "material-added-removed",
    rows: ["Material added or removed"],
    before: (w, memo) => {
      memo.material = w.edunex.postMaterial(95001, { name: "Slide pertemuan 6" });
    },
    change: (w, memo) => {
      w.edunex.deleteMaterial(memo.material);
      w.edunex.postMaterial(95059, { name: "K6. Pembiayaan" });
    },
    refresh: "edunex",
  },
  {
    id: "material-before-class",
    rows: ["Material posted just before today's class"],
    change: (w) => {
      w.edunex.postMaterial(95001, { name: "Slide pertemuan 7" });
    },
    refresh: "edunex",
  },
  {
    id: "announcement-posted",
    rows: ["Announcement posted"],
    change: (w) => w.edunex.postAnnouncement(95001, { announcement: "Kuliah minggu depan daring", created_at: "2026-10-08 09:00:00" }),
    refresh: "edunex",
  },
  { id: "gradebook-published", rows: ["Gradebook published"], before: (w) => w.edunex.publishGradebook(95001, 82.5, "A") },

  // ---------------------------------------------------------------- SIX
  {
    id: "six-count-stuck",
    rows: ["Count didn't go up after a class"],
    change: (w) => w.six.setAttendance("II4091", 7, 8),
    refresh: "six",
  },
  {
    id: "six-meeting-moved",
    rows: ["Meeting moved (time or room)"],
    change: (w) => w.six.moveMeeting("2153983", "11.00", "12.59"),
    refresh: "six",
  },
  {
    id: "six-other-month",
    rows: ["A meeting in another month (an extra one, a quiz, one on the edge of the next month's grid)"],
    before: (w) => {
      w.six.addMeetingOn(23, { id: "2299002", code: "II4091", name: "Proposal Tugas Akhir", start: "13.00", end: "15.00" });
      w.six.addMeeting({ id: "2194360", code: "PL3002", name: "Ekonomi dan Inovasi dalam Perencanaan", day: "2026-11-12", start: "08:00", end: "09:30" });
    },
  },
  { id: "six-english", rows: ["Pages in English (SIX's language switch)"], before: (w) => w.six.useEnglish() },
  {
    id: "six-grade-released",
    rows: ["Grade released"],
    change: (w) => {
      w.six.releaseGrade("II4091", "A");
      w.six.gradeCourse("2026-1", "II4091", "A");
    },
    refresh: "six",
  },
  {
    id: "six-grade-changed",
    rows: ["Grade changed, T (incomplete) grade"],
    change: (w) => {
      w.six.gradeCourse("2025-1", "II3130", "B");
      w.six.gradeCourse("2026-1", "II4091", "T");
    },
    refresh: "six",
  },
  {
    id: "six-retake",
    rows: ["Repeated course"],
    before: (w) => {
      w.six.retake("II3130", "2025-1", "2026-1");
      w.six.gradeCourse("2026-1", "II3130", "B");
      w.six.markOnTranscript("2025-1", "II3130", false);
    },
  },
  {
    id: "six-not-on-transcript",
    rows: ['Course not counted in the transcript ("Masuk Transkrip" ✗)'],
    before: (w) => w.six.markOnTranscript("2025-2", "FK3057", false),
  },
  {
    id: "six-krs-changed",
    rows: ["KRS step not taken yet, course not approved by the advisor"],
    before: (w) => {
      w.six.krsStep("plan", "Pengesahan KSM", null);
      w.six.dropKrsChange();
      w.six.krsCourse("DK4073", { classNo: "02" });
      w.six.krsCourse("KU5014", { approved: false });
    },
  },
  {
    id: "six-bills",
    rows: ["Bills (paid, in instalments, not billed yet)"],
    before: (w) => w.six.setBill("2026-1", { amount: "5.400.000", paid: "-", due: "24 Agu 2026" }),
  },

  // ---------------------------------------------------------------- Public sources
  { id: "itb-program-500", rows: ["A program page answering 500"], before: (w) => w.itb.fail(/^\/pub\/kur2024\/174$/, 500, 1) },
  { id: "itb-catalog-layout", rows: ["Catalog page layout changed"], before: (w) => w.itb.changeLayout("/pub/kur2024/154", "PL4111", "PL4XYZ") },
  {
    id: "itb-calendar-moved",
    rows: ["Calendar changed (a moved exam week, not a calendar any more)"],
    change: (w) => {
      w.itb.calendar = w.itb.calendar.replaceAll("20261012", "20261019").replaceAll("20261016", "20261023");
    },
    refresh: "itb",
  },
  {
    id: "itb-not-a-calendar",
    rows: ["Calendar changed (a moved exam week, not a calendar any more)"],
    before: (w) => {
      w.itb.calendar = "<html><body>Halaman tidak ditemukan</body></html>";
    },
  },
  {
    id: "offline-after-first-read",
    rows: ["Offline with a cached copy", "Searching offline"],
    change: (w) => w.setOffline(true),
  },

  // ---------------------------------------------------------------- The outside world
  { id: "edunex-session-expired", rows: ["Edunex session expired (401 on everything)"], change: (w) => w.edunex.expireSession(), refresh: "edunex" },
  { id: "six-session-ended", rows: ["SIX session ended (redirect to `/login`)"], change: (w) => w.six.expireSession(), refresh: "six" },
  { id: "offline-from-start", rows: ["Network down"], before: (w) => w.setOffline(true) },
  {
    id: "slow-network",
    rows: ["Slow network, request timeout"],
    before: (w) => w.setLatency(45_000),
    inMemoryOnly: "the request's wait is played on the world's own clock (world.setLatency), which the engine's clock can't drive over HTTP",
  },
  { id: "edunex-maintenance", rows: ["Edunex maintenance page (503 HTML)"], before: (w) => w.edunex.maintenance() },
  ...[401, 403, 404, 429, 500].map(
    (status): Scenario => ({
      id: `edunex-${status}`,
      rows: ["Error statuses 401, 403, 404, 429, 5xx"],
      before: (w) => w.edunex.fail(/^\/course\/tasks$/, status, 1),
    }),
  ),
  { id: "six-404", rows: ["Error statuses 401, 403, 404, 429, 5xx"], before: (w) => w.six.fail(/\/kelas\/pertemuan\/2194391\//, 404) },
  { id: "six-rate-limit", rows: ["SIX rate limit (429)"], before: (w) => w.six.rateLimit(1), tailMs: 16 * MINUTE },

  // ---------------------------------------------------------------- Vendor changes
  { id: "vendor-missing-field", rows: ["Missing field"], before: (w) => w.edunex.mangle(PRESENCE_LIST, { kind: "missing-field", field: "course_code" }) },
  { id: "vendor-wrong-type", rows: ["Wrong type"], before: (w) => w.edunex.mangle(PRESENCE_LIST, { kind: "wrong-type", field: "course_id" }) },
  {
    id: "vendor-unknown-field",
    rows: ["Unknown new field (must be ignored)"],
    before: (w) => w.edunex.mangle(PRESENCE_LIST, { kind: "unknown-field", field: "new_thing" }),
  },
  { id: "vendor-empty-body", rows: ["Empty body"], before: (w) => w.edunex.mangle(/^\/course\/contents$/, { kind: "empty-body" }) },
  { id: "vendor-html", rows: ["HTML instead of JSON"], before: (w) => w.edunex.mangle(PRESENCE_LIST, { kind: "html" }) },
  { id: "six-layout-changed", rows: ["SIX table layout changed"], before: (w) => w.six.changeLayout(TRANSCRIPT, "<th>Kode</th>", "<th>Kode MK</th>") },

  // ---------------------------------------------------------------- The app's own updates
  {
    id: "update-newer",
    rows: ["A newer release on GitHub"],
    checkForUpdates: true,
    before: (w) => {
      w.github.latestTag = "v2.1.0";
    },
    act: (engine) => [{ name: "checkForUpdates", run: () => engine.checkForUpdates() }],
  },
  {
    id: "update-latest",
    rows: ["Already the latest, or nothing published"],
    checkForUpdates: true,
    before: (w) => {
      w.github.latestTag = "v2.0.0-test";
    },
    act: (engine) => [{ name: "checkForUpdates", run: () => engine.checkForUpdates() }],
  },
  {
    id: "update-refused",
    rows: ["GitHub refuses or is unreachable"],
    checkForUpdates: true,
    before: (w) => {
      w.github.failWith = 403;
    },
    act: (engine) => [{ name: "checkForUpdates", run: () => engine.checkForUpdates() }],
  },

  // ---------------------------------------------------------------- Quick search and the first-run scan
  {
    id: "first-sync-stops",
    rows: ["A system stops during the first sync (offline, changed something)"],
    before: (w) => {
      w.six.fail(TIMETABLE, 503);
      w.six.changeLayout(TRANSCRIPT, "<th>Kode</th>", "<th>Kode MK</th>");
    },
  },

  // ---------------------------------------------------------------- Recorded page variants from Students' reports (test/fixtures/six/report-*)
  {
    id: "report-unlinked-class",
    rows: ["fixture six/report-unlinked-class-kelas-jadwal-mahasiswa-2021000001-bulan-202611.html"],
    before: swap(TIMETABLE, "report-unlinked-class-kelas-jadwal-mahasiswa-2021000001-bulan-202611.html"),
  },
  {
    id: "report-placeholder-code",
    rows: ["fixture six/report-placeholder-code-kurikulum-kurikulum-1037-struktur.html"],
    before: swap(STRUCTURE, "report-placeholder-code-kurikulum-kurikulum-1037-struktur.html"),
  },
  {
    id: "report-placeholder-x",
    rows: ["fixture six/report-placeholder-x-kurikulum-kurikulum-1027-struktur.html"],
    before: swap(STRUCTURE, "report-placeholder-x-kurikulum-kurikulum-1027-struktur.html"),
  },
  {
    id: "report-six-cut-short",
    rows: ["fixture six/report-six-cut-short-kurikulum-kurikulum-1012-struktur.html"],
    before: swap(STRUCTURE, "report-six-cut-short-kurikulum-kurikulum-1012-struktur.html"),
  },
  {
    id: "report-placeholder-progress",
    rows: ["fixture six/report-placeholder-progress-statusmhs-transkrip-kurikulum-2021000001.html"],
    before: swap(PROGRESS, "report-placeholder-progress-statusmhs-transkrip-kurikulum-2021000001.html"),
  },
  {
    id: "report-tpb-no-curriculum",
    rows: ["fixture six/report-tpb-no-curriculum-kurikulum-kurikulum-list.html"],
    before: swap(CURRICULA, "report-tpb-no-curriculum-kurikulum-kurikulum-list.html"),
  },
  {
    id: "report-masters-schemes",
    rows: ["fixture six/report-masters-schemes-statusmhs-program-integrasi-riwayat-2021000001.html"],
    before: swap(HISTORY, "report-masters-schemes-statusmhs-program-integrasi-riwayat-2021000001.html"),
  },
  {
    id: "report-krs-no-courses",
    rows: ["fixture six/report-krs-tables-registrasi-rencanastudi-2021000001.html"],
    before: swap(KRS, "report-krs-tables-registrasi-rencanastudi-2021000001.html"),
  },
  { id: "report-lecturer-home", rows: ["fixture six/report-lecturer-home-home.html"], before: swap(HOME, "report-lecturer-home-home.html") },
  {
    id: "report-campus-wifi-page",
    rows: ["fixture six/report-campus-wifi-sign-in-statusmhs.html"],
    before: (w) => {
      w.signInFirst = "page";
    },
  },
  {
    id: "report-campus-wifi-redirect",
    rows: ["fixture six/report-campus-wifi-sign-in-statusmhs.html"],
    before: (w) => {
      w.signInFirst = "redirect";
    },
  },
  { id: "six-data-induk", rows: ["SIX asks for Pengkinian Data Induk first (#278)"], before: (w) => w.six.requireDataInduk() },
];

export const scenarioById = (id: string): Scenario => {
  const found = SCENARIOS.find((s) => s.id === id);
  if (!found) throw new Error(`No scenario "${id}"`);
  return found;
};
