// Files from Edunex on the phone (A12, A13): the desktop's "files.*" handlers (src/desktop/handlers
// /files.ts and core.ts's "files.download") the phone's way. A download lands in the app's own
// files (no other app reads them), recorded by its link so "Unduh" opens that copy instead of
// fetching it twice; it opens in the phone's own apps (Android's "open with", never a viewer in
// the app) and goes elsewhere through the share sheet. Pictures in lecturers' notes are read
// with the desktop's own rules (src/desktop/remote-files.ts): Edunex's storage only, no cookies,
// a size cap, and the bytes must really be a picture.
import { fetch as expoFetch } from "expo/fetch";
import { Directory, File, Paths } from "expo-file-system";
import * as Sharing from "expo-sharing";
import { Platform } from "react-native";
import { planOfflineFiles } from "../../../src/core/course-materials";
import type { DatasetName, DatasetValue } from "../../../src/core/models";
import { type FetchFile, readFile } from "../../../src/desktop/remote-files";
import type { AreaLog } from "../../../src/engine/app-log";
import type { Engine } from "../../../src/engine/engine";
import { EngineError } from "../../../src/engine/errors";
import { codeOf, downloadTrouble, type FileStep, fileTroubleLine, linkGone, siteOf, statusIn, withoutLinks } from "./download-errors";
import { downloadName, extensionOf, typeOf } from "./file-kind";
import type { Handlers } from "./handlers";
import { freeName, intoPickedFolder, keepOrReplace, type PickedFolder, type SaveWays, saveOffline, saveProgress } from "./save-offline";

type FileAction = "files.download" | "files.local" | "files.open" | "files.reveal" | "files.read" | "course.saveOffline";

export interface FileContext {
  /** What "Simpan untuk offline" reads a course's files from, and the language its module names are in. */
  engine: Engine;
  /** Fetches a file from Edunex's storage; the demo gives the pretend storage's. The phone's own network by default. */
  fetchFile?: FetchFile;
  /** The app's log, "files": why a file didn't download, open or share, so a report from the phone says (issue #398). */
  log?: AreaLog;
}

/** Where Edunex keeps files: its storage on Azure, its API, ITB's own sites (src/desktop/downloads.ts's isDownloadable). */
const FILE_HOSTS = [/\.blob\.core\.windows\.net$/, /^api-edunex\.cognisia\.id$/, /(^|\.)itb\.ac\.id$/];

function isDownloadable(url: string): boolean {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && FILE_HOSTS.some((host) => host.test(parsed.hostname));
  } catch {
    return false;
  }
}

/** A file name with no folders or characters the file system refuses (src/desktop/downloads.ts's safeName). */
function safeName(name: string): string {
  const clean = name
    .replace(/[/\\:*?"<>|\u0000-\u001f]/g, "_")
    .replace(/^\.+/, "")
    .trim();
  return clean || "file";
}

/** The file name a Content-Disposition header gives ("attachment; filename=\"Slide.pdf\""), if any. */
function attachmentName(header: string | null): string | null {
  const match = header ? /filename\*?=(?:UTF-8'')?"?([^";]+)"?/i.exec(header) : null;
  if (!match) return null;
  try {
    return safeName(decodeURIComponent(match[1]!));
  } catch {
    return safeName(match[1]!);
  }
}

/** Where Android's folder picker opens: the phone's Documents, where the desktop saves too ("Documents/Edunex Plus"). */
const DOCUMENTS = "content://com.android.externalstorage.documents/document/primary%3ADocuments";

/** The code or message an Expo error carries: the picker closed, or a file of that name already in the folder. */
const said = (error: unknown, code: string, message: RegExp) =>
  (error as { code?: unknown } | null)?.code === code || (error instanceof Error && message.test(error.message));

/** Each picked folder's own folder on the phone, for the copy into it. */
const folders = new WeakMap<PickedFolder, Directory>();

/**
 * A folder Android's picker gave (a content:// folder, written through Android's own storage), as the save wants it.
 * Each entry's name is what the Files app shows: the file library reads it from the entry's address. Listed once:
 * Android answers each entry of a listing with a query of its own. `failed` says what went wrong, for the app's log.
 */
