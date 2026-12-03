// "Simpan untuk offline" on the phone (mobile/src/host/save-offline.ts): the desktop's counts
// (src/desktop/handlers/course-page.ts), into the app's downloads or a folder the Student picked
// (issue #406), with how far it has got.
import { describe, expect, it } from "vitest";
import {
  freeName,
  intoPickedFolder,
  isAmong,
  keepOrReplace,
  type PickedFolder,
  type SaveProgress,
  saveOffline,
  saveProgress,
} from "../../mobile/src/host/save-offline";
import type { OfflineFile, OfflinePlan } from "../../src/core/course-materials";

const plan = (...urls: string[]): OfflinePlan => ({
  folder: "II4091 Proyek",
  files: urls.map((url, i) => ({ url, folders: [], name: `file-${i}.pdf`, sizeBytes: 10 })),
});

describe("saving a course's files on the phone", () => {
  it("keeps what's already there, downloads the rest, and counts what failed", async () => {
    const have = new Set(["https://a/kept"]);
    const fetched: string[] = [];
    const counts = await saveOffline(plan("https://a/kept", "https://a/new", "https://a/broken", "http://elsewhere/x"), {
      isDownloadable: (url) => url.startsWith("https://a/"),
      has: ({ url }) => have.has(url),
      download: async ({ url }) => {
        if (url.endsWith("broken")) throw new Error("404");
        fetched.push(url);
        have.add(url);
      },
    });
    expect(counts).toEqual({ saved: 1, kept: 1, failed: 2 });
    expect(fetched).toEqual(["https://a/new"]);
  });

  it("saving again fetches only what's new", async () => {
    const have = new Set<string>();
    const ways = {
      isDownloadable: () => true,
      has: ({ url }: OfflineFile) => have.has(url),
      download: async ({ url }: OfflineFile) => void have.add(url),
    };
    await saveOffline(plan("https://a/1", "https://a/2"), ways);
    expect(await saveOffline(plan("https://a/1", "https://a/2", "https://a/3"), ways)).toEqual({ saved: 1, kept: 2, failed: 0 });
  });

  it("says how far it has got, file by file", async () => {
    const seen: SaveProgress[] = [];
    await saveOffline(plan("https://a/1", "https://a/2"), {
      isDownloadable: () => true,
      has: () => false,
      download: async () => undefined,
      onProgress: (progress) => seen.push(progress),
    });
    expect(seen).toEqual([
      { done: 0, total: 2 },
      { done: 1, total: 2 },
      { done: 2, total: 2 },
    ]);
  });

  it("a course with no files saves nothing", async () => {
    expect(await saveOffline(plan(), { isDownloadable: () => true, has: () => false, download: async () => undefined })).toEqual({
      saved: 0,
      kept: 0,
      failed: 0,
    });
  });

  it("the course page hears a save start and end, per course", () => {
    let heard = 0;
    const stop = saveProgress.subscribe(() => heard++);
    saveProgress.set("II4091", { done: 1, total: 3 });
    expect(saveProgress.get("II4091")).toEqual({ done: 1, total: 3 });
    expect(saveProgress.get("PL3002")).toBeNull();
    saveProgress.set("II4091", null);
    expect(saveProgress.get("II4091")).toBeNull();
    stop();
    saveProgress.set("II4091", null);
    expect(heard).toBe(2);
  });
});

/** A folder on the phone as Android's picker hands it over: its entries, files and folders, by name. */
class Folder implements PickedFolder {
  readonly files = new Map<string, string>();
  readonly folders = new Map<string, Folder>();
  /** Sizes of the files in it; a file without one is one the phone can't tell the size of. */
  readonly sizes = new Map<string, number>();
  made = 0;
  names() {
    return [...this.folders.keys(), ...this.files.keys()];
  }
  child(name: string) {
    return [...this.folders].find(([n]) => n.toLowerCase() === name.toLowerCase())?.[1] ?? null;
  }
  size(name: string) {
    return this.sizes.get(name) ?? null;
  }
  make(name: string) {
    // Android names a second folder of the same name apart ("PL3002 (1)"): the save must never make one.
    if (this.folders.has(name)) throw new Error(`${name} is there already`);
    const folder = new Folder();
    this.folders.set(name, folder);
    this.made += 1;
    return folder;
  }
  at(...path: string[]): Folder | undefined {
    return path.reduce<Folder | undefined>((folder, name) => folder?.folders.get(name), this);
  }
}

