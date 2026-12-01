//! Where the engine keeps things on disk (`src/engine/store/storage.ts`, `src/desktop/storage.ts`): one
//! file per key under a folder (the app's `<userData>/v2/data`), readable only by this user. Every write
//! goes to a temporary file first and is then renamed over the old one, so a crash mid-write leaves the
//! old value (and a stray temporary file, swept on the next start).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

pub trait Storage: Send + Sync {
    fn read(&self, key: &str) -> io::Result<Option<String>>;
    /// Replaces the whole value at once: a crash mid-write leaves the old value.
    fn write(&self, key: &str, text: &str) -> io::Result<()>;
    fn remove(&self, key: &str) -> io::Result<()>;
    /// Every key starting with `prefix`, sorted.
    fn list(&self, prefix: &str) -> io::Result<Vec<String>>;
}

/// `FileStorage`: files under `root`, keys as relative paths ("datasets/edunex.tasks.json").
pub struct FileStorage {
    root: PathBuf,
    /// Changes happen one at a time, so an older value never lands last.
    writing: Mutex<()>,
}

/// TS's `KEY`: `^[a-z0-9][a-z0-9._-]*(\/[a-z0-9][a-z0-9._-]*)*$` (any case), and no "..".
fn valid_key(key: &str) -> bool {
    key.split('/').all(|part| {
        let mut chars = part.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            && part != ".."
    })
}

impl FileStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            writing: Mutex::new(()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn file(&self, key: &str) -> io::Result<PathBuf> {
        if !valid_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Not a storage key: {key}"),
            ));
        }
        Ok(key
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part)))
    }

    /// Removes temporary files that a quit or crash mid-write left behind; recent ones may still be in use.
    pub fn sweep(&self, older_than: Duration) -> usize {
        fn walk(dir: &Path, older_than: Duration, removed: &mut usize) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, older_than, removed);
                } else if path.extension().is_some_and(|e| e == "tmp") {
                    let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| {
                        SystemTime::now().duration_since(at).unwrap_or_default() >= older_than
                    });
                    if old && std::fs::remove_file(&path).is_ok() {
                        *removed += 1;
                    }
                }
            }
        }
        let mut removed = 0;
        walk(&self.root, older_than, &mut removed);
        removed
    }
}

/// A temporary file's unique part: time and a counter, as hex (TS: 6 random bytes).
fn temp_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    format!(
        "{:012x}",
        (nanos ^ (std::process::id() as u64) << 32)
            .wrapping_add(COUNTER.fetch_add(1, Ordering::Relaxed))
            & 0xffff_ffff_ffff
    )
}

#[cfg(unix)]
fn private_file(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(not(unix))]
fn private_file(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(unix)]
fn private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

#[cfg(not(unix))]
fn private_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Windows can briefly lock a file (antivirus, indexer); try again a few times.
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    for attempt in 0.. {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if attempt < 4 && error.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(25 << attempt));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

impl Storage for FileStorage {
    fn read(&self, key: &str) -> io::Result<Option<String>> {
        match std::fs::read_to_string(self.file(key)?) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write(&self, key: &str, text: &str) -> io::Result<()> {
        let file = self.file(key)?;
        let _one_at_a_time = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = file.parent() {
            private_dir(dir)?;
        }
        let temp = PathBuf::from(format!("{}.{}.tmp", file.display(), temp_suffix()));
        let written = private_file(&temp, text).and_then(|()| rename_with_retry(&temp, &file));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written
    }

    fn remove(&self, key: &str) -> io::Result<()> {
        let file = self.file(key)?;
        let _one_at_a_time = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        match std::fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        fn walk(dir: &Path, relative: &str, prefix: &str, keys: &mut Vec<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".tmp") {
                    continue;
                }
                let key = if relative.is_empty() {
                    name
                } else {
                    format!("{relative}/{name}")
                };
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    walk(&entry.path(), &key, prefix, keys);
                } else if key.starts_with(prefix) {
                    keys.push(key);
                }
            }
        }
        let mut keys = Vec::new();
        walk(&self.root, "", prefix, &mut keys);
        keys.sort();
        Ok(keys)
    }
}

/// Keys in memory, for tests (`test/pretend/memory.ts`).
#[derive(Default)]
pub struct MemoryStorage {
    pub files: Mutex<BTreeMap<String, String>>,
}

impl Storage for MemoryStorage {
    fn read(&self, key: &str) -> io::Result<Option<String>> {
        Ok(self.files.lock().expect("files").get(key).cloned())
    }

    fn write(&self, key: &str, text: &str) -> io::Result<()> {
        self.files
            .lock()
            .expect("files")
            .insert(key.into(), text.into());
        Ok(())
    }

    fn remove(&self, key: &str) -> io::Result<()> {
        self.files.lock().expect("files").remove(key);
        Ok(())
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        Ok(self
            .files
            .lock()
            .expect("files")
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect())
    }
}

/// One storage shared by the engine's parts (the datasets, the state, the update check).
impl<S: Storage + ?Sized> Storage for std::sync::Arc<S> {
    fn read(&self, key: &str) -> io::Result<Option<String>> {
        (**self).read(key)
    }
    fn write(&self, key: &str, text: &str) -> io::Result<()> {
        (**self).write(key, text)
    }
    fn remove(&self, key: &str) -> io::Result<()> {
        (**self).remove(key)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        (**self).list(prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_relative_paths_without_climbing_out() {
        assert!(valid_key("datasets/edunex.tasks.json"));
        assert!(valid_key("state.json"));
        assert!(!valid_key("../secrets"));
        assert!(!valid_key("datasets/../x"));
        assert!(!valid_key("/abs"));
        assert!(!valid_key(".hidden"));
        assert!(!valid_key(""));
        assert!(!valid_key("a b"));
    }
}

