//! Updating itself (Hill 7): the same feed the Electron app reads (electron-builder's `latest*.yml` on the
//! release, `src/desktop/self-update.ts`), so an Electron install and a Rust install update from one release, and
//! the same chunk maps (ADR 0008, `src/desktop/chunks.ts` ported byte for byte), so an update downloads only the
//! chunks this computer doesn't have. Every file is checked against the sha512 its `latest*.yml` lists; anything
//! that doesn't line up, and the whole file is downloaded instead.
//!
//! - Linux: the AppImage running now (`APPIMAGE`) is replaced by the new one, which opens once this copy quits.
//!   A `.deb` doesn't update itself (the release page opens), as in Electron.
//! - Windows: the new installer, run silently as an update (`/S --updated --force-run`).
//! - macOS: the new app (from its zip), swapped in once this copy quits, as `MAC_SWAP_SCRIPT` does.
//!
//! The feed is GitHub's release (`https://github.com/pablonification/edunex-plus/releases/latest/download/`), or
//! `EDUNEX_UPDATE_FEED` when that's a loopback address (tests, `docs/rust/update-path.md`): nothing else.

use super::download::{Fetch, Fetched};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The real feed: the newest release's files.
pub const FEED: &str = "https://github.com/pablonification/edunex-plus/releases/latest/download/";
/// The hosts a release's files come from (GitHub, and where it sends downloads on to).
const DOWNLOAD_HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

// ---------------------------------------------------------------- versions

/// A semver version, as the releases are numbered (`0.1.0-alpha.41`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub core: [u64; 3],
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim().trim_start_matches('v');
        let text = text.split('+').next()?;
        let (core, pre) = text.split_once('-').unwrap_or((text, ""));
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let core = [parts.next()??, parts.next()??, parts.next()??];
        if parts.next().is_some() {
            return None;
        }
        let pre = if pre.is_empty() {
            Vec::new()
        } else {
            pre.split('.').map(String::from).collect()
        };
        Some(Version { core, pre })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release comes after its pre-releases.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let order = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

// ---------------------------------------------------------------- the feed

/// How this copy puts a new version in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    AppImage,
    Windows,
    Mac,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

impl Arch {
    pub fn this() -> Arch {
        if cfg!(target_arch = "aarch64") {
            Arch::Arm64
        } else {
            Arch::X64
        }
    }
}

/// The `latest*.yml` that lists this computer's file (electron-builder's names, as `updateInfoName`).
pub fn info_name(kind: Kind, arch: Arch) -> &'static str {
    match (kind, arch) {
        (Kind::Mac, _) => "latest-mac.yml",
        (Kind::Windows, Arch::Arm64) => "latest-win-arm64.yml",
        (Kind::Windows, Arch::X64) => "latest.yml",
        (Kind::AppImage, Arch::X64) => "latest-linux.yml",
        (Kind::AppImage, Arch::Arm64) => "latest-linux-arm64.yml",
    }
}

/// Whether `name` is this computer's update file (as `pickReleaseFile`).
pub fn is_update_file(name: &str, kind: Kind, arch: Arch) -> bool {
    match (kind, arch) {
        (Kind::Mac, Arch::Arm64) => name.ends_with("-arm64-mac.zip"),
        (Kind::Mac, Arch::X64) => name.ends_with("-x64-mac.zip"),
        (Kind::Windows, Arch::Arm64) => name.ends_with("-arm64.exe"),
        (Kind::Windows, Arch::X64) => name.contains("Setup") && name.ends_with(".exe"),
        (Kind::AppImage, Arch::X64) => name.ends_with("-x86_64.AppImage"),
        (Kind::AppImage, Arch::Arm64) => name.ends_with("-arm64.AppImage"),
    }
}

/// A file as a `latest*.yml` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub sha512: String,
    pub size: u64,
}

/// What a `latest*.yml` says: the version, and its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub files: Vec<Listed>,
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    for q in ['\'', '"'] {
        if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}

