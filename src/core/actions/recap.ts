// Kilas's picture, out of the window: the page draws its own poster as a PNG (src/recap/picture.ts) and the window
// hands it to the main process, which is the one that can write a file or fill the clipboard. The window names no
// place: it hands over the picture and the Term, and the main process builds the file's name from the Term itself.
import { z } from "zod";
import { isPicture } from "../../recap/messages";

/** A PNG as the page hands it over (`data:image/png;base64,`), capped at about 12 MB of picture. */
const Picture = z.custom<string>(isPicture, "Not a picture from Kilas");
/** SIX's Term code ("2026-1"), for the file's name only. */
const Term = z.string().max(40);

export const recapActions = {
  /**
   * "Save image": the picture written as a new PNG where the Student chooses in the system save dialog (Downloads,
   * as "kilas-<term>.png", unless they pick otherwise). `file`: the name it was saved under; null when they closed
   * the dialog.
   */
  "recap.savePicture": { input: z.object({ term: Term, picture: Picture }), output: z.object({ file: z.string().nullable() }) },
  /** "Share": the picture put on the clipboard, for the Student to paste where they share it. */
  "recap.copyPicture": { input: z.object({ picture: Picture }), output: z.object({}) },
} as const;
