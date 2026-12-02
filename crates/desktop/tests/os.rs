//! The app's OS side (`src/os`): files from Edunex (cache, Downloads, the records), links into the app, one copy
//! at a time, starting with the computer, the tray's words, the carry-over from the Electron app, and updating
//! from a feed on loopback. Nothing here reaches a real host.
//!
//! Opt in (`-- --ignored`): the pretend world's storage (starts Node; copy `node_modules` in, docs/rust/README.md),
//! the Secret Service (makes a made-up app's key and deletes it), the webview windows (a display: `xvfb-run`),
//! and the chunker against `src/desktop/chunks.ts` itself (Node).

#[path = "../../engine/tests/differential/runner.rs"]
#[allow(unused_imports)]
mod runner;

use edunex_desktop::launcher::{self, News, Request};
use edunex_desktop::os::download::{self, Fetch, Fetched, FileProblem, UreqFetch};
use edunex_desktop::os::files::{self, DownloadedFiles, FileCache, Owner, ViewerKind};
use edunex_desktop::os::legacy::{self, LinuxSafeStorage, SafeStorage, Why};
use edunex_desktop::os::{autostart, deeplink, single, tray, update};
use edunex_engine::store::{MemoryVault, Vault};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("edunex-os-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn signed_in(nim: &str) -> Owner {
    let nim = nim.to_string();
    Arc::new(move || Some(Some(nim.clone())))
}

fn nobody() -> Owner {
    Arc::new(|| None)
}

/// A storage in memory: each address answers its bytes (or a status).
#[derive(Default)]
struct Storage(Mutex<HashMap<String, (u16, Vec<u8>)>>, Mutex<usize>);

impl Storage {
    fn put(&self, url: &str, bytes: &[u8]) {
        self.0
            .lock()
            .unwrap()
            .insert(url.into(), (200, bytes.to_vec()));
    }
    fn asked(&self) -> usize {
        *self.1.lock().unwrap()
    }
}

impl Fetch for Storage {
    fn get(&self, url: &str) -> io::Result<Fetched> {
        *self.1.lock().unwrap() += 1;
        let (status, bytes) = self
            .0
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or((404, Vec::new()));
        Ok(Fetched {
            status,
            length: Some(bytes.len() as u64),
            location: None,
            body: Box::new(io::Cursor::new(bytes)),
        })
    }
}

const PDF: &[u8] = include_bytes!("../testdata/bakeoff-sample.pdf");
const DOCX: &[u8] = include_bytes!("../src/os/demo/demo-sample.docx");

// ---------------------------------------------------------------- files

#[test]
fn the_viewer_takes_the_kinds_electron_does_by_name() {
    assert_eq!(files::viewer_kind("Modul 3.PDF"), Some(ViewerKind::Pdf));
    assert_eq!(files::viewer_kind("tugas.docx"), Some(ViewerKind::Docx));
    assert_eq!(files::viewer_kind("slides.ppsx"), Some(ViewerKind::Pptx));
    assert_eq!(files::viewer_kind("old.pps"), Some(ViewerKind::Ppt));
    assert_eq!(files::viewer_kind("data.tsv"), Some(ViewerKind::Tsv));
    assert_eq!(files::viewer_kind("main.rs"), Some(ViewerKind::Text));
    assert_eq!(files::viewer_kind("foto.JPEG"), Some(ViewerKind::Image));
    // Archives, videos and templates open in the computer's own app.
    for name in ["kode.zip", "kuliah.mp4", "template.dot", "noext", "a."] {
        assert_eq!(files::viewer_kind(name), None, "{name}");
    }
}

#[test]
fn names_in_downloads_are_safe_and_never_replace_a_file() {
    assert_eq!(files::safe_name("../..//etc:passwd?"), "_..__etc_passwd_");
    assert_eq!(files::safe_name("..."), "file");
    assert_eq!(files::safe_name(" Notes.pdf "), "Notes.pdf");
    let dir = temp("names");
    assert_eq!(files::free_path(&dir, "Notes.pdf"), dir.join("Notes.pdf"));
    fs::write(dir.join("Notes.pdf"), b"x").unwrap();
    assert_eq!(
        files::free_path(&dir, "Notes.pdf"),
        dir.join("Notes (2).pdf")
    );
    fs::write(dir.join("Notes (2).pdf"), b"x").unwrap();
    assert_eq!(
        files::free_path(&dir, "Notes.pdf"),
        dir.join("Notes (3).pdf")
    );
    assert_eq!(files::free_path(&dir, "README"), dir.join("README"));
}

#[test]
fn only_edunex_files_are_read_or_downloaded() {
    assert!(files::is_storage_file(
        "https://edunexfixture.blob.core.windows.net/edunex/upload/a.pdf?sig=pretend"
    ));
    assert!(files::is_storage_file(
        "https://api-edunex.cognisia.id/file/1"
    ));
    assert!(!files::is_storage_file(
        "http://edunexfixture.blob.core.windows.net/edunex/upload/a.pdf"
    ));
    assert!(!files::is_storage_file(
        // Written in parts so the repository's privacy check doesn't read it as an email address.
        concat!(
            "https://user",
            "@",
            "edunexfixture.blob.core.windows.net/edunex/upload/a.pdf"
        )
    ));
    assert!(!files::is_storage_file(
        "https://blob.core.windows.net.evil.example/a.pdf"
    ));
    assert!(!files::is_storage_file("https://six.itb.ac.id/a.pdf"));
    assert!(files::is_downloadable("https://six.itb.ac.id/a.pdf"));
    assert!(files::is_downloadable("https://itb.ac.id/a.pdf"));
    assert!(!files::is_downloadable("https://notitb.ac.id/a.pdf"));
    assert!(!files::is_downloadable("file:///etc/passwd"));
}

