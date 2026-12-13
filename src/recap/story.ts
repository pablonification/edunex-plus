// Kilas, the semester recap, as a page: what a host hands it and what it may ask of the host.
// The numbers come from src/core/recap; this page only tells them. Nothing here is worked out a second time.
import type { Recap, RecapChapter } from "../core/recap";

export interface RecapStory {
  /** The Student's first name, for the cover. */
  name: string;
  facts: Recap;
  /**
   * The Term's courses, in SIX's order: names for the course codes in `facts`. `materials` is the count shown on the
   * busiest-course chapter, when known. `hue` is the course's own color in the app (an OKLCH hue, 0 to 360); a
   * course without one gets a hue from its code.
   */
  courses: { code: string; name: string; materials?: number; hue?: number }[];
  /** Shown only after the Student taps to see it; null when there is none or grades are hidden. */
  ipk: number | null;
}

/** What the page asks of the window or the phone app around it. Without one, sharing only says it isn't there yet. */
export interface RecapHost {
  close?(): void;
  /** "Share this story" on a chapter, or "Share" on the last one. */
  share?(chapter: RecapChapter): void;
  savePicture?(): void;
}
