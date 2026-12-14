// Kilas's one-file document, proven without a phone: opened in headless Chrome at phone sizes with a stand-in for the
// web view's bridge (window.ReactNativeWebView), for made-up Students. It checks what a phone can't be asked for here:
// the story goes in and is told, the page's messages come out (ready, close, share, save), its policy blocks nothing
// it needs and no request leaves the document. And it takes a picture of every chapter.
//
//   node mobile/qa/recap-document.mjs [out-dir]        (default .scratch/recap-phone/document)
//
// Needs the repository's packages (playwright-core) and Google Chrome. Every Student is made up (src/recap/dev).
import fs from "node:fs";
import path from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { buildRecapPage } from "../scripts/recap-page.mjs";

const root = path.resolve(import.meta.dirname, "..", "..");
const out = path.resolve(process.argv[2] ?? path.join(root, ".scratch", "recap-phone", "document"));

/** The made-up Students' stories and the document's own `withStory`, bundled from the TypeScript they live in. */
export async function madeUp() {
  const bundle = await build({
    stdin: {
      contents: `export { STUDENTS, EDGE_STUDENTS, storyOf } from "./src/recap/dev/students"; export { withStory } from "./src/recap/document";`,
      resolveDir: root,
      loader: "ts",
    },
    bundle: true,
    write: false,
    format: "esm",
    loader: { ".png": "dataurl", ".css": "empty" },
    logLevel: "silent",
  });
  return import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`);
}

/** Where the stand-in web view finds the document: nothing is served there but the document itself. */
const HOME = "http://kilas.invalid/";

/** Phone screens, as the web view's box inside the safe area (CSS px): a usual one, a short one, a squat one, a tall one. */
export const SIZES = [
  { name: "400x712", width: 400, height: 712 },
  { name: "400x640", width: 400, height: 640 },
  { name: "360x568", width: 360, height: 568 },
  { name: "412x846", width: 412, height: 846 },
];

/**
 * Opens the document with a story in it, as the phone's web view would: no network, a bridge that keeps the messages.
 * Motion is reduced so each chapter is at rest for its picture.
 */
export async function openDocument(browser, html, size) {
  const context = await browser.newContext({
    viewport: { width: size.width, height: size.height },
    deviceScaleFactor: 2,
    reducedMotion: "reduce",
    hasTouch: true,
  });
  // The document arrives as a page of its own (so its policy is in force from the first byte); every other request is
  // noted and refused.
  const requests = [];
  await context.route("**/*", (route) => {
    if (route.request().url() === HOME) return route.fulfill({ contentType: "text/html; charset=utf-8", body: html });
    requests.push(route.request().url());
    return route.abort();
  });
  const page = await context.newPage();
  const messages = [];
  const problems = [];
  page.on("console", (line) => {
    if (line.type() === "error" || /Content Security Policy/i.test(line.text())) problems.push(line.text());
  });
  page.on("pageerror", (error) => problems.push(String(error)));
  await page.exposeFunction("__said", (message) => messages.push(message));
  await page.addInitScript(() => {
    window.ReactNativeWebView = { postMessage: (message) => window.__said(message) };
  });
  await page.goto(HOME, { waitUntil: "load" });
  return { context, page, messages, problems, requests };
}

const parsed = (messages) => messages.map((message) => JSON.parse(message));

async function main() {
  fs.mkdirSync(out, { recursive: true });
  const html = await buildRecapPage();
  const { STUDENTS, EDGE_STUDENTS, storyOf, withStory } = await madeUp();
  const browser = await chromium.launch({ channel: "chrome", headless: true });
  const failures = [];
  const check = (ok, what) => {
    if (!ok) failures.push(what);
    console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  };

  // 1. Every chapter of two Students at every size, and each edge Student's first and last.
  for (const student of [...STUDENTS, ...EDGE_STUDENTS]) {
    const story = storyOf(student);
    const full = STUDENTS.indexOf(student) >= 0 && STUDENTS.indexOf(student) < 2;
    for (const size of full ? SIZES : SIZES.slice(0, 1)) {
      const { context, page, messages, problems, requests } = await openDocument(browser, withStory(html, story), size);
      const chapters = story.facts.chapters;
      for (const [i, chapter] of chapters.entries()) {
        await page.waitForTimeout(950);
        if (full || i === 0 || i === chapters.length - 1)
          await page.screenshot({ path: path.join(out, `${student.key}-${size.name}-${String(i).padStart(2, "0")}-${chapter}.png`) });
        // Nothing of the card is cut: it sits whole inside the screen.
        const box = await page.evaluate(() => {
          const r = document.querySelector(".stage").getBoundingClientRect();
          return { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        });
        if (box.left < -0.5 || box.top < -0.5 || box.right > size.width + 0.5 || box.bottom > size.height + 0.5)
          failures.push(`${student.key} ${size.name} ${chapter}: the card is cut (${JSON.stringify(box)})`);
        await page.keyboard.press("ArrowDown");
      }
      const shown = await page.evaluate(() => document.querySelectorAll(".slide").length);
      check(
        shown === chapters.length && parsed(messages)[0]?.type === "ready",
        `${student.key} ${size.name}: ${chapters.length} chapters told, the page said ready`,
      );
      check(
        problems.length === 0,
        `${student.key} ${size.name}: no error and nothing blocked by the policy${problems.length ? `: ${problems.join(" | ")}` : ""}`,
      );
      check(requests.length === 0, `${student.key} ${size.name}: no request left the document${requests.length ? `: ${requests.join(", ")}` : ""}`);
      await context.close();
    }
  }

  // 2. What the page asks of its host: close, "Share this story" on a chapter, and the last chapter's two buttons.
  {
    const story = storyOf(STUDENTS[0]);
    const { context, page, messages, problems } = await openDocument(browser, withStory(html, story), SIZES[0]);
    await page.waitForTimeout(600);
    await page.locator("[data-act=close]").tap();
    await page.locator(".nextb").tap();
    await page.waitForTimeout(900);
    await page.locator(".shareb").tap();
    for (let i = 2; i < story.facts.chapters.length; i++) await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(1200);
    await page.locator(".slide.active [data-act=save]").tap();
    await page.locator(".slide.active [data-act=share]").tap();
    await page.waitForTimeout(1500);
    const said = parsed(messages).map((m) => (m.picture ? { ...m, picture: `${m.picture.slice(0, 22)}… (${m.picture.length} characters)` } : m));
    console.log(JSON.stringify(said));
    check(
      JSON.stringify(said.map((m) => [m.type, m.chapter ?? ""])) ===
        JSON.stringify([
          ["ready", ""],
          ["close", ""],
          ["share", story.facts.chapters[1]],
          ["save", ""],
          ["share", "share"],
        ]),
      "close, share on a chapter, save and share on the last one reach the host, in order",
    );
    check(problems.length === 0, `the buttons raise no error${problems.length ? `: ${problems.join(" | ")}` : ""}`);
    await context.close();
  }

  // 3. A lecturer's words stay words, under the real policy: nothing runs, nothing is fetched.
  {
    const story = storyOf(STUDENTS[0]);
    const hostile = `</script><script>window.pwned=1</script><img src=x onerror="window.pwned=1">"'\`$&`;
    story.name = hostile;
    story.courses = story.courses.map((course) => ({ ...course, name: `${hostile} ${course.code}` }));
    if (story.facts.deadlines.closest) story.facts.deadlines.closest.title = hostile;
    const { context, page, messages, requests } = await openDocument(browser, withStory(html, story), SIZES[0]);
    await page.waitForTimeout(600);
    const state = await page.evaluate(() => ({
      pwned: window.pwned ?? null,
      scripts: document.scripts.length,
      cover: document.querySelector(".slide[data-id=cover]").textContent,
    }));
    check(state.pwned === null && state.scripts === 2 && state.cover.includes(hostile), "a name with markup in it is shown as text and runs nothing");
    check(parsed(messages)[0]?.type === "ready" && requests.length === 0, "and the story is still told, with no request");
    await page.screenshot({ path: path.join(out, "hostile-name-cover.png") });
    await context.close();
  }

  // 4. The policy is really in force: a script that isn't the page's own doesn't run, and nothing can be fetched.
  {
    const { context, page, requests } = await openDocument(browser, withStory(html, storyOf(STUDENTS[0])), SIZES[0]);
    const before = requests.length;
    const blocked = await page.evaluate(async () => {
      const script = document.createElement("script");
      script.textContent = "window.injected = 1";
      document.body.append(script);
      let fetched = "blocked";
      try {
        await fetch("https://example.com/");
        fetched = "went out";
      } catch {}
      const picture = new Image();
      picture.src = "https://example.com/x.png";
      const frame = document.createElement("iframe");
      frame.src = "https://example.com/";
      document.body.append(frame);
      // A timer handed a string is an eval: the policy has no 'unsafe-eval'.
      setTimeout("window.evaluated = 1", 0);
      await new Promise((done) => setTimeout(done, 300));
      return { injected: window.injected ?? null, fetched, evaluated: window.evaluated ?? null };
    });
    blocked.requests = requests.length - before;
    check(
      blocked.injected === null && blocked.fetched === "blocked" && blocked.evaluated === null && blocked.requests === 0,
      `the policy refuses another script, eval, fetch, an outside picture and a frame, before any request is made (${JSON.stringify(blocked)})`,
    );
    await context.close();
  }

  await browser.close();
  console.log(failures.length ? `\n${failures.length} failed:\n${failures.join("\n")}` : `\nAll checks passed. Pictures: ${out}`);
  process.exit(failures.length ? 1 : 0);
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) await main();
