// Kilas (/recap), the semester recap: the Student's Term told as a story, behind Beranda's card in the last weeks of
// a Term. The story is one web page the phone and the desktop both show (docs/adr/0019): here it is a document the
// app carries (../../recap/page.generated.js, made by scripts/recap-page.mjs), shown in a web view over the whole
// screen with the Student's own numbers put into it as data (src/recap/document.ts). Nothing is fetched: the web view
// may load that document and nothing else, opens no window and reads no file. The numbers are the app's own
// (src/app/recap.ts), worked out on the phone.
//
// The page draws itself 400 wide and fits its box, so the web view takes the screen between the phone's bars and the
// strips under those bars take the page's own dark. Its close button, Android's Back and the back swipe all leave.
// "Share" and "Save image" hand over a picture the page drew itself: the screen writes it to a file and opens the
// phone's share sheet (./share.ts).
// While there is no story (nothing read yet, a Term with too little in it) the screen says so on the app's own page.
import { NavigationBar } from "expo-navigation-bar";
import { StatusBar } from "expo-status-bar";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Platform, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { type Translate, useT } from "../../../../src/app/i18n";
import { useRecapStory } from "../../../../src/app/recap";
import { useSettings } from "../../../../src/app/store";
import { gradesHidden } from "../../../../src/core/hide-grades";
import { type RecapStoryResult, withoutGrades } from "../../../../src/core/recap-story";
import { withStory } from "../../../../src/recap/document";
import type { RecapStory } from "../../../../src/recap/story";
import { useNav } from "../../nav";
import { usePerfDrawn } from "../../perf";
import page from "../../recap/page.generated";
import { Web } from "../../shell/sign-in";
import { usePullToRefresh } from "../../shell/source-status";
import { Button } from "../../ui/controls";
import { EmptyState } from "../../ui/display";
import { Icons } from "../../ui/icons";
import { ErrorBanner } from "../../ui/settings-list";
import { space, useTheme } from "../../ui/theme";
import { TopBar } from "../../ui/top-bar";
import { RECAP_COLORS } from "./colors";
import { RECAP_BASE, RECAP_OPEN_LIMIT, recapAction, recapMayLoad } from "./logic";
import { forgetPicture, sharePicture } from "./share";

export function RecapScreen() {
  const told = useRecapStory();
  const hidden = gradesHidden(useSettings());
  // The story as it was when the screen opened: what the app reads meanwhile doesn't start it over under the Student.
  // Unless grades are hidden meanwhile (the screen stays under one opened over it): the story then goes on without the grade in it.
  const first = useRef<RecapStory | null>(null);
  if (!first.current && told.kind === "story") first.current = told.story;
  if (hidden && first.current) first.current = withoutGrades(first.current);
  const story = first.current;
  usePerfDrawn(true);
  return story ? <Story story={story} /> : <NoStory why={told.kind === "none" ? told.why : "not-synced"} />;
}