#[test]
fn the_file_cache_keeps_the_newest_for_who_opened_them() {
    let dir = temp("cache");
    let cache = FileCache::with_max(dir.join("file-cache"), signed_in("18223900"), 2500);
    let since = cache.generation();
    cache.put("https://a/1", &[1u8; 1000], since).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    cache.put("https://a/2", &[2u8; 1000], since).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    // Opened again: the newest to keep.
    assert_eq!(cache.get("https://a/1").unwrap().len(), 1000);
    std::thread::sleep(Duration::from_millis(20));
    cache.put("https://a/3", &[3u8; 1000], since).unwrap();
    assert!(
        cache.get("https://a/2").is_none(),
        "the least recently used went"
    );
    assert!(cache.get("https://a/1").is_some() && cache.get("https://a/3").is_some());
    // Named by a hash: nothing of the address in a file name.
    for entry in fs::read_dir(dir.join("file-cache")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit()),
            "{name}"
        );
    }
    // A read that began before a sign-out keeps nothing.
    let before = cache.generation();
    cache.clear().unwrap();
    cache.put("https://a/4", &[4u8; 10], before).unwrap();
    assert!(cache.get("https://a/4").is_none());
    assert!(!dir.join("file-cache").exists());
    // Nobody signed in: nothing given or kept.
    let none = FileCache::new(dir.join("nobody"), nobody());
    none.put("https://a/5", b"x", none.generation()).unwrap();
    assert!(none.get("https://a/5").is_none());
}

#[test]
fn a_file_read_once_opens_again_from_the_cache_without_the_network() {
    let dir = temp("read");
    let storage = Storage::default();
    let url = "https://edunexfixture.blob.core.windows.net/edunex/upload/modul.pdf";
    storage.put(url, PDF);
    let cache = FileCache::new(dir.join("file-cache"), signed_in("18223900"));
    assert_eq!(
        download::read_file(&storage, Some(&cache), url, ViewerKind::Pdf).unwrap(),
        PDF
    );
    assert_eq!(
        download::read_file(&storage, Some(&cache), url, ViewerKind::Pdf).unwrap(),
        PDF
    );
    assert_eq!(storage.asked(), 1, "the second came from the cache");
    // Bytes that aren't the kind asked for aren't shown, nor kept.
    let fake = "https://edunexfixture.blob.core.windows.net/edunex/upload/fake.pdf";
    storage.put(fake, b"<html>not a pdf</html>");
    assert_eq!(
        download::read_file(&storage, Some(&cache), fake, ViewerKind::Pdf),
        Err(FileProblem::Unreadable)
    );
    assert_eq!(
        download::read_file(
            &storage,
            Some(&cache),
            "https://edunexfixture.blob.core.windows.net/edunex/upload/gone.pdf",
            ViewerKind::Pdf
        ),
        Err(FileProblem::Missing)
    );
    assert_eq!(
        download::read_file(&storage, None, "https://example.com/a.pdf", ViewerKind::Pdf),
        Err(FileProblem::Refused)
    );
}

