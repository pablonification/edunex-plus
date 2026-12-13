// 2 · the course that kept you busiest. First the bands rush past, then the cover fills the card with its code
// down the edge.
import { cover, cv, tiles } from "../art";
import { esc, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import type { Chapter } from "./chapter";

export function top(v: View): Chapter {
  const [first, ...rest] = v.facts.perCourse;
  const course = v.course(first.code);
  const tone: Tone = { a: `oklch(.88 .09 ${course.hue})`, a2: "#5b7cff" };
  const codes = `<span>${esc(v.courses.map((c) => c.code).join(" · "))} ·</span>`;
  const bands = [0, 1, 2, 3, 4, 5]
    .map((r) =>
      r % 2 === 0
        ? `<div class="band"><div class="run${r % 4 ? " rev" : ""}" style="--t:${14 + r * 3}s">${tiles(v.courses, r).repeat(2)}</div></div>`
        : `<div class="band txt"><div class="run x${r === 3 ? " rev" : " ol"}" style="--t:${16 + r * 2}s">${codes.repeat(3)}</div></div>`,
    )
    .join("");

  // Tasks always; materials and attendance when they are known.
  const stats: [label: string, value: number | string][] = [[say.top.tasks, first.count]];
  if (course.materials != null) stats.push([say.top.materials, course.materials]);
  const seat = v.facts.attendance.rows.find((row) => row.code === first.code);
  if (seat) stats.push([say.top.present, `${seat.attended}/${seat.held}`]);

  const el = slide(
    "top",
    tone,
    `<div class="tease bands" data-ms="3800">${bands}<div class="tag">${say.top.tease}</div></div>
    <div class="body">
      <div class="cv herocv">${cover(course)}</div>
      <div class="x vcode">${esc(course.code)}</div><div class="grain"></div>
      <div class="pad">
        <div class="sp"></div>
        <p class="k rise" style="max-width:270px">${say.top.lead}</p>
        <h2 class="x title rise" style="--i:1" data-shrink="130" data-from="45">${esc(course.name)}</h2>
        <div class="tbl rise" style="--i:2;--cols:${stats.length}">${stats
          .map(([label, value]) => `<div><span>${label}</span><b class="x"${typeof value === "number" ? ` data-count="${value}"` : ""}>${value}</b></div>`)
          .join("")}</div>
        <p class="sub rise" style="--i:3">${say.top.next}</p>
        <div class="rows">${rest
          .slice(0, 2)
          .map((next, i) => {
            const other = v.course(next.code);
            return `<div class="row rise" style="--i:${4 + i}"><span class="rk">${i + 2}</span>${cv(other)}<div class="nm"><div>${esc(other.name)}</div><small>${esc(other.code)} · <span>${say.top.tasksOf(next.count)}</span></small></div></div>`;
          })
          .join("")}</div>
      </div>
    </div>`,
  );
  return { id: "top", el, tone };
}