/// A file name and nothing more (`isPlainFileName`): it's saved under it.
pub fn is_plain_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && name.len() <= 200
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn is_sha512(value: &str) -> bool {
    value.len() == 88
        && value.ends_with("==")
        && value[..86]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
}

/// Reads the short, fixed shape electron-builder writes (`files:` then `- url:` items with `sha512:` and `size:`).
pub fn parse_info(yml: &str) -> Option<UpdateInfo> {
    let mut version = None;
    let mut files = Vec::new();
    let mut current: Option<(String, Option<String>, Option<u64>)> = None;
    let flush = |current: &mut Option<(String, Option<String>, Option<u64>)>,
                 files: &mut Vec<Listed>| {
        if let Some((name, Some(sha512), Some(size))) = current.take()
            && is_plain_name(&name)
            && is_sha512(&sha512)
        {
            files.push(Listed { name, sha512, size });
        }
    };
    for line in yml.lines() {
        let trimmed = line.trim_start();
        if let Some(url) = trimmed.strip_prefix("- url:") {
            flush(&mut current, &mut files);
            current = Some((unquote(url), None, None));
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            flush(&mut current, &mut files);
            if let Some(v) = line.strip_prefix("version:") {
                version = Some(unquote(v));
            }
            continue;
        }
        if let Some(entry) = current.as_mut() {
            if let Some(sha) = trimmed.strip_prefix("sha512:") {
                entry.1 = Some(unquote(sha));
            } else if let Some(size) = trimmed.strip_prefix("size:") {
                entry.2 = size.trim().parse().ok();
            }
        }
    }
    flush(&mut current, &mut files);
    Some(UpdateInfo {
        version: version?,
        files,
    })
}

/// Where the updates come from, and the only places their files may.
pub struct Feed {
    base: String,
    fetch: std::sync::Arc<dyn Fetch>,
    loopback: bool,
}

fn host_of(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    Some((scheme, authority))
}

fn is_loopback(url: &str) -> bool {
    host_of(url).is_some_and(|(scheme, authority)| {
        scheme == "http"
            && (authority.starts_with("127.0.0.1:")
                || authority == "127.0.0.1"
                || authority.starts_with("localhost:")
                || authority.starts_with("[::1]:"))
    })
}

impl Feed {
    /// GitHub's release, or `EDUNEX_UPDATE_FEED` when that's on loopback (anything else in it is ignored).
    pub fn from_env(fetch: std::sync::Arc<dyn Fetch>) -> Feed {
        match std::env::var("EDUNEX_UPDATE_FEED") {
            Ok(base) if is_loopback(&base) => Feed::loopback(&base, fetch),
            _ => Feed {
                base: FEED.into(),
                fetch,
                loopback: false,
            },
        }
    }

    /// A test feed on this computer.
    pub fn loopback(base: &str, fetch: std::sync::Arc<dyn Fetch>) -> Feed {
        assert!(is_loopback(base), "a test feed is on loopback");
        Feed {
            base: format!("{}/", base.trim_end_matches('/')),
            fetch,
            loopback: true,
        }
    }

    fn allowed(&self, url: &str) -> bool {
        if self.loopback {
            return url.starts_with(&self.base);
        }
        host_of(url).is_some_and(|(scheme, authority)| {
            scheme == "https" && DOWNLOAD_HOSTS.contains(&authority)
        })
    }

    pub fn url(&self, name: &str) -> String {
        format!("{}{name}", self.base)
    }

    /// GET, following redirects only to the feed's own hosts.
    fn get(&self, url: &str, range: Option<(u64, u64)>) -> io::Result<Fetched> {
        let mut url = url.to_string();
        for _ in 0..5 {
            if !self.allowed(&url) {
                return Err(io::Error::other(format!("not the feed's: {url}")));
            }
            let answer = match range {
                Some((start, end)) => self.fetch.range(&url, start, end)?,
                None => self.fetch.get(&url)?,
            };
            match (answer.status, &answer.location) {
                (301 | 302 | 303 | 307 | 308, Some(to)) => url = to.clone(),
                _ => return Ok(answer),
            }
        }
        Err(io::Error::other("too many redirects"))
    }