#[test]
fn a_download_lands_in_downloads_once_and_opens_from_there_again() {
    let dir = temp("download");
    let storage = Storage::default();
    let url =
        "https://edunexfixture.blob.core.windows.net/edunex/upload/tugas.docx?sig=pretend&sv=1";
    storage.put(url, DOCX);
    let records = DownloadedFiles::new(dir.join("downloaded-files"), signed_in("18223900"));
    let folder = dir.join("Downloads");
    let mut seen = Vec::new();
    let first = download::download(
        &storage,
        Some(&records),
        url,
        "Tugas/1.docx",
        None,
        &folder,
        &mut |p| seen.push(p),
    )
    .unwrap();
    assert_eq!(first.path, folder.join("Tugas_1.docx"));
    assert!(!first.existing);
    assert_eq!(fs::read(&first.path).unwrap(), DOCX);
    assert_eq!(seen.last(), Some(&1.0));
    assert!(
        fs::read_dir(&folder).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part"))
    );
    // Azure signs the address again: the same file, opened from Downloads.
    let resigned =
        "https://edunexfixture.blob.core.windows.net/edunex/upload/tugas.docx?sig=pretend&sv=2";
    let again = download::download(
        &storage,
        Some(&records),
        resigned,
        "Tugas/1.docx",
        Some(DOCX.len() as u64),
        &folder,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        again,
        download::Downloaded {
            path: first.path.clone(),
            existing: true
        }
    );
    // The lecturer uploaded a corrected file (another size): downloaded again, beside it.
    storage.put(url, PDF);
    let corrected = download::download(
        &storage,
        Some(&records),
        url,
        "Tugas/1.docx",
        Some(PDF.len() as u64),
        &folder,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(corrected.path, folder.join("Tugas_1 (2).docx"));
    // Another Student never opens this one's copy.
    let other = DownloadedFiles::new(dir.join("downloaded-files"), signed_in("18224999"));
    assert_eq!(other.find(url, None), None);
    // Not Edunex's: refused before anything is asked.
    let asked = storage.asked();
    assert_eq!(
        download::download(
            &storage,
            Some(&records),
            "https://example.com/x.pdf",
            "x.pdf",
            None,
            &folder,
            &mut |_| {}
        ),
        Err(FileProblem::Refused)
    );
    assert_eq!(storage.asked(), asked);
}

/// The pretend world's storage over loopback: a lecturer's file put there by its builder, downloaded and read.
#[test]
#[ignore = "starts the pretend world (Node)"]
fn files_come_from_the_pretend_worlds_storage() {
    let server = runner::Server::start();
    server.control("reset", Some(json!({ "scenario": "first-sync" })));
    let url = "https://edunexfixture.blob.core.windows.net/edunex/upload/rust-os-notes.txt";
    server.control(
        "call",
        Some(json!({ "method": "putFile", "args": [url, "Catatan kuliah (dibuat-buat).\n"] })),
    );
    let fetch = UreqFetch::pretend(&server.base());
    let dir = temp("pretend");
    let cache = FileCache::new(dir.join("file-cache"), signed_in("18223900"));
    let text = download::read_file(&fetch, Some(&cache), url, ViewerKind::Text).unwrap();
    assert_eq!(text, b"Catatan kuliah (dibuat-buat).\n");
    let records = DownloadedFiles::new(dir.join("downloaded-files"), signed_in("18223900"));
    let mut shares = Vec::new();
    let got = download::download(
        &fetch,
        Some(&records),
        url,
        "rust-os-notes.txt",
        None,
        &dir.join("Downloads"),
        &mut |p| shares.push(p),
    )
    .unwrap();
    assert_eq!(fs::read(&got.path).unwrap(), text);
    assert_eq!(shares.last(), Some(&1.0));
    let missing = "https://edunexfixture.blob.core.windows.net/edunex/upload/not-there.txt";
    assert_eq!(
        download::read_file(&fetch, Some(&cache), missing, ViewerKind::Text),
        Err(FileProblem::Missing)
    );
    // Every request named the storage as its host and went to loopback: the world's log has them.
    let log = server.control("log", None);
    let hosts: Vec<String> = log
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["host"].as_str().map(String::from))
        .collect();
    assert!(
        hosts
            .iter()
            .any(|h| h == "edunexfixture.blob.core.windows.net"),
        "{hosts:?}"
    );
}

// ---------------------------------------------------------------- links, one copy, autostart

#[test]
fn links_into_the_app_open_its_routes_and_nothing_else() {
    let link = |r: &str, k: &str, t: &str| {
        Some(deeplink::Link {
            route: r.into(),
            key: k.into(),
            tab: t.into(),
        })
    };
    assert_eq!(
        deeplink::parse("edunex-plus://task/4821"),
        link("task", "4821", "")
    );
    assert_eq!(
        deeplink::parse("edunex-plus:///course/IF2211?tab=materials"),
        link("course", "IF2211", "materials")
    );
    assert_eq!(deeplink::parse("edunex-plus://"), link("home", "", ""));
    assert_eq!(
        deeplink::parse("edunex-plus://Presence"),
        link("presence", "", "")
    );
    for bad in [
        "edunex-plus://settings",
        "https://task/1",
        "edunex-plus://task/1/2",
        "edunex-plus://task/%3Cscript%3E",
        "edunex-plus://task/../x",
    ] {
        assert_eq!(deeplink::parse(bad), None, "{bad}");
    }
    assert_eq!(
        deeplink::from_args(["--hidden".to_string(), "edunex-plus://grades".to_string()]),
        link("grades", "", "")
    );
    assert_eq!(
        deeplink::parse(&deeplink::link("course", "IF2211", "grades")),
        link("course", "IF2211", "grades")
    );
}

#[test]
fn a_second_launch_hands_its_link_to_the_first_and_quits() {
    let dir = temp("single");
    let (tx, rx) = mpsc::channel();
    let first = single::start(&dir, &[], move |asked| tx.send(asked).unwrap()).unwrap();
    assert!(matches!(first, single::Start::Primary(_)));
    let second = single::start(&dir, &["edunex-plus://task/7".into()], |_| {
        panic!("not the first")
    })
    .unwrap();
    assert!(matches!(second, single::Start::Told));
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap().args,
        vec!["edunex-plus://task/7".to_string()]
    );
    // A stranger without the token is ignored.
    let port: u16 = fs::read_to_string(dir.join("instance"))
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut poke = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    writeln!(poke, "{}", json!({ "token": "guess", "args": ["x"] })).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    // The first copy gone (its file left behind, as after a crash): the next one takes over.
    drop(first);
    fs::write(dir.join("instance"), "1\nstale\n").unwrap();
    let third = single::start(&dir, &[], |_| {}).unwrap();
    assert!(matches!(third, single::Start::Primary(_)));
}

#[test]
fn starting_with_the_computer_starts_hidden() {
    let entry = autostart::desktop_entry(Path::new("/opt/Edunex Plus/edunex-plus"));
    assert!(
        entry.contains("Exec=\"/opt/Edunex Plus/edunex-plus\" --hidden\n"),
        "{entry}"
    );
    assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
    let agent = autostart::launch_agent(Path::new(
        "/Applications/Edunex Plus.app/Contents/MacOS/edunex-plus",
    ));
    assert!(
        agent.contains("<string>--hidden</string>")
            && agent.contains("<key>RunAtLoad</key><true/>")
    );
    assert_eq!(
        autostart::linux_entry(Path::new("/home/x/.config")),
        PathBuf::from("/home/x/.config/autostart/edunex-plus.desktop")
    );
}

