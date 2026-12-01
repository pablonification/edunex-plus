//! Files from Edunex on this computer, as Electron keeps them (`src/desktop/file-cache.ts`,
//! `downloaded-files.ts`, `downloads.ts`, `src/app/pdf.tsx`'s `viewerKind`): what the viewer shows a file as,
//! safe names in Downloads, the file cache (named by a hash of the address, the oldest going past 300 MB) and
//! the record of each download, so opening a file again opens the copy already in Downloads.
//!
//! Both belong to the Student who opened them: `owner` is who is signed in (their NIM), `None` when nobody is,
//! and then nothing is kept or found. Signing out clears both folders; a read or download still on its way
//! when that happens writes nothing (the generation count).

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// The file cache's folder in the app's data folder (Electron's name).
pub const FILE_CACHE_FOLDER: &str = "file-cache";
/// The downloads' records (Electron's name).
pub const DOWNLOADED_FILES_FOLDER: &str = "downloaded-files";
/// The most the file cache keeps.
pub const CACHE_MAX_BYTES: u64 = 300 * 1024 * 1024;

/// What the viewer window shows a file as (`ViewerKind` in `src/app/pdf.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerKind {
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Csv,
    Tsv,
    Text,
    Image,
    Doc,
    Xls,
    Ppt,
}

impl ViewerKind {
    /// As the viewer page names it (`src/viewer/protocol.ts`).
    pub fn as_str(self) -> &'static str {
        match self {
            ViewerKind::Pdf => "pdf",
            ViewerKind::Docx => "docx",
            ViewerKind::Xlsx => "xlsx",
            ViewerKind::Pptx => "pptx",
            ViewerKind::Csv => "csv",
            ViewerKind::Tsv => "tsv",
            ViewerKind::Text => "text",
            ViewerKind::Image => "image",
            ViewerKind::Doc => "doc",
            ViewerKind::Xls => "xls",
            ViewerKind::Ppt => "ppt",
        }
    }
}

const TEXT: &str = "txt md markdown log py java c h cpp cc cxx hpp cs js mjs cjs ts tsx jsx json xml yaml yml toml ini cfg sql sh bat ps1 r m go rs kt swift php rb lua scala dart hs asm s v vhd vhdl sv tex bib css scss";

/// What the viewer shows a file as, by its name; `None`: it opens in the computer's own app instead.
pub fn viewer_kind(name: &str) -> Option<ViewerKind> {
    let ext = name.trim().rsplit_once('.')?.1.to_ascii_lowercase();
    if ext.is_empty() || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(match ext.as_str() {
        "pdf" => ViewerKind::Pdf,
        "docx" => ViewerKind::Docx,
        "xlsx" => ViewerKind::Xlsx,
        "pptx" | "ppsx" => ViewerKind::Pptx,
        "csv" => ViewerKind::Csv,
        "tsv" => ViewerKind::Tsv,
        "doc" => ViewerKind::Doc,
        "xls" => ViewerKind::Xls,
        "ppt" | "pps" => ViewerKind::Ppt,
        "png" | "jpg" | "jpeg" | "gif" | "webp" => ViewerKind::Image,
        other if TEXT.split(' ').any(|t| t == other) => ViewerKind::Text,
        _ => return None,
    })
}

/// A file name with no folders or characters a file system refuses (`safeName`).
pub fn safe_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                || (c as u32) < 0x20
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = replaced.trim_start_matches('.').trim();
    if clean.is_empty() {
        "file".into()
    } else {
        clean.into()
    }
}

/// "Notes.pdf", then "Notes (2).pdf" …: nothing already in `folder` is replaced.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let (base, ext) = match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    };
    let mut candidate = folder.join(name);
    let mut n = 2;
    while candidate.exists() {
        candidate = folder.join(format!("{base} ({n}){ext}"));
        n += 1;
    }
    candidate
}

/// The parts of an https URL this needs, or `None` for anything else (a name or password in it, another scheme).
fn https_host(url: &str) -> Option<(String, &str)> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => authority,
    };
    Some((host.to_ascii_lowercase(), &rest[end..]))
}

/// A file on Edunex's storage, which the app may read in to show (`isStorageFile`, `src/core/links.ts`).
pub fn is_storage_file(url: &str) -> bool {
    https_host(url).is_some_and(|(host, _)| {
        host.ends_with(".blob.core.windows.net") || host == "api-edunex.cognisia.id"
    })
}

/// A file Edunex keeps that the app may download (`isDownloadable`): its storage, its API, ITB's own sites.
pub fn is_downloadable(url: &str) -> bool {
    https_host(url).is_some_and(|(host, _)| {
        host.ends_with(".blob.core.windows.net")
            || host == "api-edunex.cognisia.id"
            || host == "itb.ac.id"
            || host.ends_with(".itb.ac.id")
    })
}

fn sha256_hex(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Who is signed in: their NIM, `Some(None)` when it isn't known (records aren't tied to anyone), `None` when
/// nobody is.
pub type Owner = Arc<dyn Fn() -> Option<Option<String>> + Send + Sync>;

/// Writes `bytes` whole beside `target`, then moves it into place: a crash never leaves half a file under the name.
fn write_whole(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, bytes)?;
    fs::rename(&temp, target).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

fn private_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Files from Edunex the viewer showed, kept so opening one again is instant and works offline.
pub struct FileCache {
    folder: PathBuf,
    max_bytes: u64,
    owner: Owner,
    generation: AtomicU64,
}

