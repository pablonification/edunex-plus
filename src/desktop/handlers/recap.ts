// Bridge handlers for Kilas's picture (src/core/actions/recap.ts): saved where the Student chooses in the save
// dialog, or put on the clipboard. The window hands over a PNG and the Term, never a place: the bridge has already
// refused anything that isn't a `data:image/png;base64,` address of a sane size, and here the bytes themselves must
// be a PNG before anything is written or copied.
import { promises as fs } from "node:fs";
import path from "node:path";
import { app, ClipboardItem, clipboard, dialog } from "electron";
import { EngineError } from "../../engine/errors";
import { pictureBase64, pictureFileName } from "../../recap/messages";
import type { HandlerGroup } from "./context";

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
/** The most a picture may weigh once decoded: a 1080 by 1920 poster is well under 2 MB. */
export const PICTURE_MAX_BYTES = 12_000_000;

/** The picture's bytes, or a refusal: a PNG by its first bytes, starting with its header chunk, and not too big. */
export function pngBytes(picture: string): Buffer {
  const bytes = Buffer.from(pictureBase64(picture), "base64");
  const png = PNG_SIGNATURE.every((byte, i) => bytes[i] === byte) && bytes.subarray(12, 16).toString("latin1") === "IHDR";
  if (!png) throw new EngineError("Rejected", "Only a PNG is saved or copied from Kilas");
  if (bytes.byteLength > PICTURE_MAX_BYTES) throw new EngineError("Rejected", "That picture is too big");
  return bytes;
}

/** A file name that ends in ".png", whatever the Student typed. */
export const pngName = (name: string) => (/\.png$/i.test(name) ? name : `${name}.png`);

export const recapHandlers: HandlerGroup<"recap.savePicture" | "recap.copyPicture"> = (context) => ({
  "recap.savePicture": async ({ term, picture }) => {
    const bytes = pngBytes(picture);
    const window = context.window();
    if (!window) throw new EngineError("Failed", "The window is closed");
    // The dialog asks before it replaces a file that's already there, by the name it was given: a name typed
    // without ".png" gets it added afterwards, and that rare name is not asked about again.
    const chosen = await dialog.showSaveDialog(window, {
      defaultPath: path.join(app.getPath("downloads"), pictureFileName(term)),
      filters: [{ name: "PNG", extensions: ["png"] }],
    });
    if (chosen.canceled || !chosen.filePath) return { file: null };
    const file = pngName(chosen.filePath);
    await fs.writeFile(file, bytes);
    return { file: path.basename(file) };
  },
  "recap.copyPicture": async ({ picture }) => {
    const bytes = pngBytes(picture);
    await clipboard.write([new ClipboardItem({ "image/png": new Blob([new Uint8Array(bytes)], { type: "image/png" }) })]);
    return {};
  },
});
