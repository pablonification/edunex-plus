// Kilas's screen, the parts that need no phone: which addresses its web view may load (one), and what each message
// from the page means for the screen. Tested in test/mobile/recap-screen.test.ts.
import { type PageMessage, readPageMessage } from "../../../../src/recap/messages";

/** Where the document lives in the web view: nowhere. It is handed over as text, with this as its address. */
export const RECAP_BASE = "about:blank";

/**
 * Whether the web view may load `url`. Only the document itself: the page has no links and asks for nothing, so any
 * other address (a link a lecturer's text somehow became, a redirect, a new window) is refused, and never handed to
 * another app either.
 */
export const recapMayLoad = (url: string): boolean => url === RECAP_BASE;

/** What the screen does about a message. */
export type RecapAction =
  | { do: "show" }
  | { do: "fail" }
  | { do: "close" }
  /**
   * "Share" and "Save image": both open the phone's share sheet with the picture (which offers saving it). The
   * picture is the page's PNG, or null when the page couldn't draw one: then the screen says so.
   */
  | { do: "share"; picture: string | null }
  | { do: "nothing" };

export function recapAction(raw: unknown): RecapAction {
  const message: PageMessage | null = readPageMessage(raw);
  switch (message?.type) {
    case "ready":
      return { do: "show" };
    case "failed":
      return { do: "fail" };
    case "close":
      return { do: "close" };
    case "share":
    case "save":
      return { do: "share", picture: message.picture };
    default:
      return { do: "nothing" };
  }
}

/** How long the page has to say it is ready before the screen says it couldn't open (ms). */
export const RECAP_OPEN_LIMIT = 10_000;

/** The picture's file name: the Term in it, and nothing of the Student. */
export const pictureFileName = (term: string): string => `kilas-${term.replace(/[^0-9A-Za-z]+/g, "-") || "semester"}.png`;