impl FileCache {
    pub fn new(folder: impl Into<PathBuf>, owner: Owner) -> Self {
        Self::with_max(folder, owner, CACHE_MAX_BYTES)
    }

    pub fn with_max(folder: impl Into<PathBuf>, owner: Owner, max_bytes: u64) -> Self {
        Self {
            folder: folder.into(),
            max_bytes,
            owner,
            generation: AtomicU64::new(0),
        }
    }

    fn nobody(&self) -> bool {
        (self.owner)().is_none()
    }

    fn file_of(&self, url: &str) -> PathBuf {
        self.folder.join(sha256_hex(url))
    }

    /// The file's bytes when it's kept; it becomes the newest to keep.
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        if self.nobody() {
            return None;
        }
        let file = self.file_of(url);
        let bytes = fs::read(&file).ok()?;
        let _ = fs::File::options()
            .append(true)
            .open(&file)
            .and_then(|f| f.set_modified(SystemTime::now()));
        Some(bytes)
    }

    /// Where a kept file is, for the viewer window to read.
    pub fn path(&self, url: &str) -> Option<PathBuf> {
        self.get(url).map(|_| self.file_of(url))
    }

    /// Counts the wipes so far: a read begun before a wipe isn't kept.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Keeps a file read in; `since`: [`generation`](Self::generation) when its reading began.
    pub fn put(&self, url: &str, bytes: &[u8], since: u64) -> io::Result<()> {
        if since != self.generation() || bytes.len() as u64 > self.max_bytes || self.nobody() {
            return Ok(());
        }
        private_folder(&self.folder)?;
        write_whole(&self.file_of(url), bytes)?;
        if since != self.generation() {
            // Wiped while this was written (a sign-out): nothing it wrote may stay.
            let _ = fs::remove_dir_all(&self.folder);
            return Ok(());
        }
        self.trim();
        Ok(())
    }

    /// Removes the least recently used files until the rest fit.
    fn trim(&self) {
        let mut files: Vec<(PathBuf, u64, SystemTime)> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit())
            })
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                Some((e.path(), meta.len(), meta.modified().ok()?))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort_by_key(|f| f.2);
        for (path, size, _) in files {
            if total <= self.max_bytes {
                break;
            }
            let _ = fs::remove_file(path);
            total -= size;
        }
    }

    pub fn clear(&self) -> io::Result<()> {
        self.generation.fetch_add(1, Ordering::SeqCst);
        match fs::remove_dir_all(&self.folder) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    owner: Option<String>,
    file: String,
    size: u64,
    modified_ms: f64,
}

fn modified_ms(meta: &fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// What names a file on Edunex's storage: Azure's address without its signature (signed again while the file
/// stays the same), any other the whole address.
fn file_key(url: &str) -> String {
    match https_host(url) {
        Some((host, _)) if host.ends_with(".blob.core.windows.net") => {
            url.split(['?', '#']).next().unwrap_or(url).to_string()
        }
        _ => url.to_string(),
    }
}

/// The record of each file downloaded into Downloads, so opening it again opens that copy.
pub struct DownloadedFiles {
    folder: PathBuf,
    owner: Owner,
    generation: AtomicU64,
}

impl DownloadedFiles {
    pub fn new(folder: impl Into<PathBuf>, owner: Owner) -> Self {
        Self {
            folder: folder.into(),
            owner,
            generation: AtomicU64::new(0),
        }
    }

    fn record_of(&self, url: &str) -> PathBuf {
        self.folder.join(sha256_hex(&file_key(url)))
    }

    /// Where the copy downloaded before is, while it's still there as it was; `size`: Edunex's size for it now.
    pub fn find(&self, url: &str, size: Option<u64>) -> Option<PathBuf> {
        let who = (self.owner)()?;
        let text = fs::read_to_string(self.record_of(url)).ok()?;
        let record: Record = serde_json::from_str(&text).ok()?;
        // Another Student's download is never theirs to open.
        if record.owner != who {
            return None;
        }
        let meta = fs::metadata(&record.file).ok()?;
        let unchanged =
            meta.is_file() && meta.len() == record.size && modified_ms(&meta) == record.modified_ms;
        // Edunex has it at another size: the lecturer uploaded a corrected file.
        if !unchanged || size.is_some_and(|s| s != record.size) {
            return None;
        }
        Some(PathBuf::from(record.file))
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Remembers a finished download; `since`: [`generation`](Self::generation) when it began.
    pub fn record(&self, url: &str, file: &Path, since: u64) -> io::Result<()> {
        let Some(who) = (self.owner)() else {
            return Ok(());
        };
        if since != self.generation() {
            return Ok(());
        }
        let meta = fs::metadata(file)?;
        private_folder(&self.folder)?;
        let record = Record {
            owner: who,
            file: file.to_string_lossy().into_owned(),
            size: meta.len(),
            modified_ms: modified_ms(&meta),
        };
        let json = serde_json::to_string(&record).map_err(io::Error::other)?;
        write_whole(&self.record_of(url), json.as_bytes())?;
        if since != self.generation() {
            let _ = fs::remove_dir_all(&self.folder);
        }
        Ok(())
    }

    pub fn clear(&self) -> io::Result<()> {
        self.generation.fetch_add(1, Ordering::SeqCst);
        match fs::remove_dir_all(&self.folder) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}
