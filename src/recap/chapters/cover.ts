// 0 · cover: a strip of covers, the name set as a poster, and who made it.
import { LOGO, PARTNER, tiles } from "../art";
import { esc, find, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { BACKDROP, type Chapter } from "./chapter";

/** Whether anything the story tells is Edunex's: a Task, handed in, missed or only due. */
const fromEdunex = ({ facts }: View) => facts.handedIn + facts.deadlines.missed > 0 || facts.months.some((m) => m.count > 0);

/** The badges counted from what SIX gave: attendance and SKS. */
const SIX_BADGES: ReadonlySet<string> = new Set(["neverMissed", "firstSks", "graduationSks", "sksMark"]);

/**
 * Whether anything the story shows is SIX's: attendance (told from ten sessions counted), SKS (its chapter, or its
 * figure on the card), the IPK, or a badge counted from SIX's (badges show only in their own chapter).
 */
const fromSix = ({ facts, story }: View) =>
  facts.sks.known ||
  facts.chapters.includes("sks") ||
  facts.attendance.held >= 10 ||
  story.ipk !== null ||
  (facts.chapters.includes("badges") && facts.badges.some((badge) => SIX_BADGES.has(badge.kind)));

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
        <p class="k rise" style="--i:0">${esc(say.cover.hello(v.story.name, fromEdunex(v), fromSix(v)))}</p>
        <h1 class="cover-t"><span class="x rise" style="--i:1" data-fit="348" data-max="138">${esc(name)}</span><span class="x ol rise" style="--i:2" data-fit="262" data-max="152">${esc(year)}</span></h1>
        <div class="chips rise" style="--i:3"><span class="pill glass">${esc(say.term(v.facts.term))}</span></div>
        <div class="made rise" style="--i:5">
          <div class="logo">${LOGO}</div>${say.app}<em>×</em><div class="gs">${PARTNER}</div>${say.partner}
        </div>
      </div>
    </div>`,
  );
  // The two lines are sized to the card's width, up to the size the poster face gives them: a phone without that face
  // draws a narrower one, and unbounded the lines would grow tall enough to push the greeting into the covers.
  // On a shorter card the words come up towards the strip of covers: it moves up and draws smaller, out of their way.
  const strip = find(el, ".strip");
  const layout = (short: number) => {
    strip.style.top = `${104 - Math.round(short * 0.55)}px`;
    strip.style.transform = `rotate(-7deg) scale(${(1 - Math.min(short, 72) / 360).toFixed(3)})`;
  };
  layout(0);
  return { id: "cover", el, tone, layout };
}
