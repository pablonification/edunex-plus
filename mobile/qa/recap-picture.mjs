// The picture Kilas shares, proven without a phone: for each of the six types and a few made-up Students, the
// one-file document is opened in headless Chrome as the phone's web view would hold it, "Share" is pressed, and the PNG
// that reaches the host over the bridge is saved beside a picture of the poster as it stands on screen.
//
//   node mobile/qa/recap-picture.mjs [out-dir]        (default .scratch/recap-phone/picture)
//
// Each case writes <case>-screen.png (the poster on screen, set straight) and <case>-shared.png (what the host got,
// 1080x1920). It checks the PNG's size, that only the parts switched on are in it, and that an IPK is never offered
// when the story has none.
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright-core";
import { buildRecapPage } from "../scripts/recap-page.mjs";
import { madeUp, openDocument, SIZES } from "./recap-document.mjs";

const root = path.resolve(import.meta.dirname, "..", "..");
const out = path.resolve(process.argv[2] ?? path.join(root, ".scratch", "recap-phone", "picture"));
const TYPES = ["night", "racer", "early", "regular", "steady", "own-pace"];

fs.mkdirSync(out, { recursive: true });
const html = await buildRecapPage();
const { STUDENTS, EDGE_STUDENTS, storyOf, withStory } = await madeUp();
const everyone = [...STUDENTS, ...EDGE_STUDENTS];
const browser = await chromium.launch({ channel: "chrome", headless: true });
const failures = [];
const check = (ok, what) => {
  if (!ok) failures.push(what);
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
};

/** One case: a story, which switches to press on the last chapter, and which button sends the picture. */
async function shoot(name, story, { press = [], button = "share", size = SIZES[0] } = {}) {
  const { context, page, messages, problems, requests } = await openDocument(browser, withStory(html, story), size);
  for (let i = 1; i < story.facts.chapters.length; i++) await page.keyboard.press("ArrowDown");
  await page.waitForTimeout(1300);
  for (const part of press) await page.locator(`.slide.active [data-pick=${part}]`).tap();
  const picks = await page.evaluate(() =>
    Object.fromEntries([...document.querySelectorAll(".slide.active .pick")].map((pick) => [pick.dataset.pick, pick.getAttribute("aria-pressed") === "true"])),
  );
  // The poster as it stands on screen, set straight for the comparison.
  await page.evaluate(() => {
    const poster = document.querySelector(".slide.active .poster");
    poster.style.animation = "none";
    poster.style.transform = "none";
  });
  await page.locator(".slide.active .poster").screenshot({ path: path.join(out, `${name}-screen.png`) });
  await page.locator(`.slide.active [data-act=${button}]`).tap();
  await page.waitForFunction(() => true, null, { timeout: 100 });
  for (let i = 0; i < 50 && messages.length < 2; i++) await page.waitForTimeout(100);
  const sent = messages.map((message) => JSON.parse(message)).find((message) => message.type === button);
  const picture = sent?.picture ?? null;
  let size_ = null;
  if (picture) {
    const bytes = Buffer.from(picture.slice(picture.indexOf(",") + 1), "base64");
    fs.writeFileSync(path.join(out, `${name}-shared.png`), bytes);
    size_ = { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20), kb: Math.round(bytes.length / 1024) };
  }
  // What the picture is drawn from, read back: its words, and that it is shapes and text only.
  const drawing = await page.evaluate(() => {
    const poster = document.querySelector(".slide.active .poster");
    // biome-ignore lint/performance/useDomNodeTextContent: only the words that show, which is what innerText gives
    return { words: poster.innerText.replace(/\s+/g, " "), ipkShown: !!poster.querySelector("[data-part=ipk]:not([hidden])") };
  });
  check(
    size_?.width === 1080 && size_?.height === 1920 && /^data:image\/png;base64,/.test(picture ?? ""),
    `${name}: a PNG ${size_ ? `${size_.width}x${size_.height}, ${size_.kb} KB` : "(none)"} reached the host with "${button}"`,
  );
  check(
    problems.length === 0 && requests.length === 0,
    `${name}: drawn with no error, nothing blocked and no request${problems.length ? `: ${problems.join(" | ")}` : ""}`,
  );
  await context.close();
  return { picks, drawing, picture };
}

// Every type, on the first Student's numbers; then a few Students as they are.
for (const type of TYPES) await shoot(`type-${type}`, storyOf(STUDENTS[0], type));
for (const key of ["nadia", "bima", "sari", "few", "many"]) {
  const student = everyone.find((s) => s.key === key);
  if (student) await shoot(`student-${key}`, storyOf(student));
}
// On a narrower and a squatter phone the picture is the same size.
await shoot("small-phone", storyOf(STUDENTS[0]), { size: SIZES[2] });

// The Student's choices: the IPK only when switched on, the type and attendance off when switched off.
{
  const story = storyOf(STUDENTS[0]);
  const withIpk = { ...story, ipk: 3.42 };
  const off = await shoot("ipk-not-chosen", withIpk);
  check(off.picks.ipk === false && !off.drawing.ipkShown && !off.drawing.words.includes("3.42"), "an IPK the Student didn't switch on isn't on the poster");
  const on = await shoot("ipk-chosen", withIpk, { press: ["ipk"] });
  check(on.picks.ipk === true && on.drawing.ipkShown && on.drawing.words.includes("3.42"), "switched on, it is");
  const hidden = await shoot("grades-hidden", { ...story, ipk: null });
  check(
    !("ipk" in hidden.picks) && !hidden.drawing.words.includes("IPK"),
    "with grades hidden (no IPK in the story) there is no IPK switch and none on the poster",
  );
  const bare = await shoot("type-and-attendance-off", story, { press: ["type", "attendance"], button: "save" });
  check(bare.picks.type === false && bare.picks.attendance === false, `"Save image" sends the same picture, without the parts switched off`);
}

// "Share this story" on a chapter in the middle hands over the same poster, though it isn't the chapter on screen.
{
  const story = storyOf(STUDENTS[0]);
  const { context, page, messages, problems } = await openDocument(browser, withStory(html, story), SIZES[0]);
  await page.waitForTimeout(600);
  await page.locator(".nextb").tap();
  await page.waitForTimeout(900);
  await page.locator(".shareb").tap();
  for (let i = 0; i < 50 && messages.length < 2; i++) await page.waitForTimeout(100);
  const sent = messages.map((message) => JSON.parse(message)).find((message) => message.type === "share");
  const bytes = Buffer.from((sent?.picture ?? ",").split(",")[1], "base64");
  if (bytes.length) fs.writeFileSync(path.join(out, "from-a-middle-chapter-shared.png"), bytes);
  const last = await shoot("from-the-last-chapter", story);
  check(
    problems.length === 0 && bytes.length > 24 && sent.picture === last.picture,
    `shared from "${sent?.chapter}", the picture is the very one the last chapter shares`,
  );
  await context.close();
}

await browser.close();
console.log(failures.length ? `\n${failures.length} failed:\n${failures.join("\n")}` : `\nAll checks passed. Pictures: ${out}`);
process.exit(failures.length ? 1 : 0);