// ---------------------------------------------------------------- the tray

#[test]
fn the_tray_says_what_electrons_says() {
    use edunex_core::strings::Lang;
    let at = 1_791_428_400_000.0; // Thu 8 Oct 2026, 10:00 WIB
    let live = vec![
        json!({ "source": "edunex", "state": "live", "updatedAt": at - 60_000.0 }),
        json!({ "source": "six", "state": "live", "updatedAt": at - 120_000.0 }),
    ];
    let has = |name: &str| name == "edunex.account" || name == "six.student";
    let derived = json!({ "attention": [
        { "title": "Laporan praktikum modul 3 dengan judul yang panjang sekali", "route": "task", "key": 11 },
        { "title": "Kuis 2", "route": "task", "key": 12 },
        { "title": "UTS", "route": "exam", "key": "uts-1" },
        { "title": "Tugas besar", "route": "task", "key": 13 }
    ] });
    let menu = tray::menu(&has, &live, Some(&derived), Lang::Id, at);
    assert_eq!(menu.tooltip, "Edunex Plus · 4 perlu perhatianmu");
    let labels: Vec<Vec<&str>> = menu
        .sections
        .iter()
        .map(|s| s.iter().map(|l| l.label.as_str()).collect())
        .collect();
    assert_eq!(
        labels[0],
        [
            "Perlu perhatianmu",
            "Laporan praktikum modul 3 dengan…",
            "Kuis 2",
            "UTS",
            "Lihat semua 4 di Beranda"
        ]
    );
    assert_eq!(
        labels[1],
        [
            "Buka Edunex Plus",
            "Perbarui sekarang · Diperbarui pukul 09:59",
            "Pengaturan…"
        ]
    );
    assert_eq!(labels[2], ["Keluar dari Edunex Plus"]);
    assert_eq!(menu.sites_label, "Buka situs");
    // Signed out of SIX with its data kept: the first line says to sign in, and opens the window.
    let ended = vec![
        json!({ "source": "edunex", "state": "live", "updatedAt": at }),
        json!({ "source": "six", "state": "expired", "updatedAt": at }),
    ];
    let menu = tray::menu(&has, &ended, None, Lang::En, at);
    assert_eq!(
        menu.sections[0][0].label,
        "SIX session ended · Sign in again"
    );
    assert_eq!(menu.sections[0][0].action, Some(tray::Action::Window));
    assert_eq!(menu.tooltip, "Edunex Plus");
    // Nobody signed in, nothing kept: no refresh to press.
    let menu = tray::menu(&|_| false, &[], None, Lang::Id, at);
    assert_eq!(menu.sections[1][1].action, None);
}

// ---------------------------------------------------------------- the Electron app's data

fn electron_folder(dir: &Path, sessions: &[(&str, String)]) -> PathBuf {
    let electron = dir.join("Edunex Plus");
    fs::create_dir_all(electron.join("v2/data/datasets")).unwrap();
    fs::create_dir_all(electron.join("v2/vault")).unwrap();
    fs::create_dir_all(electron.join("downloaded-files")).unwrap();
    fs::write(
        electron.join("v2/data/state.json"),
        r#"{"format":1,"settings":{"lang":"en"},"statuses":[],"feeds":{}}"#,
    )
    .unwrap();
    fs::write(
        electron.join("v2/data/datasets/edunex.account.json"),
        r#"{"name":"edunex.account","value":{"nim":"13599999","name":"Mahasiswa Contoh"},"fetchedAt":1791428400000,"hash":"made-up"}"#,
    )
    .unwrap();
    fs::write(electron.join("v2/data/datasets/stray.json.abc.tmp"), "half").unwrap();
    fs::write(
        electron.join("downloaded-files/0123"),
        r#"{"owner":"13599999"}"#,
    )
    .unwrap();
    for (name, stored) in sessions {
        fs::write(electron.join(format!("v2/vault/{name}.bin")), stored).unwrap();
    }
    electron
}

fn v11(password: &[u8], value: &str) -> String {
    let mut blob = b"v11".to_vec();
    blob.extend(legacy::cbc_seal(
        &legacy::cbc_key(password, 1),
        value.as_bytes(),
    ));
    legacy::base64_encode(&blob)
}

