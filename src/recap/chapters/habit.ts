// 4 · how early you hand in: every hand-in as a dot, by how long before its deadline, on a scale that tightens
// towards the deadline line on the right. Under it, the usual gap as two lines set to the card's width.
import { fill, find, slide, type Tone } from "../dom";
import type { View } from "../view";
import { gapLines, say } from "../words";
import { BACKDROP, type Chapter, tease } from "./chapter";

const HOUR = 3_600_000;
const WIDTH = 348;

interface Dot {
  x: number;
  y: number;
  late: boolean;
  hot: boolean;
}

/**
 * Where every dot goes, in a box this tall. The left edge is 7 days, or 14 or 30 for a Student who hands in earlier
 * than that. A late one sits past the line, hollow. Dots are as big as the count allows, then smaller until every one
 * of them lands inside the box.
 */
export function swarm(onTimeLeads: readonly number[], lateBy: readonly number[], height: number) {
  const n = onTimeLeads.length + lateBy.length;
  const hasLate = lateBy.length > 0;
  // The line moves left only when a big share was late, so those dots get the room they need.
  const line = hasLate ? Math.round(WIDTH * (0.82 - 0.4 * Math.max(0, lateBy.length / n - 0.25))) : WIDTH - 5;
  const far = Math.max(1, ...onTimeLeads.map((lead) => lead / HOUR));
  const span = far <= 168 ? 168 : far <= 336 ? 336 : 720;
  const lo = Math.log(0.01);
  const hi = Math.log(span);
  const want = n <= 12 ? 26 : n <= 22 ? 20 : n <= 36 ? 16 : 14;
  const closest = Math.min(...onTimeLeads);

  const lay = (size: number) => {
    const xOf = (hours: number) => size / 2 + 2 + (1 - (Math.log(Math.min(span, Math.max(0.01, hours))) - lo) / (hi - lo)) * (line - size - 6);
    const lateX = (hours: number) =>
      line + size / 2 + 6 + ((Math.log(Math.min(72, Math.max(0.02, hours))) - Math.log(0.02)) / (Math.log(72) - Math.log(0.02))) * (WIDTH - line - size - 8);
    let hot = false;
    const dots: Dot[] = onTimeLeads
      // The closest call glows; only one dot does, when two were as close.
      .map((lead) => ({ x: xOf(lead / HOUR), y: Number.NaN, late: false, hot: lead === closest && !hot && (hot = true) }))
      .concat(lateBy.map((by) => ({ x: lateX(by / HOUR), y: Number.NaN, late: true, hot: false })))
      .sort((p, q) => p.x - q.x);
    const placed: Dot[] = [];
    let fits = true;
    for (const dot of dots) {
      for (let k = 0; k < 60 && Number.isNaN(dot.y); k++) {
        const y = height / 2 + Math.ceil(k / 2) * (size * 0.58) * (k % 2 ? -1 : 1);
        if (y - size / 2 < 0 || y + size / 2 > height) continue;
        if (placed.every((p) => Math.hypot(p.x - dot.x, p.y - y) > size + 2)) dot.y = y;
      }
      if (Number.isNaN(dot.y)) {
        fits = false;
        dot.y = size / 2 + ((placed.length * 53) % (height - size));
      }
      placed.push(dot);
    }
    return { size, xOf, dots, fits };
  };
  const sizes = [26, 20, 16, 14, 11, 9, 7, 5].filter((size) => size <= want);
  let got = lay(sizes[0]);
  for (const size of sizes) {
    got = lay(size);
    if (got.fits) break;
  }
  return { ...got, line, span, far, hasLate };
}

export function habit(v: View): Chapter {
  const tone: Tone = { a: "#ff9ad5", a2: "#ff7a59" };
  const [first, second] = gapLines(v.median);
  const el = slide(
    "habit",
    tone,
    `${BACKDROP}
    ${tease(say.habit.tease, say.habit.teaseSub)}
    <div class="body"><div class="pad">
      <p class="k rise">${say.habit.lead}</p>
      <div class="swarm"></div>
      <div class="axis rise" style="--i:4"></div>
      <div class="sp"></div>
      <div class="stack">
        <span class="x rise" style="--i:6" data-fit="350" data-max="112">${first}</span>
        <span class="x ol rise" style="--i:7" data-fit="350" data-max="112">${second}</span>
        <p class="x tail rise" style="--i:8">${say.habit.tail}</p>
      </div>
      <p class="n rise" style="--i:9">${say.habit.note(v.median, v.lead, v.facts.deadlines.late, v.onTimeLeads.filter((lead) => lead >= 48 * HOUR).length * 2 > v.withDue)}</p>
    </div></div>`,
  );
  const box = find(el, ".swarm");
  const axis = find(el, ".axis");
  const layout = (short: number) => {
    const height = Math.round(196 - short / 2);
    const { size, xOf, dots, line, span, far, hasLate } = swarm(v.onTimeLeads, v.lateBy, height);
    box.style.height = `${height}px`;
    fill(
      box,
      `<div class="dl" style="left:${line}px"></div>` +
        dots
          .map(
            (d, j) =>
              `<div class="d${d.hot ? " hot" : ""}${d.late ? " late" : ""}" style="left:${d.x.toFixed(1)}px;top:${d.y.toFixed(1)}px;--j:${j};width:${size}px;height:${size}px;margin:${-size / 2}px"></div>`,
          )
          .join(""),
    );
    // The marks under it: the two ends always, the ones between only where they have room.
    const beyond = far > span;
    const taken: [number, number][] = [
      [0, beyond ? 50 : span > 168 ? 42 : 34],
      [line - 54, line],
    ];
    const free = (from: number, to: number) => taken.every(([p, q]) => to + 5 < p || from - 5 > q) && taken.push([from, to]);
    let marks = `<span style="left:0">${say.habit.scale(span / 24, beyond)}</span>`;
    for (const [hours, label] of [
      [1, say.habit.hour],
      [24, say.habit.day],
    ] as const) {
      const x = xOf(hours);
      if (free(x - 16, x + 16)) marks += `<span style="left:${x.toFixed(1)}px">${label}</span>`;
    }
    fill(
      axis,
      marks +
        `<span class="end" style="left:${line}px">${say.habit.deadline}</span>` +
        (hasLate ? `<span class="late" style="left:${line + 8}px">${say.habit.late}</span>` : ""),
    );
  };
  layout(0);
  return { id: "habit", el, tone, layout };
}
