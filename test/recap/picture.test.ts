// @vitest-environment jsdom
// The picture Kilas shares (src/recap/picture.ts), as far as a pretend browser can tell: what the poster is drawn
// from. It is shapes and text only, names nothing outside itself, carries a lecturer's words as text, and leaves out
// what the Student switched off. That it looks like the poster is proven in a real browser (mobile/qa/recap-picture.mjs).
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { STUDENTS, storyOf } from "../../src/recap/dev/students";
import { mountRecap } from "../../src/recap/page";
import { drawable, PICTURE_HEIGHT, PICTURE_WIDTH, posterDrawing, recapPicture } from "../../src/recap/picture";
import type { RecapStory } from "../../src/recap/story";

beforeAll(() => {
  // The pretend browser lays nothing out: every word gets a box, so every word is drawn.
  const box = { left: 0, top: 0, right: 10, bottom: 10, width: 10, height: 10, x: 0, y: 0, toJSON: () => ({}) } as DOMRect;
  Range.prototype.getClientRects = () => [box] as unknown as DOMRectList;
  // And it has no canvas to measure words on: the drawing does without.
  HTMLCanvasElement.prototype.getContext = () => null;
});
afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

function drawn(story: RecapStory, press: string[] = []): string {
  const root = document.body.appendChild(document.createElement("div"));
  mountRecap(root, story);
  for (const part of press) root.querySelector<HTMLElement>(`.slide[data-id=share] [data-pick=${part}]`)?.click();
  const drawing = posterDrawing(root);
  if (!drawing) throw new Error("no poster");
  return drawing.svg;
}
const raka = (): RecapStory => storyOf(STUDENTS[0]);