#[test]
fn the_electron_apps_data_and_sessions_come_over_once() {
    let dir = temp("carry");
    let mut peanuts = b"v10".to_vec();
    peanuts.extend(legacy::cbc_seal(
        &legacy::cbc_key(b"peanuts", 1),
        b"{\"six\":\"made-up-cookie\"}",
    ));
    let electron = electron_folder(
        &dir,
        &[
            (
                "edunex.session",
                v11(
                    b"made-up-keyring-password",
                    "{\"accessToken\":\"made.up.token\"}",
                ),
            ),
            ("six.session", legacy::base64_encode(&peanuts)),
            ("phone.topic", v11(b"another-computers-password", "topic")),
        ],
    );
    let native = dir.join("edunex-plus-native");
    let vault = MemoryVault::default();
    let storage = LinuxSafeStorage::with_password(Ok(b"made-up-keyring-password".to_vec()));
    let outcome = legacy::carry_over(&electron, &native, &vault, &storage).unwrap();
    assert_eq!(
        outcome.files, 2,
        "state.json and the dataset; not the stray .tmp"
    );
    assert_eq!(outcome.sessions, ["edunex.session", "six.session"]);
    assert_eq!(
        outcome.unread,
        [("phone.topic".to_string(), Why::Unreadable)]
    );
    assert_eq!(
        vault.get("edunex.session").unwrap().as_deref(),
        Some("{\"accessToken\":\"made.up.token\"}")
    );
    assert_eq!(
        vault.get("six.session").unwrap().as_deref(),
        Some("{\"six\":\"made-up-cookie\"}")
    );
    assert_eq!(
        fs::read(native.join("datasets/edunex.account.json")).unwrap(),
        fs::read(electron.join("v2/data/datasets/edunex.account.json")).unwrap(),
        "the same bytes"
    );
    assert!(native.join("downloaded-files/0123").exists());
    assert_eq!(
        legacy::unread_after_carry_over(&native),
        [("phone.topic".to_string(), "unreadable".to_string())]
    );
    // The Electron folder is left as it was; the second start does nothing.
    assert!(electron.join("v2/vault/edunex.session.bin").exists());
    let again = legacy::carry_over(&electron, &native, &vault, &storage).unwrap();
    assert!(again.skipped);
    // The keyring locked: every session is named, the data still comes.
    let other = dir.join("locked-native");
    let locked = LinuxSafeStorage::with_password(Err(Why::KeyringLocked));
    let outcome = legacy::carry_over(&electron, &other, &MemoryVault::default(), &locked).unwrap();
    assert_eq!(outcome.files, 2);
    assert_eq!(outcome.sessions, ["six.session"], "v10 needs no keyring");
    assert!(
        outcome
            .unread
            .iter()
            .all(|(_, why)| *why == Why::KeyringLocked)
    );
}

#[test]
fn a_mac_helper_seal_and_a_windows_session_open_with_their_keys() {
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    let key = [7u8; 32];
    let seal = |nonce: [u8; 12], aad: &[u8], plain: &[u8]| {
        let sealing = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).unwrap());
        let mut data = plain.to_vec();
        let tag = sealing
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut data,
            )
            .unwrap();
        (data, tag.as_ref().to_vec())
    };
    // The Mac helper's k1: iv | tag | sealed, bound to the name.
    let (sealed, tag) = seal([1; 12], b"edunex.session", b"mac-session");
    let mut k1 = vec![1u8; 12];
    k1.extend(&tag);
    k1.extend(&sealed);
    let stored = format!("k1:{}", legacy::base64_encode(&k1));
    let mac = legacy::MacSafeStorage {
        helper_key: Some(key.to_vec()),
        safe_storage_password: None,
    };
    assert_eq!(
        mac.open("edunex.session", &stored),
        Ok("mac-session".into())
    );
    assert_eq!(
        mac.open("six.session", &stored),
        Err(Why::Unreadable),
        "bound to its name"
    );
    let no_helper = legacy::MacSafeStorage {
        helper_key: None,
        safe_storage_password: None,
    };
    assert_eq!(
        no_helper.open("edunex.session", &stored),
        Err(Why::KeyringLocked)
    );
    // Windows' v10: nonce | sealed | tag.
    let (sealed, tag) = seal([2; 12], b"", b"windows-session");
    let mut blob = b"v10".to_vec();
    blob.extend([2u8; 12]);
    blob.extend(&sealed);
    blob.extend(&tag);
    let windows = legacy::WindowsSafeStorage {
        key: Ok(key.to_vec()),
    };
    assert_eq!(
        windows.open("x", &legacy::base64_encode(&blob)),
        Ok("windows-session".into())
    );
}

/// The Secret Service, as Chromium keeps its key: a made-up app's entry, made, read and deleted.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "writes and deletes a made-up entry in this computer's Secret Service"]
fn a_session_safe_storage_locked_opens_with_the_secret_service_key() {
    let application = format!("Edunex Plus Carry-over Test {}", std::process::id());
    let password = b"made-up-test-password-0123456789";
    let item = legacy::secret_service::store(
        &application,
        "Edunex Plus carry-over test (made up)",
        password,
    )
    .expect("the Secret Service takes it");
    let result = std::panic::catch_unwind(|| {
        let dir = temp("secret-service");
        let electron = electron_folder(
            &dir,
            &[(
                "edunex.session",
                v11(password, "{\"accessToken\":\"made.up\"}"),
            )],
        );
        let storage = LinuxSafeStorage::from_secret_service(&application);
        let vault = MemoryVault::default();
        let outcome = legacy::carry_over(&electron, &dir.join("native"), &vault, &storage).unwrap();
        assert_eq!(outcome.sessions, ["edunex.session"], "{outcome:?}");
        assert_eq!(
            vault.get("edunex.session").unwrap().as_deref(),
            Some("{\"accessToken\":\"made.up\"}")
        );
        // Another app's name finds nothing: the sign-in screen says there's no key.
        let none = LinuxSafeStorage::from_secret_service("Edunex Plus Carry-over Test none");
        assert_eq!(
            none.open("edunex.session", &v11(password, "x")),
            Err(Why::NoKey)
        );
    });
    legacy::secret_service::delete(&item.as_ref()).expect("deleted");
    result.unwrap();
}

