// The picture to share: the last chapter's poster, with the parts the Student chose, as a PNG 1080 by 1920. The
// page makes it itself, so every host (the phone app, the window) hands out the same picture.
//
// The poster on screen is the one source: its boxes and lines are read where the browser laid them out and drawn
// again as an SVG of shapes and text only (no foreignObject, no address outside the picture), which a canvas can
// take and give back as a PNG. What is switched off on the poster isn't laid out, so it isn't in the picture: an IPK
// the Student didn't switch on is never drawn, and with grades hidden there is none to switch on.
import { DEFS } from "./art";
import { esc } from "./dom";

export const PICTURE_WIDTH = 1080;
export const PICTURE_HEIGHT = 1920;
/** The poster's own width on the card (chapters.css `.poster`): the picture is drawn in these units, then scaled up. */
const UNITS = 228;
const HEIGHT = (UNITS * PICTURE_HEIGHT) / PICTURE_WIDTH;

/** What `<defs>` the page keeps for its drawings: the app's mark, the type cards' sky and characters. */
const SHARED_DEFS = /<defs>([\s\S]*)<\/defs>/.exec(DEFS)?.[1] ?? "";
const num = (value: number) => String(Math.round(value * 100) / 100);

/** A bitmap the poster shows (the partner's logo): drawn on the canvas after the SVG, so the SVG stays shapes and text. */
interface Bitmap {
  image: HTMLImageElement;
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Text the picture can carry, whatever was typed: half an emoji (a name cut short somewhere upstream) becomes the
 * "unknown character" mark, and the few characters XML has no place for are dropped. Without this one odd character
 * in a course's name would stop the picture from being drawn at all.
 */
export function drawable(text: string): string {
  let out = "";
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    const half = code >= 0xd800 && code <= 0xdfff;
    const forbidden = (code < 0x20 && code !== 0x9 && code !== 0xa && code !== 0xd) || code === 0xfffe || code === 0xffff;
    out += half ? "\ufffd" : forbidden ? "" : ch;
  }
  return out;
}

export interface PosterDrawing {
  /** A whole SVG document, `UNITS` wide, in the picture's 9:16. */
  svg: string;
  bitmaps: Bitmap[];
}

/**
 * The poster as an SVG, read from the poster on screen. The poster sits tilted on its card and may be mid-animation:
 * for the reading it is set straight, then put back, before the browser paints.
 */
export function posterDrawing(root: HTMLElement): PosterDrawing | null {
  const poster = root.querySelector<HTMLElement>(".slide[data-id=share] .poster");
  const win = root.ownerDocument.defaultView;
  if (!poster || !win) return null;
  const kept = poster.getAttribute("style");
  poster.style.transform = "none";
  poster.style.animation = "none";
  try {
    return draw(poster, win);
  } finally {
    if (kept === null) poster.removeAttribute("style");
    else poster.setAttribute("style", kept);
  }
}