function pickedFolder(dir: Directory, failed: (what: string, error: unknown, name?: string) => Error): PickedFolder {
  let entries: (Directory | File)[] | null = null;
  const list = () => {
    try {
      entries ??= dir.list();
      return entries;
    } catch (error) {
      throw failed("couldn't list a folder", error);
    }
  };
  const fileNamed = (name: string) => list().find((entry): entry is File => entry instanceof File && entry.name.toLowerCase() === name.toLowerCase());
  const folder: PickedFolder = {
    names: () => list().map((entry) => entry.name),
    child: (name) => {
      const found = list().find((entry) => entry instanceof Directory && entry.name.toLowerCase() === name.toLowerCase());
      return found instanceof Directory ? pickedFolder(found, failed) : null;
    },
    // Android answers 0 for a size it can't tell: unknown, not empty.
    size: (name) => {
      try {
        const size = fileNamed(name)?.size ?? 0;
        return size > 0 ? size : null;
      } catch {
        return null;
      }
    },
    make: (name) => {
      try {
        const made = dir.createDirectory(safeName(name));
        list().push(made);
        return pickedFolder(made, failed);
      } catch (error) {
        throw failed("couldn't make a folder", error);
      }
    },
  };
  folders.set(folder, dir);
  return folder;
}

const phoneFetch: FetchFile = (url, init) => expoFetch(url, init) as unknown as Promise<Response>;

/**
 * The downloads the app made, by link: one folder under the app's documents, and an index saying
 * which file holds which link. Wiped with the rest of the app's files when the Student signs out
 * of everything (the lead's `forgetEverything` clears the documents folder it lives in).
 */
class Downloads {
  private readonly root = new Directory(Paths.document, "downloads");
  private readonly index = new File(this.root, "index.json");

  private read(): Record<string, string> {
    try {
      return this.index.exists ? (JSON.parse(this.index.textSync()) as Record<string, string>) : {};
    } catch {
      return {};
    }
  }

  /** The copy of `url` the app downloaded, while it's still there. */
  find(url: string): File | null {
    const name = this.read()[url];
    if (!name) return null;
    const file = new File(this.root, name);
    return file.exists ? file : null;
  }

  /** A new file for `name`: "Notes.pdf", then "Notes (2).pdf" … so nothing already there is replaced. */
  place(name: string): File {
    if (!this.root.exists) this.root.create({ intermediates: true });
    const safe = safeName(name);
    const ext = /\.[^.]{1,8}$/.exec(safe)?.[0] ?? "";
    const base = safe.slice(0, safe.length - ext.length);
    let file = new File(this.root, safe);
    for (let n = 2; file.exists || file.name === "index.json"; n++) file = new File(this.root, `${base} (${n})${ext}`);
    return file;
  }

  record(url: string, file: File): void {
    const next = { ...this.read(), [url]: file.name };
    this.index.writeSync(JSON.stringify(next));
  }
}