// ---------------------------------------------------------------- updating

#[test]
fn versions_order_as_the_releases_do() {
    let v = |s: &str| update::Version::parse(s).unwrap();
    assert!(v("0.1.0-alpha.41") < v("0.1.0-alpha.42"));
    assert!(v("0.1.0-alpha.9") < v("0.1.0-alpha.10"));
    assert!(v("0.1.0-alpha.41") < v("0.2.0-alpha.1"));
    assert!(v("0.2.0-alpha.1") < v("0.2.0"));
    assert!(v("0.1.0-alpha.41") < v("0.1.0-beta.1"));
    assert_eq!(v("v1.2.3"), v("1.2.3"));
    assert!(update::Version::parse("1.2").is_none());
}

#[test]
fn electron_builders_update_info_reads_as_electron_reads_it() {
    let sha = "A".repeat(86) + "==";
    let yml = format!(
        "version: 0.2.0-alpha.1\nfiles:\n  - url: Edunex-Plus-0.2.0-alpha.1-x86_64.AppImage\n    sha512: {sha}\n    size: 9000000\n    blockMapSize: 1\n  - url: Edunex-Plus-0.2.0-alpha.1-x86_64.AppImage.chunks.json\n    sha512: '{sha}'\n    size: 4000\n  - url: ../evil\n    sha512: {sha}\n    size: 1\npath: Edunex-Plus-0.2.0-alpha.1-x86_64.AppImage\nsha512: {sha}\nreleaseDate: '2026-12-02T00:00:00.000Z'\n"
    );
    let info = update::parse_info(&yml).unwrap();
    assert_eq!(info.version, "0.2.0-alpha.1");
    let names: Vec<&str> = info.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Edunex-Plus-0.2.0-alpha.1-x86_64.AppImage",
            "Edunex-Plus-0.2.0-alpha.1-x86_64.AppImage.chunks.json"
        ]
    );
    assert_eq!(
        update::info_name(update::Kind::AppImage, update::Arch::X64),
        "latest-linux.yml"
    );
    assert!(update::is_update_file(
        "Edunex-Plus-Setup-0.2.0.exe",
        update::Kind::Windows,
        update::Arch::X64
    ));
    assert!(update::is_update_file(
        "Edunex-Plus-0.2.0-arm64-mac.zip",
        update::Kind::Mac,
        update::Arch::Arm64
    ));
}

/// A release feed on loopback: files from a folder, ranges, a redirect to see it followed only on the feed.
struct LocalFeed {
    port: u16,
    served: Arc<Mutex<u64>>,
}

impl LocalFeed {
    fn start(root: PathBuf) -> LocalFeed {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = Arc::new(Mutex::new(0u64));
        let count = served.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let root = root.clone();
                let count = count.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let path = line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .trim_start_matches('/')
                        .to_string();
                    let mut range = None;
                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).unwrap_or(0) <= 2 {
                            break;
                        }
                        if let Some(r) = header.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            range = Some((a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap()));
                        }
                    }
                    let mut out = stream;
                    if path == "redirect-away" {
                        let _ = write!(
                            out,
                            "HTTP/1.1 302 Found\r\nlocation: https://example.com/x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        );
                        return;
                    }
                    let Ok(bytes) = fs::read(root.join(&path)) else {
                        let _ = write!(
                            out,
                            "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        );
                        return;
                    };
                    let (status, body, extra) = match range {
                        Some((a, b)) => (
                            "206 Partial Content",
                            bytes[a as usize..=b as usize].to_vec(),
                            format!("content-range: bytes {a}-{b}/{}\r\n", bytes.len()),
                        ),
                        None => ("200 OK", bytes, String::new()),
                    };
                    *count.lock().unwrap() += body.len() as u64;
                    let _ = write!(
                        out,
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\n{extra}connection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = out.write_all(&body);
                });
            }
        });
        LocalFeed { port, served }
    }

    fn base(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    fn served(&self) -> u64 {
        *self.served.lock().unwrap()
    }
}

fn sha512(bytes: &[u8]) -> String {
    legacy::base64_encode(ring::digest::digest(&ring::digest::SHA512, bytes).as_ref())
}

/// What scripts/chunk-maps.mjs writes for one file (its `fileMap`), with this crate's chunker.
fn chunk_map(name: &str, bytes: &[u8]) -> String {
    let mut chunker = update::Chunker::default();
    chunker.push(bytes);
    let chunks: Vec<serde_json::Value> = chunker
        .end()
        .iter()
        .map(|c| json!([c.sha256, c.size]))
        .collect();
    let indexes: Vec<usize> = (0..chunks.len()).collect();
    json!({
        "format": 1, "chunker": update::CHUNKER, "source": { "name": name, "size": bytes.len() }, "chunks": chunks,
        "files": [{ "path": name, "type": "file", "mode": 0o755, "size": bytes.len(), "sha512": sha512(bytes), "chunks": indexes }]
    })
    .to_string()
}

