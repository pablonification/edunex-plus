# Signing in and privacy

What Edunex Plus keeps, where, and every server it talks to. Back to the [README](../README.md).

## Signing in

You sign in with your own **INA account** on ITB's real Microsoft sign-in page, inside a
sign-in window the app opens. Your password only ever reaches Microsoft; Edunex Plus never sees
it. The app keeps the session those pages hand back, and closes the window as soon as Microsoft
is done with you. Sign in to one of Edunex and SIX and the app connects the other on the same
sign-in by itself, out of sight; if Microsoft wants something from you for that one, it simply
stays one "Hubungkan" away.

## What the app keeps and sends

This part describes the desktop app. What differs on a phone is under [On the phone](#on-the-phone).

Everything stays on your computer:

- **Your sessions** (Edunex token, SIX cookie) are encrypted with a key your system's keychain
  keeps (Keychain on macOS, DPAPI on Windows, the keyring on Linux). On macOS the key is in
  "Edunex Plus Vault", and only Edunex Plus can get it: its small keychain helper hands it to the
  app signed with the project's certificate, and to nothing else. If there is no secure storage,
  they are kept only in memory until you quit.
- **What the app has read** (Tasks, courses, timetable, grades, alerts, settings) is saved as
  files in the app's data folder, so it opens instantly and works offline:
  `~/Library/Application Support/Edunex Plus` on macOS, `%APPDATA%\Edunex Plus` on Windows,
  `~/.config/Edunex Plus` on Linux.
- **What you enter yourself** (your study plan, course weights and scores, attendance targets,
  snoozed reminders, your courses' colors, the text you highlight in course files and the notes
  you write on their pages) is saved in the same folder. Highlights and notes are never sent to
  Edunex.
- **Files you save** go where you put them: downloads to your Downloads folder, offline course
  files to `Documents/Edunex Plus` unless you pick another folder. The app remembers where each
  download went, so downloading it again opens the copy you already have; signing out of Edunex
  forgets that.

- **A page the app couldn't read** (one whose layout changed, or with rows it doesn't recognise)
  is kept in memory while it can't, never on disk, so you can report it if you want to. It's gone
  once that page reads again or you sign out.
- **What the app did in the last hour** (which pages it read and how that went, sign-in steps,
  updates, which notifications showed, errors, the window breaking) is kept in memory only, 300
  lines at most, never on disk, so a problem report can say what led up to it. Quitting the app
  forgets it.
- **Usage data** (until it's sent): for each day, how many times each screen opened, each feature
  was used, each page read well or not, and each part of the app logged an error, by the app's own
  names for them; the app's version, system and language; whether you were signed in to Edunex and
  SIX that day; and a random id made on this computer. A day waits here until it's over and sent, a
  week at most.
- **Problem reports you sent** with **Kirim langsung**, or that went by themselves: when, which
  page, and their issue number, so Settings can list them; and for each problem a fingerprint made
  from what went wrong (never what was in the report), so the same one isn't sent twice.

**Settings → Keluar** (sign out of everything) removes every session and every saved trace
from this computer.

Nothing leaves your computer except the app's own requests to:

- **Edunex** (`api-edunex.cognisia.id` and its file storage) and **SIX** (`six.itb.ac.id`),
  with your session, to read your data, to hand in what you choose to submit, and to send a
  comment you write under your answer to your lecturer. During a class
  that includes the class's popup on SIX's timetable, every 2 minutes, to see whether **Tandai
  Hadir** is open. Opening SIX for it from the app shows SIX in a window of the app, signed in
  with your SIX session; that window keeps nothing after it closes, and the app never presses
  the button for you;
- **ITB's public pages** (the academic calendar and SIX's public course catalog), without any
  session;
- **GitHub**, once a day and when you press **Check for updates**, to check for a newer release
  (no personal data is sent), and to download it: by itself with **Update automatically** on
  (the default), otherwise only when you press **Download & install**;
