// A download from Edunex's storage that fails on the phone (mobile/src/host/download-errors.ts): a
// link Edunex no longer honours is told apart from a connection problem, the desktop's way. And each
// file that doesn't download, open or share leaves a line in the app's log, so a report from the phone
// says which step failed and why (issue #398: a PDF that didn't open, with nothing in its log to say
// why). A report carries the log, so the line never holds the file's link or name.
import { describe, expect, it } from "vitest";
import { codeOf, downloadTrouble, fileTroubleLine, linkGone, siteOf, statusIn } from "../../mobile/src/host/download-errors";
import { personalHits } from "../kit/privacy-rules";

describe("why a download failed", () => {
  it("reads the status out of Android's download errors", () => {
    expect(statusIn("Unable to download a file: response has status: 403")).toBe(403);
    expect(statusIn("Unable to download a file: HTTP 404")).toBe(404);
    expect(statusIn("Unable to download a file: Unable to resolve host")).toBeNull();
    expect(statusIn("timeout after 30000 ms")).toBeNull();
  });

  it("an expired, revoked or removed link is gone for good; a busy or broken server isn't", () => {
    for (const status of [401, 403, 404, 410]) expect(linkGone(status)).toBe(true);
    for (const status of [429, 500, 502, 503]) expect(linkGone(status)).toBe(false);
  });
});

const signed = "https://edunexfixture.blob.core.windows.net/edunex/fixture-5/Network%20Security%20W3.pdf?sv=2024-01-01&se=2026-12-01";

describe("a file's trouble in the app's log", () => {
  it("says the status the storage answered, and whether that ends the link", () => {
    expect(downloadTrouble(`Unable to download a file: response has status: 403 for ${signed}`)).toBe("the storage refused it (HTTP 403)");
    expect(downloadTrouble("Unable to download a file: HTTP 503")).toBe("the storage answered HTTP 503");
  });

  it("tells a dropped connection from a download that failed some other way, the link aside", () => {
    expect(downloadTrouble('Unable to download a file: Unable to resolve host "edunexfixture.blob.core.windows.net"')).toBe("no connection");
    expect(downloadTrouble("timeout after 30000 ms")).toBe("no connection");
    // "Network" is in the file's link, not in what went wrong.
    expect(downloadTrouble(`Unable to download ${signed}: Permission denied`)).toBe("it failed with no status");
    expect(downloadTrouble("write failed: ENOSPC (No space left on device)")).toBe("the phone is out of space");
    // A bare folder isn't stripped like a link: "reconnect" or "geofence" in it isn't the connection.
    expect(downloadTrouble("Unable to write /data/user/0/app/cache/reconnect-geofence.pdf")).toBe("it failed with no status");
  });

  it("names an error from Android by its code or class, never by its message", () => {
    expect(codeOf(Object.assign(new Error("No Activity found for /downloads/Slide.pdf"), { code: "ERR_FILE_PREVIEW" }))).toBe("ERR_FILE_PREVIEW");
    expect(codeOf(new TypeError("cannot read /downloads/Slide.pdf"))).toBe("TypeError");
    expect(codeOf(Object.assign(new Error("x"), { code: "a code with spaces and /downloads/Slide.pdf" }))).toBe("Error");
    expect(codeOf("just a string")).toBe("unknown error");
  });

  it("never carries the link Android's message held, nor anything a report would be refused for", () => {
    const line = fileTroubleLine("download", { ext: ".pdf" }, downloadTrouble(`Unable to download ${signed}: EOF`));
    expect(line).toBe("download .pdf: no connection");
    expect(line).not.toMatch(/blob|Network|se=/);
    expect(personalHits(line)).toEqual([]);
  });

  it("names the file by its kind only, and says when its kind isn't known or the phone doesn't have it", () => {
    expect(fileTroubleLine("open", { ext: ".pdf" }, "no app on this phone opens application/pdf")).toBe(
      "open .pdf: no app on this phone opens application/pdf",
    );
    expect(fileTroubleLine("open", { ext: null }, "no app on this phone opens it")).toBe(
      "open a file with no extension the phone knows: no app on this phone opens it",
    );
    expect(fileTroubleLine("share", null, "it isn't on this phone any more")).toBe("share a file: it isn't on this phone any more");
    // Before it's downloaded, the file is only its title: no extension there says nothing yet.
    expect(fileTroubleLine("download", { ext: null }, "no connection")).toBe("download a file: no connection");
  });

  it("names a site files are linked on, never another site's domain, which can be a person's name", () => {
    expect(siteOf("https://drive.google.com/file/d/xyz/view")).toBe("Google Drive");
    expect(siteOf("https://youtu.be/xyz")).toBe("YouTube");
    expect(siteOf("https://dimaspratama.example.com/slides.pdf")).toBe("another site");
    expect(siteOf("not a link at all")).toBe("not a link");
  });
});
