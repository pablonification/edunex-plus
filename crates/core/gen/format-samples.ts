// What the TypeScript time words say (makeFormat in src/core/format.ts, and src/core/intl.ts), for
// crates/core/tests/format.rs: the same moments in both languages, on a computer set to WIB.
//
//   TZ=Asia/Jakarta node_modules/.bin/jiti crates/core/gen/format-samples.ts > crates/core/tests/samples/format.json
import { makeFormat } from "../../../src/core/format";
import { pluralOf, relativeTime } from "../../../src/core/intl";

const now = Date.parse("2026-10-08T08:12:00+07:00");
const at = (iso: string) => Date.parse(`${iso}+07:00`);
const whens = [
  "2026-10-08T08:12:30",
  "2026-10-08T08:40:00",
  "2026-10-08T14:12:00",
  "2026-10-08T23:59:00",
  "2026-10-09T00:30:00",
  "2026-10-07T20:16:00",
  "2026-10-12T23:00:00",
  "2026-11-13T23:59:00",
  "2026-10-01T07:00:00",
  "2026-09-01T07:00:00",
].map(at);
const out: Record<string, unknown> = {};
for (const lang of ["id", "en"] as const) {
  const f = makeFormat(lang, now);
  out[lang] = {
    time: whens.map(f.time),
    weekday: whens.map(f.weekday),
    weekdayShort: whens.map(f.weekdayShort),
    dayMonth: whens.map(f.dayMonth),
    dateLong: whens.map(f.dateLong),
    relativeDay: whens.map(f.relativeDay),
    dueLabel: whens.map(f.dueLabel),
    dayTime: whens.map(f.dayTime),
    dayTimeWord: whens.map(f.dayTimeWord),
    fromNow: whens.map(f.fromNow),
    countdown: whens.map(f.countdown),
    dayOffset: whens.map(f.dayOffset),
    dayTimeRange: f.dayTimeRange(whens[2]!, whens[3]!),
    timeRange: f.timeRange(whens[1]!, whens[2]!),
    dayRange: [f.dayRange("2026-10-12", "2026-10-16"), f.dayRange("2026-11-30", "2026-12-11"), f.dayRange("2026-10-12", "2026-10-12")],
    greeting: [6, 11, 13, 16, 19].map((h) => makeFormat(lang, at(`2026-10-08T${String(h).padStart(2, "0")}:00:00`)).greeting()),
    term: ["2026-1", "2026-2", "2026-3", "x"].map(f.term),
    fileSize: [512, 2048, 1990000, 1048576].map(f.fileSize),
    number: [f.number(3.256), f.number(12345.675), f.number(2, 1)],
    list: [f.list([]), f.list(["UTS"]), f.list(["UTS", "UAS"]), f.list(["UTS", "Tugas", "UAS"])],
    relative: [
      [-2, "day"],
      [2, "day"],
      [0, "hour"],
      [5, "minute"],
      [-1, "hour"],
      [1234, "day"],
      [-1, "minute"],
    ].map(([v, u]) => relativeTime(lang)(v as number, u as "day")),
    plural: [0, 1, 2, -1].map(pluralOf(lang)),
  };
}
console.log(JSON.stringify(out));
