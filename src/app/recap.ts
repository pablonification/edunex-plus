// Kilas for the screens: the Student's story from what the app has now (src/core/recap-story.ts), or why there is
// none yet. DOM-free: the phone uses it as it is. The page that tells the story is src/recap.
import { useMemo } from "react";
import { gradesHidden } from "../core/hide-grades";
import { recapInSeason } from "../core/recap-season";
import { firstTaskAt, type RecapStoryResult, recapStory, termTasks } from "../core/recap-story";
import { sixListIncomplete } from "../core/term-courses";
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
  const coursesIncomplete = sixListIncomplete(useDataset("six.skipped"));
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
        coursesIncomplete,
        edunex,
        tasks,
        materials,
        record,
        name: full ? firstName(full) : undefined,
        gradesHidden: hidden,
      }),
    [hour, signedIn, term, courses, coursesIncomplete, edunex, tasks, materials, record, full, hidden],
  );
}

/**
 * Whether Kilas is offered now (src/core/recap-season.ts): the last weeks of a Term, by ITB's calendar. Cheap, and
 * asked first: only in season does a screen go on to work the story out.
 */
export function useRecapInSeason(): boolean {
  const term = useTerm();
  const calendar = useDataset("itb.calendar");
  const edunex = useDataset("edunex.courses");
  const tasks = useDataset("edunex.tasks");
  const hour = Math.floor(useNow() / HOUR);
  return useMemo(
    () => recapInSeason({ term, calendar, now: hour * HOUR, firstTaskAt: firstTaskAt(termTasks({ term, edunex, tasks })) }),
    [term, calendar, edunex, tasks, hour],
  );
}
