// Kilas as one document: the page, its styles and its one picture in a single HTML text a host can carry and show
// with no network and no server (made by mobile/scripts/recap-page.mjs from ./embed-webview.ts). The host puts the
// Student's story into it here. No DOM and nothing of a host: the phone app and, later, the window both use it.
import type { RecapStory } from "./story";

/** The id of the document's data block that holds the story, and what stands in it until a host puts one there. */
export const STORY_ID = "recap-story";
export const STORY_SLOT = '{"recap":"the story goes here"}';

/**
 * The story as JSON that is safe inside the document's data block. A Task's title or a course's name is whatever a
 * lecturer typed: "<" never appears as itself, so nothing in it can close the block or open a tag, and the two line
 * separators JSON allows raw are written out. It still parses to the same story.
 */
export const storyJson = (story: RecapStory): string =>
  JSON.stringify(story).replace(/[<>&\u2028\u2029]/g, (ch) => `\\u${ch.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** The document with the Student's story in it. The story is data in a block that never runs: no script text is built from it. */
export function withStory(page: string, story: RecapStory): string {
  const at = page.indexOf(STORY_SLOT);
  if (at < 0 || page.indexOf(STORY_SLOT, at + 1) >= 0) throw new Error("recap: the document has no single place for the story");
  return page.slice(0, at) + storyJson(story) + page.slice(at + STORY_SLOT.length);
}

/** The story a data block holds; null while it holds none (the document as built) or something that isn't a story. */
export function readStory(text: string | null | undefined): RecapStory | null {
  try {
    const story = JSON.parse(text ?? "") as Partial<RecapStory> | null;
    return story && typeof story.name === "string" && story.facts && Array.isArray(story.facts.chapters) && Array.isArray(story.courses)
      ? (story as RecapStory)
      : null;
  } catch {
    return null;
  }
}