function draw(poster: HTMLElement, win: Window): PosterDrawing {
  const frame = poster.getBoundingClientRect();
  // The card is scaled to its screen: back to the poster's own units.
  const k = frame.width / UNITS || 1;
  const taller = HEIGHT - frame.height / k;
  const foot = poster.querySelector(".pf");
  /** An element's box in the picture. What stands at the poster's foot stays at the picture's foot. */
  const boxOf = (el: Element, rect: DOMRect = el.getBoundingClientRect()) => ({
    x: (rect.left - frame.left) / k,
    y: (rect.top - frame.top) / k + (foot?.contains(el) ? taller : 0),
    width: rect.width / k,
    height: rect.height / k,
  });
  const look = win.getComputedStyle(poster);
  const css = (name: string) => look.getPropertyValue(name).trim();
  const measure = win.document.createElement("canvas").getContext("2d");
  const out: string[] = [];
  const defs: string[] = [];
  const bitmaps: Bitmap[] = [];
  let ids = 0;

  // The card's two tones, top to bottom, leaning as on the poster (175deg).
  const lean = (175 * Math.PI) / 180;
  const reach = (Math.abs(UNITS * Math.sin(lean)) + Math.abs(HEIGHT * Math.cos(lean))) / 2;
  const [dx, dy] = [Math.sin(lean) * reach, -Math.cos(lean) * reach];
  defs.push(
    `<linearGradient id="pic-card" gradientUnits="userSpaceOnUse" x1="${num(UNITS / 2 - dx)}" y1="${num(HEIGHT / 2 - dy)}" x2="${num(UNITS / 2 + dx)}" y2="${num(HEIGHT / 2 + dy)}"><stop offset="0" stop-color="${esc(css("--c1") || "#1c1670")}"/><stop offset=".55" stop-color="${esc(css("--c2") || "#0a0a26")}"/></linearGradient>`,
    // The app's tile (page.css `.logo`).
    `<linearGradient id="pic-tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#4f8cff"/><stop offset=".55" stop-color="#2f6feb"/><stop offset="1" stop-color="#1f55d0"/></linearGradient>`,
    // The header's words keep their shadow over the sky.
    `<filter id="pic-shadow" x="-20%" y="-60%" width="140%" height="220%"><feDropShadow dx="0" dy="0" stdDeviation="1.5" flood-color="#000" flood-opacity=".65"/><feDropShadow dx="0" dy=".5" stdDeviation=".5" flood-color="#000" flood-opacity=".55"/></filter>`,
  );
  out.push(`<rect width="${UNITS}" height="${num(HEIGHT)}" fill="url(#pic-card)"/>`);

  // What is switched off is taken out of the layout (`hidden`). A chapter that isn't the one on screen is only kept
  // from view: its poster is laid out all the same, and is drawn when "Share this story" is pressed on another chapter.
  const shown = (el: Element) => win.getComputedStyle(el).display !== "none";
  /** How see-through an element is, with everything it sits in up to the poster. */
  const opacityOf = (el: Element) => {
    let opacity = 1;
    for (let at: Element | null = el; at && at !== poster; at = at.parentElement) opacity *= Number(win.getComputedStyle(at).opacity);
    return opacity;
  };
  const rounded = (el: Element, box: { width: number }) => {
    const radius = win.getComputedStyle(el).borderTopLeftRadius;
    return radius.endsWith("%") ? (Number.parseFloat(radius) / 100) * box.width : Number.parseFloat(radius) || 0;
  };

  /** A run of words, line by line where the browser broke it. */
  function words(node: Text, el: Element) {
    const style = win.getComputedStyle(el);
    const size = Number.parseFloat(style.fontSize);
    const spacing = Number.parseFloat(style.letterSpacing) || 0;
    if (measure) {
      // A canvas takes no width in percent (`font-stretch: 100%`) in its font: left out, or the whole font is refused.
      measure.font = `${style.fontStyle} ${style.fontWeight} ${size}px ${style.fontFamily}`;
      measure.letterSpacing = `${spacing}px`;
    }
    const upper = style.textTransform === "uppercase";
    const widthOf = (text: string) => measure?.measureText(text).width ?? 0;
    const metrics = measure?.measureText("Hg");
    const [ascent, descent] = [metrics?.fontBoundingBoxAscent ?? size * 0.9, metrics?.fontBoundingBoxDescent ?? size * 0.25];
    // Each word's place, gathered into the lines the browser made of them.
    const range = win.document.createRange();
    const lines: { rect: DOMRect; text: string }[] = [];
    for (const word of (node.textContent ?? "").matchAll(/\S+/g)) {
      range.setStart(node, word.index);
      range.setEnd(node, word.index + word[0].length);
      const rect = range.getClientRects()[0];
      if (!rect?.width) continue;
      const line = lines.at(-1);
      if (line && Math.abs(line.rect.top - rect.top) < rect.height / 2) line.text += ` ${word[0]}`;
      else lines.push({ rect, text: word[0] });
    }
    const clip = el as HTMLElement;
    const cut = style.textOverflow === "ellipsis" && clip.scrollWidth > clip.clientWidth + 1;
    const opacity = opacityOf(el);
    for (const line of lines) {
      let text = drawable(upper ? line.text.toUpperCase() : line.text);
      // A name too long for its row ends in "…" on the poster: cut the same way here.
      if (cut) {
        const room = clip.clientWidth;
        // By whole characters: half an emoji is no text, and the picture's address can't carry it.
        const letters = Array.from(text);
        while (letters.length > 1 && widthOf(`${letters.join("")}…`) > room) letters.pop();
        text = letters.join("").trimEnd();
        text = `${text}…`;
      }
      const box = boxOf(el, line.rect);
      // The words' box is the font's own height around the baseline, scaled with the card.
      const baseline = box.y + (box.height - (ascent + descent)) / 2 + ascent;
      const attrs = [
        `x="${num(box.x)}"`,
        `y="${num(baseline)}"`,
        `font-family="${esc(style.fontFamily)}"`,
        `font-size="${num(size)}"`,
        `font-weight="${esc(style.fontWeight)}"`,
        `fill="${esc(style.color)}"`,
      ];
      const more = [`font-stretch:${style.fontStretch}`];
      if (style.fontVariationSettings && style.fontVariationSettings !== "normal") more.push(`font-variation-settings:${style.fontVariationSettings}`);
      if (spacing) more.push(`letter-spacing:${num(spacing)}px`);
      attrs.push(`style="${esc(more.join(";"))}"`);
      if (opacity < 1) attrs.push(`opacity="${num(opacity)}"`);
      if (style.textShadow && style.textShadow !== "none") attrs.push('filter="url(#pic-shadow)"');
      out.push(`<text ${attrs.join(" ")} xml:space="preserve">${esc(text)}</text>`);
    }
  }

  function walk(el: Element) {
    if (!shown(el)) return;
    const box = boxOf(el);
    const place = `x="${num(box.x)}" y="${num(box.y)}" width="${num(box.width)}" height="${num(box.height)}"`;
    if (el.matches("svg.art")) {
      // The type's character under its sky: the page's own drawing, in the type's colors.
      const vars = ["--sky", "--orb", "--stars", "--clouds"].map((name) => `${name}:${css(name)}`).join(";");
      out.push(`<svg ${place} viewBox="0 0 300 210" preserveAspectRatio="xMidYMid slice" style="${esc(vars)}">${el.innerHTML}</svg>`);
      return;
    }
    if (el.matches(".logo")) {
      out.push(`<rect ${place} rx="${num(rounded(el, box))}" fill="url(#pic-tile)"/><use href="#recap-eplus" ${place}/>`);
      return;
    }
    if (el.matches(".gs")) {
      out.push(`<rect ${place} rx="${num(rounded(el, box))}" fill="#fff"/>`);
      const image = el.querySelector("img");
      if (image) bitmaps.push({ image, ...boxOf(image) });
      return;
    }
    if (el.matches(".cv")) {
      // A course's cover in its rounded frame.
      const art = el.querySelector("svg");
      const id = `pic-cv${ids++}`;
      defs.push(`<clipPath id="${id}"><rect ${place} rx="${num(rounded(el, box))}"/></clipPath>`);
      if (art)
        out.push(
          `<g clip-path="url(#${id})"><svg ${place} viewBox="${esc(art.getAttribute("viewBox") ?? "0 0 4 4")}" preserveAspectRatio="xMidYMid slice">${art.innerHTML}</svg></g>`,
        );
      return;
    }
    for (const child of el.childNodes) {
      if (child.nodeType === 3) words(child as Text, el);
      else if (child.nodeType === 1) walk(child as Element);
    }
  }
  for (const child of poster.children) walk(child);

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${PICTURE_WIDTH}" height="${PICTURE_HEIGHT}" viewBox="0 0 ${UNITS} ${num(HEIGHT)}"><defs>${SHARED_DEFS}${defs.join("")}</defs>${out.join("")}</svg>`;
  return { svg, bitmaps };
}

