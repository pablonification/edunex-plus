//! What `main.rs` calls: [`start`] before the window (the Electron app's data carried over, one copy at a time,
//! the OS side started), [`Hooks`] for what the tray, a link or a second launch asks of the window, and
//! [`tray`] once the window is up. Keeps `main.rs`'s part to a few lines.

use super::deeplink::{self, Link};
use super::{Config, legacy, single, tray};
use crate::data::{KeyringVault, Snapshot, data_folder};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Who is signed in, as the window last heard (the cache and downloads belong to them).
static OWNER: Mutex<Option<Option<String>>> = Mutex::new(None);

/// What the window must know from the start.
pub struct Started {
    /// A copy was running already and was told: this one quits.
    pub told: bool,
    /// The link this launch was started with, if any.
    pub link: Option<Link>,
    /// Start hidden in the tray (`--hidden`, at login).
    pub hidden: bool,
    /// Sessions the Electron app had that didn't come over, and why (for the one sign-in screen).
    pub unread: Vec<(String, String)>,
    /// Kept for as long as the app runs (it holds the one-copy file).
    pub primary: Option<single::Primary>,
}

/// Before the window: carries the Electron app's data over (once), becomes the one copy (or hands a second
/// launch's link to the first), and starts the OS side. `heard`: a later launch's link, on a thread of its own.
pub fn start(demo: bool, scripted: bool, heard: impl Fn(Option<Link>) + Send + 'static) -> Started {
    if std::env::var("EDUNEX_CARRY_OVER_ONLY").is_ok_and(|v| v == "1") {
        carry_over_only();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let link = deeplink::from_args(args.iter().cloned());
    let hidden = args.iter().any(|a| a == super::autostart::HIDDEN);
    let dir = std::env::var_os("EDUNEX_DATA_DIR")
        .map(PathBuf::from)
        .or_else(data_folder)
        .unwrap_or_else(|| std::env::temp_dir().join("edunex-plus-native"));
    let mut unread = Vec::new();
    let mut primary = None;
    // The demo and scripted runs (pictures, the bench) run side by side and never touch real data.
    if !demo && !scripted {
        if let Some(electron) = legacy::electron_folder()
            && electron.join("v2").join("data").is_dir()
        {
            let storage = legacy::system_safe_storage(&electron);
            match legacy::carry_over(&electron, &dir, &KeyringVault, storage.as_ref()) {
                Ok(outcome) if !outcome.skipped => eprintln!(
                    "carry-over: {} files, sessions {:?}, not carried {:?}",
                    outcome.files, outcome.sessions, outcome.unread
                ),
                Ok(_) => {}
                Err(error) => eprintln!("carry-over: {error}"),
            }
        }
        unread = legacy::unread_after_carry_over(&dir);
        match single::start(&dir, &args, move |asked| {
            heard(deeplink::from_args(asked.args))
        }) {
            Ok(single::Start::Told) => {
                return Started {
                    told: true,
                    link,
                    hidden,
                    unread,
                    primary: None,
                };
            }
            Ok(single::Start::Primary(p)) => primary = Some(p),
            Err(error) => eprintln!("single instance: {error}"),
        }
    }
    super::init(Config {
        data_dir: dir,
        demo,
        downloads: None,
        fetch: None,
        owner: Arc::new(|| OWNER.lock().ok().and_then(|o| o.clone())),
        helper: None,
    });
    if demo {
        *OWNER.lock().expect("owner") = Some(Some("demo".into()));
    }
    Started {
        told: false,
        link,
        hidden,
        unread,
        primary,
    }
}

/// `EDUNEX_CARRY_OVER_ONLY=1` (`packaging/update-path.mjs`): the carry-over alone, from the made-up Electron folder
/// `EDUNEX_ELECTRON_DIR` into `EDUNEX_DATA_DIR`, its key looked up under the made-up app name
/// `EDUNEX_ELECTRON_KEYRING_APP`, the sessions into a keyring in memory (never the OS's); what came over is
/// printed as JSON, then the app ends. Refused without all three: it never reads the real Electron app's.
fn carry_over_only() -> ! {
    let (Some(electron), Some(native), Ok(application)) = (
        std::env::var_os("EDUNEX_ELECTRON_DIR").map(PathBuf::from),
        std::env::var_os("EDUNEX_DATA_DIR").map(PathBuf::from),
        std::env::var("EDUNEX_ELECTRON_KEYRING_APP"),
    ) else {
        eprintln!(
            "carry-over only: EDUNEX_ELECTRON_DIR, EDUNEX_DATA_DIR and EDUNEX_ELECTRON_KEYRING_APP are needed"
        );
        std::process::exit(2);
    };
    #[cfg(target_os = "linux")]
    let storage = legacy::LinuxSafeStorage::from_secret_service(&application);
    #[cfg(not(target_os = "linux"))]
    let storage = {
        let _ = application;
        legacy::LinuxSafeStorage::with_password(Err(legacy::Why::NoKey))
    };
    let vault = edunex_engine::store::MemoryVault::default();
    match legacy::carry_over(&electron, &native, &vault, &storage) {
        Ok(outcome) => {
            let sessions: serde_json::Map<String, serde_json::Value> = vault
                .secrets
                .lock()
                .expect("secrets")
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::Value::from(v.len())))
                .collect();
            println!(
                "{}",
                serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "files": outcome.files,
                    "sessions": outcome.sessions,
                    "sessionLengths": sessions,
                    "unread": outcome.unread.iter().map(|(n, w)| serde_json::json!([n, w.as_str()])).collect::<Vec<_>>(),
                })
            );
            std::process::exit(0)
        }
        Err(error) => {
            eprintln!("carry-over only: {error}");
            std::process::exit(1)
        }
    }
}