const course = (files: Array<Pick<OfflineFile, "url" | "name"> & { folders?: string[] }>): OfflinePlan => ({
  folder: "II4091 Proyek",
  files: files.map((file) => ({ folders: [], sizeBytes: 10, ...file })),
});

/**
 * Saves `plan` into `root` as the phone does (mobile/src/host/files.ts): `as` names a download the way its bytes say (a
 * title without an extension gets one), a name another file of the folder owns is named apart, and a name already in
 * the folder is kept.
 */
const saveInto = (
  root: Folder,
  plan: OfflinePlan,
  as: (file: OfflineFile) => string = (file) => file.name,
  /** How big each download really is: what Edunex says, unless a test says otherwise. Throws for one that fails. */
  arrived: (file: OfflineFile) => number = (file) => file.sizeBytes ?? 1,
) =>
  saveOffline(plan, {
    isDownloadable: () => true,
    ...intoPickedFolder(root, plan, async (into, file, taken) => {
      const bytes = arrived(file);
      const name = freeName(as(file), taken);
      const folder = into as Folder;
      if (folder.files.has(name) && keepOrReplace(folder.size(name), bytes) === "keep") return "kept";
      folder.files.set(name, file.url);
      folder.sizes.set(name, bytes);
      return name;
    }),
  });

