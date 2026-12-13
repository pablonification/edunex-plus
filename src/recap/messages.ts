// What Kilas, shown as a document inside a host, says to that host: one small JSON message each time. No DOM and
// nothing of a host here: the page writes them (./embed.ts) and the host reads them with `readPageMessage`, which
// lets through only what a message may hold, whatever the page sent.
import { RECAP_CHAPTERS, type RecapChapter } from "../core/recap";

export type PageMessage =
  /** The story is on screen. */
  | { type: "ready" }
  /** The document holds no story the page can tell. */
  | { type: "failed" }
  /** The Student pressed the close button. */
  | { type: "close" }
  /** "Share this story" on a chapter, or "Share" on the last one. */
  | { type: "share"; chapter: RecapChapter }
  /** "Save image" on the last chapter. */
  | { type: "save" };

export const writePageMessage = (message: PageMessage): string => JSON.stringify(message);

/** A message as the page may send it, or null for anything else. */
export function readPageMessage(raw: unknown): PageMessage | null {
  if (typeof raw !== "string") return null;
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof data !== "object" || data === null) return null;
  const { type, chapter } = data as { type?: unknown; chapter?: unknown };
  switch (type) {
    case "ready":
    case "failed":
    case "close":
    case "save":
      return { type };
    case "share": {
      const known = RECAP_CHAPTERS.find((id) => id === chapter);
      return known ? { type, chapter: known } : null;
    }
    default:
      return null;
  }
}