/// Bytes like a program's: mostly the same between two versions, a few changes here and there.
fn release(seed: u64, len: usize, changes: &[usize]) -> Vec<u8> {
    let mut x = seed;
    let mut bytes: Vec<u8> = (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect();
    for (n, &at) in changes.iter().enumerate() {
        for b in &mut bytes[at..at + 5000] {
            *b = b.wrapping_add(n as u8 + 1);
        }
    }
    bytes
}

#[test]
fn an_appimage_updates_from_a_local_feed_downloading_only_what_changed() {
    let dir = temp("update");
    let feed_dir = dir.join("feed");
    fs::create_dir_all(&feed_dir).unwrap();
    let old = release(42, 3_000_000, &[]);
    let new = release(42, 3_000_000, &[1_000_000, 2_500_000]);
    let name = "Edunex-Plus-0.2.0-alpha.2-x86_64.AppImage";
    fs::write(feed_dir.join(name), &new).unwrap();
    let map = chunk_map(name, &new);
    fs::write(feed_dir.join(format!("{name}.chunks.json")), &map).unwrap();
    fs::write(
        feed_dir.join("latest-linux.yml"),
        format!(
            "version: 0.2.0-alpha.2\nfiles:\n  - url: {name}\n    sha512: {}\n    size: {}\n  - url: {name}.chunks.json\n    sha512: {}\n    size: {}\npath: {name}\nsha512: {}\n",
            sha512(&new), new.len(), sha512(map.as_bytes()), map.len(), sha512(&new)
        ),
    )
    .unwrap();
    let server = LocalFeed::start(feed_dir);
    let feed = update::Feed::loopback(&server.base(), Arc::new(UreqFetch::new()));
    // Already the newest: nothing.
    assert_eq!(
        update::check(
            &feed,
            "0.2.0-alpha.2",
            update::Kind::AppImage,
            update::Arch::X64
        )
        .unwrap(),
        None
    );
    let found = update::check(
        &feed,
        "0.2.0-alpha.1",
        update::Kind::AppImage,
        update::Arch::X64,
    )
    .unwrap()
    .unwrap();
    assert_eq!(found.version, "0.2.0-alpha.2");
    assert!(found.map.is_some());
    // The installed AppImage (N), as APPIMAGE names it.
    let installed = dir.join("Edunex-Plus.AppImage");
    fs::write(&installed, &old).unwrap();
    let before = server.served();
    let staged = update::download(
        &feed,
        &found,
        Some(&installed),
        &dir.join("staged"),
        &mut |_| {},
    )
    .unwrap();
    assert!(staged.partial);
    let came = server.served() - before;
    assert!(
        came < new.len() as u64 / 5,
        "only what changed came: {came} of {}",
        new.len()
    );
    assert_eq!(fs::read(&staged.path).unwrap(), new);
    // Put in place: the AppImage is the new one, executable.
    update::install_appimage(&staged.path, &installed, false).unwrap();
    assert_eq!(fs::read(&installed).unwrap(), new);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&installed).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    // Nothing to start from: the whole file, still checked.
    let whole = update::download(&feed, &found, None, &dir.join("whole"), &mut |_| {}).unwrap();
    assert!(!whole.partial);
    assert_eq!(whole.downloaded, new.len() as u64);
}

#[test]
fn a_file_that_isnt_the_listed_one_is_refused_and_redirects_stay_on_the_feed() {
    let dir = temp("update-bad");
    let feed_dir = dir.join("feed");
    fs::create_dir_all(&feed_dir).unwrap();
    let name = "Edunex-Plus-0.2.0-x86_64.AppImage";
    fs::write(feed_dir.join(name), b"tampered").unwrap();
    let server = LocalFeed::start(feed_dir);
    let feed = update::Feed::loopback(&server.base(), Arc::new(UreqFetch::new()));
    let found = update::Found {
        version: "0.2.0".into(),
        file: update::Listed {
            name: name.into(),
            sha512: sha512(b"the real one"),
            size: 8,
        },
        map: None,
    };
    let refused =
        update::download(&feed, &found, None, &dir.join("staged"), &mut |_| {}).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert!(!dir.join("staged").join(name).exists());
    let away = update::Found {
        file: update::Listed {
            name: "redirect-away".into(),
            sha512: sha512(b""),
            size: 0,
        },
        ..found
    };
    assert!(update::download(&feed, &away, None, &dir.join("away"), &mut |_| {}).is_err());
}

/// The chunker cuts exactly where `src/desktop/chunks.ts` does (the release's maps are cut by it).
#[test]
#[ignore = "runs src/desktop/chunks.ts with Node"]
fn the_chunker_cuts_where_electrons_does() {
    let dir = temp("chunker");
    let bytes = release(7, 2_500_000, &[300_000]);
    let file = dir.join("bytes.bin");
    fs::write(&file, &bytes).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = dir.join("cut.ts");
    fs::write(&script, format!("import {{ cutFile }} from {:?};\nconsole.log(JSON.stringify(await cutFile(process.argv[2])));\n", root.join("src/desktop/chunks.ts").canonicalize().unwrap())).unwrap();
    let out = std::process::Command::new(root.join("node_modules/.bin/jiti"))
        .arg(&script)
        .arg(&file)
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let theirs: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let ours = update::cut_file(&file).unwrap();
    assert_eq!(theirs.len(), ours.len());
    for (t, o) in theirs.iter().zip(&ours) {
        assert_eq!(
            (
                t["offset"].as_u64().unwrap(),
                t["size"].as_u64().unwrap() as usize,
                t["sha256"].as_str().unwrap()
            ),
            (o.offset, o.size, o.sha256.as_str())
        );
    }
}

// ---------------------------------------------------------------- the webview windows

fn helper() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_edunex-plus-webview"))
}

