// The script of Kilas's one-file document (mobile/scripts/recap-page.mjs builds it from here): the page inside the
// phone app's web view. Messages go out through the bridge react-native-webview puts on the window; with no bridge
// (the document opened in a browser) they go nowhere.
import { embedRecap, pageCanShow } from "./embed";
import { writePageMessage } from "./messages";

declare global {
  interface Window {
    ReactNativeWebView?: { postMessage(message: string): void };
  }
}

const send = (message: Parameters<typeof writePageMessage>[0]) => window.ReactNativeWebView?.postMessage(writePageMessage(message));
const root = document.getElementById("recap");
// A web view too old to draw the page says so, and the host says Kilas couldn't open: better than a broken card.
if (!pageCanShow(window.CSS)) send({ type: "failed" });
else if (root) embedRecap(document, root, { send });
