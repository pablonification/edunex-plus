// 9 · SKS, and grades kept private: the card is a measuring cup, filled to where the Student is. IPK sits above it,
// blurred until tapped.
import { find, slide, type Tone } from "../dom";
import type { View } from "../view";
import { say } from "../words";
import { BACKDROP, type Chapter, tease } from "./chapter";

/**
 * The cup's three bands as shares of its height: still to take, under way, passed. Each keeps room for its words, so
 * a first-year's or a final-year's cup still reads. `exact` says no band had to be stretched: only then are the
 * ruler's marks true.
 */
export function cupShares(now: number, passed: number, target: number, left: number) {
  const floor = (value: number, min: number) => (value > 0 ? Math.max(value / target, min) : 0);
  const share = { rest: Math.max(left / target, 0.24), now: floor(now, 0.13), done: floor(passed, 0.13) };
  return { ...share, exact: share.rest === left / target && share.now === now / target && share.done === passed / target };
}

export function sks(v: View, added: number, passed: number, target: number, left: number): Chapter {
  const tone: Tone = { a: "#dbe6ff", a2: "#4f8cff", m1: "#4f8cff", m2: "#7c5cff" };
  const { now } = v.facts.sks;
  const { ipk } = v.story;
  // The cup adds up to the target, so its middle band is what this Term adds (a course taken again adds nothing);
  // the headline below it is the Term's whole load.
  const share = cupShares(added, passed, target, left);
  const ticks = share.exact
    ? [1, 2, 3, 4, 5]
        .map((i) => Math.round((target * i) / 6))
        .map((mark) => `<i class="tick" style="bottom:${((mark / target) * 100).toFixed(2)}%"><span>${mark}</span></i>`)
        .join("")
    : "";
  const el = slide(
    "sks",
    tone,
    `${BACKDROP}
    ${tease(say.sks.tease(v.facts.sks), say.sks.teaseSub)}
    <div class="body">
      <div class="cup">
        <div class="fill">
          <div class="lv rest${left ? "" : " full"}" style="flex:${share.rest}"><span class="x ol">${say.sks.rest(left)}</span><small>${say.sks.restSub(left)}</small></div>
          <div class="lv now" style="flex:${share.now}"${added ? "" : " hidden"}><span class="x">${say.sks.now(added, now)}</span></div>
          <div class="lv done" style="flex:${share.done}"${passed ? "" : " hidden"}><span class="x">${say.sks.done(passed)}</span></div>
          ${ticks}<i class="tick" style="bottom:100%;background:none"><span style="top:6px">${say.sks.graduation(target)}</span></i>
        </div>
        <div class="base${passed ? "" : " now"}"></div>
      </div>
      <div class="pad">
        <p class="k rise">${say.sks.lead}</p>
        <h2 class="x h20 rise" style="--i:1"><span data-count="${now}">${now}</span> ${say.sks.unit}</h2>
        <button class="vault glass rise" style="--i:2" data-ui${ipk === null ? " hidden" : ""}>
          <b>${say.sks.ipk}</b><span class="val x">${ipk === null ? "" : say.sks.ipkValue(ipk)}</span>
          <span class="hint"><svg viewBox="0 0 24 24"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/></svg><span>${say.sks.show}</span></span>
        </button>
        <p class="vnote rise" style="--i:3"${ipk === null ? " hidden" : ""}>${say.sks.private}</p>
      </div>
    </div>`,
  );
  const vault = find(el, ".vault");
  const hint = find(vault, ".hint span");
  vault.addEventListener("click", () => {
    hint.textContent = vault.classList.toggle("shown") ? say.sks.hide : say.sks.show;
  });
  return { id: "sks", el, tone };
}
