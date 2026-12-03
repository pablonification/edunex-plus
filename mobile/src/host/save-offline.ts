// "Simpan untuk offline" on the phone: the desktop's "course.saveOffline" loop
// (src/desktop/handlers/course-page.ts). By default every file of the course goes into the app's
// downloads (./files.ts), the same place and index "Unduh" uses, so a file saved here opens offline
// from its own row and is never fetched twice. "Simpan ke folder lain…" (Android) puts them in a
// folder the Student picked instead, as the desktop's folders: <folder>/<course>/<module>/<file>, where
// the phone's Files app shows them (issue #406). Kept free of Expo so test/mobile runs it.
import type { OfflineFile, OfflinePlan } from "../../../src/core/course-materials";
import { extensionOf } from "./file-kind";

export interface SaveCounts {
  saved: number;
  kept: number;
  failed: number;
}

/** How far a course's save has got: `done` of `total` files tried. */
export interface SaveProgress {
  done: number;
  total: number;
}

export interface SaveWays {
  /** Only Edunex's own storage: anything else counts as failed, as on the desktop. */
  isDownloadable(url: string): boolean;
  /** The file is already where this save puts it. */
  has(file: OfflineFile): boolean;
  /** Downloads one file to where this save puts it; throws when it doesn't arrive. Resolves "kept" when it was there after all. */
  download(file: OfflineFile): Promise<unknown>;
  onProgress?(progress: SaveProgress): void;
}

/** One file at a time, as the desktop does: polite to Edunex, and a slow phone network isn't split. */
export async function saveOffline(plan: OfflinePlan, ways: SaveWays): Promise<SaveCounts> {
  const counts: SaveCounts = { saved: 0, kept: 0, failed: 0 };
  const total = plan.files.length;
  ways.onProgress?.({ done: 0, total });
  for (const [i, file] of plan.files.entries()) {
    if (!ways.isDownloadable(file.url)) counts.failed += 1;
    else if (ways.has(file)) counts.kept += 1;
    else {
      try {
        if ((await ways.download(file)) === "kept") counts.kept += 1;
        else counts.saved += 1;
      } catch {
        counts.failed += 1;
      }
    }
    ways.onProgress?.({ done: i + 1, total });
  }
  return counts;
}

// ---------------------------------------------------------------- into a folder the Student picked

/** What a save needs of a folder the Student picked with Android's own picker, and of the folders in it. */
export interface PickedFolder {
  /** The names of what's in it now, as the Files app shows them. */
  names(): string[];
  /** The folder of that name in it, or null when there's none. */
  child(name: string): PickedFolder | null;
  /** A new folder of that name in it. */
  make(name: string): PickedFolder;
}

/**
 * Whether a file of this name is already among `names`: by its name, or, for a name without an extension, with the one
 * its download gave it ("Slide Pengantar" kept as "Slide Pengantar.pdf"). Android's shared storage ignores case.
 */
export function isAmong(names: readonly string[], name: string): boolean {
  const wanted = name.toLowerCase();
  return names.some((other) => {
    const have = other.toLowerCase();
    if (have === wanted) return true;
    const ext = extensionOf(other);
    return extensionOf(name) === null && ext !== null && have.slice(0, -ext.length) === wanted;
  });
}

/**
 * The ways to save `plan` into `root`, the desktop's way: <root>/<course>/<module>/<file>, folders made only when a file
 * goes in them, a file already there by its name kept. `put` downloads a file into its folder and gives the name it
 * got, or "kept" when the folder had it after all.
 */
export function intoPickedFolder(
  root: PickedFolder,
  plan: OfflinePlan,
  put: (into: PickedFolder, file: OfflineFile) => Promise<string | "kept">,
): Pick<SaveWays, "has" | "download"> {
  // Each folder found or made once, and its names read once: Android answers a folder's listing slowly.
  const folders = new Map<string, { folder: PickedFolder; names: string[] }>();
  const at = (path: readonly string[], make: boolean): { folder: PickedFolder; names: string[] } | null => {
    const key = path.join("/");
    const known = folders.get(key);
    if (known) return known;
    if (path.length === 0) {
      const top = { folder: root, names: root.names() };
      folders.set(key, top);
      return top;
    }
    const parent = at(path.slice(0, -1), make);
    if (!parent) return null;
    const name = path.at(-1)!;
    const found = parent.names.some((n) => n.toLowerCase() === name.toLowerCase()) ? parent.folder.child(name) : null;
    if (!found && !make) return null;
    const folder = found ?? parent.folder.make(name);
    if (!found) parent.names.push(name);
    const entry = { folder, names: found ? folder.names() : [] };
    folders.set(key, entry);
    return entry;
  };
  return {
    has: (file) => {
      const into = at([plan.folder, ...file.folders], false);
      return into !== null && isAmong(into.names, file.name);
    },
    download: async (file) => {
      const into = at([plan.folder, ...file.folders], true)!;
      const got = await put(into.folder, file);
      if (got === "kept") return "kept";
      into.names.push(got);
    },
  };
}

// ---------------------------------------------------------------- progress, for the course page

type Listener = () => void;
const running = new Map<string, SaveProgress>();
const listeners = new Set<Listener>();
const publish = () => {
  for (const listener of listeners) listener();
};

/** The course pages listen: a save keeps going when its page closes, and says so when it's open again. */
export const saveProgress = {
  get(code: string): SaveProgress | null {
    return running.get(code) ?? null;
  },
  set(code: string, progress: SaveProgress | null): void {
    if (progress) running.set(code, progress);
    else running.delete(code);
    publish();
  },
  subscribe(listener: Listener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
};
