// Made-up Students for looking at Kilas: five to tell the story with, and more that push a chart to its edge.
// None of them is anyone. Each is the saved data the app would hold (SIX's courses, Edunex's Tasks), run through the
// real calculator. Tasks are spread over the Term and handed in the way the habit says, from a seeded stream, so
// every Student comes out the same each time.
import type { Task } from "../../core/models";
import { type RecapInput, type RecapType, recap } from "../../core/recap";
import { hash, rng } from "../seeded";
import type { RecapStory } from "../story";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const WIB = 7 * HOUR;
/** A moment on Bandung's clock. */
const wib = (y: number, mo: number, d: number, h = 0, mi = 0, s = 0) => Date.UTC(y, mo - 1, d, h, mi, s) - WIB;
const at = (ms: number) => {
  const t = new Date(ms + WIB);
  return { y: t.getUTCFullYear(), mo: t.getUTCMonth() + 1, d: t.getUTCDate() };
};

// How likely each hour of the day is, for three habits.
const HOURS_DAY = [0, 0, 0, 0, 0, 0, 1, 2, 4, 6, 6, 5, 3, 5, 6, 6, 4, 2, 1, 1, 0, 0, 0, 0];
const HOURS_NIGHT = [5, 2, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 3, 5, 9, 12];
const HOURS_AFTERNOON = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 3, 4, 6, 7, 7, 6, 4, 3, 2, 2, 1, 1, 0];
type Clock = [hour: number, minute: number];
const DUE_MIXED: Clock[] = [
  [23, 59],
  [23, 59],
  [23, 59],
  [17, 0],
  [12, 0],
  [7, 0],
];

interface MadeUpCourse {
  code: string;
  name: string;
  hue?: number;
  sks: number;
  attended: number | null;
  held: number | null;
  materials: number;
  /** How many Tasks to make up for it. */
  tasks: number;
}

interface Habit {
  /** Seeds the stream. */
  key: string;
  name: string;
  /** For the workbench's list: who this is, and what they are like. */
  label: [string, string];
  /** The usual gap before a deadline in hours, and how widely it varies. */
  lead: number;
  spread: number;
  /** The share handed in late, and the share never handed in. */
  late?: number;
  skip?: number;
  /** The Student's own hours, for answers that go in well before the deadline. */
  hours?: number[];
  dueAt?: Clock[];
  courses: MadeUpCourse[];
  /** Tasks set by hand, after the made-up ones. */
  fixed?: { code: string; title: string; due: number; sent: number }[];
  sksPassed?: number;
  graduationSks?: number;
  ipk?: number;
}

export interface MadeUpStudent {
  key: string;
  name: string;
  label: [string, string];
  input: RecapInput;
  courses: RecapStory["courses"];
  ipk: number | null;
}

type Answer = NonNullable<Task["answer"]>;
const answer = (sentAt: number): Answer => ({ id: 1, sent: true, text: null, files: [], createdAt: null, updatedAt: null, sentAt, reviewedAt: null });

