// Kilas inside a host's web view: reads the story the host put in the document (./document.ts), tells it, and turns
// what the page asks of its host (./story.ts RecapHost) into messages (./messages.ts). How a message travels is the
// host's: the phone's web view has one way (./embed-webview.ts). The desktop window doesn't come through here: it
// builds the page straight into its own screen (src/app/screens/recap.tsx).
import { readStory, STORY_ID } from "./document";
import type { PageMessage } from "./messages";
import { mountRecap } from "./page";
import { recapPicture } from "./picture";

/**
 * Whether this web view can draw the page: the newest things its styles lean on (colors in OKLCH, `:has()`). On
 * Android that means Chrome 111, the oldest the document is built for; every iPhone the app runs on has both.
 */
export function pageCanShow(css: Pick<typeof CSS, "supports"> | undefined): boolean {
  try {
    return !!css && css.supports("color", "oklch(50% 0.1 0)") && css.supports("selector(:has(a))");
  } catch {
    return false;
  }
}

/**
 * When the page is drawn again in its first seconds (ms after it opened): an even count, so the last one leaves the
 * stage as it was.
 */
export const REDRAW_AT = [100, 300, 600, 1000, 2000, 4000];

/**
 * Draws the page again a few times as it opens. An Android web view can leave a page's first picture off the screen;
 * with the phone's animations off nothing on the page changes afterwards, so the Student would look at an empty
 * screen until they touched it (the cover's picture in mobile/flows/kilas.yaml caught it on CI's emulator, whose
 * animations are off). Any new drawing brings the page up. This one can't be seen: the stage goes a thousandth
 * see-through, then back. Returns what stops it.
 */
function redrawWhileOpening(root: HTMLElement, win: Pick<Window, "setTimeout" | "clearTimeout">): () => void {
  const stage = root.querySelector<HTMLElement>(".stage");
  if (!stage) return () => {};
  const timers = REDRAW_AT.map((ms, i) =>
    win.setTimeout(() => {
      stage.style.opacity = i % 2 ? "" : "0.999";
    }, ms),
  );
  return () => {
    for (const id of timers) win.clearTimeout(id);
    stage.style.opacity = "";
  };
}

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
  // The picture takes a moment to draw: a second press meanwhile isn't a second share.
  let drawing = false;
  const withPicture = (send: (picture: string | null) => void) => {
    if (drawing) return;
    drawing = true;
    recapPicture(root)
      .catch(() => null)
      .then((picture) => {
        drawing = false;
        send(picture);
      });
  };
  const remove = mountRecap(root, story, {
    close: () => transport.send({ type: "close" }),
    // Every chapter shares the one picture, the last chapter's poster, as the Student set it there.
    share: (chapter) => withPicture((picture) => transport.send({ type: "share", chapter, picture })),
    savePicture: () => withPicture((picture) => transport.send({ type: "save", picture })),
  });
  transport.send({ type: "ready" });
  const stopRedraw = doc.defaultView ? redrawWhileOpening(root, doc.defaultView) : () => {};
  return () => {
    stopRedraw();
    remove();
  };
}
