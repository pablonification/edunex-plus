//! Edunex's files over the network: read in for the viewer window (`src/desktop/remote-files.ts`), or downloaded
//! into Downloads under their own name (`downloads.ts`). Only Edunex's storage and ITB's sites, no cookies, no
//! redirects, a size cap for each kind, progress as it comes; nothing opens by itself.
//!
//! Behind [`Fetch`]: the real one is `ureq` (rustls); tests route it to the pretend world on loopback, with the
//! real host in `x-pretend-host`, as the engine's transport does. Nothing here writes to Edunex.

use super::files::{
    DownloadedFiles, FileCache, ViewerKind, free_path, is_downloadable, is_storage_file, safe_name,
};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// An answer to a GET: its status, its length when it said one, its body as it comes.
pub struct Fetched {
    pub status: u16,
    pub length: Option<u64>,
    /// Where a redirect sends it (it isn't followed: the caller decides).
    pub location: Option<String>,
    pub body: Box<dyn Read + Send>,
}

/// A GET with no cookies and no redirects.
pub trait Fetch: Send + Sync {
    fn get(&self, url: &str) -> io::Result<Fetched>;

    /// Bytes `start` to `end` (not included), as an HTTP range (an update's chunks).
    fn range(&self, url: &str, start: u64, end: u64) -> io::Result<Fetched> {
        let _ = (url, start, end);
        Err(io::Error::new(io::ErrorKind::Unsupported, "no ranges"))
    }
}

/// The network, or the pretend world (`base` on loopback, the real host in `x-pretend-host`).
pub struct UreqFetch {
    agent: ureq::Agent,
    pretend: Option<String>,
}

impl UreqFetch {
    pub fn new() -> Self {
        Self::routed(None)
    }

    /// Every request to `base` instead, as the pretend world takes it (tests).
    pub fn pretend(base: &str) -> Self {
        Self::routed(Some(base.trim_end_matches('/').to_string()))
    }

    fn routed(pretend: Option<String>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            // A storage that goes quiet this long counts as out of reach.
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .user_agent(concat!("EdunexPlus/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent, pretend }
    }
}

impl Default for UreqFetch {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqFetch {
    fn ask(&self, url: &str, range: Option<(u64, u64)>) -> io::Result<Fetched> {
        let request = match &self.pretend {
            None => self.agent.get(url),
            Some(base) => {
                let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
                let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
                let path = if path.is_empty() { "/" } else { path };
                self.agent
                    .get(format!("{base}{path}"))
                    .header("x-pretend-host", host)
            }
        };
        let request = match range {
            Some((start, end)) => {
                request.header("range", format!("bytes={start}-{}", end.saturating_sub(1)))
            }
            None => request,
        };
        let response = request.call().map_err(io::Error::other)?;
        let status = response.status().as_u16();
        let length = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let body = response.into_body().into_reader();
        Ok(Fetched {
            status,
            length,
            location,
            body: Box::new(body),
        })
    }
}

impl Fetch for UreqFetch {
    fn get(&self, url: &str) -> io::Result<Fetched> {
        self.ask(url, None)
    }

    fn range(&self, url: &str, start: u64, end: u64) -> io::Result<Fetched> {
        self.ask(url, Some((start, end)))
    }
}

/// Why a file wasn't read or downloaded (`FileProblem` in `src/core/actions/files.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileProblem {
    /// Not one of Edunex's files: refused before anything is asked.
    Refused,
    /// The storage link ran out (401, 403).
    Expired,
    /// Gone from the storage (404, 410).
    Missing,
    /// No connection, or the storage answered something else.
    Unreachable,
    /// Bigger than the viewer takes.
    TooBig,
    /// Not the kind of file its name says.
    Unreadable,
    /// This computer couldn't write it.
    Disk,
}

impl FileProblem {
    pub fn as_str(self) -> &'static str {
        match self {
            FileProblem::Refused => "refused",
            FileProblem::Expired => "expired",
            FileProblem::Missing => "missing",
            FileProblem::Unreachable => "unreachable",
            FileProblem::TooBig => "too-big",
            FileProblem::Unreadable => "unreadable",
            FileProblem::Disk => "disk",
        }
    }
}

const MB: u64 = 1024 * 1024;

/// The most read in for each kind (`LIMITS`).
pub fn limit(kind: ViewerKind) -> u64 {
    match kind {
        ViewerKind::Image | ViewerKind::Xlsx | ViewerKind::Xls => 20 * MB,
        ViewerKind::Pdf | ViewerKind::Pptx | ViewerKind::Ppt => 100 * MB,
        ViewerKind::Docx | ViewerKind::Doc => 50 * MB,
        ViewerKind::Text | ViewerKind::Csv | ViewerKind::Tsv => 5 * MB,
    }
}

fn problem_of(status: u16) -> Option<FileProblem> {
    match status {
        200 => None,
        401 | 403 => Some(FileProblem::Expired),
        404 | 410 => Some(FileProblem::Missing),
        _ => Some(FileProblem::Unreachable),
    }
}

/// Whether the bytes are the kind asked for (`sniff`): a PDF starts `%PDF-`, Office files are ZIPs or compound
/// files, a picture has its signature; text is anything without NULs.
pub fn sniff(bytes: &[u8], kind: ViewerKind) -> bool {
    let zip = bytes.starts_with(b"PK\x03\x04");
    let compound = bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    match kind {
        ViewerKind::Pdf => bytes.windows(5).take(1024).any(|w| w == b"%PDF-"),
        ViewerKind::Docx | ViewerKind::Xlsx | ViewerKind::Pptx => zip || compound,
        ViewerKind::Doc | ViewerKind::Xls | ViewerKind::Ppt => compound || zip,
        ViewerKind::Image => {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
                || bytes.starts_with(b"GIF8")
                || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        }
        ViewerKind::Text | ViewerKind::Csv | ViewerKind::Tsv => !bytes.contains(&0),
    }
}

/// A file for the viewer: the copy kept before when there is one, else Edunex's storage (then kept).
pub fn read_file(
    fetch: &dyn Fetch,
    cache: Option<&FileCache>,
    url: &str,
    kind: ViewerKind,
) -> Result<Vec<u8>, FileProblem> {
    if !is_storage_file(url) {
        return Err(FileProblem::Refused);
    }
    let since = cache.map(FileCache::generation);
    if let Some(bytes) = cache.and_then(|c| c.get(url))
        && bytes.len() as u64 <= limit(kind)
        && sniff(&bytes, kind)
    {
        return Ok(bytes);
    }
    let fetched = fetch.get(url).map_err(|_| FileProblem::Unreachable)?;
    if let Some(problem) = problem_of(fetched.status) {
        return Err(problem);
    }
    let max = limit(kind);
    if fetched.length.is_some_and(|l| l > max) {
        return Err(FileProblem::TooBig);
    }
    let mut bytes = Vec::new();
    let read = fetched
        .body
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FileProblem::Unreachable)?;
    if read as u64 > max {
        return Err(FileProblem::TooBig);
    }
    if !sniff(&bytes, kind) {
        return Err(FileProblem::Unreadable);
    }
    if let (Some(cache), Some(since)) = (cache, since) {
        let _ = cache.put(url, &bytes, since);
    }
    Ok(bytes)
}

