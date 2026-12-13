// @vitest-environment jsdom
// The picture Kilas shares (src/recap/picture.ts), as far as a pretend browser can tell: what the poster is drawn
// from. It is shapes and text only, names nothing outside itself, carries a lecturer's words as text, and leaves out
// what the Student switched off. That it looks like the poster is proven in a real browser (mobile/qa/recap-picture.mjs).
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { STUDENTS, storyOf } from "../../src/recap/dev/students";
import { mountRecap } from "../../src/recap/page";
import { PICTURE_HEIGHT, PICTURE_WIDTH, posterDrawing } from "../../src/recap/picture";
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
