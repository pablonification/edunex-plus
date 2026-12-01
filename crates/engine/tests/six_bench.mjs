#!/usr/bin/env node
// How long the TypeScript engine takes over SIX's recorded pages on Node: parsing each page (cheerio/slim) and
// reading it (the SIX reader for it), for the Rust numbers in six_bench.rs to be set beside.
//
//   node crates/engine/tests/six_bench.mjs
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "cheerio/slim";
import { loadTs } from "../../core/gen/load-ts.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const six = await loadTs(
  root,
  "six-bench",
  [
    'export { readStatusPage } from "./src/engine/sources/six/status.ts";',
    'export { readTimetable } from "./src/engine/sources/six/timetable.ts";',
    'export { readTranscript } from "./src/engine/sources/six/readers/transcript.ts";',
    'export { readProgress } from "./src/engine/sources/six/readers/progress.ts";',
    'export { readKrs } from "./src/engine/sources/six/readers/krs.ts";',
    'export { readBills } from "./src/engine/sources/six/readers/bills.ts";',
    'export { readCurriculumList } from "./src/engine/sources/six/readers/curriculum-list.ts";',
    'export { readCurriculumStructure } from "./src/engine/sources/six/readers/curriculum-structure.ts";',
    'export { readSchemes } from "./src/engine/sources/six/readers/schemes.ts";',
    'export { readSyllabus } from "./src/engine/sources/six/readers/syllabus.ts";',
  ].join("\n"),
);
const page = (name) => readFileSync(path.join(root, "test/fixtures/six", name), "utf8");
const IPK = { value: 3.26, sks: 125 };
export const PAGES = [
  ["statusmhs.html", (html) => six.readStatusPage(html, "18223901")],
  ["kelas-jadwal-mahasiswa-2021000001.html", (html) => six.readTimetable(html, "202610")],
  ["statusmhs-transkrip-historis-2021000001.html", (html) => six.readTranscript(html, IPK)],
  ["statusmhs-transkrip-kurikulum-2021000001.html", (html) => six.readProgress(html)],
  ["registrasi-rencanastudi-2021000001.html", (html) => six.readKrs(html)],
  ["keuangan.html", (html) => six.readBills(html)],
  ["kurikulum-kurikulum-list.html", (html) => six.readCurriculumList(html)],
  ["kurikulum-kurikulum-1047-struktur.html", (html) => six.readCurriculumStructure(html)],
  ["statusmhs-program-integrasi-riwayat-2021000001.html", (html) => six.readSchemes(html)],
  ["kurikulum-silabus-47837-view.html", (html) => six.readSyllabus(html, "47837")],
];

/** Median ms per run of `work`, after warming up, over about a second. */
function time(work) {
  for (let i = 0; i < 20; i++) work();
  const runs = [];
  const until = performance.now() + 1000;
  while (performance.now() < until || runs.length < 20) {
    const start = performance.now();
    work();
    runs.push(performance.now() - start);
  }
  runs.sort((a, b) => a - b);
  return runs[Math.floor(runs.length / 2)];
}

const rows = PAGES.map(([name, read]) => {
  const html = page(name);
  return { page: name, kb: Math.round(html.length / 1024), parseMs: time(() => load(html)), readMs: time(() => read(html)) };
});
console.log(JSON.stringify(rows, null, 1));
