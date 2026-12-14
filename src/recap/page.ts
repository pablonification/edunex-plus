// Kilas, the page: builds the story inside an element and plays it. A card drawn 400 wide and scaled to fit, one
// chapter at a time: swipe up or down, scroll, tap the right side to go on and the left edge to go back, or use the
// arrow keys. Most chapters open on a teaser line, then show their answer.
import "./page.css";
import "./chapters/chapters.css";
import type { RecapChapter } from "../core/recap";
import { DEFS, LOGO } from "./art";
import { type Chapter, chaptersOf } from "./chapters";
import { esc, fill, find, make } from "./dom";
import type { RecapHost, RecapStory } from "./story";
import { viewOf } from "./view";
import { say } from "./words";

/** For looking at the page while working on it: a host has no use for these. */
export interface RecapOptions {
  /** Nothing moves: every chapter is shown as it ends up, answered and opened. For pictures. */
  still?: boolean;
  /** Stay on each chapter's teaser line instead of going on to its answer. */
  holdTeasers?: boolean;
  /** The chapter to open on: its name, or its place in this Student's story. */
  start?: RecapChapter | number;
  /** Told each time the chapter on the card changes. */
  onChapter?(chapter: RecapChapter, index: number): void;
}

export interface RecapPlayer {
  /** The chapters this Student got, in order. */
  chapters: readonly RecapChapter[];
  current(): RecapChapter;
  go(to: RecapChapter | number): void;
  /** One step on: the answer if the teaser is still up, otherwise the next chapter. */
  advance(): void;
  back(): void;
  /** Takes the page out of its element, with its listeners and timers. */
  remove(): void;
}

const SHARE_ICON = `<svg viewBox="0 0 24 24"><path d="M12 15V3M7 8l5-5 5 5M5 13v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6"/></svg>`;
const CLOSE_ICON = `<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/></svg>`;
/** State the page keeps on its element, taken off again when it is removed. */
const ROOT_CLASSES = ["recap", "still", "phone"];
const ROOT_VARS = ["--s", "--sh", "--half", "--recap-amb1", "--recap-amb2"];

/** Builds the story inside `root` and starts it. Returns a function that removes it and its listeners. */
export function mountRecap(root: HTMLElement, story: RecapStory, host?: RecapHost): () => void {
  return openRecap(root, story, host).remove;
}

