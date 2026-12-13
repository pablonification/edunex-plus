// 6 · closest call: the time it went in, stacked as tall as the card, and what was left on the clock: seconds,
// minutes or hours.
import type { RecapHandIn } from "../../core/recap";
import { esc, slide, type Tone } from "../dom";
import { type View, wibClock } from "../view";
import { say } from "../words";
import { type Chapter, FLOOD, tease } from "./chapter";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const p2 = (n: number) => String(n).padStart(2, "0");

export function close(v: View, closest: RecapHandIn): Chapter {
  const tone: Tone = { a: "#ff6f52", a2: "#ffb23e" };
  const { onTime, late, missed, untimed } = v.facts.deadlines;
  const lead = v.lead;
  const sent = wibClock(closest.sentAt);
  const due = wibClock(closest.dueAt);

  // The ring of sixty ticks: one per second or per minute left, or the share of six hours.
  // In its middle the figure counts down from sixty; with hours left it is written out.
  const ticks = lead < MINUTE ? Math.floor(lead / 1000) : lead < HOUR ? Math.floor(lead / MINUTE) : Math.round((lead / (6 * HOUR)) * 60);
  const middle =
    lead < HOUR
      ? `<div class="mid x thump" data-count="${ticks}" data-from="60" data-dur="1000" data-delay="700" data-linear>${ticks}</div>`
      : `<div class="mid x thump" style="font-size:29px">${Math.floor(lead / HOUR)}:${p2(Math.floor((lead % HOUR) / MINUTE))}</div>`;
  let ring = "";
  for (let i = 0; i < 60; i++) {
    const a = (i / 60) * Math.PI * 2 - Math.PI / 2;
    const cos = Math.cos(a);
    const sin = Math.sin(a);
    ring += `<line class="${i >= ticks ? "off" : ""}" style="--j:${59 - i}" x1="${160 + 122 * cos}" y1="${160 + 122 * sin}" x2="${160 + 150 * cos}" y2="${160 + 150 * sin}"/>`;
  }

  const el = slide(
    "close",
    tone,
    `${FLOOD}
    ${tease(say.close.tease(onTime, late, missed + untimed), say.close.teaseSub(lead, late))}
    <div class="body"><div class="pad">
      <p class="k rise">${say.close.lead}</p>
      <div class="stamp">
        <span class="x ol rise" style="--i:1">${p2(sent.hour)}</span><span class="x ol rise" style="--i:2">${p2(sent.minute)}</span><span class="x rise" style="--i:3" data-count="${sent.second}" data-pad="2" data-delay="1000" data-dur="900" data-linear>${p2(sent.second)}</span>
      </div>
      <div class="badge rise" style="--i:4">
        <div class="ringwrap"><svg class="ring" viewBox="0 0 320 320">${ring}</svg>${middle}</div>
        <p>${say.close.left(lead)}</p>
      </div>
      <div class="sp"></div>
      <p class="x t5 rise" style="--i:9" data-shrink="62" data-from="30">${esc(closest.title)}</p>
      <p class="m rise" style="--i:10">${esc(say.close.closed(closest.courseCode, due.hour, due.minute))}</p>
      <p class="n rise" style="--i:11">${say.close.note(lead)}</p>
    </div></div>`,
    true,
  );
  return { id: "close", el, tone };
}
