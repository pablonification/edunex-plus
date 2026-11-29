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

/**
 * Why a download that didn't arrive failed, in a few words for the app's log (ADR 0014): the status the storage
 * answered, else whether it looks like the connection. Android's own message is read with its links taken out (a
 * file called "Network Security.pdf" isn't a dropped connection) and never copied: it can hold the file's link.
 */
export function downloadTrouble(message: string): string {
  const bare = message.replace(LINKS, "");
  const status = statusIn(bare);
  if (status !== null) return linkGone(status) ? `the storage refused it (HTTP ${status})` : `the storage answered HTTP ${status}`;
  if (/resolve host|timed? ?out|network|connect|reset|abort|ssl|socket|eof/i.test(bare)) return "no connection";
  return "it failed with no status";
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
export function fileTroubleLine(step: "download" | "open" | "share", file: { ext: string | null } | null, why: string): string {
  const kind = file === null ? "a file" : (file.ext ?? "a file with no extension the phone knows");
  return `${step} ${kind}: ${why}`;
}