/** The same, handing back the player: for the workbench and the tests. */
export function openRecap(root: HTMLElement, story: RecapStory, host: RecapHost = {}, options: RecapOptions = {}): RecapPlayer {
  const win = root.ownerDocument.defaultView ?? window;
  const view = viewOf(story);
  const still = options.still ?? false;
  // Nothing is timed or counted up for a picture, or for a Student who asked for less motion.
  const calm = still || (win.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false);
  const brand = esc(say.brand(story.facts.term));

  root.classList.add("recap");
  root.classList.toggle("still", still);
  fill(
    root,
    `${DEFS}
    <div class="ambient"></div>
    <div class="stage first" role="group" aria-roledescription="carousel" aria-label="${brand}">
      <header class="chrome">
        <div class="bars"></div>
        <div class="brand">
          <div class="logo">${LOGO}</div>${brand}<span>${esc(say.term(story.facts.term))}</span>
          <div class="grow"></div>
          ${host.close ? `<button class="cbtn" data-ui data-act="close" aria-label="${say.foot.close}">${CLOSE_ICON}</button>` : ""}
        </div>
      </header>
      <footer class="foot">
        <button class="nextb" data-ui><span></span><i aria-hidden="true">↓</i></button>
        <button class="shareb" data-ui data-act="share">${SHARE_ICON}<span>${say.foot.share}</span></button>
      </footer>
      <div class="toast">${say.share.nothing}</div>
    </div>
    <button class="side u glass" aria-label="${say.foot.previous}">↑</button>
    <button class="side d glass" aria-label="${say.foot.next}">↓</button>
    <p class="keys">${say.foot.keys}</p>`,
  );

  const stage = find(root, ".stage");
  const chapters = chaptersOf(view);
  stage.prepend(...chapters.map((chapter) => chapter.el));
  // The shapes behind each chapter, and the line that times each teaser.
  root.querySelectorAll(".motif").forEach((motif, i) => {
    if (i % 2) motif.classList.add("alt");
    fill(
      motif,
      `<svg class="p1"><use href="#recap-plus"/></svg><svg class="p2"><use href="#recap-plus"/></svg><svg class="e1"><use href="#recap-ering"/></svg><svg class="e2"><use href="#recap-ering"/></svg>`,
    );
  });
  const teaseMs = (tease: HTMLElement) => Number(tease.dataset.ms ?? 3200);
  for (const tease of root.querySelectorAll<HTMLElement>(".tease")) {
    tease.style.setProperty("--ms", `${teaseMs(tease)}ms`);
    tease.append(make('<i class="tl"><b></b></i>'));
  }
  fill(find(root, ".bars"), chapters.map(() => "<i><b></b></i>").join(""));
  const fills = [...root.querySelectorAll<HTMLElement>(".bars b")];
  const nextLabel = find(root, ".nextb span");
  const toast = find(root, ".toast");
  if (still && !options.holdTeasers) for (const chapter of chapters) chapter.settle?.();

  let alive = true;
  let cur = -1;
  let teaseTimer = 0;
  let toastTimer = 0;
  const seen = new Set<Chapter>();
  const timers = new Set<number>();
  const later = (run: () => void, ms: number) => {
    const id = win.setTimeout(() => {
      timers.delete(id);
      if (alive) run();
    }, ms);
    timers.add(id);
    return id;
  };
  const frame = (run: (now: number) => void) => (alive && win.requestAnimationFrame ? win.requestAnimationFrame(run) : 0);

  // A figure marked data-count runs up (or down, from data-from) to its value when its chapter's answer shows.
  const runs = new WeakMap<HTMLElement, number>();
  function count(el: HTMLElement) {
    if (el.dataset.count == null) return;
    const to = Number(el.dataset.count);
    const from = Number(el.dataset.from ?? 0);
    const duration = Number(el.dataset.dur ?? 1300);
    const delay = Number(el.dataset.delay ?? 250);
    const pad = Number(el.dataset.pad ?? 0);
    const show = (value: number) => {
      el.textContent = String(value).padStart(pad, "0");
    };
    if (calm || !win.requestAnimationFrame) return show(to);
    show(from);
    const start = win.performance.now() + delay;
    const mine = (runs.get(el) ?? 0) + 1;
    runs.set(el, mine);
    const step = (now: number) => {
      if (runs.get(el) !== mine) return;
      const p = Math.min(1, Math.max(0, (now - start) / duration));
      show(Math.round(from + (to - from) * (el.dataset.linear != null ? p : 1 - (1 - p) ** 4)));
      if (p < 1) frame(step);
    };
    frame(step);
  }

  // The bars at the top, and the color of everything that sits over the card.
  function paint() {
    const { el, tone } = chapters[cur];
    const shown = el.classList.contains("go");
    fills.forEach((fill, i) => {
      fill.style.width = i < cur ? "100%" : i > cur ? "0" : shown ? "100%" : "35%";
    });
    stage.style.setProperty("--ink", shown && el.classList.contains("flood") ? "#141414" : tone.a);
    stage.classList.toggle("teasing", !shown);
    stage.classList.toggle("first", cur === 0);
    stage.classList.toggle("last", cur === chapters.length - 1);
  }
  // Second beat: the teaser steps aside and the answer plays.
  function reveal(chapter: Chapter) {
    win.clearTimeout(teaseTimer);
    if (chapter.el.classList.contains("go")) return;
    chapter.el.classList.add("go");
    seen.add(chapter);
    chapter.el.querySelectorAll<HTMLElement>("[data-count]").forEach(count);
    paint();
  }
  function go(to: number) {
    const i = Math.max(0, Math.min(chapters.length - 1, to));
    if (i === cur) return;
    const before = chapters[cur];
    cur = i;
    chapters.forEach((chapter, j) => {
      chapter.el.classList.toggle("active", j === cur);
      chapter.el.classList.toggle("past", j < cur);
      // A chapter that left the card is out of reach at once, though it is still drawn while it slides away.
      chapter.el.toggleAttribute("inert", j !== cur);
    });
    if (before)
      later(() => {
        if (!before.el.classList.contains("active")) before.el.classList.remove("go");
      }, 760);
    const chapter = chapters[cur];
    const tease = chapter.el.querySelector<HTMLElement>(".tease");
    win.clearTimeout(teaseTimer);
    root.style.setProperty("--recap-amb1", chapter.tone.m1 ?? chapter.tone.a);
    root.style.setProperty("--recap-amb2", chapter.tone.m2 ?? chapter.tone.a2);
    nextLabel.textContent = cur === 0 ? say.foot.start : say.foot.next;
    if (tease && options.holdTeasers) {
      // Stay on the teaser, for pictures.
    } else if (tease && !seen.has(chapter) && !calm) teaseTimer = later(() => reveal(chapter), teaseMs(tease));
    else {
      void chapter.el.offsetWidth;
      reveal(chapter);
    }
    paint();
    startSway();
    options.onChapter?.(chapter.id, cur);
  }
  const advance = () => {
    const chapter = chapters[cur];
    if (!chapter.el.classList.contains("go")) reveal(chapter);
    else go(cur + 1);
  };
  const back = () => go(cur - 1);
  const indexOf = (to: RecapChapter | number) => (typeof to === "number" ? to : chapters.findIndex((chapter) => chapter.id === to));

  // Lines marked data-fit are sized so they run exactly that wide (up to data-max): the poster lines.
  // Lines marked data-shrink get smaller until they fit their box: names of courses, which can be long.
  function fitText() {
    for (const el of root.querySelectorAll<HTMLElement>("[data-fit]")) {
      el.style.fontSize = "100px";
      const width = el.offsetWidth;
      if (width) el.style.fontSize = `${Math.min(Number(el.dataset.max ?? 999), (100 * Number(el.dataset.fit)) / width).toFixed(1)}px`;
    }
    for (const el of root.querySelectorAll<HTMLElement>("[data-shrink]")) {
      let size = Number(el.dataset.from);
      el.style.fontSize = `${size}px`;
      while (size > 18 && (el.offsetHeight > Number(el.dataset.shrink) || el.scrollWidth > el.clientWidth + 1)) {
        size -= 2;
        el.style.fontSize = `${size}px`;
      }
    }
  }
  // Fit the card to its element: a framed card where there is room, the whole of it on a phone. A short phone gets a
  // shorter card, and the charts that can give up some height are drawn again for it. The card is never shorter than
  // 640: a screen squatter than that shows it whole and narrower, with room at its sides, never cut at its foot.
  let short = 0;
  function fitCard() {
    const w = root.clientWidth || 400;
    const h = root.clientHeight || 712;
    const phone = w < 520;
    const s = phone ? Math.min(w / 400, h / 640) : Math.min((w - 180) / 400, (h - 76) / 712, 1.4);
    const height = phone ? Math.max(640, h / s) : 712;
    root.classList.toggle("phone", phone);
    root.style.setProperty("--s", s.toFixed(4));
    root.style.setProperty("--sh", `${height}px`);
    root.style.setProperty("--half", `${200 * s}px`);
    const shorter = Math.max(0, 712 - height);
    if (shorter !== short) {
      short = shorter;
      for (const chapter of chapters) chapter.layout?.(short);
    }
    fitText();
  }

  // Swipe up or down, scroll, or tap: the right side goes on, the left edge goes back.
  let down: { t: number; x: number; y: number } | null = null;
  const onDown = (event: PointerEvent) => {
    if ((event.target as Element).closest("[data-ui]")) return;
    down = { t: win.performance.now(), x: event.clientX, y: event.clientY };
  };
  const onUp = (event: PointerEvent) => {
    if (!down) return;
    const dx = event.clientX - down.x;
    const dy = event.clientY - down.y;
    const box = stage.getBoundingClientRect();
    if (Math.abs(dy) > 44 && Math.abs(dy) > Math.abs(dx)) (dy < 0 ? advance : back)();
    else if (win.performance.now() - down.t < 400 && Math.hypot(dx, dy) < 12) ((down.x - box.left) / (box.width || 400) < 0.26 ? back : advance)();
    down = null;
  };
  const onCancel = () => {
    down = null;
  };
  // One scroll is one step. A trackpad sends it as many small moves, so they are added up until they amount to a
  // step; a mouse that counts in lines or pages is read in pixels. After a step, the rest of that scroll is spent.
  let wheelLock = false;
  let wheelSum = 0;
  let wheelTimer = 0;
  const onWheel = (event: WheelEvent) => {
    // A pinch (it arrives as a scroll with Ctrl held) and a sideways swipe are not a step in the story.
    if (event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
    win.clearTimeout(wheelTimer);
    wheelTimer = later(() => {
      wheelLock = false;
      wheelSum = 0;
    }, 180);
    if (wheelLock) return;
    wheelSum += event.deltaY * (event.deltaMode === 1 ? 40 : event.deltaMode === 2 ? root.clientHeight || 712 : 1);
    if (Math.abs(wheelSum) < 24) return;
    wheelLock = true;
    const on = wheelSum > 0;
    wheelSum = 0;
    (on ? advance : back)();
  };
  // The keys are the page's while the keyboard is in it, or nowhere in particular. Inside a window with more than
  // the page in it (a search box, a dialog open over the story), a key pressed there is that part's own.
  const doc = root.ownerDocument;
  const onKey = (event: KeyboardEvent) => {
    const from = event.target instanceof win.Node ? event.target : null;
    if (from && from !== doc.body && from !== doc.documentElement && from !== doc && !root.contains(from)) return;
    // A key held with ⌘, Ctrl or Alt is a shortcut of the window or the system, not a step in the story.
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    // Space on a button presses that button, as everywhere: it turns the chapter only from the card itself.
    const onButton = from instanceof win.Element && from.closest("button, a, input, select, textarea, [role=button]") !== null;
    if (event.key === " " && onButton) return;
    if (["ArrowDown", "ArrowRight", "PageDown", " "].includes(event.key)) {
      event.preventDefault();
      advance();
    } else if (["ArrowUp", "ArrowLeft", "PageUp"].includes(event.key)) {
      event.preventDefault();
      back();
    } else if (event.key === "Escape") host.close?.();
  };
  // The buttons around the card, and what the page hands to its host. With no host to share through, it says so.
  const onClick = (event: MouseEvent) => {
    const target = event.target as Element;
    if (target.closest(".nextb, .side.d")) return advance();
    if (target.closest(".side.u")) return back();
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "close") host.close?.();
    else if (act === "share" && host.share) host.share(chapters[cur].id);
    else if (act === "save" && host.savePicture) host.savePicture();
    else if (act) {
      toast.classList.add("on");
      win.clearTimeout(toastTimer);
      toastTimer = later(() => toast.classList.remove("on"), 2200);
    }
  };

  // The type card leans towards the pointer, and sways by itself when left alone.
  const card = chapters.find((chapter) => chapter.tilt);
  let lastMove = -1e9;
  const lean = (x: number, y: number) => {
    card?.tilt?.style.setProperty("--mx", x.toFixed(3));
    card?.tilt?.style.setProperty("--my", y.toFixed(3));
  };
  const onMove = (event: PointerEvent) => {
    // Still pictures and reduced motion: the card keeps its pose.
    if (calm || !card?.tilt || chapters[cur] !== card) return;
    const box = card.tilt.getBoundingClientRect();
    lean(Math.max(0, Math.min(1, (event.clientX - box.left) / box.width)), Math.max(0, Math.min(1, (event.clientY - box.top) / box.height)));
    lastMove = win.performance.now();
  };
  // The sway runs only while its card is the chapter on show: no other chapter pays for a frame loop.
  let swaying = 0;
  const sway = (now: number) => {
    swaying = 0;
    if (chapters[cur] !== card) return;
    if (now - lastMove > 1800) lean(0.5 + Math.sin(now / 900) * 0.38, 0.5 + Math.cos(now / 1300) * 0.3);
    swaying = frame(sway);
  };
  const startSway = () => {
    if (card && !calm && !swaying && chapters[cur] === card) swaying = frame(sway);
  };
  if (still) lean(0.72, 0.3);

  stage.addEventListener("pointerdown", onDown);
  stage.addEventListener("pointermove", onMove);
  root.addEventListener("click", onClick);
  root.addEventListener("wheel", onWheel, { passive: true });
  win.addEventListener("pointerup", onUp);
  win.addEventListener("pointercancel", onCancel);
  win.addEventListener("keydown", onKey);
  win.addEventListener("resize", fitCard);
  const watcher = win.ResizeObserver ? new win.ResizeObserver(fitCard) : null;
  watcher?.observe(root);

  fitCard();
  go(options.start === undefined ? 0 : indexOf(options.start));
  startSway();

  return {
    chapters: chapters.map((chapter) => chapter.id),
    current: () => chapters[cur].id,
    go(to) {
      const i = indexOf(to);
      if (alive && i >= 0) go(i);
    },
    advance: () => alive && advance(),
    back: () => alive && back(),
    remove() {
      if (!alive) return;
      alive = false;
      for (const id of timers) win.clearTimeout(id);
      if (swaying) win.cancelAnimationFrame(swaying);
      watcher?.disconnect();
      win.removeEventListener("pointerup", onUp);
      win.removeEventListener("pointercancel", onCancel);
      win.removeEventListener("keydown", onKey);
      win.removeEventListener("resize", fitCard);
      root.removeEventListener("click", onClick);
      root.removeEventListener("wheel", onWheel);
      root.replaceChildren();
      root.classList.remove(...ROOT_CLASSES);
      for (const name of ROOT_VARS) root.style.removeProperty(name);
    },
  };
}
