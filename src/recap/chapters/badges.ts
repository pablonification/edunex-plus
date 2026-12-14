// 8 · badges: coins that catch the light. Only the ones this Student earned.
import { esc, slide, type Tone } from "../dom";
import type { View } from "../view";
import { badge, say } from "../words";
import { BACKDROP, type Chapter, tease } from "./chapter";

export function badges(v: View): Chapter {
  const tone: Tone = { a: "#fff", a2: "#ffb3ec", m1: "#b9d7ff", m2: "#ffb3ec" };
  const earned = v.facts.badges.map(badge);
  const el = slide(
    "badges",
    tone,
    `${BACKDROP}
    ${tease(say.badges.tease, say.badges.teaseSub)}
    <div class="body"><div class="pad">
      <p class="k rise">${say.badges.lead}</p>
      <h2 class="x h34 rise" style="--i:1">${say.badges.headline(earned.length)}</h2>
      <div class="coins" data-n="${earned.length}">${earned
        .map(
          (coin, i) =>
            `<div class="coin" style="--i:${i}"><div class="face"><b class="x">${esc(coin.big)}</b><small>${esc(coin.small)}</small></div><p>${esc(coin.label)}</p></div>`,
        )
        .join("")}</div>
      <div class="sp"></div>
    </div></div>`,
  );
  return { id: "badges", el, tone };
}
