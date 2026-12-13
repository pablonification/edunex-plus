// 0 · cover: a strip of covers, the name set as a poster, and who made it.
import { LOGO, PARTNER, tiles } from "../art";
import { esc, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { BACKDROP, type Chapter } from "./chapter";

export function cover(v: View): Chapter {
  const tone: Tone = { a: "#fff", a2: "#b05aff", m1: "#2f6feb", m2: "#b05aff" };
  const [name, year] = say.brand(v.facts.term).split(" ");
  const el = slide(
    "cover",
    tone,
    `${BACKDROP}
    <div class="body">
      <div class="strip"><div class="run" style="--t:46s">${tiles(v.courses, 0).repeat(2)}</div></div>
      <div class="pad">
        <div class="sp"></div>
        <p class="k rise" style="--i:0">${esc(say.cover.hello(v.story.name))}</p>
        <h1 class="cover-t"><span class="x rise" style="--i:1" data-fit="348">${esc(name)}</span><span class="x ol rise" style="--i:2" data-fit="262">${esc(year)}</span></h1>
        <div class="chips rise" style="--i:3"><span class="pill glass">${esc(say.term(v.facts.term))}</span></div>
        <div class="made rise" style="--i:5">
          <div class="logo">${LOGO}</div>${say.app}<em>×</em><div class="gs">${PARTNER}</div>${say.partner}
        </div>
      </div>
    </div>`,
  );
  return { id: "cover", el, tone };
}