export function phoneFileHandlers(context: FileContext): Pick<Handlers, FileAction> {
  const downloads = new Downloads();
  const fetchFile = context.fetchFile ?? phoneFetch;
  /** Writes why a file failed, then fails with it: the screens say it on the row, the log keeps it for a report. */
  /** `level`: "error" when Android itself failed (usage data counts those), "warn" for a cause the Student can meet. */
  const trouble = (step: FileStep, name: string | null, why: string, error: EngineError, level: "warn" | "error" = "warn"): EngineError => {
    context.log?.(level, fileTroubleLine(step, name === null ? null : { ext: extensionOf(name) }, why));
    return error;
  };

  /** Keeps a download in the app's own downloads, under the name it should have, and records it by its link. */
  const inApp = (url: string) => (got: File, name: string) => {
    const file = downloads.place(name);
    got.moveSync(file);
    downloads.record(url, file);
    return file;
  };

  /**
   * Downloads `url` and keeps it as `name` with the extension the file really has (./file-kind.ts: the server's name
   * or type, else its first bytes), so Android knows which app opens it: in the app's downloads, recorded, unless `keep`
   * says where else. Nothing is left in the cache when it fails.
   */
  const download = async <T>(url: string, name: string, keep: (got: File, name: string) => T | Promise<T>): Promise<T> => {
    // A folder of its own for each download: Android names the file there from the server's answer.
    const incoming = new Directory(Paths.cache, "incoming", Math.random().toString(36).slice(2, 10));
    // Past this, the bytes are on the phone: what fails then is keeping them (a full phone), not the download.
    let arrived = false;
    try {
      incoming.create({ intermediates: true });
      let got: File;
      let contentType: string | null = null;
      if (context.fetchFile) {
        // The demo's pretend storage answers in memory.
        const response = await fetchFile(url, { signal: new AbortController().signal, credentials: "omit", redirect: "error" });
        if (!response.ok)
          throw trouble(
            "download",
            name,
            downloadTrouble(`HTTP ${response.status}`),
            new EngineError(linkGone(response.status) ? "Rejected" : "Failed", `The storage answered ${response.status}`),
          );
        contentType = response.headers.get("content-type");
        got = new File(incoming, attachmentName(response.headers.get("content-disposition")) ?? "download");
        got.create();
        got.writeSync(new Uint8Array(await response.arrayBuffer()));
      } else {
        // Straight to the file, however big: Android's own download, not through the app's memory.
        got = await File.downloadFileAsync(url, incoming);
      }
      arrived = true;
      const handle = got.open();
      const head = handle.readBytesSync(4096);
      handle.close();
      return await keep(got, downloadName(name, { serverName: got.name, contentType, head }));
    } catch (error) {
      if (error instanceof EngineError) throw error;
      const message = error instanceof Error ? error.message : String(error);
      // Refused: the link expired or the file is gone. Anything else is the connection.
      const status = statusIn(withoutLinks(message));
      throw trouble(
        "download",
        name,
        // The error's class only once it arrived: its message names the file's folder and name.
        arrived ? `it arrived but couldn't be kept on the phone (${codeOf(error)})` : downloadTrouble(message),
        new EngineError(status !== null && linkGone(status) ? "Rejected" : "Failed", `The download failed: ${message}`),
      );
    } finally {
      // A folder left in the cache is no reason to fail a download, or to say a second thing went wrong.
      try {
        if (incoming.exists) incoming.delete();
      } catch {}
    }
  };

  const local = (url: string, step: FileStep): File => {
    const file = isDownloadable(url) ? downloads.find(url) : null;
    if (!file) throw trouble(step, null, "it isn't on this phone any more", new EngineError("Rejected", "That file isn't on this phone"));
    return file;
  };

  return {
    "files.download": async ({ url, name }) => {
      if (!isDownloadable(url))
        throw trouble(
          "download",
          name,
          url.startsWith("http://") ? "its link isn't https" : `not on Edunex's storage (${siteOf(url)})`,
          new EngineError("Rejected", "Only Edunex's files download from the app"),
        );
      // Already on the phone: that copy is the one, rather than another "Notes (2).docx" next to it.
      const existing = downloads.find(url);
      if (existing) return { path: existing.name, existing: true };
      const file = await download(url, name, inApp(url));
      // The screens never learn where it is: the name is all they show.
      return { path: file.name, existing: false };
    },
    // No list of apps on a phone: Android asks which one (or uses the Student's default) when it opens.
    "files.local": async ({ url }) => {
      const file = isDownloadable(url) ? downloads.find(url) : null;
      return file ? { name: file.name, apps: [], preferred: null, chooser: true } : null;
    },
    "files.open": async ({ url }) => {
      const file = local(url, "open");
      // The type by the file's extension (./file-kind.ts), not the system's guess, which knows fewer.
      const mimeType = typeOf(file.name) ?? undefined;
      // Android not answering which app opens it is said apart from no app: the student sees "no app" for both.
      const openable = await file.canPreview({ mimeType }).then(
        (yes) => (yes ? "yes" : "no"),
        (error: unknown) => `Android didn't say which app opens ${mimeType ?? "it"} (${codeOf(error)})`,
      );
      if (openable !== "yes")
        throw trouble(
          "open",
          file.name,
          openable === "no" ? `no app on this phone opens ${mimeType ?? "it"}` : openable,
          new EngineError("Rejected", `No app on this phone opens ${file.name}`),
        );
      // Android failing to hand it over is said as the row's "didn't open" ("Failed"), and logged here by its code:
      // its message names the file.
      await file.preview({ title: file.name, mimeType }).catch((error: unknown) => {
        throw trouble("open", file.name, `Android couldn't hand it to an app (${codeOf(error)})`, new EngineError("Failed", "The file didn't open"), "error");
      });
      return {};
    },
    // A phone has no folder to show the file in: the share sheet is where it goes from here (Drive, chat, another app).
    "files.reveal": async ({ url }) => {
      const file = local(url, "share");
      if (!(await Sharing.isAvailableAsync()))
        throw trouble("share", file.name, "this phone can't share files", new EngineError("Rejected", "This phone can't share files"));
      await Sharing.shareAsync(file.uri, { dialogTitle: file.name }).catch((error: unknown) => {
        throw trouble("share", file.name, `Android couldn't share it (${codeOf(error)})`, new EngineError("Failed", "The file didn't share"), "error");
      });
      return {};
    },
    "files.read": ({ url, as }) => readFile({ fetch: fetchFile }, url, as),
    // Every file of a course into the same downloads, so each one's own row opens it offline. On Android, "Simpan ke
    // folder lain…" (`pick`) puts them in a folder the Student picks instead, where the phone's Files app shows them
    // (issue #406). An iPhone lets an app keep a picked folder only until it closes, so it isn't offered there.
    "course.saveOffline": async ({ code, pick }) => {
      if (pick && Platform.OS !== "android") throw new EngineError("Rejected", "Only Android saves into a folder the Student picks");
      if (saveProgress.get(code)) throw new EngineError("Rejected", `${code}'s files are already being saved`);
      const snapshot = context.engine.snapshot();
      const dataset = <N extends DatasetName>(name: N) => snapshot.datasets.find((d) => d.name === name)?.value as DatasetValue<N> | undefined;
      const course = dataset("edunex.courses")?.find((c) => c.code === code);
      if (!course) throw new EngineError("Rejected", `${code} isn't one of this term's courses`);
      const plan = planOfflineFiles(
        { code: course.code, name: course.name, mainCourseId: course.edunex.courseId },
        dataset("edunex.outline")?.[code],
        dataset("edunex.materials")?.[code] ?? [],
        snapshot.settings.lang,
      );
      let picked: Directory | null = null;
      if (pick) {
        try {
          picked = await Directory.pickDirectoryAsync(DOCUMENTS);
        } catch (error) {
          // Closed without a folder: nothing saved, nothing said, as the desktop's picker.
          if (said(error, "ERR_PICKER_CANCELLED", /cancel/i)) return { folder: null, saved: 0, kept: 0, failed: 0 };
          throw trouble("save", null, `Android's folder picker failed (${codeOf(error)})`, new EngineError("Failed", "The folder picker failed"), "error");
        }
      }
      // Android failing in the picked folder: logged as the save's step, by the file's kind only, and the file failed.
      const failed = (what: string, error: unknown, name: string | null = null) =>
        trouble("save", name, `${what} in the picked folder (${codeOf(error)})`, new EngineError("Failed", "The picked folder refused it"), "error");
      const where: Pick<SaveWays, "has" | "download"> = picked
        ? intoPickedFolder(pickedFolder(picked, failed), plan, (into, file, taken) =>
            download(file.url, file.name, async (got, name) => {
              // Named in the cache as it'll be in the folder: the copy takes the name and type from it. A title-only
              // file named like another file of the folder once it has its extension is named apart ("Tugas 1 (2).pdf").
              const named = new File(got.parentDirectory, "named", freeName(safeName(name), taken));
              named.parentDirectory.create({ intermediates: true });
              got.moveSync(named);
              const dir = folders.get(into)!;
              // One of that name is there already: kept, or replaced if it's a copy cut short (keepOrReplace).
              let there: File | undefined;
              try {
                there = dir.list().find((entry): entry is File => entry instanceof File && entry.name.toLowerCase() === named.name.toLowerCase());
              } catch (error) {
                throw failed("couldn't list a folder", error, named.name);
              }
              if (there) {
                if (keepOrReplace(into.size(there.name), named.size) === "keep") return "kept" as const;
                try {
                  there.delete();
                } catch (error) {
                  throw failed("couldn't replace a file cut short", error, named.name);
                }
              }
              try {
                await named.copy(dir);
              } catch (error) {
                // A file of that name is in the folder already (one the Student put there, or named apart from the plan).
                if (said(error, "ERR_DESTINATION_ALREADY_EXISTS", /already exists/i)) return "kept" as const;
                // Cut short (a full phone): what the copy began goes. When the app is closed mid-copy instead, nothing here
                // runs: the next save finds the file smaller than Edunex says and fetches it again (./save-offline.ts).
                try {
                  dir
                    .list()
                    .find((entry) => entry instanceof File && entry.name === named.name)
                    ?.delete();
                } catch {}
                throw failed("couldn't copy a file", error, named.name);
              }
              return named.name;
            }),
          )
        : { has: (file) => downloads.find(file.url) !== null, download: async (file) => void (await download(file.url, file.name, inApp(file.url))) };
      try {
        const counts = await saveOffline(plan, { isDownloadable, ...where, onProgress: (progress) => saveProgress.set(code, progress) });
        return { folder: plan.folder, ...counts };
      } finally {
        saveProgress.set(code, null);
      }
    },
  };
}
