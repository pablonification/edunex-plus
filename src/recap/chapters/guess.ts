// 5 · the hour you hand in: a guess first, then the 24 hours as a dial, midnight at the top, with the verdict
// turning slowly round it.
import type { DayPart } from "../../core/recap";
import { find, slide, type Tone } from "../dom";
import { rng } from "../seeded";
import type { View } from "../view";
import { say } from "../words";
import type { Chapter } from "./chapter";

const PARTS: readonly DayPart[] = [0, 1, 2, 3];
const partOf = (hour: number): DayPart => (hour >= 6 && hour < 12 ? 0 : hour >= 12 && hour < 18 ? 1 : hour >= 18 && hour < 22 ? 2 : 3);

export function guess(v: View): Chapter {
  const tone: Tone = { a: "#9cc9ff", a2: "#7c5cff" };
  const { hours, handedIn } = v.facts;
  const c = 200;
  const r0 = 100;
  const max = Math.max(...hours.byHour);
  // One hour lit when it stands alone; otherwise every hour of the winning part of the day that has an answer in it.
  const lit = (hour: number) => (hours.clearPeak ? hour === hours.peak : partOf(hour) === hours.part && hours.byHour[hour] > 0);
  let dial = "";
  hours.byHour.forEach((answers, hour) => {
    const a = (hour / 24) * Math.PI * 2 - Math.PI / 2;
    const length = 8 + (answers / max) * 56;
    const cos = Math.cos(a);
    const sin = Math.sin(a);
    dial += `<line class="${lit(hour) ? "hi" : ""}" pathLength="1" style="--j:${hour}" x1="${c + r0 * cos}" y1="${c + r0 * sin}" x2="${c + (r0 + length) * cos}" y2="${c + (r0 + length) * sin}"/>`;
  });
  for (const hour of [0, 6, 12, 18]) {
    const a = (hour / 24) * Math.PI * 2 - Math.PI / 2;
    dial += `<text x="${c + 173 * Math.cos(a)}" y="${c + 173 * Math.sin(a)}">${String(hour).padStart(2, "0")}</text>`;
  }
  const ring = `${say.guess.ring(hours.part)}  ✦  `;
  dial += `<text class="big" x="${c}" y="${c - 6}">${say.guess.big(hours)}</text><text class="cap" x="${c}" y="${c + 26}">${say.guess.cap}</text>`;
  dial += `<defs><path id="recap-ringpath" d="M200,200 m-183,0 a183,183 0 1,1 366,0 a183,183 0 1,1 -366,0"/></defs><g class="spin"><text class="ringt"><textPath href="#recap-ringpath" textLength="1146" lengthAdjust="spacing">${ring.repeat(Math.max(3, Math.round(132 / ring.length)))}</textPath></text></g>`;

  const sky = rng(7);
  const stars = Array.from(
    { length: 34 },
    () =>
      `<i style="left:${(sky() * 100).toFixed(1)}%;top:${(sky() * 100).toFixed(1)}%;--dl:${(-sky() * 3).toFixed(2)}s;opacity:${(0.3 + sky() * 0.6).toFixed(2)}"></i>`,
  ).join("");

  const el = slide(
    "guess",
    tone,
    `<div class="motif"></div><div class="stars">${stars}</div><div class="grain"></div>
    <div class="body"><div class="pad">
      <div class="q">
        <div class="sp"></div>
        <p class="k rise">${say.guess.lead}</p>
        <h3 class="x rise" style="--i:1">${say.guess.question}</h3>
        <div class="opts">${PARTS.map(
          (part) =>
            `<button class="opt rise" style="--i:${part + 3}" data-ui data-opt="${part}"><b class="x">${say.guess.part(part)}</b><span>${say.guess.hours(part)}</span></button>`,
        ).join("")}</div>
        <div class="sp"></div>
      </div>
      <div class="ans">
        <p class="k center rise verdict"></p>
        <div class="sp"></div>
        <svg class="clock" viewBox="0 0 400 400">${dial}</svg>
        <div class="sp"></div>
        <p class="n center rise" style="--i:7">${say.guess.note(hours, handedIn)}</p>
      </div>
    </div></div>`,
  );
  const verdict = find(el, ".verdict");
  const answer = (pick: DayPart) => {
    verdict.textContent = pick === hours.part ? say.guess.right : say.guess.wrong(hours.part);
    el.classList.add("answered");
  };
  for (const part of PARTS) find(el, `[data-opt="${part}"]`).addEventListener("click", () => answer(part));
  return { id: "guess", el, tone, settle: () => answer(hours.part) };
}
