// Kilas's screen on the phone (mobile/src/screens/recap): the one address its web view may load, what each message from
// the page makes the screen do, and that the web view is shut to everything else. The screens aren't drawn in tests
// here (no React Native), so, as test/mobile/touch-targets.test.ts does, the screen's source is read for what it sets.
import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { isPictureExport, pictureExportName, pictureFileName, RECAP_BASE, recapAction, recapMayLoad } from "../../mobile/src/screens/recap/logic";
import { RECAP_CHAPTERS } from "../../src/core/recap";
import { isPicture, pictureBase64, writePageMessage } from "../../src/recap/messages";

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

describe("the picture the page hands over", () => {
  // The smallest PNG there is (one clear pixel), as the page would send it.
  const PNG = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

  it("reaches the screen with Share and with Save image, as the PNG it is", () => {
    expect(recapAction(writePageMessage({ type: "share", chapter: "share", picture: PNG }))).toEqual({ do: "share", picture: PNG });
    expect(recapAction(writePageMessage({ type: "save", picture: PNG }))).toEqual({ do: "share", picture: PNG });
    expect(Buffer.from(pictureBase64(PNG), "base64").subarray(1, 4).toString()).toBe("PNG");
  });

  it("is no picture when the page couldn't draw it, or sent anything that isn't a PNG", () => {
    expect(recapAction(writePageMessage({ type: "save", picture: null }))).toEqual({ do: "share", picture: null });
    for (const picture of [
      "data:image/svg+xml;base64,PHN2Zz48c2NyaXB0PmFsZXJ0KDEpPC9zY3JpcHQ+PC9zdmc+",
      "data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
      "data:image/png;base64,../../files/session.json",
      "data:image/png;base64,",
      "https://example.com/kilas.png",
      "file:///data/data/app/files/session.json",
      `data:image/png;base64,${"A".repeat(16_000_000)}`,
      { uri: "x" },
      7,
    ]) {
      expect(isPicture(picture)).toBe(false);
      expect(recapAction(JSON.stringify({ type: "save", picture }))).toEqual({ do: "share", picture: null });
    }
  });

  it("is written under a name that says the Term and nothing of the Student, and never leaves its folder", () => {
    expect(pictureFileName("2026-1")).toBe("kilas-2026-1.png");
    expect(pictureFileName("../../files/session")).toBe("kilas--files-session.png");
    expect(pictureFileName("")).toBe("kilas-semester.png");
  });

  it("is a file of its own each time, so a picture already handed to another app is never written over", () => {
    expect(pictureExportName("2026-1", "k3x9qa")).toBe("kilas-2026-1-k3x9qa.png");
    expect(pictureExportName("2026-1", "b7m2zd")).not.toBe(pictureExportName("2026-1", "k3x9qa"));
    const share = read("src/screens/recap/share.ts");
    // Written only to a name no file has yet, and never to the Term's bare name.
    expect(share).toContain("if (!file.exists) return file;");
    expect(share).toContain("const file = newFile(term);");
    expect(share).not.toContain("pictureFileName");
  });

  it("forgets every earlier picture of the Term when Kilas opens, and no other file", () => {
    for (const name of ["kilas-2026-1-k3x9qa.png", "kilas-2026-1-000000.png", "kilas-2026-1.png"]) expect(isPictureExport(name, "2026-1"), name).toBe(true);
    for (const name of [
      "kilas-2026-2-k3x9qa.png",
      "kilas-2026-10-k3x9qa.png",
      "kilas-2026-1-k3x9qa.png.bak",
      "kilas-2026-1-K3X9QA.png",
      "session.json",
      "kilas-2026-1-k3x9qa",
    ])
      expect(isPictureExport(name, "2026-1"), name).toBe(false);
    expect(read("src/screens/recap/share.ts")).toContain("isPictureExport(file.name, term)");
  });

  it("goes out through the share sheet only: no gallery library and no access to the Student's photos", () => {
    const share = read("src/screens/recap/share.ts");
    expect(share).toContain('mimeType: "image/png"');
    expect(share).toContain("Sharing.shareAsync(");
    expect(`${share}${read("package.json")}${read("app.config.ts")}`).not.toMatch(/expo-media-library|WRITE_EXTERNAL_STORAGE|NSPhotoLibrary/);
    // A picture that couldn't be drawn or shared is said on the page, never in a snackbar.
    expect(read("src/screens/recap/recap-screen.tsx")).toContain('<ErrorBanner text={t("mobile.recap.shareFailed")}');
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
    // Private mode on the iPhone only: on Android it would empty every web view's cookies, the sign-in ones too.
    expect(screen).toContain('incognito={Platform.OS === "ios"}');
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

  it("gives the web view its list settings as lists: Android crashes the app on a bare word", () => {
    // The library wraps a bare word into a list on the iPhone only; on Android it reaches native code as written.
    expect(screen).toContain('dataDetectorTypes={["none"]}');
    expect(screen).not.toMatch(/dataDetectorTypes="/);
    expect(screen).toContain('originWhitelist={["*"]}');
  });

  it("takes the IPK out of the story it keeps once grades are hidden", () => {
    expect(screen).toContain("if (hidden && first.current) first.current = withoutGrades(first.current);");
  });

  it("is a route on the stack, opened from Beranda's card", () => {
    expect(read("app/recap.tsx")).toContain("RecapScreen");
    expect(read("src/screens/home/kilas.tsx")).toContain('router.push("/recap")');
    expect(read("src/screens/home/index.tsx")).toContain("<KilasCard />");
  });
});