    fn text(&self, name: &str, max: u64) -> io::Result<String> {
        let answer = self.get(&self.url(name), None)?;
        if answer.status != 200 {
            return Err(io::Error::other(format!("{name}: {}", answer.status)));
        }
        let mut text = String::new();
        answer.body.take(max).read_to_string(&mut text)?;
        Ok(text)
    }
}

/// A newer version the feed has for this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    pub file: Listed,
    /// Its chunk map, when the release has one (ADR 0008).
    pub map: Option<Listed>,
}

/// Asks the feed whether there's a version newer than `current` for this computer.
pub fn check(feed: &Feed, current: &str, kind: Kind, arch: Arch) -> io::Result<Option<Found>> {
    let yml = feed.text(info_name(kind, arch), 1024 * 1024)?;
    let info = parse_info(&yml).ok_or_else(|| io::Error::other("not update info"))?;
    let (Some(new), Some(now)) = (Version::parse(&info.version), Version::parse(current)) else {
        return Err(io::Error::other("a version that isn't one"));
    };
    if new <= now {
        return Ok(None);
    }
    let Some(file) = info
        .files
        .iter()
        .find(|f| is_update_file(&f.name, kind, arch))
        .cloned()
    else {
        return Ok(None);
    };
    let map_name = format!("{}.chunks.json", file.name);
    let map = info.files.iter().find(|f| f.name == map_name).cloned();
    Ok(Some(Found {
        version: info.version,
        file,
        map,
    }))
}

// ---------------------------------------------------------------- the chunker (src/desktop/chunks.ts)

/// The chunker's name: a map cut any other way is never used.
pub const CHUNKER: &str = "gear-16k-64k-256k";
const MIN: usize = 16 * 1024;
const AVERAGE: usize = 64 * 1024;
const MAX: usize = 256 * 1024;
const STRICT: u32 = 0xffff_c000;
const LOOSE: u32 = 0xfffc_0000;

fn gear() -> &'static [u32; 256] {
    static GEAR: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    GEAR.get_or_init(|| {
        let mut table = [0u32; 256];
        for (byte, slot) in table.iter_mut().enumerate() {
            let digest = ring::digest::digest(
                &ring::digest::SHA256,
                format!("edunex-plus gear {byte}").as_bytes(),
            );
            let b = digest.as_ref();
            *slot = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        table
    })
}

/// A chunk: where it starts, its size, its sha256 (base64).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub offset: u64,
    pub size: usize,
    pub sha256: String,
}

/// Cuts bytes as they come, exactly where `chunks.ts` cuts them.
pub struct Chunker {
    offset: u64,
    size: usize,
    fingerprint: u32,
    hash: ring::digest::Context,
    pub chunks: Vec<Chunk>,
}

impl Default for Chunker {
    fn default() -> Self {
        Self {
            offset: 0,
            size: 0,
            fingerprint: 0,
            hash: ring::digest::Context::new(&ring::digest::SHA256),
            chunks: Vec::new(),
        }
    }
}

impl Chunker {
    fn cut(&mut self) {
        let hash = std::mem::replace(
            &mut self.hash,
            ring::digest::Context::new(&ring::digest::SHA256),
        );
        self.chunks.push(Chunk {
            offset: self.offset,
            size: self.size,
            sha256: super::legacy::base64_encode(hash.finish().as_ref()),
        });
        self.offset += self.size as u64;
        self.size = 0;
        self.fingerprint = 0;
    }

    pub fn push(&mut self, data: &[u8]) {
        let gear = gear();
        let mut start = 0;
        let mut i = 0;
        while i < data.len() {
            if self.size < MIN {
                let skip = (MIN - self.size).min(data.len() - i);
                self.size += skip;
                i += skip;
                continue;
            }
            let until = data.len().min(i + MAX - self.size);
            let mut at = None;
            while i < until {
                self.fingerprint = (self.fingerprint << 1).wrapping_add(gear[data[i] as usize]);
                self.size += 1;
                let mask = if self.size <= AVERAGE { STRICT } else { LOOSE };
                if self.fingerprint & mask == 0 || self.size == MAX {
                    at = Some(i);
                    break;
                }
                i += 1;
            }
            let Some(at) = at else { break };
            self.hash.update(&data[start..=at]);
            self.cut();
            start = at + 1;
            i = at + 1;
        }
        if start < data.len() {
            self.hash.update(&data[start..]);
        }
    }