- **The maintainer's report relay**, only with a problem report, and only in two cases. When you
  press **Kirim langsung** in "Laporkan masalah": the report it showed you, with what you wrote.
  Or by itself, if you said so: the first time the app can't read a page it asks once whether
  reports like it should go by themselves, ask each time, or never, and **Settings → Laporan
  masalah** changes that any time ("Jangan" stops it). Then each problem goes once (again only if
  it went away and came back a week or more later), never while you're offline, and right after,
  the app says it went and lets you add a story. A report carries the app's version, your computer's system and language, your study program and semester, which
  page couldn't be read and why, that page with your name, NIM, contacts and links replaced and
  your grades and amounts made up, the rows that didn't fit, and what the app did in the last hour
  with the same details taken out. The relay checks it for anything personal again and refuses
  it if it finds any. The whole report stays private on the relay, for the maintainer; it files a
  public issue on GitHub with only the summary: which page and check, the rows that didn't fit
  (scrubbed), whether the scrubbed page still fails, what it cost, the app's version and system,
  your study program, entry year and semester, and your story if you add one. That issue, and your story, anyone can read. This copy of the
  app has no relay address yet: until the maintainer runs it, none of this appears;
- **A problem report** on LINE or GitHub, only when you send one and only what it showed you
  first: the app's version, your computer's system, which page couldn't be read and why, that page
  with your name, NIM, contacts and links replaced and your grades and amounts made up, what the
  app did in the last hour with the same details taken out, and what you wrote. The app doesn't
  send these itself. For LINE, it saves the report as a file in
  Downloads and shows the maintainer's LINE code, and you send them the file there. For GitHub, it
  opens a new issue, filled in (public, so anyone can read it), and saves the report as a file (the
  page, and what the app did) for you to add to it;
- **The maintainer's relay, for usage data**, once a day while **Kirim data pemakaian** is on (it's on
  unless you turn it off, in Settings → Tentang): the day before's counts described above, and
  nothing else. Never anything the app read from Edunex or SIX, your NIM, your name, a course, a
  grade, what you typed, a file's name or a message from an error. The names come from the
  app's code, and one that doesn't look like one (a leading capital letter, a space) is sent as "other". The relay doesn't keep the address it came from, keeps each day for 400 days
  (the random id's first and last day it sent are kept while the relay runs), and only the maintainer can read it, as
  totals over every app. Turning it off forgets what wasn't
  sent and counts nothing more. Signing out of everything, or turning it off and on, makes a new id,
  so your days before and after can't be joined. Why and how: [ADR 0016](adr/0016-usage-data.md);
- **ntfy** (`ntfy.sh`), only if you turn on phone notifications: the alert's text (for example
  a Task's name and deadline), sent under a private code that only this app and your phones
  use. ntfy's operator can read these messages, and Settings says so. Turning it off cancels
  the reminders already booked there; if ntfy can't be reached then, the app tells you some
  may still arrive.

No other servers. What's sent about how you use the app is the usage data above, only while it's
on, and a problem report goes only as described above. Every request says it comes from Edunex Plus
(its User-Agent), and the app reads at a human pace. How it uses each system is written down in
[API.md](../API.md) (Edunex) and [SIX.md](../SIX.md).

## On the phone

The phone app (Android and iPhone) keeps and sends the same things, with these differences:

- **Your sessions** are locked by Android's keystore or the iPhone's keychain. The Edunex and SIX
  pages the app opens inside itself also keep their own signed-in session, as a browser would:
  Edunex's in its site's storage, SIX's and Microsoft's as cookies, all in the app's private
  storage. Signing out of Edunex clears its site's storage; signing out of SIX clears its cookies.
- **What the app has read**, and the files you save for offline, are kept in the app's own storage
  on the phone.
- **Simpan ke folder lain…** (Android) puts a course's files in a folder you pick instead, outside the
  app: your Files app shows them, other apps allowed to read your storage can read them, and they stay
  when you sign out or remove the app. Android lets the app keep its access to that folder until the
  app is removed or its data is cleared.
- **Course files open in your phone's own apps** (a PDF or Office reader), not inside Edunex Plus:
  the app you choose gets the file you open.
- **Kalender HP** (in Jadwal's menu), only if you turn it on: your classes and exams are copied
  into a calendar of the app's own in the phone's calendar. If that calendar syncs to an account
  (Google, iCloud), your phone sends those events there. The app itself doesn't.
- **Updates on Android** download the new APK from GitHub when you press **Unduh & pasang**.