describe("saving a course's files into a folder the Student picked (#406)", () => {
  it("puts them where their file manager shows them, by course and module, as the desktop does", async () => {
    const root = new Folder();
    const plan = course([
      { url: "https://a/kontrak", name: "Kontrak Kuliah.pdf" },
      { url: "https://a/slide", name: "Slide 1.pdf", folders: ["Minggu 1"] },
      { url: "https://a/tugas", name: "Tugas 1.docx", folders: ["Minggu 2"] },
    ]);
    expect(await saveInto(root, plan)).toEqual({ saved: 3, kept: 0, failed: 0 });
    expect([...root.folders.keys()]).toEqual(["II4091 Proyek"]);
    expect([...root.at("II4091 Proyek")!.files.keys()]).toEqual(["Kontrak Kuliah.pdf"]);
    expect([...root.at("II4091 Proyek", "Minggu 1")!.files.keys()]).toEqual(["Slide 1.pdf"]);
    expect([...root.at("II4091 Proyek", "Minggu 2")!.files.keys()]).toEqual(["Tugas 1.docx"]);
  });

  it("saving again into the same folder fetches only what's new, and makes no second course folder", async () => {
    const root = new Folder();
    const fetched: string[] = [];
    const plan = (...urls: string[]) => course(urls.map((url) => ({ url, name: `${url.slice(-1)}.pdf`, folders: ["Minggu 1"] })));
    const save = (p: OfflinePlan) =>
      saveOffline(p, {
        isDownloadable: () => true,
        ...intoPickedFolder(root, p, async (into, file) => {
          fetched.push(file.url);
          (into as Folder).files.set(file.name, file.url);
          return file.name;
        }),
      });
    await save(plan("https://a/1", "https://a/2"));
    expect(await save(plan("https://a/1", "https://a/2", "https://a/3"))).toEqual({ saved: 1, kept: 2, failed: 0 });
    expect(fetched).toEqual(["https://a/1", "https://a/2", "https://a/3"]);
    expect(root.made).toBe(1);
    expect(root.at("II4091 Proyek")!.made).toBe(1);
  });

  it("knows a file saved under the extension its download gave it", async () => {
    const root = new Folder();
    const plan = course([{ url: "https://a/slide", name: "Slide Pengantar" }]);
    expect(await saveInto(root, plan, (file) => `${file.name}.pdf`)).toEqual({ saved: 1, kept: 0, failed: 0 });
    expect([...root.at("II4091 Proyek")!.files.keys()]).toEqual(["Slide Pengantar.pdf"]);
    expect(await saveInto(root, plan, () => "never fetched")).toEqual({ saved: 0, kept: 1, failed: 0 });
  });

  it("counts a file the folder turned out to have as kept, a failed one as failed, and only looking makes no folder", async () => {
    const root = new Folder();
    const plan = course([
      { url: "https://a/ada", name: "Ada" },
      { url: "https://a/rusak", name: "Rusak.pdf", folders: ["Minggu 9"] },
    ]);
    const counts = await saveOffline(plan, {
      isDownloadable: () => true,
      ...intoPickedFolder(root, plan, async (_into, file) => {
        if (file.url.endsWith("rusak")) throw new Error("404");
        return "kept";
      }),
    });
    expect(counts).toEqual({ saved: 0, kept: 1, failed: 1 });
    // Asking whether a file is there makes nothing: only a file going in makes its folders.
    const empty = new Folder();
    intoPickedFolder(empty, plan, async () => "x").has(plan.files[1]!);
    expect(empty.made).toBe(0);
  });

  it("tells a title-only file from another file of its module named like it once it has its extension", async () => {
    const both = course([
      { url: "https://a/pdf", name: "Tugas 1.pdf", folders: ["Minggu 1"] },
      { url: "https://a/link", name: "Tugas 1", folders: ["Minggu 1"] },
    ]);
    const pdf = (file: OfflineFile) => (file.name.endsWith(".pdf") ? file.name : `${file.name}.pdf`);
    // The .pdf first: the title-only one still downloads, and is named apart.
    const root = new Folder();
    expect(await saveInto(root, both, pdf)).toEqual({ saved: 2, kept: 0, failed: 0 });
    expect(Object.fromEntries(root.at("II4091 Proyek", "Minggu 1")!.files)).toEqual({ "Tugas 1.pdf": "https://a/pdf", "Tugas 1 (2).pdf": "https://a/link" });
    // The title-only one first: it doesn't take the .pdf's name.
    const other = new Folder();
    expect(await saveInto(other, { ...both, files: [...both.files].reverse() }, pdf)).toEqual({ saved: 2, kept: 0, failed: 0 });
    expect(Object.fromEntries(other.at("II4091 Proyek", "Minggu 1")!.files)).toEqual({ "Tugas 1 (2).pdf": "https://a/link", "Tugas 1.pdf": "https://a/pdf" });
    // Again: both kept. The title-only one, named apart, is fetched again but not copied twice.
    expect(await saveInto(root, both, pdf)).toEqual({ saved: 0, kept: 2, failed: 0 });
  });

  it("doesn't let one title-only file take the name another will need", async () => {
    // Edunex's planner names a second "Materi" "Materi (2)": the first, arriving as Materi.pdf beside a real Materi.pdf,
    // mustn't become "Materi (2).pdf", which the second would then be taken for.
    const plan = course([
      { url: "https://a/pdf", name: "Materi.pdf" },
      { url: "https://a/one", name: "Materi" },
      { url: "https://a/two", name: "Materi (2)" },
    ]);
    const pdf = (file: OfflineFile) => (file.name.endsWith(".pdf") ? file.name : `${file.name}.pdf`);
    const root = new Folder();
    expect(await saveInto(root, plan, pdf)).toEqual({ saved: 3, kept: 0, failed: 0 });
    expect(Object.fromEntries(root.at("II4091 Proyek")!.files)).toEqual({
      "Materi.pdf": "https://a/pdf",
      "Materi (3).pdf": "https://a/one",
      "Materi (2).pdf": "https://a/two",
    });
  });

  it("replaces a file cut short when the app closed mid-copy, once the whole one has arrived", async () => {
    const root = new Folder();
    const folder = root.make("II4091 Proyek");
    folder.files.set("Video.mp4", "cut short");
    folder.sizes.set("Video.mp4", 4_000);
    const plan: OfflinePlan = { folder: "II4091 Proyek", files: [{ url: "https://a/video", folders: [], name: "Video.mp4", sizeBytes: 200_000 }] };
    // The download fails: the copy already there stays, whatever it is.
    const fails = () => {
      throw new Error("no signal");
    };
    expect(await saveInto(root, plan, undefined, fails)).toEqual({ saved: 0, kept: 0, failed: 1 });
    expect(folder.files.get("Video.mp4")).toBe("cut short");
    // It arrives whole: the short one is replaced.
    expect(await saveInto(root, plan)).toEqual({ saved: 1, kept: 0, failed: 0 });
    expect(folder.files.get("Video.mp4")).toBe("https://a/video");
    expect(await saveInto(root, plan)).toEqual({ saved: 0, kept: 1, failed: 0 });
  });

  it("keeps a file whose size Edunex gives wrong, or the phone can't tell", async () => {
    const root = new Folder();
    const folder = root.make("II4091 Proyek");
    folder.files.set("K1.pdf", "whole");
    folder.sizes.set("K1.pdf", 1_500);
    // Edunex says 1.9 MB, the file is 1.5 kB (the demo's pretend storage): fetched to compare, and kept as it is.
    const plan: OfflinePlan = { folder: "II4091 Proyek", files: [{ url: "https://a/k1", folders: [], name: "K1.pdf", sizeBytes: 1_947_726 }] };
    expect(await saveInto(root, plan, undefined, () => 1_500)).toEqual({ saved: 0, kept: 1, failed: 0 });
    expect(folder.files.get("K1.pdf")).toBe("whole");
    // The phone can't tell its size, or Edunex gives none: kept without a download.
    folder.sizes.delete("K1.pdf");
    expect(await saveInto(root, plan, undefined, () => Number.NaN)).toEqual({ saved: 0, kept: 1, failed: 0 });
    folder.sizes.set("K1.pdf", 1_500);
    expect(await saveInto(root, { ...plan, files: [{ ...plan.files[0]!, sizeBytes: null }] }, undefined, () => Number.NaN)).toEqual({
      saved: 0,
      kept: 1,
      failed: 0,
    });
  });

  it("a folder that can't be read fails each file, and the save goes on", async () => {
    const root = new Folder();
    root.names = () => {
      throw new Error("the card was taken out");
    };
    expect(
      await saveInto(
        root,
        course([
          { url: "https://a/1", name: "1.pdf" },
          { url: "https://a/2", name: "2.pdf" },
        ]),
      ),
    ).toEqual({
      saved: 0,
      kept: 0,
      failed: 2,
    });
  });

  it("finds a folder the Student already has under another case, as Android's storage does", async () => {
    const root = new Folder();
    root.make("ii4091 proyek").files.set("Kontrak.pdf", "old");
    const plan = course([{ url: "https://a/kontrak", name: "Kontrak.pdf" }]);
    expect(await saveInto(root, plan)).toEqual({ saved: 0, kept: 1, failed: 0 });
    expect(root.made).toBe(1);
  });
});

