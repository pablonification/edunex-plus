// Kilas's picture, out of the app: the PNG the page drew (src/recap/picture.ts) is written to the app's cache and
// handed to the phone's share sheet, as Jadwal's .ics is (../schedule/phone-calendar.ts shareIcs). "Save image" goes
// the same way: the sheet offers saving to the gallery, so the app asks for no access to the Student's photos.
import { File, Paths } from "expo-file-system";
import * as Sharing from "expo-sharing";
import { pictureBase64 } from "../../../../src/recap/messages";
import { pictureFileName } from "./logic";

/** Takes the picture out of the app's cache again. A file that isn't there, or won't go, is left for the phone to clear. */
export function forgetPicture(term: string): void {
  try {
    const file = new File(Paths.cache, pictureFileName(term));
    if (file.exists) file.delete();
  } catch {
    // The cache is the phone's to empty.
  }
}

/** Opens the share sheet with the picture. Rejects when the phone can't write or share it. */
export async function sharePicture(picture: string, term: string, title: string): Promise<void> {
  const file = new File(Paths.cache, pictureFileName(term));
  file.writeSync(pictureBase64(picture), { encoding: "base64" });
  if (!(await Sharing.isAvailableAsync())) throw new Error("This phone can't share files");
  await Sharing.shareAsync(file.uri, { mimeType: "image/png", UTI: "public.png", dialogTitle: title });
}
