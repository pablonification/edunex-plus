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

/**
 * Why a download that didn't arrive failed, in a few words for the app's log (ADR 0014): the status the storage
 * answered, else whether it looks like the connection. Never Android's own message, which can hold the file's link.
 */
export function downloadTrouble(message: string): string {
  const status = statusIn(message);
  if (status !== null) return linkGone(status) ? `the storage refused it (HTTP ${status})` : `the storage answered HTTP ${status}`;
  if (/resolve host|timed? ?out|network|connect|reset|abort|ssl|socket|eof/i.test(message)) return "no connection";
  return "it didn't arrive";
}

/**
 * A file that didn't download, open or share, as a line of the app's log, so a report from the phone says which
 * step failed and why: "open .pdf: no app on this phone opens application/pdf". The file by its extension only
 * (`kind`, from ./file-kind.ts), never its name or link: a report carries the log.
 */
export function fileTroubleLine(step: "download" | "open" | "share", kind: string | null, why: string): string {
  return `${step} ${kind ?? "a file of no known kind"}: ${why}`;
}
