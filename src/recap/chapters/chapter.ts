import type { RecapChapter } from "../../core/recap";
import type { Tone } from "../dom";

/** One chapter of the story, built and filled: the player only moves between them. */
export interface Chapter {
  id: RecapChapter;
  el: HTMLElement;
  /** Its colors, for the bars over the card and the glow around it. */
  tone: Tone;
  /** Draws the chart again for a card this much shorter than 712 (a short phone). */
  layout?(short: number): void;
  /** For a picture of the page: shows the chapter as it is once the Student has answered or opened it. */
  settle?(): void;
  /** The card that leans towards the pointer. */
  tilt?: HTMLElement;
}

/** The shapes behind a chapter and the grain over it; the page fills the shapes in. */
export const BACKDROP = `<div class="motif"></div><div class="grain"></div>`;
/** The same, for a chapter that floods with its color when the answer lands. */
export const FLOOD = `<div class="motif"></div><div class="wash"></div><div class="grain"></div>`;

/** The first beat: a line that sets the answer up. */
export const tease = (headline: string, sub: string) => `<div class="tease"><h3 class="x">${headline}</h3><p>${sub}</p></div>`;
