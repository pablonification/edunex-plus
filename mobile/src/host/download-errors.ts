// Why a download from Edunex's storage failed, told apart the desktop's way (src/desktop/remote-files.ts):
// a link Edunex no longer honours (Azure answers an expired or revoked link with 403, a removed file
// with 404 or 410) isn't a connection problem, and the Student is sent to Edunex's page instead of
// being told to check their connection. Kept free of Expo so test/mobile runs it.

/** The storage's answer ends the link for good: trying again won't help, Edunex's own page might. */
export function linkGone(status: number): boolean {
  return status === 401 || status === 403 || status === 404 || status === 410;
}

/** The HTTP status in Android's download error ("Unable to download a file: response has status: 403", "HTTP 403"). */
export function statusIn(message: string): number | null {
  const found = /(?:status:?\s*|HTTP\s+)(\d{3})\b/i.exec(message);
  return found ? Number(found[1]) : null;
}

/** Links and file paths in a message: read past, never into the log (Android's messages can hold the file's signed link). */
const LINKS = /\b(?:https?|file|content):\/\/\S+/gi;

/** Android's message with its links taken out: what the cause is read from, for the row and the log alike. */
export function withoutLinks(message: string): string {
  return message.replace(LINKS, "");
}

/** The steps a file goes through on the phone, as the log names them. "save": into a folder the Student picked. */
export type FileStep = "download" | "open" | "share" | "save";

/**
 * Why a download that didn't arrive failed, in a few words for the app's log (ADR 0014): the status the storage
 * answered, else whether it looks like the connection. Android's own message is read with its links taken out (a
 * file called "Network Security.pdf" isn't a dropped connection) and never copied: it can hold the file's link.
 */
export function downloadTrouble(message: string): string {
  const bare = withoutLinks(message);
  const status = statusIn(bare);
  if (status !== null) return linkGone(status) ? `the storage refused it (HTTP ${status})` : `the storage answered HTTP ${status}`;
  // Android writes the bytes to the phone as they arrive: a full phone fails the download itself.
  if (/no space|\benospc\b|disk full/i.test(bare)) return "the phone is out of space";
  if (/resolve host|\btimed? ?out\b|\bnetwork\b|\bconnect|\breset\b|\babort|\bssl\b|\bsocket\b|\beof\b/i.test(bare)) return "no connection";
  return "it failed with no status";
}

/**
 * What an error from Android is, for the log: its code (Expo's native errors carry one, "ERR_FILE_PREVIEW"), else its
 * class, and only when it's a short name. Never its message, which can name the file and its folder.
 */
export function codeOf(error: unknown): string {
  const named = (value: unknown) => (typeof value === "string" && /^[A-Za-z_]\w{0,39}$/.test(value) ? value : null);
  if (typeof error !== "object" || error === null) return "unknown error";
  return named((error as { code?: unknown }).code) ?? named((error as { name?: unknown }).name) ?? "unknown error";
}

/** The sites lecturers link files on, by name; any other is "another site", since a domain can be a person's name. */
const SITES: [RegExp, string][] = [
  [/(^|\.)drive\.google\.com$/, "Google Drive"],
  [/(^|\.)docs\.google\.com$/, "Google Docs"],
  [/(^|\.)(youtube\.com|youtu\.be)$/, "YouTube"],
  [/(^|\.)(onedrive\.live\.com|1drv\.ms|sharepoint\.com)$/, "OneDrive"],
  [/(^|\.)dropbox\.com$/, "Dropbox"],
];

/** Where a link that isn't on Edunex's storage points, for the log: a known site's name, never the link or its domain. */
export function siteOf(url: string): string {
  let host: string;
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    return "not a link";
  }
  return SITES.find(([pattern]) => pattern.test(host))?.[1] ?? "another site";
}

/**
 * A file that didn't download, open or share, as a line of the app's log, so a report from the phone says which
 * step failed and why: "open .pdf: no app on this phone opens application/pdf". The file by its extension only,
 * never its name or link: a report carries the log. `file`: null when the phone doesn't have it to look at; its
 * `ext` (from ./file-kind.ts) null when its name has no extension the phone knows.
 */
export function fileTroubleLine(step: FileStep, file: { ext: string | null } | null, why: string): string {
  // Before it's downloaded, a file is only its lecturer's title, which often has no extension ("Slide Pengantar").
  const kind = file?.ext ?? (file === null || step === "download" ? "a file" : "a file with no extension the phone knows");
  return `${step} ${kind}: ${why}`;
}