function madeUp(o: Habit): MadeUpStudent {
  const r = rng(hash(o.key));
  const gauss = () => Math.sqrt(-2 * Math.log(r() + 1e-9)) * Math.cos(2 * Math.PI * r());
  const hourFrom = (weights: number[]) => {
    let x = r() * weights.reduce((a, b) => a + b, 0);
    for (let h = 0; h < 24; h++) {
      x -= weights[h];
      if (x < 0) return h;
    }
    return 23;
  };
  const start = wib(2026, 8, 24);
  const days = 108;
  const dueAt = o.dueAt ?? DUE_MIXED;
  const tasks: { code: string; title: string; due: number; sent: number | null }[] = [];
  // The order of the draws below is the stream: changing it changes every Student.
  for (const c of o.courses) {
    for (let i = 0; i < c.tasks; i++) {
      const p = at(start + Math.floor(((i + 0.2 + r() * 0.7) / c.tasks) * days) * DAY);
      const [h, mi] = dueAt[(r() * dueAt.length) | 0];
      const due = wib(p.y, p.mo, p.d, h, mi);
      let sent: number | null = null;
      if (r() >= (o.skip ?? 0)) {
        if (r() < (o.late ?? 0)) sent = due + Math.exp(Math.log(3) + gauss() * 1.2) * HOUR;
        else {
          const lead = Math.min(160, Math.max(0.03, Math.exp(Math.log(o.lead) + gauss() * o.spread))) * HOUR;
          sent = due - lead;
          if (o.hours && lead > 5 * HOUR) {
            // Well before the deadline, the hour is the Student's own habit.
            const q = at(sent);
            const own = wib(q.y, q.mo, q.d, hourFrom(o.hours), (r() * 60) | 0, (r() * 60) | 0);
            if (own < due) sent = own;
          }
        }
        sent = Math.round(sent / 1000) * 1000;
      }
      tasks.push({ code: c.code, title: `${["Tugas", "Latihan", "Kuis", "Laporan"][i % 4]} ${i + 1}`, due, sent });
    }
  }
  return {
    key: o.key,
    name: o.name,
    label: o.label,
    input: {
      term: "2026-1",
      now: wib(2026, 12, 14, 9),
      courses: o.courses.map((c) => ({
        code: c.code,
        sks: c.sks,
        attendance: c.attended === null || c.held === null ? null : { attended: c.attended, held: c.held },
      })),
      tasks: [...tasks, ...(o.fixed ?? [])].map((t) => ({ courseCode: t.code, title: t.title, dueAt: t.due, answer: t.sent === null ? null : answer(t.sent) })),
      sksPassed: o.sksPassed ?? null,
      graduationSks: o.graduationSks ?? null,
      sksNew: null,
    },
    courses: o.courses.map((c) => ({ code: c.code, name: c.name, materials: c.materials, ...(c.hue === undefined ? {} : { hue: c.hue }) })),
    ipk: o.ipk ?? null,
  };
}

/** A made-up course list: `tasks[i]` Tasks for course i, every course alike but for what `more` changes. */
const alike = (prefix: string, tasks: number[], more: (i: number) => Partial<MadeUpCourse> = () => ({})): MadeUpCourse[] =>
  tasks.map((count, i) => ({ code: `${prefix}${i}`, name: `Matkul ${i}`, sks: 2, attended: 13, held: 14, materials: 5, tasks: count, ...more(i) }));

