// 10 · the type: a sealed pack, and the card inside it. The card carries three facts the Student would be glad to
// show, picked from what they have.
import { dress, LOGO, TYPE_LOOK, typeArt } from "../art";
import { esc, find, slide, type Tone } from "../dom";
import type { View } from "../view";
import { clock, say } from "../words";
import type { Chapter } from "./chapter";

/** The three facts at the foot of the card: the first three that this Student has, best first. */
export function traits(v: View): [value: string, label: string][] {
  const { facts } = v;
  const { hours, deadlines, attendance, handedIn } = facts;
  const t = say.type.trait;
  const all: [string, string][] = [];
  if (handedIn >= 5) all.push(hours.clearPeak ? [clock(hours.peak, 0), t.hour] : [say.guess.part(hours.part), t.part]);
  if (v.withDue >= 5 && deadlines.onTime / v.withDue >= 0.9) all.push([`${deadlines.onTime}/${v.withDue}`, t.onTime]);
  if (attendance.held >= 10 && (attendance.percent ?? 0) >= 85) all.push([`${attendance.percent}%`, t.attendance]);
  all.push([String(handedIn), t.tasks(handedIn)]);
  if (facts.sks.known) all.push([String(facts.sks.now), t.sks]);
  all.push([String(v.courses.length), t.courses(v.courses.length)]);
  return all.slice(0, 3);
}

export function type(v: View): Chapter {
  const kind = v.facts.type;
  const sky = TYPE_LOOK[kind].sky;
  const tone: Tone = { a: "#fff", a2: sky, m1: sky, m2: "#ff5ac8" };
  const name = say.type.name(kind);
  const brand = esc(say.brand(v.facts.term));
  const marquee = esc(`${name} ✦ `.repeat(4));
  const el = slide(
    "type",
    tone,
    `<div class="motif"></div><div class="grain"></div>
    <div class="body">
      <div class="x ol mq a">${marquee}</div><div class="x ol mq b">${marquee}</div>
      <div class="pad">
        <p class="k center rise"><span class="h-pack">${say.type.packLead}</span><span class="h-card">${say.type.lead}</span></p>
        <div class="deck">
          <div class="tilt">
            <div class="pcard">
              ${typeArt(kind)}
              <div class="inner">
                <div class="no"><span>${say.type.number(kind)}</span><span>${brand}</span></div>
                <h2 class="x">${name}</h2>
                <p>${say.type.about(kind, v.facts.deadlines.late + v.facts.deadlines.missed + v.facts.deadlines.untimed)}</p>
              </div>
              <div class="traits">${traits(v)
                .map(([value, label]) => `<div><b class="x">${esc(value)}</b><span>${esc(label)}</span></div>`)
                .join("")}</div>
              <div class="foil"></div><div class="glare"></div>
            </div>
          </div>
          <button class="pack" data-ui>
            <span class="top">${say.type.tear}</span>
            <span class="bag"><span class="logo">${LOGO}</span><span class="x nm">${brand}</span><small>${say.type.inside}</small></span>
          </button>
        </div>
        <div class="sp"></div>
        <p class="n center rise" style="--i:6"><span class="h-pack">${say.type.packHint}</span><span class="h-card">${say.type.cardHint}</span></p>
      </div>
    </div>`,
  );
  dress(find(el, ".pcard"), kind);
  const open = () => el.classList.add("opened");
  find(el, ".pack").addEventListener("click", open);
  return { id: "type", el, tone, settle: open, tilt: find<HTMLElement>(el, ".tilt") };
}
