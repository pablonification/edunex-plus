//! The app's side of the operating system (ADR 0019): files from Edunex (the cache, Downloads, the viewer window,
//! the system's own app), the answer editor window, the tray, notifications' clicks, one copy at a time, links
//! into the app, starting with the computer, the carry-over from the Electron app, and updating itself.
//!
//! Screens call the functions at the bottom of this file (`os::open_file`, `os::open_editor`, `os::download`,
//! `os::open_url`, `os::reveal`); `main.rs` calls [`init`] once, before the window shows. Each slow step runs on a
//! thread of its own, and its answer comes back through the callback given (on that thread: a screen hands it
//! to the window with `slint::invoke_from_event_loop`). Nothing here writes to Edunex: hand-ins go through the
//! engine, behind the write wall.

pub mod app;
pub mod autostart;
pub mod deeplink;
pub mod download;
pub mod files;
pub mod legacy;
pub mod open;
pub mod single;
pub mod tray;
pub mod update;

use crate::launcher::{self, Look, News, Request, Window};
use download::{Downloaded, Fetch, Fetched, FileProblem, UreqFetch};
use files::{DownloadedFiles, FileCache, Owner, ViewerKind, viewer_kind};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// How the app's OS side starts.
pub struct Config {
    /// The app's data folder (the cache and the downloads' records go in it).
    pub data_dir: PathBuf,
    /// The demo: files come from made-up samples, nothing is read from the network.
    pub demo: bool,
    /// Where downloads go; the computer's Downloads by default.
    pub downloads: Option<PathBuf>,
    /// The network; the real one by default (the demo's samples in the demo).
    pub fetch: Option<Arc<dyn Fetch>>,
    /// Who is signed in (their NIM); the cache and the records belong to them.
    pub owner: Owner,
    /// The webview helper; the one beside the app's binary by default.
    pub helper: Option<PathBuf>,
}

/// The OS side, once [`init`] has run.
pub struct Os {
    demo: bool,
    fetch: Arc<dyn Fetch>,
    cache: Arc<FileCache>,
    records: Arc<DownloadedFiles>,
    downloads: Option<PathBuf>,
    viewing: PathBuf,
    helper: PathBuf,
    look: Mutex<Look>,
}

static OS: OnceLock<Os> = OnceLock::new();

/// Starts the OS side (once; later calls get the first).
pub fn init(config: Config) -> &'static Os {
    OS.get_or_init(|| Os::new(config))
}

/// The OS side, once started.
pub fn get() -> Option<&'static Os> {
    OS.get()
}

/// The demo's files: made-up samples by kind, never the network (its addresses are the pretend world's).
const DEMO_PDF: &[u8] = include_bytes!("../../testdata/bakeoff-sample.pdf");
const DEMO_DOCX: &[u8] = include_bytes!("demo/demo-sample.docx");

/// The made-up file the demo shows for a file of this kind, if it has one.
pub fn demo_sample(kind: ViewerKind) -> Option<&'static [u8]> {
    match kind {
        ViewerKind::Pdf => Some(DEMO_PDF),
        ViewerKind::Docx => Some(DEMO_DOCX),
        _ => None,
    }
}

/// The demo's answers: a sample by the name's kind, whatever the address.
struct DemoFetch {
    kind: ViewerKind,
}

impl Fetch for DemoFetch {
    fn get(&self, _url: &str) -> io::Result<Fetched> {
        let bytes = demo_sample(self.kind);
        Ok(Fetched {
            status: if bytes.is_some() { 200 } else { 404 },
            length: Some(bytes.map_or(0, |b| b.len() as u64)),
            location: None,
            body: Box::new(bytes.unwrap_or_default()),
        })
    }
}