/** The story, in its web view. `attempt` starts the web view over after it failed to open. */
function Story({ story }: { story: RecapStory }) {
  const t = useT();
  const nav = useNav();
  const insets = useSafeAreaInsets();
  const html = useMemo(() => withStory(page, story), [story]);
  const [state, setState] = useState<"opening" | "shown" | "failed">("opening");
  const [attempt, setAttempt] = useState(0);
  /** The picture couldn't be drawn or shared: said on the page until closed or the next try works. */
  const [problem, setProblem] = useState(false);

  // A page that never says it is ready (a web view too old for it, one the phone shut down) isn't waited on for ever.
  // biome-ignore lint/correctness/useExhaustiveDependencies: counted again from each new attempt
  useEffect(() => {
    if (state !== "opening") return;
    const timer = setTimeout(() => setState("failed"), RECAP_OPEN_LIMIT);
    return () => clearTimeout(timer);
  }, [state, attempt]);

  // The picture is the Student's to send, not the app's to keep: the last one goes when Kilas opens again. Not on
  // leaving: an app it was shared to (a mail draft, say) may only read the file later.
  const term = story.facts.term;
  useEffect(() => forgetPicture(term), [term]);
  /** The share sheet is on its way or open: a second press meanwhile isn't a failed share. */
  const sharing = useRef(false);

  const onMessage = useCallback(
    (raw: string) => {
      const action = recapAction(raw);
      if (action.do === "show") setState("shown");
      else if (action.do === "fail") setState("failed");
      else if (action.do === "close") nav.back();
      else if (action.do === "share") {
        if (sharing.current) return;
        setProblem(false);
        // Leaving the share sheet without choosing isn't a failure: only a picture that couldn't be drawn, written or handed over.
        if (!action.picture) setProblem(true);
        else {
          sharing.current = true;
          void sharePicture(action.picture, story.facts.term, t("mobile.recap.shareTitle"))
            .catch(() => setProblem(true))
            .finally(() => {
              sharing.current = false;
            });
        }
      }
    },
    [nav, story, t],
  );

  if (state === "failed")
    return (
      <Plain>
        <EmptyState icon={<Icons.AlertTriangle size={24} />} title={t("mobile.recap.failed")}>
          <Button
            variant="primary"
            label={t("action.tryAgain")}
            testID="action.recap.retry"
            onPress={() => {
              setAttempt((n) => n + 1);
              setState("opening");
            }}
          />
        </EmptyState>
      </Plain>
    );

  return (
    <View testID="screen.recap" style={{ flex: 1, backgroundColor: RECAP_COLORS.night, paddingTop: insets.top, paddingBottom: insets.bottom }}>
      {/* The page is dark in both themes: the phone's bars take light icons while it shows. */}
      <StatusBar style="light" />
      <NavigationBar style="light" />
      <View style={{ flex: 1, backgroundColor: RECAP_COLORS.around }}>
        <Web
          key={attempt}
          testID="web.recap"
          source={{ html, baseUrl: RECAP_BASE }}
          onMessage={(event) => onMessage(event.nativeEvent.data)}
          // Every address is the app's to judge (none goes to another app), and it lets one through: the document.
          originWhitelist={["*"]}
          onShouldStartLoadWithRequest={(request) => recapMayLoad(request.url)}
          onError={() => setState("failed")}
          onHttpError={() => setState("failed")}
          onRenderProcessGone={() => setState("failed")}
          onContentProcessDidTerminate={() => setState("failed")}
          javaScriptEnabled
          // Nothing of the phone or the web is the page's: no window, no file, no storage, no cookie, no cache.
          setSupportMultipleWindows={false}
          javaScriptCanOpenWindowsAutomatically={false}
          allowFileAccess={false}
          allowFileAccessFromFileURLs={false}
          allowUniversalAccessFromFileURLs={false}
          domStorageEnabled={false}
          thirdPartyCookiesEnabled={false}
          sharedCookiesEnabled={false}
          cacheEnabled={false}
          // A private store of its own, on the iPhone only: on Android this switch empties the cookies of every web
          // view in the app, the sign-in ones too, and the Student would be asked to sign in again.
          incognito={Platform.OS === "ios"}
          geolocationEnabled={false}
          mixedContentMode="never"
          allowsLinkPreview={false}
          allowsBackForwardNavigationGestures={false}
          // A list, never the bare word: Android hands this prop to native code as it is, and a string where a list
          // is expected takes the whole app down the moment the screen opens (mobile/flows/kilas.yaml caught it).
          dataDetectorTypes={["none"]}
          // The card is drawn to a fixed size and scaled by the page: the phone's font size, zoom and scrolling stay out.
          textZoom={100}
          setBuiltInZoomControls={false}
          scalesPageToFit={false}
          scrollEnabled={false}
          bounces={false}
          overScrollMode="never"
          showsVerticalScrollIndicator={false}
          showsHorizontalScrollIndicator={false}
          automaticallyAdjustContentInsets={false}
          contentInsetAdjustmentBehavior="never"
          // Drawn from the start, under the cover below, and never faded in.
          style={{ flex: 1, backgroundColor: RECAP_COLORS.around }}
        />
        {problem && (
          <View style={{ position: "absolute", top: 0, right: 0, left: 0 }}>
            <ErrorBanner text={t("mobile.recap.shareFailed")} onClose={() => setProblem(false)} />
          </View>
        )}
        {state === "opening" && <Opening chapters={story.facts.chapters.length} label={t("mobile.recap.opening")} />}
      </View>
    </View>
  );
}

/**
 * The story's shape while its page starts (a moment): the card's dark, with the row of bars at its top, one per
 * chapter, where the page will draw them. Never a spinner on a blank screen.
 */
function Opening({ chapters, label }: { chapters: number; label: string }) {
  return (
    <View
      testID="recap.opening"
      accessible
      accessibilityLabel={label}
      accessibilityState={{ busy: true }}
      pointerEvents="none"
      style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, backgroundColor: RECAP_COLORS.night }}
    >
      <View style={{ flexDirection: "row", gap: space[1], paddingHorizontal: space[3], paddingTop: space[3] }}>
        {Array.from({ length: chapters }, (_, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the bars are alike and never move
          <View key={i} style={{ flex: 1, height: 3, borderRadius: 2, backgroundColor: RECAP_COLORS.bar }} />
        ))}
      </View>
    </View>
  );
}

/** Why there is no story, in words: a title, and what to do about it where there is something. */
function whyWords(why: Extract<RecapStoryResult, { kind: "none" }>["why"], t: Translate): { title: string; body?: string } {
  if (why === "signed-out") return { title: t("mobile.recap.signedOut") };
  if (why === "not-synced") return { title: t("mobile.recap.notSynced"), body: t("mobile.recap.notSyncedBody") };
  return { title: t("mobile.recap.nothing"), body: t("mobile.recap.nothingBody") };
}

/** No story to tell: why, on the app's own page, with the one next step where there is one. */
function NoStory({ why }: { why: Extract<RecapStoryResult, { kind: "none" }>["why"] }) {
  const t = useT();
  const theme = useTheme();
  const { onRefresh, refreshing } = usePullToRefresh();
  const { title, body } = whyWords(why, t);
  return (
    <Plain>
      <EmptyState icon={<Icons.Star size={24} color={theme.color.onSurfaceVariant} />} title={title} description={body}>
        {why === "not-synced" && <Button variant="primary" label={t("sync.refreshNow")} busy={refreshing} onPress={onRefresh} testID="action.recap.refresh" />}
      </EmptyState>
    </Plain>
  );
}

/** The app's own page under its bar, for what stands in for the story. */
function Plain({ children }: { children: React.ReactNode }) {
  const t = useT();
  const theme = useTheme();
  return (
    <View testID="screen.recap" style={{ flex: 1, backgroundColor: theme.v4.page }}>
      <TopBar v4 title={t("mobile.recap.title")} />
      <View style={{ flex: 1, justifyContent: "center", padding: space[4] }}>{children}</View>
    </View>
  );
}
