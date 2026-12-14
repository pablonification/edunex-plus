// Kilas's picture, out of the app: the PNG the page drew (src/recap/picture.ts) is written to the app's cache and
// handed to the phone's share sheet, as Jadwal's .ics is (../schedule/phone-calendar.ts shareIcs). "Save image" goes
// the same way: the sheet offers saving to the gallery, so the app asks for no access to the Student's photos.
// Every picture is a file of its own, never written again: an app it was shared to keeps the file's address.
import { File, Paths } from "expo-file-system";
import * as Sharing from "expo-sharing";
import { pictureBase64 } from "../../../../src/recap/messages";
import { isPictureExport, pictureExportName } from "./logic";

/** Takes the Term's pictures out of the app's cache again. A file that won't go is left for the phone to clear. */
export function forgetPicture(term: string): void {
  try {
    for (const file of Paths.cache.list()) {
      if (!(file instanceof File) || !isPictureExport(file.name, term)) continue;
      try {
        file.delete();
      } catch {
        // The cache is the phone's to empty.
      }
    }
  } catch {
    // The cache is the phone's to empty.
  }
}

/** A file no picture was written to yet: named by the moment, and by the next one while that name is taken. */
function newFile(term: string): File {
  for (let at = Date.now(); ; at++) {
    const own = at.toString(36).slice(-6).padStart(6, "0");
    const file = new File(Paths.cache, pictureExportName(term, own));
    if (!file.exists) return file;
  }
}

/** Opens the share sheet with the picture. Rejects when the phone can't write or share it. */
export async function sharePicture(picture: string, term: string, title: string): Promise<void> {
  const file = newFile(term);
  file.writeSync(pictureBase64(picture), { encoding: "base64" });
  if (!(await Sharing.isAvailableAsync())) throw new Error("This phone can't share files");
  await Sharing.shareAsync(file.uri, { mimeType: "image/png", UTI: "public.png", dialogTitle: title });
}
