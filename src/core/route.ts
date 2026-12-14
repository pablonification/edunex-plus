// The screens the window can show, as data: the window navigates with them and
// the engine names them as the target of an alert, so a click on an OS
// notification opens the right screen.
import { z } from "zod";

export const Route = z.discriminatedUnion("screen", [
  z.object({ screen: z.literal("home") }),
  // "Selesai" picked (Belum selesai, its default, goes unnamed): so Back from a handed-in Task finds it, and an alert for new Tasks opens on them.
  z.object({ screen: z.literal("tasks"), show: z.literal("done").optional() }),
  z.object({ screen: z.literal("task"), taskId: z.number() }),
  z.object({ screen: z.literal("exam"), examId: z.string() }),
  z.object({ screen: z.literal("course"), code: z.string(), tab: z.string().optional(), module: z.number().optional() }),
  z.object({ screen: z.literal("schedule") }),
  z.object({ screen: z.literal("presence") }),
  z.object({ screen: z.literal("grades") }),
  z.object({ screen: z.literal("plan"), tab: z.string().optional() }),
  // Kilas, the semester recap: behind Beranda's card in the last weeks of a Term.
  z.object({ screen: z.literal("recap") }),
]);
export type Route = z.infer<typeof Route>;
