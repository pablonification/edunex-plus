// What Kilas, shown as a document inside a host, says to that host: one small JSON message each time. No DOM and
// nothing of a host here: the page writes them (./embed.ts) and the host reads them with `readPageMessage`, which
// lets through only what a message may hold, whatever the page sent.
import { RECAP_CHAPTERS, type RecapChapter } from "../core/recap-names";

export type PageMessage =
  /** The story is on screen. */
  | { type: "ready" }
  /** The document holds no story the page can tell. */
  | { type: "failed" }
  /** The Student pressed the close button. */
  | { type: "close" }
  /**
   * "Share this story" on a chapter, or "Share" on the last one, with the picture to share (./picture.ts): a PNG as a
   * `data:image/png;base64,` address, or null when the page couldn't draw it.
   */
  | { type: "share"; chapter: RecapChapter; picture: string | null }
  /** "Save image" on the last chapter, with the same picture. */
  | { type: "save"; picture: string | null };

/** A PNG as the page hands it over, and nothing else: the header, then base64. At most about 12 MB of picture. */
const PNG = /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/;
const PICTURE_LIMIT = 16_000_000;
export const isPicture = (value: unknown): value is string => typeof value === "string" && value.length <= PICTURE_LIMIT && PNG.test(value);
/** The picture's file name, wherever a host saves it: the Term in it, and nothing of the Student. */
export const pictureFileName = (term: string): string => `kilas-${term.replace(/[^0-9A-Za-z]+/g, "-") || "semester"}.png`;
/** The picture's bytes as base64, for a host to write to a file. */
export const pictureBase64 = (picture: string): string => picture.slice(picture.indexOf(",") + 1);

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
  const { type, chapter, picture: sent } = data as { type?: unknown; chapter?: unknown; picture?: unknown };
  // Anything that isn't a PNG is no picture.
  const picture = isPicture(sent) ? sent : null;
  switch (type) {
    case "ready":
    case "failed":
    case "close":
      return { type };
    case "save":
      return { type, picture };
    case "share": {
      const known = RECAP_CHAPTERS.find((id) => id === chapter);
      return known ? { type, chapter: known, picture } : null;
    }
    default:
      return null;
  }
}
