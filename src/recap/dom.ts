// The few DOM helpers the chapters share. Markup is written as text; anything that comes from the Student's data
// goes through esc() or is set as text, never pasted in as markup.
import type { Line } from "./words";

export const esc = (value: string | number): string =>
  String(value).replace(/[&<>"']/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[ch] ?? ch);

/**
 * Sets an element's markup: the one place the page parses any. The markup is the page's own templates; every text
 * that comes from the Student's data (a name, a Task's title, a course) went through esc() first, which the page's
 * tests hold it to ("a name with markup in it is shown as text and runs nothing"); the figures in it are the
 * calculator's own counts. Neither the window's content policy nor the phone document's runs a script that markup
 * could carry.
 */
export function fill(el: Element, markup: string): void {
  // nosemgrep
  el.innerHTML = markup;
}

/** One element from its markup. */
export function make<T extends Element = HTMLElement>(html: string): T {
  const template = document.createElement("template");
  fill(template, html.trim());
  return template.content.firstElementChild as T;
}

/** The element that must be there. */
export function find<T extends Element = HTMLElement>(root: ParentNode, selector: string): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`recap: nothing matches ${selector}`);
  return el;
}

/** A line as markup: its strong parts in <b>. */
export const html = (line: Line | string): string =>
  typeof line === "string" ? esc(line) : line.map((part) => (typeof part === "string" ? esc(part) : `<b>${esc(part.b)}</b>`)).join("");

/** How a chapter's colors are named: the ink, its partner, and the shapes behind when they differ from those. */
export interface Tone {
  a: string;
  a2: string;
  m1?: string;
  m2?: string;
}

/** A chapter's frame: a slide in its colors. `flood` chapters fill with their color when the answer lands. */
export function slide(id: string, tone: Tone, inner: string, flood = false): HTMLElement {
  const el = make(`<section data-id="${id}" class="slide${flood ? " flood" : ""}">${inner}</section>`);
  for (const [key, value] of Object.entries(tone)) el.style.setProperty(`--${key}`, value);
  return el;
}