/** The five the story is told with. */
export const STUDENTS: MadeUpStudent[] = [
  madeUp({
    key: "raka",
    name: "Raka",
    label: ["Raka", "diligent, works at night"],
    lead: 2.2,
    spread: 1.6,
    hours: HOURS_NIGHT,
    dueAt: [
      [23, 59],
      [23, 59],
      [23, 59],
      [23, 59],
      [12, 0],
    ],
    courses: [
      { code: "IF3170", name: "Inteligensi Artifisial", hue: 285, sks: 3, attended: 14, held: 14, materials: 24, tasks: 11 },
      { code: "IF3110", name: "Pengembangan Aplikasi Berbasis Web", hue: 225, sks: 3, attended: 13, held: 14, materials: 19, tasks: 8 },
      { code: "IF3140", name: "Sistem Basis Data", hue: 354, sks: 3, attended: 14, held: 14, materials: 16, tasks: 8 },
      { code: "IF3130", name: "Jaringan Komputer", hue: 250, sks: 3, attended: 13, held: 14, materials: 18, tasks: 8 },
      { code: "IF3151", name: "Interaksi Manusia dan Komputer", hue: 322, sks: 3, attended: 14, held: 14, materials: 14, tasks: 7 },
      { code: "IF3141", name: "Sistem Informasi", hue: 305, sks: 3, attended: 13, held: 14, materials: 12, tasks: 6 },
      { code: "KU2071", name: "Pancasila", hue: 340, sks: 2, attended: 8, held: 9, materials: 8, tasks: 3 },
    ],
    fixed: [{ code: "IF3110", title: "Tugas Besar 2", due: wib(2026, 11, 14), sent: wib(2026, 11, 13, 23, 59, 22) }],
    sksPassed: 80,
    graduationSks: 144,
    ipk: 3.71,
  }),
  madeUp({
    key: "nadia",
    name: "Nadia",
    label: ["Nadia", "first-year, always early"],
    lead: 80,
    spread: 0.9,
    hours: HOURS_DAY,
    courses: [
      { code: "MA1101", name: "Matematika IA", sks: 4, attended: 14, held: 14, materials: 22, tasks: 7 },
      { code: "FI1101", name: "Fisika Dasar IA", sks: 4, attended: 14, held: 14, materials: 20, tasks: 6 },
      { code: "KU1102", name: "Pengenalan Komputasi", sks: 3, attended: 14, held: 14, materials: 17, tasks: 5 },
      { code: "KI1101", name: "Kimia Dasar IA", sks: 3, attended: 13, held: 13, materials: 15, tasks: 4 },
      { code: "KU1011", name: "Tata Tulis Karya Ilmiah", sks: 2, attended: 12, held: 13, materials: 9, tasks: 3 },
      { code: "KU1001", name: "Olahraga", sks: 2, attended: 13, held: 13, materials: 2, tasks: 0 },
    ],
    sksPassed: 0,
  }),
  madeUp({
    key: "bima",
    name: "Bima",
    label: ["Bima", "last-minute"],
    lead: 0.7,
    spread: 1.3,
    late: 0.15,
    dueAt: [
      [23, 59],
      [23, 59],
      [17, 0],
      [17, 0],
      [21, 0],
    ],
    courses: [
      { code: "TI3001", name: "Perancangan Sistem Kerja dan Ergonomi", sks: 3, attended: 11, held: 14, materials: 18, tasks: 8 },
      { code: "TI3002", name: "Penelitian Operasional II", sks: 3, attended: 12, held: 14, materials: 21, tasks: 6 },
      { code: "TI3003", name: "Perencanaan dan Pengendalian Produksi", sks: 3, attended: 10, held: 14, materials: 16, tasks: 6 },
      { code: "TI3004", name: "Ekonomi Teknik", sks: 3, attended: 11, held: 14, materials: 12, tasks: 5 },
      { code: "TI3005", name: "Statistika Industri", sks: 3, attended: 12, held: 14, materials: 14, tasks: 3 },
      { code: "TI3101", name: "Praktikum Sistem Produksi", sks: 2, attended: 10, held: 12, materials: 7, tasks: 2 },
      { code: "KU2061", name: "Agama dan Etika", sks: 2, attended: 9, held: 12, materials: 5, tasks: 0 },
    ],
    fixed: [{ code: "TI3002", title: "Laporan Modul 4", due: wib(2026, 10, 30, 17), sent: wib(2026, 10, 30, 16, 59, 48) }],
    sksPassed: 58,
    graduationSks: 144,
    ipk: 3.12,
  }),
  madeUp({
    key: "sari",
    name: "Sari",
    label: ["Sari", "final year, few tasks"],
    lead: 30,
    spread: 1,
    hours: HOURS_DAY,
    courses: [
      { code: "FA4091", name: "Tugas Akhir I", sks: 4, attended: null, held: null, materials: 3, tasks: 0 },
      { code: "FA4012", name: "Kapita Selekta Farmasi", sks: 2, attended: 12, held: 13, materials: 11, tasks: 3 },
      { code: "KU4078", name: "Kewirausahaan", sks: 2, attended: 10, held: 12, materials: 9, tasks: 2 },
      { code: "FA4041", name: "Farmasi Klinik", sks: 2, attended: 11, held: 13, materials: 10, tasks: 1 },
    ],
    sksPassed: 130,
    graduationSks: 144,
    ipk: 3.52,
  }),
  madeUp({
    key: "dito",
    name: "Dito",
    label: ["Dito", "often late, often absent"],
    lead: 9,
    spread: 1.4,
    late: 0.3,
    skip: 0.2,
    hours: HOURS_AFTERNOON,
    courses: [
      { code: "EL3010", name: "Pengolahan Sinyal Digital", sks: 3, attended: 7, held: 14, materials: 15, tasks: 6 },
      { code: "EL3011", name: "Arsitektur Sistem Komputer", sks: 3, attended: 9, held: 14, materials: 13, tasks: 5 },
      { code: "EL3012", name: "Sistem Kendali", sks: 3, attended: 6, held: 13, materials: 17, tasks: 4 },
      { code: "EL3013", name: "Elektromagnetika II", sks: 3, attended: 8, held: 14, materials: 11, tasks: 3 },
      { code: "KU2061", name: "Agama dan Etika", sks: 2, attended: 10, held: 12, materials: 5, tasks: 2 },
    ],
    sksPassed: 62,
    graduationSks: 144,
    ipk: 2.74,
  }),
];

