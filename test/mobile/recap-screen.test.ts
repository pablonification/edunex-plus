// Kilas's screen on the phone (mobile/src/screens/recap): the one address its web view may load, what each message from
// the page makes the screen do, and that the web view is shut to everything else. The screens aren't drawn in tests
// here (no React Native), so, as test/mobile/touch-targets.test.ts does, the screen's source is read for what it sets.
import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { RECAP_BASE, recapAction, recapMayLoad } from "../../mobile/src/screens/recap/logic";
import { RECAP_CHAPTERS } from "../../src/core/recap";
import { writePageMessage } from "../../src/recap/messages";

const read = (file: string) => readFileSync(path.resolve(import.meta.dirname, "../../mobile", file), "utf8");

describe("the web view's one address", () => {
  it("loads the document it was handed, and nothing else", () => {
    expect(recapMayLoad(RECAP_BASE)).toBe(true);
    for (const url of [
      "https://edunex.itb.ac.id/",
      "http://example.com/",
      "about:blank#x",
      "about:srcdoc",
      "file:///data/data/app/files/session.json",
      "content://media/external/file/1",
      "javascript:alert(1)",
      "data:text/html,<script>alert(1)</script>",
      "intent://scan/#Intent;scheme=zxing;end",
      "edunexplus://qa/restore?port=1&key=00",
      "tel:112",
      "",
    ])
      expect(recapMayLoad(url)).toBe(false);
  });
});

describe("what the page says, and what the screen does", () => {
  it("shows the story when the page is ready, says so when it has none, and leaves on close", () => {
    expect(recapAction(writePageMessage({ type: "ready" }))).toEqual({ do: "show" });
    expect(recapAction(writePageMessage({ type: "failed" }))).toEqual({ do: "fail" });
    expect(recapAction(writePageMessage({ type: "close" }))).toEqual({ do: "close" });
  });

  it("does nothing about anything that isn't a message of the page's", () => {
    for (const raw of ["", "close", "{}", '{"type":"navigate","url":"https://example.com"}', '{"type":"share","chapter":"grades"}', null, undefined, 7])
      expect(recapAction(raw)).toEqual({ do: "nothing" });
  });

  it("knows every chapter the page can share from", () => {
    for (const chapter of RECAP_CHAPTERS) expect(recapAction(JSON.stringify({ type: "share", chapter })).do).not.toBe("nothing");
  });
});

describe("the screen's web view", () => {
  const screen = read("src/screens/recap/recap-screen.tsx");
  const prop = (name: string) => new RegExp(`\\s${name}(?:=\\{([^}]*)\\}|="([^"]*)"|(?=\\s))`).exec(screen);

  it("is handed the document as text, at no address, and judges every request itself", () => {
    expect(screen).toContain("source={{ html, baseUrl: RECAP_BASE }}");
    expect(screen).toContain("onShouldStartLoadWithRequest={(request) => recapMayLoad(request.url)}");
    // Every address passes the library's own list, so none is ever handed to another app: the screen's rule decides.
    expect(screen).toContain('originWhitelist={["*"]}');
    expect(screen).not.toMatch(/uri:|injectedJavaScript|injectJavaScript|Linking/);
  });

  it("opens no window, reads no file and keeps nothing", () => {
    for (const off of [
      "setSupportMultipleWindows",
      "javaScriptCanOpenWindowsAutomatically",
      "allowFileAccess",
      "allowFileAccessFromFileURLs",
      "allowUniversalAccessFromFileURLs",
      "domStorageEnabled",
      "thirdPartyCookiesEnabled",
      "sharedCookiesEnabled",
      "cacheEnabled",
      "geolocationEnabled",
      "allowsLinkPreview",
      "allowsBackForwardNavigationGestures",
    ])
      expect(prop(off)?.[1], off).toBe("false");
    expect(prop("incognito")).not.toBeNull();
    expect(prop("mixedContentMode")?.[2]).toBe("never");
    // The page is drawn to a fixed size: the phone's font size doesn't scale it out of its card.
    expect(prop("textZoom")?.[1]).toBe("100");
  });

  it("follows the phone app's own rules around the page", () => {
    expect(screen).toContain('testID="screen.recap"');
    expect(screen).toContain("usePerfDrawn(");
    expect(screen).toContain("useSafeAreaInsets()");
    // No colour written out in the screen: the theme's, or the page's own from ./colors.ts.
    expect(screen).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgba?\(/);
    expect(screen).not.toMatch(/ActivityIndicator|BackHandler/);
    const card = read("src/screens/home/kilas.tsx");
    expect(card).toContain('testID="home.kilas"');
    expect(card).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgba?\(/);
  });

  it("is a route on the stack, opened from Beranda's card", () => {
    expect(read("app/recap.tsx")).toContain("RecapScreen");
    expect(read("src/screens/home/kilas.tsx")).toContain('router.push("/recap")');
    expect(read("src/screens/home/index.tsx")).toContain("<KilasCard />");
  });
});
