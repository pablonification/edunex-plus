// The workbench: Kilas with made-up Students, for looking at every chapter. In the address:
//   ?s=raka|nadia|bima|sari|dito (or an edge student: few, alllate, many, one, early, three, nine)
//   &id=<chapter>   open on one chapter; a chapter this Student doesn't get says so
//   &pre            stay on the chapter's teaser line
//   &type=<type>    put another type's card in their hands
//   &still          nothing moves, everything is answered and opened: for pictures
//   &host           stand in for the window around the page: a close button shows, and sharing is noted in the console
import "./dev.css";
import { RECAP_CHAPTERS, RECAP_TYPES, type RecapChapter, type RecapType } from "../../core/recap";
import { esc } from "../dom";
import { openRecap } from "../page";
import { recapPicture } from "../picture";
import type { RecapHost } from "../story";
import { planOf } from "./bench";
import { EDGE_STUDENTS, STUDENTS, storyOf } from "./students";

// The names the first sketch of this page used, still good in an address.
const OLD_CHAPTER: Record<string, RecapChapter> = { hand: "habit", att: "attendance", persona: "type" };
const OLD_TYPE: Record<string, RecapType> = { owl: "night", pacer: "own-pace" };

const params = new URLSearchParams(location.search);
const still = params.has("still");
const student = [...STUDENTS, ...EDGE_STUDENTS].find((s) => s.key === params.get("s")) ?? STUDENTS[0];
const askedType = params.get("type") ?? "";
const type = RECAP_TYPES.find((t) => t === (OLD_TYPE[askedType] ?? askedType));
const story = storyOf(student, type);
const plan = planOf(story.facts);

const askedChapter = params.get("id") ?? "";
const wanted = RECAP_CHAPTERS.find((id) => id === (OLD_CHAPTER[askedChapter] ?? askedChapter));
const panel = document.getElementById("dev") as HTMLElement;
panel.classList.toggle("still", still);

function paintPanel(here: RecapChapter) {
  panel.innerHTML =
    `<h4>Sample students</h4>` +
    STUDENTS.map((s) => `<a class="${s.key === student.key ? "on" : ""}" href="?s=${s.key}"><b>${esc(s.label[0])}</b><span>${esc(s.label[1])}</span></a>`).join(
      "",
    ) +
    `<h4>At the edges</h4>` +
    EDGE_STUDENTS.map(
      (s) => `<a class="${s.key === student.key ? "on" : ""}" href="?s=${s.key}"><b>${esc(s.label[0])}</b><span>${esc(s.label[1])}</span></a>`,
    ).join("") +
    `<h4>Chapters for ${esc(story.name)}: ${plan.filter((p) => p.show).length} of ${plan.length}</h4>` +
    plan
      .map((p) =>
        p.show
          ? `<button class="${p.id === here ? "on" : ""}" data-go="${p.id}"><i>●</i><b>${p.label}</b><span>${esc(p.variant)}</span></button>`
          : `<div class="off"><i>–</i><b>${p.label}</b><span>${esc(p.why)}</span></div>`,
      )
      .join("");
}

/** `&host`: a stand-in host. Share and save open the picture the page draws (./picture.ts) in a new tab. */
const showPicture = () =>
  void recapPicture(document.getElementById("recap") as HTMLElement).then(
    async (picture) => window.open(URL.createObjectURL(await (await fetch(picture)).blob())),
    (error) => console.error("Kilas couldn't draw its picture", error),
  );
const host: RecapHost | undefined = params.has("host")
  ? {
      close: () => console.info("Kilas asked its host to close"),
      share: showPicture,
      savePicture: showPicture,
    }
  : undefined;
const player = openRecap(document.getElementById("recap") as HTMLElement, story, host, {
  still,
  holdTeasers: params.has("pre"),
  start: wanted ?? (Number.parseInt(location.hash.slice(1), 10) || 0),
  onChapter(chapter, index) {
    history.replaceState(null, "", `#${index}`);
    paintPanel(chapter);
  },
});
panel.addEventListener("click", (event) => {
  const to = (event.target as Element).closest<HTMLElement>("[data-go]")?.dataset.go;
  if (to) player.go(to as RecapChapter);
});

// A chapter asked for by name that this Student doesn't get, or that Kilas doesn't have.
if (askedChapter && (!wanted || !player.chapters.includes(wanted))) {
  const row = plan.find((p) => p.id === wanted);
  document.body.insertAdjacentHTML(
    "beforeend",
    `<div class="skipped"><b>${esc(row ? row.label : askedChapter)}</b><span>Skipped for ${esc(story.name)}</span><em>${esc(row ? row.why : "Kilas has no such chapter")}</em></div>`,
  );
}

// For poking at it from the console, and for the scripts that check it.
Object.assign(window, { kilas: { story, player, plan, input: student.input } });