describe("a file of the same name already in the folder", () => {
  it("is replaced only when it's smaller than what arrived, and kept when its size can't be told", () => {
    expect(keepOrReplace(4_000, 200_000)).toBe("replace");
    expect(keepOrReplace(200_000, 200_000)).toBe("keep");
    // Bigger: another version the Student kept. Not ours to throw away.
    expect(keepOrReplace(300_000, 200_000)).toBe("keep");
    expect(keepOrReplace(null, 200_000)).toBe("keep");
    expect(keepOrReplace(0, 200_000)).toBe("keep");
  });
});

describe("naming a file apart", () => {
  it("as the app's own downloads do: (2), then (3)", () => {
    const taken = new Set(["tugas 1.pdf", "tugas 1 (2).pdf"]);
    expect(freeName("Tugas 1.pdf", (name) => taken.has(name.toLowerCase()))).toBe("Tugas 1 (3).pdf");
    expect(freeName("Slide.pdf", () => false)).toBe("Slide.pdf");
    expect(freeName("Catatan", (name) => name === "Catatan")).toBe("Catatan (2)");
  });
});

describe("whether a name is already in a folder", () => {
  it("by its name, ignoring case, or with the extension its download added", () => {
    expect(isAmong(["Slide.pdf"], "Slide.pdf")).toBe(true);
    expect(isAmong(["slide.PDF"], "Slide.pdf")).toBe(true);
    expect(isAmong(["Slide Pengantar.pdf"], "Slide Pengantar")).toBe(true);
    // A name with its own extension is that file only.
    expect(isAmong(["Slide.pdf.docx"], "Slide.pdf")).toBe(false);
    expect(isAmong(["Slide Pengantar (2).pdf"], "Slide Pengantar")).toBe(false);
    expect(isAmong(["Slide Pengantar.unknownext"], "Slide Pengantar")).toBe(false);
    expect(isAmong([], "Slide")).toBe(false);
    // Unless that name is another file's own.
    expect(isAmong(["Tugas 1.pdf"], "Tugas 1", new Set(["tugas 1.pdf"]))).toBe(false);
  });
});
