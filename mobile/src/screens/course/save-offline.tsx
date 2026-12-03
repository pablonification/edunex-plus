// "Simpan untuk offline" (src/app/screens/course.tsx's MoreMenu): every file of the course into the
// app's downloads (mobile/src/host/save-offline.ts), each then opening offline from its own row.
// The menu's choice says how many files and how big, as the desktop's; while it saves, the page says
// how far it has got, and the result is said the desktop's way. On Android, "Simpan ke folder lain…"
// puts them in a folder the Student picks, where their file manager shows them (issue #406).
import { useMemo, useState, useSyncExternalStore } from "react";
import { Platform, View } from "react-native";
import { errorKey } from "../../../../src/app/bridge";
import { useFormat, useLang, useT } from "../../../../src/app/i18n";
import type { CoursePage } from "../../../../src/app/screens/course/data";
import { useBridge } from "../../../../src/app/store";
import { planOfflineFiles } from "../../../../src/core/course-materials";
import { type SaveProgress, saveProgress } from "../../host/save-offline";
import { toast } from "../../swaps/overlays";
import { ProgressBar } from "../../ui/display";
import { haptic } from "../../ui/haptics";
import { Icons } from "../../ui/icons";
import type { SheetChoice } from "../../ui/sheet";
import { Text } from "../../ui/text";
import { space, useTheme } from "../../ui/theme";

function useSaveProgress(code: string): SaveProgress | null {
  return useSyncExternalStore(saveProgress.subscribe, () => saveProgress.get(code));
}

/** The ⋯ menu's "Simpan untuk offline" and, on Android, "Simpan ke folder lain…"; none for a course Edunex doesn't have. */
export function useSaveOfflineChoices(page: CoursePage): SheetChoice[] {
  const t = useT();
  const f = useFormat();
  const lang = useLang();
  const bridge = useBridge();
  const theme = useTheme();
  const { course } = page;
  const progress = useSaveProgress(course.code);
  const [asked, setAsked] = useState(false);
  const busy = asked || progress !== null;
  const plan = useMemo(
    () =>
      course.edunex
        ? planOfflineFiles({ code: course.code, name: course.name, mainCourseId: course.edunex.courseId }, page.outline, page.materials ?? [], lang)
        : null,
    [course, page.outline, page.materials, lang],
  );
  if (!plan) return [];

  const save = async (pick: boolean) => {
    setAsked(true);
    try {
      const result = await bridge.invoke("course.saveOffline", { code: course.code, pick });
      // The folder picker closed without a folder.
      if (result.folder === null) return;
      if (result.saved + result.kept + result.failed === 0) toast(t("offline.nothing"));
      else if (result.failed > 0) toast(t(pick ? "offline.failedPicked" : "offline.failed", { count: result.failed, action: t("offline.save") }), "danger");
      else {
        // Every file is on the phone: felt, as every commit is.
        haptic.confirm();
        toast(t("offline.done", { count: result.saved, saved: result.saved, kept: result.kept }), "success");
      }
    } catch (error) {
      toast(t(errorKey(error)), "danger");
    } finally {
      setAsked(false);
    }
  };
  const { files } = plan;
  const size = files.reduce((sum, file) => sum + (file.sizeBytes ?? 0), 0);
  const hint = progress
    ? t("mobile.offline.saving", { count: progress.total, done: progress.done, total: progress.total })
    : files.length === 0
      ? t("offline.noneYet")
      : size > 0
        ? t("offline.files", { count: files.length, size: f.fileSize(size) })
        : t("offline.filesNoSize", { count: files.length });
  const choices: SheetChoice[] = [
    {
      label: t("offline.save"),
      hint,
      icon: <Icons.FolderDown size={18} color={theme.color.muted} />,
      disabled: busy || files.length === 0,
      onPress: () => void save(false),
      testID: "action.courseMenu.saveOffline",
    },
  ];
  // An iPhone lets an app keep a picked folder only until it closes: there, the files stay in the app.
  if (Platform.OS === "android")
    choices.push({
      label: t("offline.pick"),
      hint: t("mobile.offline.pickHint"),
      icon: <Icons.FolderDown size={18} color={theme.color.muted} />,
      disabled: busy || files.length === 0,
      onPress: () => void save(true),
      testID: "action.courseMenu.saveOfflinePick",
    });
  return choices;
}

/**
 * While the course's files are being saved: how far it has got, on a white card (v4) with its bar. It keeps going if
 * the Student leaves the page, and the toast says how it ended.
 */
export function SaveOfflineProgress({ code }: { code: string }) {
  const t = useT();
  const v = useTheme().v4;
  const progress = useSaveProgress(code);
  if (!progress) return null;
  const label = t("mobile.offline.saving", { count: progress.total, done: progress.done, total: progress.total });
  return (
    <View
      testID="notice.course.saveOffline"
      accessibilityLiveRegion="polite"
      style={{ marginTop: space[3], backgroundColor: v.card, borderRadius: 20, padding: space[4], gap: space[3] }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: space[3] }}>
        <Icons.FolderDown size={20} color={v.muted} />
        <Text size="bodyLarge" weight="medium" tabular style={{ color: v.fg, flex: 1 }}>
          {label}
        </Text>
      </View>
      <ProgressBar value={progress.total ? progress.done / progress.total : 0} label={label} />
    </View>
  );
}
