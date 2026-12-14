// @vitest-environment jsdom
// Kilas as one document (mobile/scripts/recap-page.mjs, src/recap/document.ts, embed.ts, messages.ts): everything it
// needs is inside it, it names no web address, its policy lets only its own script run, and the Student's story goes
// in as data: whatever a lecturer typed in a title or a name stays text. Every Student here is made up.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import path from "node:path";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { RECAP_CHAPTERS } from "../../src/core/recap";
import { STUDENTS, storyOf } from "../../src/recap/dev/students";
import { readStory, STORY_ID, STORY_SLOT, storyJson, withStory } from "../../src/recap/document";
import { embedRecap, pageCanShow, REDRAW_AT } from "../../src/recap/embed";
import { type PageMessage, readPageMessage, writePageMessage } from "../../src/recap/messages";
import type { RecapStory } from "../../src/recap/story";

let page: string;
beforeAll(() => {
  // The pretend browser has no canvas: asked for one, the page gets none (and draws no picture).
  HTMLCanvasElement.prototype.getContext = () => null;
  // Built as `npm run recap:page` builds it, in a process of its own: the bundler doesn't run inside a pretend browser.
  const script = "import { buildRecapPage } from './mobile/scripts/recap-page.mjs'; process.stdout.write(await buildRecapPage());";
  page = execFileSync(process.execPath, ["--input-type=module", "-e", script], {
    cwd: path.resolve(import.meta.dirname, "..", ".."),
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
});
afterEach(() => {
  document.documentElement.innerHTML = "<head></head><body></body>";
  delete window.ReactNativeWebView;
});

const raka = (): RecapStory => storyOf(STUDENTS[0]);
/** The two line separators JSON lets through raw and a script does not. */
const LINE_ENDS = String.fromCharCode(0x2028, 0x2029);
/** What a lecturer could type to break out of a script, an attribute or a replacement, if the story were pasted in as text. */
const HOSTILE = `</script><script>window.pwned=1</script><img src=x onerror="window.pwned=1">"'\`$&$1${LINE_ENDS}<!--`;
function hostile(): RecapStory {
  const story = raka();
  story.name = HOSTILE;
  story.courses = story.courses.map((course) => ({ ...course, name: `${HOSTILE} ${course.code}` }));
  if (story.facts.deadlines.closest) story.facts.deadlines.closest.title = HOSTILE;
  return story;
}
const part = (tag: "script" | "style", html: string) => [...html.matchAll(new RegExp(`<${tag}(?:\\s[^>]*)?>([\\s\\S]*?)</${tag}>`, "g"))].map((m) => m[1]);
/** Shows a document in the test's window, with a bridge that keeps what the page says to its host. */
function show(html: string, modern = true): PageMessage[] {
  const said: PageMessage[] = [];
  // The pretend browser knows no CSS.supports: it answers as a web view new enough for the page would, or too old.
  Object.defineProperty(window, "CSS", { configurable: true, value: { supports: () => modern } });
  window.ReactNativeWebView = {
    postMessage(message) {
      const read = readPageMessage(message);
      if (read) said.push(read);
    },
  };
  document.open();
  document.write(html);
  document.close();
  // The pretend browser doesn't run a written document's scripts: the page's own is run here, in this window.
  const script = document.querySelectorAll("script")[1]?.textContent ?? "";
  // biome-ignore lint/security/noGlobalEval: the document's own script, run as a browser would run it
  if (!said.length) window.eval(script);
  return said;
}

describe("the document", () => {
  it("is whole: one script, one stylesheet, the picture inside it, and no address to fetch from", () => {
    expect(page.startsWith("<!doctype html>")).toBe(true);
    expect(page).not.toMatch(/<link\b|<iframe\b|<object\b|<embed\b|<base\b|<form\b/i);
    expect(page).not.toMatch(/\ssrc\s*=\s*["']?(?!data:)[a-z/.]/i);
    const addresses = [...new Set(page.match(/https?:\/\/[^\s"'`)<>\\]+/g) ?? [])];
    expect(addresses.every((address) => address.startsWith("http://www.w3.org/"))).toBe(true);
    expect(page).toContain("data:image/png;base64,");
    expect(page).not.toMatch(/\bfetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts|serviceWorker|<audio|<video|new Audio/);
  });

  it("lets only its own script run, and nothing connect", () => {
    const policy = /<meta http-equiv="Content-Security-Policy" content="([^"]+)">/.exec(page)?.[1] ?? "";
    const [data, script] = part("script", page);
    expect(part("script", page)).toHaveLength(2);
    expect(data).toBe(STORY_SLOT);
    expect(policy.split("; ")).toEqual([
      "default-src 'none'",
      `script-src 'sha256-${createHash("sha256").update(script).digest("base64")}'`,
      "style-src 'unsafe-inline'",
      "img-src data:",
      "base-uri 'none'",
      "form-action 'none'",
    ]);
    // No eval, and nothing that would need a looser policy.
    expect(policy).not.toMatch(/unsafe-eval|\*|https?:/);
    // The policy comes before anything it governs.
    expect(page.indexOf("Content-Security-Policy")).toBeLessThan(page.indexOf("<style>"));
  });

  it("has one place for the story, named as the page looks for it", () => {
    expect(page.split(STORY_SLOT)).toHaveLength(2);
    expect(page).toContain(`<script type="application/json" id="${STORY_ID}">${STORY_SLOT}</script>`);
    expect(() => withStory("<p>no place</p>", raka())).toThrow();
    expect(() => withStory(page + STORY_SLOT, raka())).toThrow();
  });
});

describe("the story goes in as data", () => {
  it("comes back out the same, whatever is typed in it", () => {
    const story = hostile();
    const json = storyJson(story);
    expect(json).not.toMatch(new RegExp(`[<>&${LINE_ENDS}]`));
    expect(JSON.parse(json)).toEqual(story);
    const html = withStory(page, story);
    // Still two script elements, the second one the page's own, untouched.
    expect(part("script", html)).toHaveLength(2);
    expect(part("script", html)[1]).toBe(part("script", page)[1]);
    expect(readStory(part("script", html)[0])).toEqual(story);
  });

  it("is told as text: a title with markup in it runs nothing and adds no element", () => {
    const said = show(withStory(page, hostile()));
    expect(said).toEqual([{ type: "ready" }]);
    expect((window as unknown as { pwned?: number }).pwned).toBeUndefined();
    expect(document.querySelectorAll("script")).toHaveLength(2);
    expect(document.querySelector("img[onerror], img[src=x]")).toBeNull();
    expect(document.querySelector(".slide[data-id=cover]")?.textContent).toContain(HOSTILE);
    expect(document.querySelectorAll(".slide")).toHaveLength(raka().facts.chapters.length);
  });

  it("with no story in it, says so and shows nothing", () => {
    expect(show(page)).toEqual([{ type: "failed" }]);
    expect(document.querySelector(".slide")).toBeNull();
    expect(readStory(STORY_SLOT)).toBeNull();
    expect(readStory("")).toBeNull();
    expect(readStory('{"name":"Raka"}')).toBeNull();
  });
});

describe("what the page asks of its host", () => {
  it("close and share go out as messages", async () => {
    document.body.innerHTML = `<div id="recap"></div><script type="application/json" id="${STORY_ID}"></script>`;
    (document.getElementById(STORY_ID) as HTMLElement).textContent = storyJson(raka());
    const said: PageMessage[] = [];
    const remove = embedRecap(document, document.getElementById("recap") as HTMLElement, { send: (message) => said.push(message) });
    document.querySelector<HTMLElement>("[data-act=close]")?.click();
    document.querySelector<HTMLElement>(".shareb")?.click();
    document.querySelector<HTMLElement>(".slide[data-id=share] [data-act=save]")?.click();
    // The picture is drawn first, a moment's work, and one at a time: the second press, made meanwhile, is dropped.
    expect(said).toEqual([{ type: "ready" }, { type: "close" }]);
    await new Promise((done) => setTimeout(done, 0));
    // No canvas in a pretend browser: the page says it has no picture, and the host is still told.
    expect(said).toEqual([{ type: "ready" }, { type: "close" }, { type: "share", chapter: "cover", picture: null }]);
    document.querySelector<HTMLElement>(".slide[data-id=share] [data-act=save]")?.click();
    await new Promise((done) => setTimeout(done, 0));
    expect(said.at(-1)).toEqual({ type: "save", picture: null });
    remove?.();
    expect(document.getElementById("recap")?.childElementCount).toBe(0);
  });

  it("draws itself again a few times as it opens, unseen, and leaves the stage as it was", () => {
    vi.useFakeTimers();
    try {
      document.body.innerHTML = `<div id="recap"></div><script type="application/json" id="${STORY_ID}"></script>`;
      (document.getElementById(STORY_ID) as HTMLElement).textContent = storyJson(raka());
      const remove = embedRecap(document, document.getElementById("recap") as HTMLElement, { send: () => {} });
      const stage = document.querySelector<HTMLElement>(".stage") as HTMLElement;
      // Each one changes what is drawn, by too little to see: an Android web view with the phone's animations off
      // shows nothing of the page until something on it is drawn again.
      const seen = REDRAW_AT.map((ms, i) => {
        vi.advanceTimersByTime(ms - (REDRAW_AT[i - 1] ?? 0));
        return stage.style.opacity;
      });
      expect(seen).toEqual(["0.999", "", "0.999", "", "0.999", ""]);
      expect(REDRAW_AT.length % 2).toBe(0);
      remove?.();

      // Taken away while still opening: nothing is left running, and the stage isn't left changed.
      (document.getElementById(STORY_ID) as HTMLElement).textContent = storyJson(raka());
      const again = embedRecap(document, document.getElementById("recap") as HTMLElement, { send: () => {} });
      const second = document.querySelector<HTMLElement>(".stage") as HTMLElement;
      vi.advanceTimersByTime(REDRAW_AT[0]);
      expect(second.style.opacity).toBe("0.999");
      again?.();
      expect(second.style.opacity).toBe("");
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a host reads only messages a page may send", () => {
    for (const message of [
      { type: "ready" },
      { type: "failed" },
      { type: "close" },
      { type: "save", picture: null },
      ...RECAP_CHAPTERS.map((chapter) => ({ type: "share", chapter, picture: null })),
    ] as PageMessage[])
      expect(readPageMessage(writePageMessage(message))).toEqual(message);
    expect(readPageMessage(JSON.stringify({ type: "close", url: "https://example.com", extra: 1 }))).toEqual({ type: "close" });
    for (const raw of [
      "",
      "close",
      "null",
      "[]",
      '{"type":"open","url":"https://example.com"}',
      '{"type":"share"}',
      '{"type":"share","chapter":"grades"}',
      42,
      null,
      undefined,
      {},
    ])
      expect(readPageMessage(raw)).toBeNull();
  });
});

describe("a web view too old for the page", () => {
  it("is told it failed, with no card drawn", () => {
    expect(show(withStory(page, raka()), false)).toEqual([{ type: "failed" }]);
    expect(document.getElementById("recap")?.childElementCount).toBe(0);
    // The same document in a web view new enough is drawn.
    expect(show(withStory(page, raka()))).toEqual([{ type: "ready" }]);
    expect(document.getElementById("recap")?.childElementCount).toBeGreaterThan(0);
  });

  const supports = (known: string[]) =>
    ({ supports: (a: string, b?: string) => known.includes(b === undefined ? a : `${a}: ${b}`) }) as Pick<typeof CSS, "supports">;

  it("is told apart by what the page's styles lean on", () => {
    expect(pageCanShow(supports(["color: oklch(50% 0.1 0)", "selector(:has(a))"]))).toBe(true);
    // Chrome 110 has :has() and no OKLCH; an older Safari the other way round.
    expect(pageCanShow(supports(["selector(:has(a))"]))).toBe(false);
    expect(pageCanShow(supports(["color: oklch(50% 0.1 0)"]))).toBe(false);
    expect(pageCanShow(undefined)).toBe(false);
  });
});
