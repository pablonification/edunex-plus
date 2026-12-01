# Parity: what Electron does, and the Rust test that will hold it

One row per thing the Electron app does today ([ADR 0019](../adr/0019-native-rust-desktop.md), Hill 1). **Holds it** names the
Rust test (crate and fn) or the harness check that proves the Rust app does the same; **Status** is `todo` until that test
exists and passes, then `done`. The bug ledger (`bugs.toml`) is the other half: a rule that once broke is held there.

Ways a row is held:

- **golden `<id>`**: the differential harness (`test/differential`): the Rust engine reads the pretend world in scenario `<id>`
  and publishes the same datasets, statuses and actions as `test/differential/golden/<id>.json`, and the same requests at
  the same pace as `<id>.requests.json` (`compare.ts`). The Rust runner is `crates/engine/tests/differential.rs` (engine
  children; the contract is in `test/differential/README.md`).
- **engine `<fn>`**: a test in `crates/engine/tests/` against `crates/pretend` (things a golden can't show: timers, writes).
- **desktop `<fn>`**: a test in `crates/desktop/tests/` (windows, tray, menus, OS integration), run headless where it can be.
- **look**: judged on the demo's pictures per `docs/agents/ui-review.md`, not by a unit test (Hill 6).

## Bridge actions (`src/core/contract.ts`, `src/core/actions/*`, `src/desktop/handlers/`)

In Rust there is no IPC: each action becomes a call from the native window into the engine or the desktop. The row holds
the action's behaviour, input checks and error kinds (`Offline`, `Unauthorized`, `VendorChanged`, `Rejected`, `Failed`,
`ActionNeeded`, `ReadOnly`).