/// The window took a new snapshot: who is signed in now (their NIM from `edunex.account`).
pub fn snapshot_changed(snapshot: &Snapshot) {
    let signed_in = snapshot.statuses.iter().any(|s| {
        s["state"]
            .as_str()
            .is_some_and(|state| state != "signed-out")
    });
    let nim = snapshot
        .dataset("edunex.account")
        .and_then(|a| a["nim"].as_str().map(String::from));
    let mut owner = OWNER.lock().expect("owner");
    if owner.as_ref().is_some_and(|o| o.as_deref() == Some("demo")) {
        return;
    }
    *owner = signed_in.then_some(nim);
}

/// What the tray asks of the window.
pub struct Hooks {
    pub show: Box<dyn Fn()>,
    pub go: Box<dyn Fn(Link)>,
    pub settings: Box<dyn Fn()>,
    pub refresh: Box<dyn Fn()>,
    pub quit: Box<dyn Fn()>,
}

/// The tray icon, its menu kept to `snapshot` (call [`tray::Tray::show`] with [`menu_for`] after each one).
pub fn tray(hooks: Hooks) -> Option<tray::Tray> {
    let made = tray::Tray::new(move |action| match action {
        tray::Action::Window => (hooks.show)(),
        tray::Action::Route { route, key } => (hooks.go)(Link {
            route,
            key,
            tab: String::new(),
        }),
        tray::Action::Settings => (hooks.settings)(),
        tray::Action::Url(url) => {
            // ADR 0017 opens Edunex and SIX in the app's own windows; until those are ported, the browser.
            if let Err(error) = super::open_url(&url) {
                eprintln!("tray: {url}: {error}");
            }
        }
        tray::Action::Refresh => (hooks.refresh)(),
        tray::Action::Quit => (hooks.quit)(),
    });
    made.inspect_err(|e| eprintln!("tray: unavailable ({e})"))
        .ok()
}

/// The tray's menu for this snapshot, in the Student's language.
pub fn menu_for(snapshot: &Snapshot, english: bool) -> tray::Menu {
    let lang = if english {
        edunex_core::strings::Lang::En
    } else {
        edunex_core::strings::Lang::Id
    };
    tray::menu(
        &|name| snapshot.dataset(name).is_some(),
        &snapshot.statuses,
        snapshot.derived.as_deref(),
        lang,
        snapshot.now as f64,
    )
}

/// An update downloaded while the app ran, put in place as it quits.
static STAGED: Mutex<Option<(super::update::Kind, PathBuf)>> = Mutex::new(None);

/// Looks for a newer version on the feed and downloads it (only what changed) in the background; it's put in place
/// when the app quits ([`install_on_quit`]). Nothing in the demo, a development build, or a `.deb`.
pub fn update_in_background(current: &'static str) {
    use super::update;
    let Some(kind) = update::this_kind() else {
        return;
    };
    std::thread::spawn(move || {
        let feed = update::Feed::from_env(Arc::new(super::download::UreqFetch::new()));
        let found = match update::check(&feed, current, kind, update::Arch::this()) {
            Ok(Some(found)) => found,
            Ok(None) => return,
            Err(error) => return eprintln!("update: {error}"),
        };
        let into = std::env::temp_dir().join("edunex-plus-update");
        let _ = std::fs::remove_dir_all(&into);
        match update::download(
            &feed,
            &found,
            update::have_already(kind).as_deref(),
            &into,
            &mut |_| {},
        ) {
            Ok(staged) => {
                eprintln!(
                    "update: {} ready ({} bytes downloaded{})",
                    found.version,
                    staged.downloaded,
                    if staged.partial {
                        ", only what changed"
                    } else {
                        ""
                    }
                );
                *STAGED.lock().expect("staged") = Some((kind, staged.path));
            }
            Err(error) => eprintln!("update: {error}"),
        }
    });
}

/// The app is quitting: a downloaded update goes in place now, to open next time.
pub fn install_on_quit() {
    if let Some((kind, path)) = STAGED.lock().expect("staged").take()
        && let Err(error) = super::update::install(kind, &path, false)
    {
        eprintln!("update: not installed ({error})");
    }
}