describe("the picture's drawing", () => {
  it("is one SVG in the picture's size, of shapes and text only, naming nothing outside itself", () => {
    const svg = drawn(raka());
    expect(svg.startsWith(`<svg xmlns="http://www.w3.org/2000/svg" width="${PICTURE_WIDTH}" height="${PICTURE_HEIGHT}"`)).toBe(true);
    expect(PICTURE_WIDTH / PICTURE_HEIGHT).toBe(9 / 16);
    expect(svg).not.toMatch(/<foreignObject|<script|<image|<iframe|<style|<a\b|\son[a-z]+=/i);
    // Every reference is to something drawn in the same picture.
    for (const [, target] of svg.matchAll(/(?:href="|url\()([^")]+)/g)) expect(target.startsWith("#"), target).toBe(true);
    for (const [, id] of svg.matchAll(/(?:href="|url\()#([^")]+)/g)) expect(svg, id).toContain(`id="${id}"`);
    expect([...new Set(svg.match(/https?:\/\/[^\s"')]+/g))]).toEqual(["http://www.w3.org/2000/svg"]);
    // It parses as the XML an image has to be.
    expect(new DOMParser().parseFromString(svg, "image/svg+xml").querySelector("parsererror")).toBeNull();
  });

  it("carries a course's name as text, whatever a lecturer typed", () => {
    const story = raka();
    const hostile = `</text><script>window.pwned=1</script><image href="https://example.com/x.png"/>"'&`;
    story.courses = story.courses.map((course) => ({ ...course, name: hostile }));
    const svg = drawn(story);
    const read = new DOMParser().parseFromString(svg, "image/svg+xml");
    expect(read.querySelector("parsererror")).toBeNull();
    expect(read.querySelector("script, image")).toBeNull();
    expect([...read.querySelectorAll("text")].some((text) => text.textContent?.includes("<script>window.pwned=1</script>"))).toBe(true);
  });

  it("has the IPK only when the Student switched it on, and none to switch on while grades are hidden", () => {
    const story = { ...raka(), ipk: 3.42 };
    expect(drawn(story)).not.toContain("3.42");
    expect(drawn(story, ["ipk"])).toContain("3.42");
    const hidden = { ...raka(), ipk: null };
    expect(drawn(hidden)).not.toMatch(/>IPK</);
    expect(drawn(hidden, ["ipk"])).not.toMatch(/>IPK</);
  });

  it("puts the poster back as it stood", () => {
    const root = document.body.appendChild(document.createElement("div"));
    mountRecap(root, raka());
    const poster = root.querySelector<HTMLElement>(".slide[data-id=share] .poster");
    const before = poster?.getAttribute("style");
    posterDrawing(root);
    expect(poster?.getAttribute("style")).toBe(before);
  });
});

describe("the picture as a PNG", () => {
  /** The page with a stand-in canvas and a drawing that loads at once; the partner's logo on the poster is still on its way. */
  function studio() {
    const root = document.body.appendChild(document.createElement("div"));
    mountRecap(root, raka());
    const logo = root.querySelector<HTMLImageElement>(".slide[data-id=share] .gs img");
    if (!logo) throw new Error("no partner logo on the poster");
    const state = { complete: false, size: 0 };
    Object.defineProperty(logo, "complete", { get: () => state.complete });
    for (const side of ["naturalWidth", "naturalHeight"]) Object.defineProperty(logo, side, { get: () => state.size });
    const painted: unknown[] = [];
    const real = document.createElement.bind(document);
    vi.spyOn(document, "createElement").mockImplementation(((tag: string) => {
      if (tag === "canvas") {
        const pen = { drawImage: (image: unknown) => painted.push(image), measureText: () => ({ width: 5 }) };
        return { getContext: () => pen, toDataURL: () => "data:image/png;base64,AAAA" };
      }
      if (tag !== "img") return real(tag);
      const drawing = {
        onload: null as (() => void) | null,
        set src(_address: string) {
          queueMicrotask(() => drawing.onload?.());
        },
      };
      return drawing;
    }) as typeof document.createElement);
    const arrive = (size: number, event: "load" | "error") => {
      state.complete = true;
      state.size = size;
      logo.dispatchEvent(new Event(event));
    };
    return { root, logo, painted, arrive };
  }
  const soon = () => new Promise((resolve) => setTimeout(resolve, 5));

  it("waits for the partner's logo, and is drawn with it", async () => {
    const { root, logo, painted, arrive } = studio();
    let done = false;
    const picture = recapPicture(root).then((png) => {
      done = true;
      return png;
    });
    await soon();
    // Not handed out without it.
    expect(done).toBe(false);
    arrive(64, "load");
    expect(await picture).toMatch(/^data:image\/png;base64,/);
    expect(painted).toContain(logo);
  });

  it("fails, like any picture that couldn't be drawn, when the logo can't be shown", async () => {
    const { root, arrive } = studio();
    const picture = recapPicture(root);
    await soon();
    arrive(0, "error");
    await expect(picture).rejects.toThrow(/didn't load/);
  });
});

describe("a name the picture couldn't carry as typed", () => {
  it("loses only what can't be drawn: half an emoji, and characters XML has no place for", () => {
    expect(drawable("Kalkulus \ud83d")).toBe("Kalkulus \ufffd");
    expect(drawable("\udc00Fisika")).toBe("\ufffdFisika");
    expect(drawable("Fisika\u0001 Dasar\ufffe")).toBe("Fisika Dasar");
    // Whole characters stay as they are: an emoji, a family of them joined, a flag, a tab.
    for (const whole of ["Kimia 🧪", "👨‍👩‍👧‍👦", "🇮🇩", "a\tb"]) expect(drawable(whole)).toBe(whole);
  });

  it("still gives a picture for a course named with one", () => {
    const story = raka();
    story.courses = story.courses.map((course, i) => (i === 0 ? { ...course, name: `Kalkulus \ud83d\u0001 ${course.name}` } : course));
    const svg = drawn(story);
    // The picture travels as an address: text that isn't whole can't be written into one.
    expect(() => encodeURIComponent(svg)).not.toThrow();
    expect([...svg].some((ch) => (ch.codePointAt(0) ?? 0) < 0x20 && !"\t\n\r".includes(ch))).toBe(false);
  });
});