    pub fn end(mut self) -> Vec<Chunk> {
        if self.size > 0 {
            self.cut();
        }
        self.chunks
    }
}

/// Every chunk of a file on disk.
pub fn cut_file(path: &Path) -> io::Result<Vec<Chunk>> {
    let mut file = fs::File::open(path)?;
    let mut chunker = Chunker::default();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        chunker.push(&buffer[..n]);
    }
    Ok(chunker.end())
}

/// A single file's chunk map (format 1): its chunks in order, each `[sha256, size]`.
#[derive(Debug)]
pub struct ChunkMap {
    pub size: u64,
    pub chunks: Vec<(String, u64)>,
}

/// Reads a single file's map, checked to add up.
pub fn parse_map(text: &str, file: &Listed) -> Option<ChunkMap> {
    let map: serde_json::Value = serde_json::from_str(text).ok()?;
    if map["format"] != 1
        || map["chunker"] != CHUNKER
        || map["source"]["name"] != file.name.as_str()
    {
        return None;
    }
    let size = map["source"]["size"].as_u64()?;
    let chunks: Vec<(String, u64)> = map["chunks"]
        .as_array()?
        .iter()
        .map(|c| {
            Some((
                c[0].as_str()?.to_string(),
                c[1].as_u64().filter(|s| *s > 0 && *s as usize <= MAX)?,
            ))
        })
        .collect::<Option<_>>()?;
    let sum: u64 = chunks.iter().map(|c| c.1).sum();
    (size == file.size && sum == size).then_some(ChunkMap { size, chunks })
}

// ---------------------------------------------------------------- downloading

/// Where the new version is, and how much was downloaded for it.
#[derive(Debug)]
pub struct Staged {
    pub path: PathBuf,
    pub downloaded: u64,
    /// Put together from chunks (only what changed came).
    pub partial: bool,
}

fn sha512_base64(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA512);
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(super::legacy::base64_encode(hash.finish().as_ref()))
}

fn mismatch(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Downloads `found` into `into` (an empty folder of its own): only the chunks `have` lacks when there's a map
/// and it's worth it, else the whole file. Checked against the listed sha512 either way.
pub fn download(
    feed: &Feed,
    found: &Found,
    have: Option<&Path>,
    into: &Path,
    progress: &mut dyn FnMut(f64),
) -> io::Result<Staged> {
    if !is_plain_name(&found.file.name) {
        return Err(mismatch("not a plain file name"));
    }
    fs::create_dir_all(into)?;
    let target = into.join(&found.file.name);
    if let (Some(map), Some(have)) = (&found.map, have)
        && let Ok(Some(staged)) = download_partial(feed, found, map, have, &target, progress)
    {
        return Ok(staged);
    }
    let answer = feed.get(&feed.url(&found.file.name), None)?;
    if answer.status != 200 {
        return Err(io::Error::other(format!(
            "{}: {}",
            found.file.name, answer.status
        )));
    }
    let mut out = fs::File::create(&target)?;
    let mut body = answer.body.take(found.file.size + 1);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = body.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        out.write_all(&buffer[..n])?;
        done += n as u64;
        progress(done as f64 / found.file.size.max(1) as f64);
    }
    out.sync_all()?;
    if done != found.file.size || sha512_base64(&target)? != found.file.sha512 {
        let _ = fs::remove_file(&target);
        return Err(mismatch("the file isn't the one the release lists"));
    }
    Ok(Staged {
        path: target,
        downloaded: done,
        partial: false,
    })
}

