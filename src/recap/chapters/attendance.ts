// 7 · attendance: a row of marks per course, a sticker, and a sentence. One mark per Class session held, filled for
// each the Student was at. SIX gives the counts only, so the marks say how many, never which ones.
import type { Recap } from "../../core/recap";
import { esc, html, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { type Chapter, FLOOD, tease } from "./chapter";

type Row = Recap["attendance"]["rows"][number];
/** The height the rows share. */
const BOX = 232;

/**
 * How the rows are set. Few courses: the code and the count sit above a wide row of marks ("roomy"). Many: one
 * compact line each, spread to fill. The marks are as big as fits the box, on one line while that keeps them a good
 * size; a course with very many sessions wraps onto a second line instead of shrinking to specks.
 */
export function attendanceRows(rows: readonly Row[]): { roomy: boolean; dot: number; gap: number } {
  const tall = (dot: number, wide: number, head: number, wrap: boolean) =>
    rows.reduce((sum, row) => {
      const lines = Math.max(1, Math.ceil(row.held / Math.floor((wide + 3) / (dot + 3))));
      return sum + (lines > 1 && !wrap ? Number.POSITIVE_INFINITY : Math.max(13, head + lines * dot + (lines - 1) * 3));
    }, 0);
  const largest = (from: number, to: number, wide: number, head: number, between: number, wrap: boolean) => {
    for (let dot = from; dot >= to; dot--) if (tall(dot, wide, head, wrap) + (rows.length - 1) * between <= BOX) return dot;
    return 0;
  };
  const wide = largest(22, 12, 348, 20, 12, false) || largest(22, 8, 348, 20, 12, true);
  if (rows.length <= 5 && wide >= 8) return { roomy: true, dot: wide, gap: 12 };
  // Wrapped rows want a clearer gap than the 3px between their own lines, when there is room for one.
  const oneLine = largest(13, 8, 240, 0, 4, false);
  const airy = oneLine ? 0 : largest(13, 6, 240, 0, 8, true);
  const dot = oneLine || airy || largest(13, 4, 240, 0, 4, true) || 4;
  const gap = rows.length > 1 ? Math.max(airy ? 8 : 4, Math.min(20, Math.floor((BOX - tall(dot, 240, 0, true)) / (rows.length - 1)))) : 0;
  return { roomy: false, dot, gap };
}

export function attendance(v: View): Chapter {
  const tone: Tone = { a: "#86efc0", a2: "#d8f25c" };
  const att = v.facts.attendance;
  const percent = att.percent ?? 0;
  const { roomy, dot, gap } = attendanceRows(att.rows);
  let j = 0;
  const rows = att.rows
    .map((row) => {
      const marks = Array.from({ length: row.held }, (_, i) => `<i class="${i < row.attended ? "" : "ab"}" style="--j:${j++}"></i>`).join("");
      return `<div class="arow"><em>${esc(row.code)}</em><div class="dots">${marks}</div><span>${row.attended}/${row.held}</span></div>`;
    })
    .join("");
  const el = slide(
    "attendance",
    tone,
    `${FLOOD}
    ${tease(say.attendance.tease(percent), say.attendance.teaseSub(percent))}
    <div class="body">
      <div class="pad">
        <p class="k rise">${say.attendance.lead}</p>
        <div class="arows${roomy ? " roomy" : ""}" style="--dot:${dot}px;--gap:${gap}px">${rows}</div>
        <div class="sp"></div>
        <p class="x say rise" style="--i:6">${html(say.attendance.headline(att))}</p>
        <p class="n rise" style="--i:8">${html(say.attendance.note(att))}</p>
      </div>
      <!-- Under 75% the big percentage is left off: the chapter leads with the Student's best course instead. -->
      <div class="sticker"${percent < 75 ? " hidden" : ""}><b class="x"><span data-count="${percent}" data-delay="600">${percent}</span>%</b><span>${say.attendance.sticker}</span></div>
    </div>`,
    true,
  );
  return { id: "attendance", el, tone };
}
