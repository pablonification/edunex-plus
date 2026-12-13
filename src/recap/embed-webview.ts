// The script of Kilas's one-file document (mobile/scripts/recap-page.mjs builds it from here): the page inside the
// phone app's web view. Messages go out through the bridge react-native-webview puts on the window; with no bridge
// (the document opened in a browser) they go nowhere.
import { embedRecap } from "./embed";
import { writePageMessage } from "./messages";

declare global {
  interface Window {
    ReactNativeWebView?: { postMessage(message: string): void };
  }
}

const root = document.getElementById("recap");
if (root) embedRecap(document, root, { send: (message) => window.ReactNativeWebView?.postMessage(writePageMessage(message)) });