/** Students that push a chart to its edge: few Tasks, all late, very many, one course, very early, a dozen courses. */
export const EDGE_STUDENTS: MadeUpStudent[] = [
  madeUp({
    key: "few",
    name: "Few",
    label: ["Few", "11 tasks, all about as early"],
    lead: 96,
    spread: 0.3,
    hours: HOURS_DAY,
    courses: [
      { code: "AA1001", name: "Satu", sks: 3, attended: 13, held: 14, materials: 5, tasks: 5 },
      { code: "AA1002", name: "Dua", sks: 3, attended: 14, held: 14, materials: 5, tasks: 3 },
      { code: "AA1003", name: "Tiga", sks: 2, attended: 12, held: 13, materials: 5, tasks: 2 },
    ],
    fixed: [{ code: "AA1001", title: "Tugas Awal", due: wib(2026, 11, 20, 23, 59), sent: wib(2026, 11, 10, 20, 0) }],
    sksPassed: 60,
    graduationSks: 144,
    ipk: 3.2,
  }),
  madeUp({
    key: "alllate",
    name: "Late",
    label: ["Late", "every task late"],
    lead: 5,
    spread: 1,
    late: 1,
    hours: HOURS_DAY,
    courses: [
      { code: "BB1001", name: "Satu", sks: 3, attended: 10, held: 14, materials: 5, tasks: 6 },
      { code: "BB1002", name: "Dua", sks: 3, attended: 9, held: 14, materials: 5, tasks: 4 },
    ],
    sksPassed: 60,
    graduationSks: 144,
    ipk: 2.9,
  }),
  madeUp({
    key: "many",
    name: "Many",
    label: ["Many", "80 tasks, 9 courses"],
    lead: 6,
    spread: 1.6,
    late: 0.11,
    hours: HOURS_NIGHT,
    courses: alike("CC100", [25, 12, 10, 8, 7, 6, 5, 4, 3]),
    sksPassed: 60,
    graduationSks: 144,
    ipk: 3.4,
  }),
  madeUp({
    key: "one",
    name: "One",
    label: ["One", "1 course, 52 tasks"],
    lead: 3,
    spread: 1.5,
    hours: HOURS_NIGHT,
    courses: [{ code: "DD1001", name: "Satu-satunya", sks: 4, attended: 40, held: 40, materials: 5, tasks: 52 }],
    sksPassed: 130,
    graduationSks: 144,
    ipk: 3.4,
  }),
  madeUp({
    key: "early",
    name: "Early",
    label: ["Early", "40 days early"],
    lead: 80,
    spread: 0.9,
    hours: HOURS_DAY,
    courses: [
      { code: "EE1001", name: "Satu", sks: 3, attended: 26, held: 28, materials: 5, tasks: 7 },
      { code: "EE1002", name: "Dua", sks: 3, attended: 14, held: 14, materials: 5, tasks: 6 },
    ],
    fixed: [{ code: "EE1001", title: "Tugas Jauh Hari", due: wib(2026, 12, 1, 23, 59), sent: wib(2026, 10, 22, 10, 0) }],
    sksPassed: 60,
    graduationSks: 144,
    ipk: 3.9,
  }),
  madeUp({
    key: "three",
    name: "Three",
    label: ["Three", "3 tasks"],
    lead: 20,
    spread: 1,
    hours: HOURS_DAY,
    courses: [
      { code: "FF1001", name: "Satu", sks: 3, attended: 0, held: 0, materials: 5, tasks: 3 },
      { code: "FF1002", name: "Dua", sks: 3, attended: 15, held: 16, materials: 5, tasks: 0 },
    ],
    sksPassed: 60,
    graduationSks: 144,
    ipk: 3.1,
  }),
  madeUp({
    key: "nine",
    name: "Nine",
    label: ["Nine", "12 courses"],
    lead: 30,
    spread: 1.4,
    late: 0.4,
    hours: HOURS_DAY,
    courses: alike("GG10", [9, 8, 7, 6, 6, 5, 4, 4, 3, 2, 1, 1], (i) => ({ code: `GG10${10 + i}`, attended: 10 + (i % 5), held: i === 3 ? 40 : 14 })),
    sksPassed: 60,
    graduationSks: 144,
    ipk: 3.4,
  }),
];

/** The story the page is handed for a Student; `type` puts another type's card in their hands, to look at it. */
export function storyOf(student: MadeUpStudent, type?: RecapType): RecapStory {
  const facts = recap(student.input);
  return { name: student.name, facts: type ? { ...facts, type } : facts, courses: student.courses, ipk: student.ipk };
}