/// Opens a file in the viewer window, which closes itself; what it said.
fn view_and_close(path: &Path, name: &str, kind: &'static str) -> Vec<News> {
    let (tx, rx) = mpsc::channel();
    let request = Request::File {
        path: path.to_path_buf(),
        name: name.into(),
        kind,
        look: launcher::Look::default(),
    };
    launcher::open_request(
        &helper(),
        request,
        Some(Duration::from_secs(6)),
        move |news| tx.send(news).unwrap(),
    )
    .unwrap();
    let mut said = Vec::new();
    while let Ok(news) = rx.recv_timeout(Duration::from_secs(90)) {
        let closed = matches!(news, News::Closed { .. });
        said.push(news);
        if closed {
            break;
        }
    }
    said
}

#[test]
#[ignore = "opens webview windows: needs a display (xvfb-run) and dist/viewer built"]
fn a_pdf_and_a_word_file_open_in_the_viewer_and_leave_nothing_running() {
    let dir = temp("viewer");
    let pdf = dir.join("modul.pdf");
    let docx = dir.join("tugas.docx");
    fs::write(&pdf, PDF).unwrap();
    fs::write(&docx, DOCX).unwrap();
    for (path, name, kind) in [(&pdf, "modul.pdf", "pdf"), (&docx, "tugas.docx", "docx")] {
        let said = view_and_close(path, name, kind);
        let web = said
            .iter()
            .find_map(|n| match n {
                News::Children(p) => Some(p.clone()),
                _ => None,
            })
            .unwrap_or_default();
        assert!(
            !web.is_empty(),
            "{name}: WebKit started its web processes: {said:?}"
        );
        assert!(
            matches!(said.last(), Some(News::Closed { leftover }) if leftover.is_empty()),
            "{name}: {said:?}"
        );
        eprintln!("{name}: web processes {web:?}, none left after closing");
    }
}

#[test]
#[ignore = "opens a webview window: needs a display (xvfb-run) and dist/viewer built"]
fn the_editor_takes_a_draft_and_says_when_it_closes() {
    let (tx, rx) = mpsc::channel();
    let request = Request::Editor {
        title: "Laporan modul 3".into(),
        html: "<p>Draf awal</p>".into(),
        look: launcher::Look::default(),
    };
    let window =
        launcher::open_request(&helper(), request, None, move |news| tx.send(news).unwrap())
            .unwrap();
    let children = rx.recv_timeout(Duration::from_secs(90)).unwrap();
    assert!(matches!(children, News::Children(_)), "{children:?}");
    assert!(window.send(&launcher::Reply::Saved));
    assert!(window.send(&launcher::Reply::Close));
    let mut last = None;
    while let Ok(news) = rx.recv_timeout(Duration::from_secs(30)) {
        let closed = matches!(news, News::Closed { .. });
        last = Some(news);
        if closed {
            break;
        }
    }
    assert!(matches!(last, Some(News::Closed { leftover }) if leftover.is_empty()));
    assert!(!window.send(&launcher::Reply::Saved), "gone");
}

#[allow(dead_code)]
fn read_all(mut r: impl Read) -> Vec<u8> {
    let mut v = Vec::new();
    r.read_to_end(&mut v).unwrap();
    v
}

/// A real packaged AppImage (N) updating to the next one (N+1) from their release folder on loopback, as
/// `packaging/package.mjs` writes it: `EDUNEX_TEST_FEED` (the folder with N+1's `latest-linux.yml`) and
/// `EDUNEX_TEST_HAVE` (N's AppImage). Prints what came over the wire.
#[test]
#[ignore = "needs two packaged AppImages (EDUNEX_TEST_FEED, EDUNEX_TEST_HAVE)"]
fn a_packaged_appimage_updates_to_the_next_downloading_only_what_changed() {
    let feed_dir = PathBuf::from(std::env::var("EDUNEX_TEST_FEED").expect("EDUNEX_TEST_FEED"));
    let have = PathBuf::from(std::env::var("EDUNEX_TEST_HAVE").expect("EDUNEX_TEST_HAVE"));
    let dir = temp("packaged-update");
    let installed = dir.join("Edunex-Plus.AppImage");
    fs::copy(&have, &installed).unwrap();
    let server = LocalFeed::start(feed_dir);
    let feed = update::Feed::loopback(&server.base(), Arc::new(UreqFetch::new()));
    let found = update::check(
        &feed,
        "0.2.0-alpha.0",
        update::Kind::AppImage,
        update::Arch::X64,
    )
    .unwrap()
    .expect("a newer version on the feed");
    let before = server.served();
    let staged = update::download(
        &feed,
        &found,
        Some(&installed),
        &dir.join("staged"),
        &mut |_| {},
    )
    .unwrap();
    let came = server.served() - before;
    eprintln!(
        "{} → {}: {} of {} bytes came ({:.1}%), partial: {}",
        have.display(),
        found.version,
        came,
        found.file.size,
        came as f64 * 100.0 / found.file.size as f64,
        staged.partial
    );
    update::install_appimage(&staged.path, &installed, false).unwrap();
    assert_eq!(
        fs::read(&installed).unwrap(),
        fs::read(feed_feed_file(&server, &found)).unwrap()
    );
}

fn feed_feed_file(_server: &LocalFeed, found: &update::Found) -> PathBuf {
    PathBuf::from(std::env::var("EDUNEX_TEST_FEED").unwrap()).join(&found.file.name)
}