impl Os {
    pub fn new(config: Config) -> Os {
        let fetch: Arc<dyn Fetch> = config.fetch.unwrap_or_else(|| Arc::new(UreqFetch::new()));
        // The demo's downloads go to the temp folder, never the Student's Downloads.
        let downloads = if config.demo {
            Some(std::env::temp_dir().join("edunex-plus-demo-downloads"))
        } else {
            config.downloads.or_else(download::downloads_folder)
        };
        Os {
            demo: config.demo,
            fetch,
            cache: Arc::new(FileCache::new(
                config.data_dir.join(files::FILE_CACHE_FOLDER),
                config.owner.clone(),
            )),
            records: Arc::new(DownloadedFiles::new(
                config.data_dir.join(files::DOWNLOADED_FILES_FOLDER),
                config.owner,
            )),
            downloads,
            viewing: config.data_dir.join("viewing"),
            helper: config.helper.unwrap_or_else(launcher::helper),
            look: Mutex::new(Look::default()),
        }
    }

    /// The Student's language and theme, for the windows opened from now on.
    pub fn set_look(&self, english: bool, dark: bool) {
        *self.look.lock().expect("look") = Look { english, dark };
    }

    fn look(&self) -> Look {
        self.look.lock().expect("look").clone()
    }

    pub fn cache(&self) -> &FileCache {
        &self.cache
    }

    pub fn records(&self) -> &DownloadedFiles {
        &self.records
    }

    /// A file on this computer in the viewer window (the Student's own file, a downloaded copy).
    pub fn view_local(
        &self,
        path: &Path,
        name: &str,
        news: impl Fn(News) + Send + 'static,
    ) -> io::Result<Window> {
        let kind = viewer_kind(name).ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, "not a file the viewer shows")
        })?;
        let request = Request::File {
            path: path.to_path_buf(),
            name: name.to_string(),
            kind: kind.as_str(),
            look: self.look(),
        };
        launcher::open_request(&self.helper, request, None, news)
    }

    /// A file on Edunex: in the viewer window when it shows that kind (read from the cache or the storage),
    /// else downloaded and opened in the system's own app. `done` hears how it went, on a thread of its own;
    /// `news` what the viewer window says (Download, a link, closed).
    pub fn open_file(
        &'static self,
        url: &str,
        name: &str,
        size: Option<u64>,
        news: impl Fn(News) + Send + 'static,
        done: impl FnOnce(Result<Opened, FileProblem>) + Send + 'static,
    ) {
        let (url, name) = (url.to_string(), name.to_string());
        std::thread::spawn(move || done(self.open_file_now(&url, &name, size, news)));
    }

    fn open_file_now(
        &self,
        url: &str,
        name: &str,
        size: Option<u64>,
        news: impl Fn(News) + Send + 'static,
    ) -> Result<Opened, FileProblem> {
        let Some(kind) = viewer_kind(name) else {
            let got = self.download_now(url, name, size, &mut |_| {})?;
            open::open_with_system(&got.path).map_err(|_| FileProblem::Disk)?;
            return Ok(Opened::System(got.path));
        };
        let demo = DemoFetch { kind };
        let fetch: &dyn Fetch = if self.demo {
            &demo
        } else {
            self.fetch.as_ref()
        };
        let bytes = download::read_file(fetch, Some(&self.cache), url, kind)?;
        let (path, temporary) = match self.cache.path(url) {
            Some(path) => (path, None),
            None => {
                // Nobody signed in (the cache keeps nothing): a private copy while the window is open.
                let path = self
                    .temporary_copy(&bytes, kind)
                    .map_err(|_| FileProblem::Disk)?;
                (path.clone(), Some(path))
            }
        };
        let request = Request::File {
            path,
            name: name.to_string(),
            kind: kind.as_str(),
            look: self.look(),
        };
        let window = launcher::open_request(&self.helper, request, None, move |said| {
            if let (News::Closed { .. }, Some(copy)) = (&said, &temporary) {
                let _ = std::fs::remove_file(copy);
            }
            news(said)
        })
        .map_err(|_| FileProblem::Disk)?;
        Ok(Opened::Viewer(window))
    }

    fn temporary_copy(&self, bytes: &[u8], kind: ViewerKind) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.viewing)?;
        let path = self.viewing.join(format!(
            "{}-{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
            kind.as_str()
        ));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    /// The answer editor on `html` (the draft); `news` hears its Save draft and Submit, which the caller hands to
    /// the engine, and answers with [`Window::send`] (`Reply::Saved`, `Reply::Failed`).
    pub fn open_editor(
        &self,
        title: &str,
        html: &str,
        news: impl Fn(News) + Send + 'static,
    ) -> io::Result<Window> {
        let request = Request::Editor {
            title: title.to_string(),
            html: html.to_string(),
            look: self.look(),
        };
        launcher::open_request(&self.helper, request, None, news)
    }

    /// Downloads an Edunex file into Downloads (or finds the copy downloaded before); `progress` hears 0–1.
    pub fn download(
        &'static self,
        url: &str,
        name: &str,
        size: Option<u64>,
        mut progress: impl FnMut(f64) + Send + 'static,
        done: impl FnOnce(Result<Downloaded, FileProblem>) + Send + 'static,
    ) {
        let (url, name) = (url.to_string(), name.to_string());
        std::thread::spawn(move || done(self.download_now(&url, &name, size, &mut progress)));
    }

    fn download_now(
        &self,
        url: &str,
        name: &str,
        size: Option<u64>,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Downloaded, FileProblem> {
        let folder = self.downloads.as_ref().ok_or(FileProblem::Disk)?;
        let demo = DemoFetch {
            kind: viewer_kind(name).unwrap_or(ViewerKind::Pdf),
        };
        download::download(
            if self.demo {
                &demo
            } else {
                self.fetch.as_ref()
            },
            Some(&self.records),
            url,
            name,
            size,
            folder,
            progress,
        )
    }

    /// Signing out: the cache, the downloads' records and any copy being viewed go (the files in Downloads stay
    /// the Student's).
    pub fn sign_out(&self) -> io::Result<()> {
        self.cache.clear()?;
        self.records.clear()?;
        let _ = std::fs::remove_dir_all(&self.viewing);
        Ok(())
    }
}

