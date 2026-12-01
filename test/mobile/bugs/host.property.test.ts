// Bug-ledger rules (docs/rust/bugs.toml) about the phone's host (mobile/src/host, mobile/src/ui/sizes.ts), held as
// properties over generated inputs. Each `it` title is the row's `test`. The runner is the differential harness's
// fast-check-shaped one (test/differential/properties/check.ts): seeded, repeatable, PROPERTY_SEED replays a failure.
import { describe, expect, it } from "vitest";
import { codeOf, downloadTrouble, type FileStep, fileTroubleLine, linkGone, statusIn } from "../../../mobile/src/host/download-errors";
import { downloadName, extensionOf } from "../../../mobile/src/host/file-kind";
import { slop, slopY, TARGET } from "../../../mobile/src/ui/sizes";
import { gen, holds } from "../../differential/properties/check";
import { personalHits } from "../../kit/privacy-rules";

// Some words a cause is read from ("Network", "Reset", "Timeout"): in a file's name they say nothing about the download.
const WORDS = ["Bab", "Slide", "Tugas", "Proposal", "Rekap", "Laporan", "Modul", "Pertemuan", "Network", "Reset", "Timeout", "Socket"];
const EXTS = [".pdf", ".docx", ".pptx", ".xlsx", ".zip", ".png", ".mp4"];
const name = gen.map(
  gen.tuple(gen.array(gen.constantFrom(...WORDS), { minLength: 1, maxLength: 3 }), gen.integer({ min: 1, max: 14 })),
  ([words, n]) => `${words.join(" ")} ${n}`,
);
/** A signed storage link that carries the file's name, as Edunex's do. */
const signedLink = (file: string, ext: string) =>
  `https://edunexfixture.blob.core.windows.net/edunex/fixture-5/${encodeURIComponent(file)}${ext}?sv=2024-01-01&se=2026-12-01&sig=pretend`;
/** The shapes of Android's download and open errors, each carrying the link. */
const MESSAGES = [
  (link: string, status: number) => `Unable to download a file: response has status: ${status} for ${link}`,
  (link: string, status: number) => `Unable to download ${link}: HTTP ${status}`,
  (link: string) => `Unable to download a file: Unable to resolve host "edunexfixture.blob.core.windows.net" ${link}`,
  (link: string) => `timeout after 30000 ms (${link})`,
  (link: string) => `Unable to download ${link}: Permission denied`,
  (link: string) => `write failed: ENOSPC (No space left on device) ${link}`,
  (link: string) => `No Activity found to handle Intent { act=android.intent.action.VIEW dat=${link} }`,
];

describe("a file's trouble in the phone's log (bugs.toml e62211b3)", () => {
  it("a file that fails to download, open or share logs its step and cause, never its link or name", () => {
    const run = gen.tuple(
      gen.constantFrom<FileStep>("download", "open", "share"),
      name,
      gen.constantFrom(...EXTS, null),
      gen.integer({ min: 0, max: MESSAGES.length - 1 }),
      gen.integer({ min: 300, max: 599 }),
    );
    holds("file trouble line", run, ([step, file, ext, shape, status]) => {
      const link = signedLink(file, ext ?? "");
      const line = fileTroubleLine(step, { ext }, downloadTrouble(MESSAGES[shape]!(link, status)));
      // The step first, the file by its kind only, then why.
      expect(line.startsWith(`${step} ${ext ?? "a file"}`)).toBe(true);
      expect(line.split(": ")[1]?.length ?? 0).toBeGreaterThan(0);
      // Why is read from Android's words, never from the file's link or name.
      if (shape === 4) expect(line.endsWith(": it failed with no status")).toBe(true);
      if (shape === 5) expect(line.endsWith(": the phone is out of space")).toBe(true);
      // Never the link, its signature or the file's name (a report carries the log).
      for (const part of [link, "blob.core", "sig=", "se=", file, encodeURIComponent(file)]) expect(line).not.toContain(part);
      for (const word of file.split(" ").filter((w) => !/^\d+$/.test(w))) expect(line).not.toContain(word);
      expect(personalHits(line)).toEqual([]);
    });
  });
});