/// Only what changed: the map (checked by its sha512), the chunks `have` holds copied from it, the rest in
/// ranges. `None` when it isn't worth it (more than 70% would come anyway).
fn download_partial(
    feed: &Feed,
    found: &Found,
    map_file: &Listed,
    have: &Path,
    target: &Path,
    progress: &mut dyn FnMut(f64),
) -> io::Result<Option<Staged>> {
    let text = feed.text(&map_file.name, 8 * 1024 * 1024)?;
    let digest = ring::digest::digest(&ring::digest::SHA512, text.as_bytes());
    if super::legacy::base64_encode(digest.as_ref()) != map_file.sha512 {
        return Err(mismatch("the chunk map isn't the one the release lists"));
    }
    let map =
        parse_map(&text, &found.file).ok_or_else(|| mismatch("not a chunk map for this file"))?;
    let local: HashMap<String, Chunk> = cut_file(have)?
        .into_iter()
        .map(|c| (c.sha256.clone(), c))
        .collect();
    let missing: u64 = map
        .chunks
        .iter()
        .filter(|c| !local.contains_key(&c.0))
        .map(|c| c.1)
        .sum();
    if missing as f64 > map.size as f64 * 0.7 {
        return Ok(None);
    }
    let mut source = fs::File::open(have)?;
    let mut out = fs::File::create(target)?;
    let mut offset = 0u64;
    let mut downloaded = 0u64;
    let mut written = 0u64;
    let mut i = 0;
    while i < map.chunks.len() {
        let (sha, size) = &map.chunks[i];
        if let Some(chunk) = local.get(sha) {
            use std::io::Seek;
            source.seek(io::SeekFrom::Start(chunk.offset))?;
            let mut bytes = vec![0u8; *size as usize];
            source.read_exact(&mut bytes)?;
            out.write_all(&bytes)?;
            offset += size;
            written += size;
            i += 1;
        } else {
            // A run of missing chunks next to each other, up to 8 MB, is one range.
            let first = i;
            let mut end = offset + size;
            i += 1;
            while i < map.chunks.len()
                && !local.contains_key(&map.chunks[i].0)
                && end - offset + map.chunks[i].1 <= 8 * 1024 * 1024
            {
                end += map.chunks[i].1;
                i += 1;
            }
            let answer = feed.get(&feed.url(&found.file.name), Some((offset, end)))?;
            if answer.status != 206 {
                return Err(io::Error::other(format!("range: {}", answer.status)));
            }
            let mut body = answer.body.take(end - offset);
            for (sha, size) in &map.chunks[first..i] {
                let mut bytes = vec![0u8; *size as usize];
                body.read_exact(&mut bytes)?;
                let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
                if &super::legacy::base64_encode(digest.as_ref()) != sha {
                    return Err(mismatch("a chunk isn't the one the map lists"));
                }
                out.write_all(&bytes)?;
            }
            downloaded += end - offset;
            written += end - offset;
            offset = end;
        }
        progress(written as f64 / map.size.max(1) as f64);
    }
    out.sync_all()?;
    if sha512_base64(target)? != found.file.sha512 {
        let _ = fs::remove_file(target);
        return Err(mismatch(
            "what was put together isn't the file the release lists",
        ));
    }
    Ok(Some(Staged {
        path: target.to_path_buf(),
        downloaded,
        partial: true,
    }))
}

// ---------------------------------------------------------------- putting it in place

/// How this copy updates, or `None` (a `.deb`, a development build, a place it can't write).
pub fn this_kind() -> Option<Kind> {
    if cfg!(target_os = "linux") {
        let appimage = std::env::var_os("APPIMAGE")?;
        writable(Path::new(&appimage)).then_some(Kind::AppImage)
    } else if cfg!(windows) {
        let exe = std::env::current_exe().ok()?;
        writable(exe.parent()?).then_some(Kind::Windows)
    } else if cfg!(target_os = "macos") {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.parent()?.parent()?.parent()?;
        (bundle.extension().is_some_and(|e| e == "app")
            && !bundle.starts_with("/Volumes")
            && writable(bundle.parent()?))
        .then_some(Kind::Mac)
    } else {
        None
    }
}