/// Where a file opened.
pub enum Opened {
    Viewer(Window),
    System(PathBuf),
}

// ---------------------------------------------------------------- what screens call

fn os_or_log(what: &str) -> Option<&'static Os> {
    let os = get();
    if os.is_none() {
        eprintln!("os: {what} before os::init");
    }
    os
}

/// Opens an Edunex file: the viewer window, or the system's app for a kind the viewer doesn't show.
pub fn open_file(
    url: &str,
    name: &str,
    size: Option<u64>,
    news: impl Fn(News) + Send + 'static,
    done: impl FnOnce(Result<Opened, FileProblem>) + Send + 'static,
) {
    if let Some(os) = os_or_log("open_file") {
        os.open_file(url, name, size, news, done);
    }
}

/// Opens the answer editor on a draft.
pub fn open_editor(
    title: &str,
    html: &str,
    news: impl Fn(News) + Send + 'static,
) -> Option<Window> {
    let os = os_or_log("open_editor")?;
    os.open_editor(title, html, news)
        .inspect_err(|e| eprintln!("os: the editor didn't open ({e})"))
        .ok()
}

/// Downloads an Edunex file into Downloads.
pub fn download(
    url: &str,
    name: &str,
    size: Option<u64>,
    progress: impl FnMut(f64) + Send + 'static,
    done: impl FnOnce(Result<Downloaded, FileProblem>) + Send + 'static,
) {
    if let Some(os) = os_or_log("download") {
        os.download(url, name, size, progress, done);
    }
}

/// Opens a web page in the browser (a lecturer's link, an online class, ITB's other pages).
pub fn open_url(url: &str) -> io::Result<()> {
    open::open_url(url)
}

/// Opens a file on this computer in the system's own app.
pub fn open_with_system(path: &Path) -> io::Result<()> {
    open::open_with_system(path)
}

/// Shows a file in the file manager (a download, an exported timetable, a saved report).
pub fn reveal(path: &Path) -> io::Result<()> {
    open::reveal(path)
}
