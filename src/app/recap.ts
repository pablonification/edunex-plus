// Kilas for the screens: the Student's story from what the app has now (src/core/recap-story.ts), or why there is
// none yet. DOM-free: the phone uses it as it is. The page that tells the story is src/recap.
import { useMemo } from "react";
import { gradesHidden } from "../core/hide-grades";
import { type RecapStoryResult, recapStory } from "../core/recap-story";
import { useTerm, useTermCourses } from "./courses";
import { useNow } from "./i18n";
import { firstName } from "./names";
import { useDataset, useSettings, useSourceState } from "./store";
import { useStudentRecord } from "./study-plan";

const HOUR = 3_600_000;

/**
 * The story, worked out again when what it is made from changes, and at most once an hour as time passes (a deadline
 * going by turns a Task into a missed one; nothing in the story moves by the minute).
 */
export function useRecapStory(): RecapStoryResult {
  const term = useTerm();
  const courses = useTermCourses();
  const edunex = useDataset("edunex.courses");
  const tasks = useDataset("edunex.tasks");
  const materials = useDataset("edunex.materials");
  const account = useDataset("edunex.account");
  const student = useDataset("six.student");
  const record = useStudentRecord();
  const hidden = gradesHidden(useSettings());
  const signedIn = [useSourceState("edunex"), useSourceState("six")].some((state) => state !== "signed-out");
  const hour = Math.floor(useNow() / HOUR);
  const full = account?.name ?? student?.name;
  return useMemo(
    () =>
      recapStory({
        now: hour * HOUR,
        signedIn,
        term,
        courses,
        edunex,
        tasks,
        materials,
        record,
        name: full ? firstName(full) : undefined,
        gradesHidden: hidden,
      }),
    [hour, signedIn, term, courses, edunex, tasks, materials, record, full, hidden],
  );
}