describe("a file that won't open, in the log (bugs.toml issue 398)", () => {
  it("a file that won't open on the phone leaves why in the app's log, so a report says what went wrong", () => {
    const run = gen.tuple(
      name,
      gen.constantFrom(".pdf", ".docx", null),
      gen.constantFrom("ERR_FILE_PREVIEW", "ERR_UNAVAILABLE", undefined, "a code with spaces", "E/x"),
      gen.constantFrom("Error", "TypeError", "ActivityNotFoundException", ""),
    );
    holds("open trouble line", run, ([file, ext, code, className]) => {
      const path = `/data/user/0/id.ac.itb.edunexplus/files/downloads/${file}${ext ?? ""}`;
      const error = Object.assign(new Error(`No Activity found for ${path}`), { code });
      if (className) error.name = className;
      const why = codeOf(error);
      const line = fileTroubleLine("open", { ext }, why);
      // Something to go on: a code or a class name, or plainly "unknown error"; the step and the kind first.
      expect(why).toMatch(/^([A-Za-z_]\w{0,39}|unknown error)$/);
      expect(line).toBe(`open ${ext ?? "a file with no extension the phone knows"}: ${why}`);
      // Never the path or the name Android's message held.
      expect(line).not.toContain("/data/");
      for (const word of file.split(" ").filter((w) => !/^\d+$/.test(w))) expect(line).not.toContain(word);
    });
  });
});

describe("a gone link (bugs.toml 64efd270)", () => {
  it("a download refused with 401, 403, 404 or 410 is a gone link, never a connection problem", () => {
    const run = gen.tuple(gen.integer({ min: 100, max: 599 }), gen.integer({ min: 0, max: 1 }), name);
    holds("gone link", run, ([status, shape, file]) => {
      const gone = [401, 403, 404, 410].includes(status);
      expect(linkGone(status)).toBe(gone);
      const message = MESSAGES[shape]!(signedLink(file, ".pdf"), status);
      expect(statusIn(message)).toBe(status);
      const trouble = downloadTrouble(message);
      expect(trouble).toBe(gone ? `the storage refused it (HTTP ${status})` : `the storage answered HTTP ${status}`);
      expect(trouble).not.toBe("no connection");
    });
  });
});

describe("a download's extension (bugs.toml 85f2461d)", () => {
  const PDF = [0x25, 0x50, 0x44, 0x46, 0x2d, 0x31];
  const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a];
  it("a downloaded file gets its extension from its title, server name, Content-Type or first bytes", () => {
    const run = gen.tuple(
      name,
      gen.constantFrom(...EXTS, null),
      gen.constantFrom("Server.docx", "file", "x.PPTX", null),
      gen.constantFrom("application/pdf; charset=binary", "application/octet-stream", "image/jpg", null),
      gen.constantFrom<number[] | null>(PDF, PNG, [0x00, 0x01], null),
    );
    holds("download name", run, ([title, own, serverName, contentType, head]) => {
      const named = downloadName(`${title}${own ?? ""}`, { serverName, contentType, head: head ? Uint8Array.from(head) : null });
      // The first that says the kind wins: the title's own, the server's name, its Content-Type, the bytes.
      const fromServer = serverName ? extensionOf(serverName) : null;
      const fromType = contentType?.startsWith("application/pdf") ? ".pdf" : contentType === "image/jpg" ? ".jpg" : null;
      const fromBytes = head === PDF ? ".pdf" : head === PNG ? ".png" : null;
      const ext = own ?? fromServer ?? fromType ?? fromBytes;
      expect(named).toBe(`${title}${ext ?? ""}`);
      // Whenever anything says the kind, the name ends in an extension the phone opens.
      if (ext) expect(extensionOf(named)).toBe(ext);
    });
  });
});

describe("touch targets (bugs.toml d4675e45)", () => {
  it("every button, link and field is at least 48 dp each way", () => {
    holds("touch target", gen.integer({ min: 0, max: 96 }), (size) => {
      // A part `size` across, with its slop on each side, is at least 48 to touch; nothing added once it is.
      expect(size + 2 * slop(size)).toBeGreaterThanOrEqual(TARGET);
      if (size >= TARGET) expect(slop(size)).toBe(0);
      const y = slopY(size);
      expect(size + (y ? y.top + y.bottom : 0)).toBeGreaterThanOrEqual(TARGET);
    });
  });
});
