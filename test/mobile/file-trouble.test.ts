// A file that doesn't open on the phone is written in the app's log (mobile/src/host/download-errors.ts), so a
// report from the phone says which step failed and why (issue #398: a PDF that didn't open, with nothing in its log
// to say why). A report carries the log, so the line never holds the file's link or name.
import { describe, expect, it } from "vitest";
import { downloadTrouble, fileTroubleLine } from "../../mobile/src/host/download-errors";

const link = "https://edunexfixture.blob.core.windows.net/edunex/fixture-5/Slide%20Minggu%203.pdf";

describe("a file's trouble in the app's log", () => {
  it("says the status the storage answered, and whether that ends the link", () => {
    expect(downloadTrouble(`Unable to download a file: response has status: 403 for ${link}`)).toBe("the storage refused it (HTTP 403)");
    expect(downloadTrouble("Unable to download a file: HTTP 503")).toBe("the storage answered HTTP 503");
  });

  it("tells a dropped connection from a download that failed some other way", () => {
    expect(downloadTrouble('Unable to download a file: Unable to resolve host "edunexfixture.blob.core.windows.net"')).toBe("no connection");
    expect(downloadTrouble("timeout after 30000 ms")).toBe("no connection");
    expect(downloadTrouble("Something odd")).toBe("it didn't arrive");
  });

  it("never carries the link Android's message held", () => {
    const line = fileTroubleLine("download", ".pdf", downloadTrouble(`Unable to download ${link}: EOF`));
    expect(line).toBe("download .pdf: no connection");
    expect(line).not.toContain("blob.core.windows.net");
    expect(line).not.toContain("Slide");
  });

  it("names the file by its kind only, and says when the phone doesn't know it", () => {
    expect(fileTroubleLine("open", ".pdf", "no app on this phone opens application/pdf")).toBe("open .pdf: no app on this phone opens application/pdf");
    expect(fileTroubleLine("share", null, "this phone can't share files")).toBe("share a file of no known kind: this phone can't share files");
  });
});
