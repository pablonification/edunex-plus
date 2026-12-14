// 11 · share: the picture to share, and the switches for what goes on it. Grades are off until chosen; so is
// attendance when it isn't a number to show off.
import { cv, dress, LOGO, PARTNER, typeArt } from "../art";
import { esc, find, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { BACKDROP, type Chapter } from "./chapter";

type Part = keyof typeof say.share.pick;

/** What can go on the picture for this Student, whether it starts on, and the figure it shows. */
export function shareParts(v: View): { id: Part; on: boolean; value?: string }[] {
  const { facts, story } = v;
  const parts: { id: Part; on: boolean; value?: string }[] = [
    { id: "type", on: true },
    { id: "tasks", on: true, value: String(facts.handedIn) },
  ];
  // Only a load that is known whole: a Student without SIX would read "0 SKS", one unread course a sum too small.
  if (facts.sks.known) parts.push({ id: "sks", on: true, value: String(facts.sks.now) });
  const { held, percent } = facts.attendance;
  if (held >= 10 && percent !== null) parts.push({ id: "attendance", on: percent >= 85, value: `${percent}%` });
  if (story.ipk !== null) parts.push({ id: "ipk", on: false, value: say.sks.ipkValue(story.ipk) });
  return parts;
}

export function share(v: View): Chapter {
  const tone: Tone = { a: "#fff", a2: "#d6409f", m1: "#2f6feb", m2: "#d6409f" };
  const kind = v.facts.type;
  const parts = shareParts(v);
  const hidden = (on: boolean) => (on ? "" : " hidden");
  const figures = parts
    .filter((part) => part.id !== "type")
    .map(
      (part) =>
        `<div data-part="${part.id}"${hidden(part.on)}><b class="x">${esc(part.value ?? "")}</b><span>${part.id === "tasks" ? say.share.tasksCaption(v.facts.handedIn) : say.share.caption[part.id as Exclude<Part, "type">]}</span></div>`,
    )
    .join("");
  const el = slide(
    "share",
    tone,
    `${BACKDROP}
    <div class="body"><div class="pad" style="top:72px;bottom:22px">
      <p class="x bye center rise">${say.share.bye}</p>
      <p class="n center rise" style="--i:1;margin-top:6px">${say.share.lead}</p>
      <div class="poster">
        ${typeArt(kind, ' data-part="type"')}
        <div class="ph"><span class="logo">${LOGO}</span>${esc(say.brand(v.facts.term))}<span>${esc(say.term(v.facts.term))}</span></div>
        <div class="pb">
          <h3 class="x" data-part="type">${say.type.name(kind)}</h3>
          <div class="pg">${figures}</div>
          <div>${v.facts.perCourse
            .slice(0, 3)
            .map((c) => `<div class="pr">${cv(v.course(c.code))}<span>${esc(v.course(c.code).name)}</span></div>`)
            .join("")}</div>
        </div>
        <div class="pf"><span class="logo">${LOGO}</span>${say.app}<i></i><span class="gs">${PARTNER}</span>${say.partner}</div>
      </div>
      <div class="sp"></div>
      <div class="picks rise" style="--i:6">${parts.map((part) => `<button class="pick" data-ui data-pick="${part.id}" aria-pressed="${part.on}">${say.share.pick[part.id]}</button>`).join("")}</div>
      <div class="acts rise" style="--i:7">
        <button class="btn glass" data-ui data-act="save">${say.share.save}</button>
        <button class="btn pri" data-ui data-act="share">${say.share.share}</button>
      </div>
    </div></div>`,
  );
  const poster = find(el, ".poster");
  dress(poster, kind);
  find(el, ".picks").addEventListener("click", (event) => {
    const pick = (event.target as Element).closest<HTMLElement>(".pick");
    if (!pick) return;
    const on = pick.getAttribute("aria-pressed") !== "true";
    pick.setAttribute("aria-pressed", String(on));
    for (const part of poster.querySelectorAll<HTMLElement>(`[data-part="${pick.dataset.pick}"]`)) part.hidden = !on;
  });
  return { id: "share", el, tone };
}
