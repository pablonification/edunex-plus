// Kilas's picture out of the window ("Save image", "Share"): the main process takes only a PNG as the page draws
// it, of a sane size, writes it only where the Student chose in the save dialog (Downloads, under a name it builds
// itself from the Term, is offered first), always as a .png, and copies the same bytes to the clipboard.
import { promises as fs } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Actions } from "../../src/core/contract";
import { isEngineError } from "../../src/engine/errors";

const system = vi.hoisted(() => ({
  downloads: "",
  choose: null as ((offered: string) => string | null) | null,
  offered: [] as string[],
  properties: [] as (string[] | undefined)[],
  clipboard: [] as { types: string[]; blob: Blob }[],
}));
vi.mock("electron", () => ({
  app: { getPath: () => system.downloads, isPackaged: true },
  dialog: {
    showSaveDialog: async (_window: unknown, options: { defaultPath: string; properties?: string[] }) => {
      system.offered.push(options.defaultPath);
      system.properties.push(options.properties);
      const filePath = system.choose?.(options.defaultPath) ?? null;
      return filePath ? { canceled: false, filePath } : { canceled: true, filePath: undefined };
    },
  },
  ClipboardItem: class {
    constructor(readonly items: Record<string, Blob>) {}
  },
  clipboard: {
    write: async (items: { items: Record<string, Blob> }[]) => {
      for (const item of items) for (const [type, blob] of Object.entries(item.items)) system.clipboard.push({ types: [type], blob });
    },
  },
}));

const { recapHandlers, pngBytes, PICTURE_MAX_BYTES } = await import("../../src/desktop/handlers/recap");
type Context = Parameters<typeof recapHandlers>[0];
const handlers = (window: unknown = {}) => recapHandlers({ window: () => window } as unknown as Context);

/** A real PNG, one pixel. */
const PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGBgAAAABQABh6FO1AAAAABJRU5ErkJggg==";
const PICTURE = `data:image/png;base64,${PNG_BASE64}`;
const bytes = Buffer.from(PNG_BASE64, "base64");
const asPng = (content: Buffer | string) => `data:image/png;base64,${Buffer.from(content).toString("base64")}`;
const rejected = async (run: () => unknown) =>
  isEngineError(
    await Promise.resolve()
      .then(run)
      .catch((e: unknown) => e),
    "Rejected",
  );

beforeEach(async () => {
  system.downloads = await fs.mkdtemp(path.join(os.tmpdir(), "edunex-kilas-"));
  system.offered = [];
  system.properties = [];
  system.clipboard = [];
  system.choose = (offered) => offered;
});
afterEach(async () => {
  await fs.rm(system.downloads, { recursive: true, force: true });
});

describe("what the bridge lets through", () => {
  const save = Actions["recap.savePicture"].input;
  const copy = Actions["recap.copyPicture"].input;

  it("a PNG as the page hands it over, with the Term", () => {
    expect(save.safeParse({ term: "2026-1", picture: PICTURE }).success).toBe(true);
    expect(copy.safeParse({ picture: PICTURE }).success).toBe(true);
  });

  it.each([
    ["another kind of picture", "data:image/jpeg;base64,/9j/4AAQ"],
    ["an SVG", "data:image/svg+xml;charset=utf-8,%3Csvg%3E%3C/svg%3E"],
    ["a page", "data:text/html;base64,PGh0bWw+"],
    ["a file's place", "/Users/dimas/.ssh/id_ed25519"],
    ["an address", "https://example.com/kilas.png"],
    ["a PNG with something after it", `${PICTURE}\n<script>`],
    ["nothing", ""],
    ["bytes", new Uint8Array(bytes)],
    ["a picture past the size cap", `data:image/png;base64,${"A".repeat(16_000_000)}`],
  ])("never %s", (_what, picture) => {
    expect(save.safeParse({ term: "2026-1", picture }).success).toBe(false);
    expect(copy.safeParse({ picture }).success).toBe(false);
  });

  it("no place and no name from the window: only the Term, and that short", () => {
    expect(Object.keys(save.shape).sort()).toEqual(["picture", "term"]);
    expect(save.safeParse({ term: "x".repeat(41), picture: PICTURE }).success).toBe(false);
    // Anything else the window adds is dropped before the handler sees it.
    expect(save.parse({ term: "2026-1", picture: PICTURE, path: "/etc/passwd", name: "a.sh" })).toEqual({ term: "2026-1", picture: PICTURE });
  });
});