| Action | What Electron does | Holds it | Status |
| --- | --- | --- | --- |
| `app.snapshot` | Everything saved, statuses, settings, platform, vault kind, update state; never waits on the network | engine `snapshot_without_network`; golden (every scenario's datasets and statuses) | todo |
| `app.ready` | The window says it drew; main shows it, starts the engine's later work | desktop `window_shows_after_first_frame` | todo |
| `auth.signIn` | Opens the sign-in window for Edunex or SIX on a throwaway session, captures the token or `khongguan`, signs the other system in on the same Microsoft sign-in | desktop `sign_in_window_captures_session` (crates/signin-spike proves the capture); engine `sign_in_both` | todo |
| `auth.signInDone` | SIX's sign-in finished out of sight; the window stops waiting | desktop `sign_in_done_event` | todo |
| `auth.signOut` | Signs out of one system or all: sessions, datasets, kept pages, file cache, phone link wiped | engine `sign_out_wipes_everything`; desktop `sign_out_clears_files` | todo |
| `sync.refresh` | Reads every feed but the background ones now (one source or all) | golden `task-posted`, `six-count-stuck`, `itb-calendar-moved` (refresh after a change) | todo |
| `settings.update` | Saves settings (language, theme, alerts, targets…); a bad field falls back to its default | engine `settings_round_trip_and_fallback` | todo |
| `shell.openExternal` | Opens an https link the app trusts in the system browser, nothing else | desktop `open_external_allows_only_known_hosts` | todo |
| `shell.openLink` | Opens a lecturer's link from a note: Edunex/SIX pages in their window, others in the browser | desktop `open_link_routes_by_host` | todo |
| `files.download` | Downloads an Edunex file to the file cache with progress, refusing hosts that aren't Edunex's | desktop `download_guard_and_progress` | todo |
| `files.read` | Reads a cached file's bytes for the in-app viewer | desktop `file_cache_read` | todo |
| `files.saveCopy` | Save as… a cached file | desktop `save_copy_writes_where_asked` | todo |
| `files.local` | Whether a material is cached (offline files) | desktop `file_cache_lists_offline` | todo |
| `files.open` | Opens a file in the app's viewer (PDF, Office) or with the system's app (open-with) | desktop `open_with_system_app`; look (viewer window) | todo |
| `files.reveal` | Shows a cached file in the file manager | desktop `reveal_in_file_manager` | todo |
| `local.set` | Keeps something the Student entered (course weights, a plan) as a `local.*` dataset | engine `local_dataset_round_trip` | todo |
| `course.saveOffline` | Downloads a course's files for offline use | desktop `save_course_offline` | todo |
| `tasks.pickFiles` | The OS file picker for a hand-in | desktop `pick_files_dialog` (manual on each OS) | todo |
| `tasks.dropFiles` | Files dropped on the hand-in area | desktop `drop_files_accepted` | todo |
| `tasks.readPicked` | Reads picked files' bytes, refusing ones too big or of a kind Edunex refuses | engine `upload_limits` (bugs.toml rows) | todo |
| `tasks.upload` | Edunex's own upload: a storage link, then a PUT with the website's headers | golden `hand-in` | todo |
| `tasks.saveDraft` | Saves a draft without making a second answer | golden `hand-in` (second save is a PATCH, not a POST) | todo |
| `tasks.submit` | Submits, then reads the Task back to confirm `is_sent` | golden `hand-in`, `hand-in-export-fails` | todo |
| `tasks.unsaved` | Whether a hand-in has unsaved changes (asks before leaving) | engine `unsaved_hand_in` | todo |
| `tasks.comment` | Writes a comment under the Student's answer | engine `task_comment_write` | todo |
| `tasks.readThread` | Reads a Task's comment thread | engine `task_thread_read`; golden (edunex.taskThreads) | todo |
| `six.openCheckIn` | Opens SIX's timetable signed in, at the meeting's Tandai Hadir | desktop `six_window_opens_meeting` | todo |
| `alerts.markRead` | The Student opened the alert history | engine `alerts_mark_read` | todo |
| `alerts.test` | Sends a test alert to this computer | desktop `test_notification` | todo |
| `app.checkUpdate` | Asks GitHub for a newer release now | golden `update-newer`, `update-latest`, `update-refused` | todo |
| `app.openRelease` | Opens the release page | desktop `open_release_page` | todo |
| `app.downloadUpdate` | Downloads the update with progress | desktop `self_update_download` (Hill 7) | todo |
| `app.installUpdate` | Restarts into the update | desktop `self_update_install` (Hill 7) | todo |
| `schedule.export` | Writes the timetable as an .ics file | engine `schedule_ics_export` (test/engine/schedule-ics.test.ts) | todo |
| `schedule.reveal` | Shows the exported file | desktop `reveal_in_file_manager` | todo |
| `phone.link` | Links a phone through ntfy (a new topic, shown as a QR) | engine `phone_link_topic` | todo |
| `phone.connect` | The phone answered; the link holds | engine `phone_connect` | todo |
| `phone.test` | Sends a test alert to the phone | engine `phone_test_alert` | todo |
| `phone.copy` | Copies the topic link | desktop `clipboard_copy` | todo |
| `phone.disconnect` | Unlinks the phone | engine `phone_disconnect` | todo |
| `report.preview` | Builds the problem report about a page: scrubbed of everything personal | engine `report_scrub` (test/engine/report-scrub.test.ts, report-json-shape.test.ts) | todo |
| `report.save` | Saves the report as a file | desktop `report_save` | todo |
| `report.open` | Opens the saved report | desktop `report_open` | todo |
| `report.reveal` | Shows the saved report | desktop `reveal_in_file_manager` | todo |
| `report.send` | Sends to the maintainer's relay (outbox, retries) | engine `report_outbox_sends` (pretend relay) | todo |
| `report.note` | Adds the Student's note to a sent report | engine `report_note` | todo |
| `report.dismiss` | Closes the app's question about sending | engine `report_dismiss` | todo |
| `report.openIssue` | Opens the GitHub issue a report was filed as | desktop `open_issue` | todo |
| `report.windowError` | The window's own error goes to the app's log | desktop `window_error_logged` | todo |
| `usage.screen` | Counts a screen in usage data (release builds, when on) | engine `usage_counts` | todo |

## Bridge events (`src/core/contract.ts` Event)

| Event | What Electron does | Holds it | Status |
| --- | --- | --- | --- |
| `dataset` | A dataset whose content changed (by hash) reaches the window; same content, no event | engine `dataset_event_only_on_change`; golden hashes | todo |
| `dataset.removed` | A dataset dropped (sign-out) | engine `sign_out_wipes_everything` | todo |
| `status` | A source's status changed (live, offline, changed, action-needed, signed-out) | golden (statuses in every scenario) | todo |
| `settings` | Settings changed (from the tray, another window) | engine `settings_event` | todo |
| `command` | Menu, tray or shortcut asks the window to open settings, refresh, search or alerts | desktop `menu_and_tray_commands` | todo |
| `navigate` | An OS notification clicked opens its screen | desktop `notification_click_navigates` | todo |
| `signIn` | A sign-in's step past the Student's part (joining, finishing, slow) | desktop `sign_in_steps` | todo |
| `signIn.joined` | A system connected by itself on the other's Microsoft sign-in | desktop `sign_in_joined` | todo |
| `update` | Download progress, ready to restart, or what went wrong | desktop `self_update_events` (Hill 7) | todo |

## Routes (`src/core/route.ts`)

| Route | Screen | Holds it | Status |
| --- | --- | --- | --- |
| `home` | Beranda: today, what needs the Student, the first-run scan | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `tasks (show: done)` | Tugas & Ujian, open or done | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `task (taskId)` | One Task: instructions, files, hand-in, thread | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `exam (examId)` | One exam: SIX's sitting, Edunex's take-home, ITB's exam week | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `course (code, tab, module)` | A course: modules, materials, meetings, grades; a tab and module deep in | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `schedule` | Jadwal: the month's timetable, clashes | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `presence` | Presensi: absences left, Tandai Hadir, after-class counts | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `grades` | Nilai: transcript, IPK, the grade calculator | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |
| `plan (tab)` | Rencana studi: KRS, bills, academic calendar, curriculum | desktop `route_parses_and_opens` (every route from a notification, the tray, search); look | todo |

## Scenarios (`docs/scenarios.md`, every row)

| Row | Holds it | Status |
| --- | --- | --- |
| Task open, not started | golden `first-sync` | todo |
| Task submitted (`is_sent: 1`) | golden `first-sync` | todo |
| Task past deadline, late allowed (`is_lateable`) | golden `first-sync` | todo |
| Task past deadline, closed (`open_status: "overdue"`) | golden `first-sync` | todo |
| Take-home exam Task (`domain: "uts"`; `"UAS"` as the lecturer's form stores it) | golden `first-sync`, golden `take-home-uas` | todo |
| Task required file (`file_required`) | golden `first-sync` | todo |
| Presence window open, closed, upcoming | golden `first-sync` | todo |
| Counted by viewing the course (default category) | golden `first-sync` | todo |
| Counted by answering an assignment (`presentable: assignment`) | golden `first-sync` | todo |
| More sessions than one page | golden `first-sync` | todo |
| Class without Edunex Presence | golden `first-sync` | todo |
| Material type `pdf`, `text`, `ms-teams` | golden `first-sync` | todo |
| A module's contents (a lecturer's link written as a note, zip templates, PDF slides; the joint class's own copies) | golden `first-sync` | todo |
| A course-wide note in both the class and its joint class (two different items) | golden `first-sync` | todo |
| Parent and child class (info only in the parent) | golden `first-sync` | todo |
| Meeting announced only in a text item | golden `first-sync` | todo |
| Notification types `CONTENT`, `ASSIGNMENT` | golden `first-sync` | todo |
| Gradebook unpublished (`total: 0`, `index: "E"`) | golden `first-sync` | todo |
| Status page with attendance counts ("Hadir X dari Y pertemuan") | golden `first-sync` | todo |
| Month timetable with rooms and UTS sessions | golden `first-sync` | todo |
| Classes that overlap | golden `first-sync` | todo |
| Other months of the timetable | golden `first-sync` | todo |
| Transcript, curriculum position | golden `first-sync` | todo |
| Course passed under an older code | golden `first-sync` | todo |
| KRS sent, approved, changed (URS) | golden `first-sync` | todo |
| Bills (paid, in instalments, not billed yet) | golden `first-sync`, golden `six-bills` | todo |
| Course questionnaire window | golden `first-sync` | todo |
| Curriculum structure (required, specializations, minors) | golden `first-sync` | todo |
| Public catalog index and program pages | golden `first-sync` | todo |
| ITB academic calendar feed | golden `first-sync` | todo |
| First full sync done: Edunex, then SIX at human pace, and ITB's calendar | golden `first-sync` | todo |
| Edunex signed in, SIX not (the demo's edunex-only) | golden `edunex-only` | todo |
| Task with a draft (answer saved, `is_sent: 0`) | golden `task-draft` | todo |
| Task not open yet (`open_status: "closed"`, which the website reads as "you can answer from {start_at}") | golden `task-not-open-yet` | todo |
| Answer in review | golden `answer-in-review` | todo |
| Score published (`show_score: 1`) | golden `score-published` | todo |
| New Task posted | golden `task-posted` | todo |
| Deadline extended or moved | golden `deadline-moved` | todo |
| Instructions or files edited, before or after the Student submitted | golden `task-edited` | todo |
| Short answer window (hours, posted during class) | golden `short-answer-window` | todo |
| Draft save, file upload, submit from the app | golden `hand-in` | todo |
| Second answer for the same Task | golden `hand-in` | todo |
| Clearing the lecturer's cached download fails | golden `hand-in-export-fails` | todo |
| Group Task (`type: "GROUP"`) | golden `group-task` | todo |
| Counted by several things (a module and a Task; links joined with `;`) | golden `presence-several` | todo |
| Read Module, Join Discussion, Do Exam, Join Vicon, CRS categories | golden `presence-categories` | todo |
| Student marked present | golden `marked-present` | todo |
| The Student acts on the website (submits, opens material) | golden `marked-present` | todo |
| Material type `video`, `audio`, `url`, `file`, `ppt`, `board`, `html`, `scorm`, `h5p`, `zoom`, `google-meet`, `webex`, `cloudx` | golden `material-types` | todo |
| A picture in a note: shown, its storage link expired, not a picture | golden `note-pictures` | todo |
| Material added or removed | golden `material-added-removed` | todo |
| Material posted just before today's class | golden `material-before-class` | todo |
| Announcement posted | golden `announcement-posted` | todo |
| Gradebook published | golden `gradebook-published` | todo |
| Count didn't go up after a class | golden `six-count-stuck` | todo |
| Meeting moved (time or room) | golden `six-meeting-moved` | todo |
| A meeting in another month (an extra one, a quiz, one on the edge of the next month's grid) | golden `six-other-month` | todo |
| Pages in English (SIX's language switch) | golden `six-english` | todo |
| Grade released | golden `six-grade-released` | todo |
| Grade changed, T (incomplete) grade | golden `six-grade-changed` | todo |
| Repeated course | golden `six-retake` | todo |
| Course not counted in the transcript ("Masuk Transkrip" ✗) | golden `six-not-on-transcript` | todo |
| KRS step not taken yet, course not approved by the advisor | golden `six-krs-changed` | todo |
| A program page answering 500 | golden `itb-program-500` | todo |
| Catalog page layout changed | golden `itb-catalog-layout` | todo |
| Calendar changed (a moved exam week, not a calendar any more) | golden `itb-calendar-moved`, golden `itb-not-a-calendar` | todo |
| Offline with a cached copy | golden `offline-after-first-read` | todo |
| Searching offline | golden `offline-after-first-read` | todo |
| Edunex session expired (401 on everything) | golden `edunex-session-expired` | todo |
| SIX session ended (redirect to `/login`) | golden `six-session-ended` | todo |
| Network down | golden `offline-from-start` | todo |
| Slow network, request timeout | golden `slow-network` | todo |
| Edunex maintenance page (503 HTML) | golden `edunex-maintenance` | todo |
| Error statuses 401, 403, 404, 429, 5xx | golden `edunex-401`, golden `edunex-403`, golden `edunex-404`, golden `edunex-429`, golden `edunex-500`, golden `six-404` | todo |
| SIX rate limit (429) | golden `six-rate-limit` | todo |
| Missing field | golden `vendor-missing-field` | todo |
| Wrong type | golden `vendor-wrong-type` | todo |
| Unknown new field (must be ignored) | golden `vendor-unknown-field` | todo |
| Empty body | golden `vendor-empty-body` | todo |
| HTML instead of JSON | golden `vendor-html` | todo |
| SIX table layout changed | golden `six-layout-changed` | todo |
| A newer release on GitHub | golden `update-newer` | todo |
| Already the latest, or nothing published | golden `update-latest` | todo |
| GitHub refuses or is unreachable | golden `update-refused` | todo |
| A system stops during the first sync (offline, changed something) | golden `first-sync-stops` | todo |
| fixture six/report-unlinked-class-kelas-jadwal-mahasiswa-2021000001-bulan-202611.html | golden `report-unlinked-class` | todo |
| fixture six/report-placeholder-code-kurikulum-kurikulum-1037-struktur.html | golden `report-placeholder-code` | todo |
| fixture six/report-placeholder-x-kurikulum-kurikulum-1027-struktur.html | golden `report-placeholder-x` | todo |
| fixture six/report-six-cut-short-kurikulum-kurikulum-1012-struktur.html | golden `report-six-cut-short` | todo |
| fixture six/report-placeholder-progress-statusmhs-transkrip-kurikulum-2021000001.html | golden `report-placeholder-progress` | todo |
| fixture six/report-tpb-no-curriculum-kurikulum-kurikulum-list.html | golden `report-tpb-no-curriculum` | todo |
| fixture six/report-masters-schemes-statusmhs-program-integrasi-riwayat-2021000001.html | golden `report-masters-schemes` | todo |
| fixture six/report-krs-tables-registrasi-rencanastudi-2021000001.html | golden `report-krs-no-courses` | todo |
| fixture six/report-lecturer-home-home.html | golden `report-lecturer-home` | todo |
| fixture six/report-campus-wifi-sign-in-statusmhs.html | golden `report-campus-wifi-page`, golden `report-campus-wifi-redirect` | todo |
| SIX asks for Pengkinian Data Induk first (#278) | golden `six-data-induk` | todo |
| Sub-modules (Edunex "activities") | not an engine run: needs a recording: every recorded module has none, and the pretend world has no builder for them | todo |
| Online exam on Edunex | not an engine run: needs a recording: none on the account, and the pretend world has no builder for one | todo |
| Notification types `MESSAGE`, `COMMON`, `TASK`, `GROUP`, `COMMENT` | not an engine run: needs a recording: the pretend world has no builder for these types | todo |
| Nothing to say | not an engine run: first-scan logic over saved data (src/core/first-scan.ts), held by test/engine/first-scan.test.ts and parity.md, not an engine read | todo |
| A full term of data | not an engine run: first-scan and search logic over saved data built in the test, not an engine read (parity.md: quick search) | todo |

## Features (README "What it does", and the desktop around them)

| Feature | What Electron does | Holds it | Status |
| --- | --- | --- | --- |
| Beranda | Today's classes, deadlines and anything urgent, most important first; the first-run scan | golden `first-sync` (its inputs); engine `needs_order` (src/core/needs.ts); look | todo |
| Tugas & Ujian | Every Task and exam with its real status; save a draft or submit | golden `first-sync`, `task-*`, `hand-in`; look | todo |
| Presensi | Absences left per course, which have none left, which class to go to on a clash | engine `attendance_maths` (src/core/attendance.ts); golden `six-count-stuck`; look | todo |
| SIX check-in window (Tandai Hadir) | In class, says the moment SIX's button opens and goes straight to it; after class, whether SIX counted it | engine `check_in_reads_while_class_on` (test/engine/check-in.test.ts); desktop `six_window_opens_meeting` | todo |
| Courses | Modules, materials, meetings and rooms | golden `first-sync`, `material-*`, `note-pictures`; look | todo |
| Files in the app | Word, Excel, PowerPoint, PDF open in a viewer window (wry, only while open) | desktop `viewer_window_opens_and_closes`; look | todo |
| Downloads, file cache, open-with | Edunex files cached with progress; opened in the viewer or the system's app | desktop `download_guard_and_progress`, `open_with_system_app` | todo |
| Offline files | Saved copies open with no network | desktop `file_cache_lists_offline`; golden `offline-after-first-read` | todo |
| Rencana studi | KRS, UKT bills, ITB's academic deadlines, curriculum | golden `first-sync`, `six-krs-changed`, `six-bills`, `itb-*` | todo |
| Alerts on the computer | New Tasks, attendance opening, reminders the Student chose, grouped | engine `alert_detectors` (test/engine/alerts.test.ts); desktop `os_notification_shown` | todo |
| ntfy phone alerts | The same alerts on the linked phone through ntfy, held in quiet hours | engine `phone_alerts_via_pretend_ntfy` (test/pretend/ntfy.ts) | todo |
| Tray | Today's class, what needs the Student, Tandai Hadir, refresh, open the site, settings, quit | desktop `tray_menu_entries` (src/desktop/tray-menu.ts is pure: port its test) | todo |
| Menus | App/File/View menus with Settings (Cmd/Ctrl+,), Refresh (Cmd/Ctrl+R), search | desktop `menu_accelerators` | todo |
| Notifications | OS notifications in the Student's language; a click opens the screen | desktop `os_notification_shown`, `notification_click_navigates` | todo |
| Problem reports and scrubbing | "Laporkan masalah": the page the app couldn't read, scrubbed of names, NIMs, tokens; sent with one click | engine `report_scrub` and the privacy rules (test/kit/privacy-rules.ts) on the Rust report | todo |
| Sign-out wipes everything | Sessions from the keyring, datasets, kept pages, file cache, phone link | engine `sign_out_wipes_everything`; desktop `sign_out_clears_files` | todo |
| Language switching | Bahasa Indonesia and English, every word from src/core/strings (crates/core/strings.json) | engine `strings_json_fresh`; look (both languages) | todo |
| Theme switching | Light and dark (and system); switching is instant, nothing fades | desktop `theme_follows_system`; look | todo |
| Deep links | An OS notification or the tray opens a route (no custom URL scheme today) | desktop `route_parses_and_opens` | todo |
| Single instance | A second launch shows the running window instead | desktop `single_instance_reveals` | todo |
| Self-update | Daily check on GitHub, download with progress, restart into it; the phone only offers releases with an APK | golden `update-*`; desktop `self_update_*` (Hill 7) | todo |
| Wake from sleep | Reads again 5 s after the computer wakes | desktop `refresh_after_resume` | todo |
| The write wall | No write leaves for a real host without the `real-writes` feature | engine `write_wall` (ADR 0019) | todo |
| Usage data | Counts screens and actions, sent daily when the Student leaves it on (ADR 0016) | engine `usage_counts` | todo |

## Motion (`src/app/styles.css`, `src/app/ui/motion/tokens.ts`, `docs/design-system.md` Motion) for Hill 4

Each token's value must be the same number in the Rust app's theme; each use must move the same way (judged on recorded
frames, Hill 4).

| Token or motion | Value | Holds it | Status |
| --- | --- | --- | --- |
| `--duration-quick` | 150 ms: press, color changes, tooltips, popovers, anything leaving, a highlight sliding | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--duration-base` | 200 ms: dialogs, a panel opening, the gap closing after a row or toast leaves | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--duration-slow` | 400 ms: a number counting, a bar filling | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--ease-out` | cubic-bezier(0.16, 1, 0.3, 1): arriving | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--ease-standard` | cubic-bezier(0.2, 0, 0, 1): leaving and moving | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--ease-scene` | cubic-bezier(0.32, 0.72, 0, 1): the first run's camera | desktop `motion_tokens_match` (values); look (frames) | todo |
| `--ease-island` | a sampled spring, 650 ms (`ISLAND_MS`), overshoots about 5%: the welcome's pills | desktop `motion_tokens_match` (values); look (frames) | todo |
| Button press | to 97% in 150 ms (not rows, menu or popover triggers) | desktop `motion_tokens_match` (values); look (frames) | todo |
| Light/dark switch | instant, no color fades | desktop `motion_tokens_match` (values); look (frames) | todo |
| Screens, rows, search (Cmd+K), tab content | instant | desktop `motion_tokens_match` (values); look (frames) | todo |
| Dialogs and scrim | in 200 ms from 98%, out 150 ms | desktop `motion_tokens_match` (values); look (frames) | todo |
| Popovers and tooltips | 150 ms, growing from their control | desktop `motion_tokens_match` (values); look (frames) | todo |
| Banners | 200 ms from 6 px above | desktop `motion_tokens_match` (values); look (frames) | todo |
| Toasts | rise 200 ms from 8 px below and 98%; leave fading 150 ms, gap closes 200 ms starting 90 ms in | desktop `motion_tokens_match` (values); look (frames) | todo |
| A removed row (PresenceList) | fades 150 ms, gap closes 200 ms starting 90 ms in; focus moves to the next row | desktop `motion_tokens_match` (values); look (frames) | todo |
| DisclosurePanel | height and opacity, 200 ms open ease-out, 150 ms closed ease-standard | desktop `motion_tokens_match` (values); look (frames) | todo |
| SlidingHighlight | transform glide 150 ms ease-out | desktop `motion_tokens_match` (values); look (frames) | todo |
| AnimatedNumber | counts 400 ms ease-out, no overshoot | desktop `motion_tokens_match` (values); look (frames) | todo |
| Bars | fill 500 ms; CountdownBar 400 ms ease-out; ProgressBar 400 ms linear | desktop `motion_tokens_match` (values); look (frames) | todo |
| First run | ARRIVE_MARK, ARRIVE_WORD (70 ms apart, 900 ms each), ARRIVE_SCENE, scene change 850 ms ease-scene with 420 ms blur-out, window grows 1050 ms, scan lines 400 ms 60 ms apart | desktop `motion_tokens_match` (values); look (frames) | todo |
| Reduce motion | the light holds still, everything is there at once | desktop `motion_tokens_match` (values); look (frames) | todo |