/// Where a download went, and whether it was there already (opened again, not downloaded twice).
#[derive(Debug, PartialEq, Eq)]
pub struct Downloaded {
    pub path: PathBuf,
    pub existing: bool,
}

/// This computer's Downloads folder (`XDG_DOWNLOAD_DIR` on Linux, `~/Downloads` elsewhere).
pub fn downloads_folder() -> Option<PathBuf> {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)?;
    #[cfg(target_os = "linux")]
    if let Some(dir) = xdg_download_dir(&home) {
        return Some(dir);
    }
    Some(home.join("Downloads"))
}

/// `XDG_DOWNLOAD_DIR` from `user-dirs.dirs`, as the desktop names it (it may be "Unduhan").
#[cfg(target_os = "linux")]
fn xdg_download_dir(home: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DOWNLOAD_DIR") {
        return Some(PathBuf::from(dir));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let text = fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
    let line = text.lines().find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line["XDG_DOWNLOAD_DIR=".len()..].trim().trim_matches('"');
    let path = value.replace("$HOME", &home.to_string_lossy());
    Some(PathBuf::from(path)).filter(|p| p.is_absolute())
}

/// Downloads `url` into `folder` under `name` (made safe, never over a file already there), unless the copy
/// downloaded before is still there as it was. `progress` hears 0–1 when the length is known.
pub fn download(
    fetch: &dyn Fetch,
    records: Option<&DownloadedFiles>,
    url: &str,
    name: &str,
    size: Option<u64>,
    folder: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<Downloaded, FileProblem> {
    if !is_downloadable(url) {
        return Err(FileProblem::Refused);
    }
    if let Some(path) = records.and_then(|r| r.find(url, size)) {
        return Ok(Downloaded {
            path,
            existing: true,
        });
    }
    let since = records.map(DownloadedFiles::generation);
    let fetched = fetch.get(url).map_err(|_| FileProblem::Unreachable)?;
    if let Some(problem) = problem_of(fetched.status) {
        return Err(problem);
    }
    fs::create_dir_all(folder).map_err(|_| FileProblem::Disk)?;
    let target = free_path(folder, &safe_name(name));
    // Written beside it under a name no one opens, and moved into place whole.
    let part = target.with_file_name(format!(
        "{}.part",
        target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    let result = (|| -> Result<(), FileProblem> {
        let mut out = fs::File::create(&part).map_err(|_| FileProblem::Disk)?;
        let mut body = fetched.body;
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = body
                .read(&mut buffer)
                .map_err(|_| FileProblem::Unreachable)?;
            if n == 0 {
                break;
            }
            out.write_all(&buffer[..n]).map_err(|_| FileProblem::Disk)?;
            done += n as u64;
            if let Some(total) = fetched.length.filter(|t| *t > 0) {
                progress((done as f64 / total as f64).min(1.0));
            }
        }
        out.sync_all().map_err(|_| FileProblem::Disk)?;
        if fetched.length.is_some_and(|l| l != done) {
            return Err(FileProblem::Unreachable);
        }
        fs::rename(&part, &target).map_err(|_| FileProblem::Disk)
    })();
    if let Err(problem) = result {
        let _ = fs::remove_file(&part);
        return Err(problem);
    }
    progress(1.0);
    if let (Some(records), Some(since)) = (records, since) {
        let _ = records.record(url, &target, since);
    }
    Ok(Downloaded {
        path: target,
        existing: false,
    })
}