fn writable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| !m.permissions().readonly())
}

/// What this computer already has of the new version, for the chunks: the AppImage running now, or the installer
/// that put this version in place (Electron's installer kept it in `edunex-plus-updater`).
pub fn have_already(kind: Kind) -> Option<PathBuf> {
    let found = match kind {
        Kind::AppImage => std::env::var_os("APPIMAGE").map(PathBuf::from),
        Kind::Windows => std::env::var_os("LOCALAPPDATA").map(|d| {
            PathBuf::from(d)
                .join("edunex-plus-updater")
                .join("installer.exe")
        }),
        Kind::Mac => None,
    }?;
    found.is_file().then_some(found)
}

/// Starts `program` once process `pid` has quit (`START_AFTER_QUIT_SCRIPT`).
#[cfg(unix)]
fn start_after_quit(pid: u32, program: &Path, args: &[&str]) -> io::Result<()> {
    let script = "pid=\"$1\"; shift; waited=0; while kill -0 \"$pid\" 2>/dev/null; do waited=$((waited + 1)); [ \"$waited\" -gt 600 ] && exit 1; sleep 0.1; done; exec \"$@\"";
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(pid.to_string())
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// Replaces the AppImage at `appimage` with `staged` (Linux lets a running file be replaced), and opens it once
/// this copy quits when `reopen`.
pub fn install_appimage(staged: &Path, appimage: &Path, reopen: bool) -> io::Result<()> {
    let next = appimage.with_extension("AppImage.update");
    fs::copy(staged, &next)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&next, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&next, appimage)?;
    #[cfg(unix)]
    if reopen {
        start_after_quit(std::process::id(), appimage, &[])?;
    }
    Ok(())
}

/// Puts the staged version in place; the caller quits right after when `reopen`.
pub fn install(kind: Kind, staged: &Path, reopen: bool) -> io::Result<()> {
    match kind {
        Kind::AppImage => {
            let appimage =
                std::env::var_os("APPIMAGE").ok_or_else(|| io::Error::other("not an AppImage"))?;
            install_appimage(staged, Path::new(&appimage), reopen)
        }
        Kind::Windows => {
            // As Electron ran it: an update (keeps the shortcuts), silent, then the app (only with --force-run).
            let mut command = std::process::Command::new(staged);
            command.args(["--updated", "/S"]);
            if reopen {
                command.arg("--force-run");
            }
            command.spawn().map(|_| ())
        }
        Kind::Mac => install_mac(staged, reopen),
    }
}

#[cfg(target_os = "macos")]
fn install_mac(zip: &Path, reopen: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let bundle = exe
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("not in an app bundle"))?
        .to_path_buf();
    let into = zip.with_extension("unpacked");
    let _ = fs::remove_dir_all(&into);
    fs::create_dir_all(&into)?;
    let status = std::process::Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(&into)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("ditto couldn't unpack the update"));
    }
    let app = fs::read_dir(&into)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or_else(|| mismatch("the update doesn't hold one app"))?;
    let script = "pid=\"$1\"; new=\"$2\"; app=\"$3\"; reopen=\"$4\"; waited=0; while kill -0 \"$pid\" 2>/dev/null; do waited=$((waited + 1)); [ \"$waited\" -gt 600 ] && exit 1; sleep 0.1; done; old=\"$app.old-$pid\"; rm -rf \"$old\"; if mv \"$app\" \"$old\"; then if mv \"$new\" \"$app\"; then rm -rf \"$old\"; else mv \"$old\" \"$app\"; fi; fi; xattr -dr com.apple.quarantine \"$app\" 2>/dev/null; if [ \"$reopen\" = \"1\" ]; then open \"$app\"; fi";
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(&app)
        .arg(&bundle)
        .arg(if reopen { "1" } else { "0" })
        .spawn()
        .map(|_| ())
}

#[cfg(not(target_os = "macos"))]
fn install_mac(_zip: &Path, _reopen: bool) -> io::Result<()> {
    Err(io::Error::other("not a Mac"))
}
