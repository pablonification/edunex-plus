// 1 · tasks handed in: words top left, the number bottom right, its noun standing up beside it.
// One brick per Task, a column per course. The bricks grow when there are few, so the chart never looks empty, and
// shrink when there are many, so the tallest column always fits.
import { esc, fill, find, html, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { BACKDROP, type Chapter, tease } from "./chapter";

/** The columns: one per course, most Tasks first. Past seven courses the smallest share one last "+N" column, so the counts still add up to the big number and every code fits. */
export function taskColumns(v: View): { count: number; label: string; color: string }[] {
  const per = v.facts.perCourse;
  const more = per.length > 7 ? per.slice(6) : [];
  const columns = (more.length ? per.slice(0, 6) : per).map((c) => ({ count: c.count, label: c.code, color: `oklch(.8 .14 ${v.course(c.code).hue})` }));
  if (more.length) columns.push({ count: more.reduce((sum, c) => sum + c.count, 0), label: `+${more.length}`, color: "oklch(.8 0 0)" });
  return columns;
}

export function tasks(v: View): Chapter {
  const tone: Tone = { a: "#cdb4ff", a2: "#5b7cff" };
  const { handedIn, perCourse } = v.facts;
  const el = slide(
    "tasks",
    tone,
    `${BACKDROP}
    ${tease(esc(say.tasks.tease(handedIn)), esc(say.tasks.teaseSub(handedIn)))}
    <div class="body"><div class="pad">
      <p class="k rise">${say.tasks.lead}</p>
      <p class="n rise" style="--i:1;margin-top:4px">${html(say.tasks.across(perCourse))}</p>
      <div class="eq"></div>
      <div class="sp"></div>
      <div class="dg rise" style="--i:8"><span class="x ol up">${say.tasks.unit}</span><span class="x big" data-count="${handedIn}" style="font-size:${handedIn > 99 ? 150 : 200}px">${handedIn}</span></div>
    </div></div>`,
  );
  const eq = find(el, ".eq");
  const columns = taskColumns(v);
  const layout = (short: number) => {
    // The room the bricks get: less on a short phone, where the card itself is shorter.
    const room = 250 - short / 2;
    const max = Math.max(...columns.map((c) => c.count));
    let gap = max > 20 ? 2 : max > 8 ? 4 : 6;
    let height = Math.min(56, Math.floor((room - (max - 1) * gap) / max));
    // A column too tall for bricks of two with gaps of two: the gap goes down to one, then the brick too.
    if (height < 2) {
      gap = 1;
      height = Math.max(1, Math.floor((room - (max - 1)) / max));
    }
    // And past what even those can stack in the room, a column draws the bricks that fit: the number over it stays the count.
    const most = Math.floor((room + gap) / (height + gap));
    const width = Math.min(110, Math.floor((348 - (columns.length - 1) * 8) / columns.length));
    eq.style.setProperty("--bw", `${width}px`);
    eq.style.setProperty("--bh", `${height}px`);
    eq.style.setProperty("--gap", `${gap}px`);
    fill(
      eq,
      columns
        .map((c, i) => {
          const bricks = Array.from({ length: Math.min(c.count, most) }, (_, j) => `<u style="--j:${i * 2 + j}"></u>`).join("");
          return `<div class="c" style="--col:${c.color}">${bricks}<b class="cn rise" style="--i:${i + 4}">${c.count}</b><em>${esc(c.label)}</em></div>`;
        })
        .join(""),
    );
  };
  layout(0);
  return { id: "tasks", el, tone, layout };
}