/** A bitmap of the poster's, once the browser has it: one still on its way is waited for, one that can't be shown is a failure. */
const arrived = (image: HTMLImageElement) =>
  new Promise<void>((resolve, reject) => {
    const failed = () => reject(new Error("recap: a picture on the poster didn't load"));
    if (image.complete) return image.naturalWidth ? resolve() : failed();
    image.addEventListener("load", () => resolve(), { once: true });
    image.addEventListener("error", failed, { once: true });
  });

/** The poster as a PNG, 1080 by 1920: a `data:image/png;base64,` address. Rejects when the page can't draw it. */
export async function recapPicture(root: HTMLElement): Promise<string> {
  const drawing = posterDrawing(root);
  const doc = root.ownerDocument;
  if (!drawing) throw new Error("recap: no poster to draw");
  const image = doc.createElement("img");
  const loaded = new Promise<void>((resolve, reject) => {
    image.onload = () => resolve();
    image.onerror = () => reject(new Error("recap: the poster's drawing didn't load"));
  });
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(drawing.svg)}`;
  await loaded;
  // The picture is never handed out as done with a part of the poster missing.
  await Promise.all(drawing.bitmaps.map((bitmap) => arrived(bitmap.image)));
  const canvas = doc.createElement("canvas");
  canvas.width = PICTURE_WIDTH;
  canvas.height = PICTURE_HEIGHT;
  const pen = canvas.getContext("2d");
  if (!pen) throw new Error("recap: no canvas to draw on");
  pen.drawImage(image, 0, 0, PICTURE_WIDTH, PICTURE_HEIGHT);
  const scale = PICTURE_WIDTH / UNITS;
  for (const bitmap of drawing.bitmaps) {
    // As the page shows it (`object-fit: contain`): whole, centered in its box.
    const fit = Math.min(bitmap.width / bitmap.image.naturalWidth, bitmap.height / bitmap.image.naturalHeight);
    const [w, h] = [bitmap.image.naturalWidth * fit, bitmap.image.naturalHeight * fit];
    pen.drawImage(bitmap.image, (bitmap.x + (bitmap.width - w) / 2) * scale, (bitmap.y + (bitmap.height - h) / 2) * scale, w * scale, h * scale);
  }
  return canvas.toDataURL("image/png");
}
