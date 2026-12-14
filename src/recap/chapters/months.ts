// 3 · month by month: the months as headlines, the course with the most Tasks due in each beside it.
// A month with none is "quiet".
import { cv } from "../art";
import { esc, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { type Chapter, FLOOD } from "./chapter";

export function months(v: View): Chapter {
  const tone: Tone = { a: "#d8f25c", a2: "#5cf2b0" };
  const list = v.facts.months;
  const rows = list
    .map((m, i) => {
      const name = `<span class="x mo${i % 2 ? " ol" : ""}">${say.months.name(m.month)}</span>`;
      // A course that shared the top of its month is named with how many shared it: "IF3110 +2", "3 tasks each".
      return m.top
        ? `<div class="mrow rise" style="--i:${i + 1}">${name}<div class="mc"><b class="x">${esc(m.top.code)}${m.top.tied ? `<span class="tie">${say.months.others(m.top.tied)}</span>` : ""}</b><small>${say.months.tasksOf(m.top.count, m.top.tied)}</small></div>${cv(v.course(m.top.code))}</div>`
        : `<div class="mrow quiet rise" style="--i:${i + 1}">${name}<div class="mc"><small>${say.months.quiet}</small></div></div>`;
    })
    .join("");
  const el = slide(
    "months",
    tone,
    `${FLOOD}
    <div class="body"><div class="pad">
      <p class="k rise">${say.months.lead}</p>
      <div class="sp"></div>
      <div class="months" style="--mh:${Math.min(88, Math.floor(440 / list.length))}px">${rows}</div>
      <div class="sp"></div>
    </div></div>`,
    true,
  );
  return { id: "months", el, tone };
}