describe("the bytes themselves", () => {
  it("are the PNG's", () => {
    expect(pngBytes(PICTURE).equals(bytes)).toBe(true);
  });

  it("are refused when they aren't a PNG, whatever the address says", async () => {
    expect(await rejected(() => pngBytes(asPng("<html><script>alert(1)</script></html>")))).toBe(true);
    expect(await rejected(() => pngBytes(asPng("#!/bin/sh\nrm -rf ~\n")))).toBe(true);
    // The first bytes of a PNG, then something else.
    expect(await rejected(() => pngBytes(asPng(Buffer.concat([bytes.subarray(0, 8), Buffer.from("not a header chunk")]))))).toBe(true);
    expect(await rejected(() => pngBytes(asPng(Buffer.alloc(0))))).toBe(true);
  });

  it("are refused past the size cap", async () => {
    const big = Buffer.concat([bytes, Buffer.alloc(PICTURE_MAX_BYTES)]);
    expect(await rejected(() => pngBytes(asPng(big)))).toBe(true);
  });
});

describe("Save image", () => {
  it("offers Downloads under a name made from the Term, and writes the PNG where the Student chose", async () => {
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: "kilas-2026-1.png" });
    expect(system.offered).toEqual([path.join(system.downloads, "kilas-2026-1.png")]);
    expect((await fs.readFile(path.join(system.downloads, "kilas-2026-1.png"))).equals(bytes)).toBe(true);
  });

  it("builds the name itself: a Term that reads like a place stays a plain name in Downloads", async () => {
    await handlers()["recap.savePicture"]({ term: "../../.ssh/authorized_keys", picture: PICTURE });
    await handlers()["recap.savePicture"]({ term: "C:\\Windows\\x.exe", picture: PICTURE });
    await handlers()["recap.savePicture"]({ term: "", picture: PICTURE });
    for (const offered of system.offered) expect(path.dirname(offered)).toBe(system.downloads);
    expect(system.offered.map((offered) => path.basename(offered))).toEqual([
      "kilas--ssh-authorized-keys.png",
      "kilas-C-Windows-x-exe.png",
      "kilas-semester.png",
    ]);
    expect((await fs.readdir(system.downloads)).sort()).toEqual(["kilas--ssh-authorized-keys.png", "kilas-C-Windows-x-exe.png", "kilas-semester.png"]);
  });

  it("keeps it a PNG when the Student types a name without .png", async () => {
    system.choose = () => path.join(system.downloads, "semesterku");
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: "semesterku.png" });
    expect(await fs.readdir(system.downloads)).toEqual(["semesterku.png"]);
  });

  it("never replaces a file the dialog didn't ask about: a name that only became one already there by its added .png", async () => {
    await fs.writeFile(path.join(system.downloads, "semesterku.png"), "the Student's own picture");
    system.choose = () => path.join(system.downloads, "semesterku");
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: "semesterku (2).png" });
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: "semesterku (3).png" });
    expect(await fs.readFile(path.join(system.downloads, "semesterku.png"), "utf8")).toBe("the Student's own picture");
    expect((await fs.readFile(path.join(system.downloads, "semesterku (2).png"))).equals(bytes)).toBe(true);
  });

  it("replaces a file whose name the dialog itself asked about, and asks on Linux too", async () => {
    await fs.writeFile(path.join(system.downloads, "kilas-2026-1.png"), "last week's");
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: "kilas-2026-1.png" });
    expect((await fs.readFile(path.join(system.downloads, "kilas-2026-1.png"))).equals(bytes)).toBe(true);
    expect(system.properties).toEqual([["showOverwriteConfirmation"]]);
  });

  it("says it failed when the file can't be written where the Student chose", async () => {
    // A folder that isn't there stands in for a full disk or a place that can't be written to.
    system.choose = () => path.join(system.downloads, "no-such-folder", "kilas.png");
    await expect(handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).rejects.toThrow(/ENOENT/);
    expect(await fs.readdir(system.downloads)).toEqual([]);
  });

  it("writes nothing when the Student closes the dialog", async () => {
    system.choose = () => null;
    expect(await handlers()["recap.savePicture"]({ term: "2026-1", picture: PICTURE })).toEqual({ file: null });
    expect(await fs.readdir(system.downloads)).toEqual([]);
  });

  it("writes nothing, and opens no dialog, for what isn't a PNG", async () => {
    expect(await rejected(() => handlers()["recap.savePicture"]({ term: "2026-1", picture: asPng("<html>") }))).toBe(true);
    expect(system.offered).toEqual([]);
    expect(await fs.readdir(system.downloads)).toEqual([]);
  });
});

describe("Share", () => {
  it("puts the PNG on the clipboard, as a picture", async () => {
    expect(await handlers()["recap.copyPicture"]({ picture: PICTURE })).toEqual({});
    expect(system.clipboard.map((item) => item.types)).toEqual([["image/png"]]);
    expect(Buffer.from(await system.clipboard[0].blob.arrayBuffer()).equals(bytes)).toBe(true);
    expect(system.clipboard[0].blob.type).toBe("image/png");
  });

  it("copies nothing that isn't a PNG", async () => {
    expect(await rejected(() => handlers()["recap.copyPicture"]({ picture: asPng("teks biasa") }))).toBe(true);
    expect(system.clipboard).toEqual([]);
  });
});
