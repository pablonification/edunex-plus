// Kilas inside a host's web view: reads the story the host put in the document (./document.ts), tells it, and turns
// what the page asks of its host (./story.ts RecapHost) into messages (./messages.ts). How a message travels is the
// host's: the phone's web view has one way (./embed-webview.ts), the window will have another.
import { readStory, STORY_ID } from "./document";
import type { PageMessage } from "./messages";
import { mountRecap } from "./page";

export interface RecapTransport {
  send(message: PageMessage): void;
}

/** Tells the document's story inside `root`. Returns what takes the page away again, or null when there was no story to tell. */
export function embedRecap(doc: Document, root: HTMLElement, transport: RecapTransport): (() => void) | null {
  const story = readStory(doc.getElementById(STORY_ID)?.textContent);
  if (!story) {
    transport.send({ type: "failed" });
    return null;
  }
  const remove = mountRecap(root, story, {
    close: () => transport.send({ type: "close" }),
    share: (chapter) => transport.send({ type: "share", chapter }),
    savePicture: () => transport.send({ type: "save" }),
  });
  transport.send({ type: "ready" });
  return remove;
}
