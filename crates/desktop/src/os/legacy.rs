//! The first start after the Electron app updated itself to this one (Hill 7, `docs/rust/update-path.md`):
//! the Electron app's saved datasets come over as they are (the same JSON, ADR 0019), and so does each saved
//! sign-in that this computer can still open; the rest are named, so the window shows one sign-in screen that
//! says why.
//!
//! Electron kept (`src/desktop/main.ts`, `vault.ts`, `storage.ts`), in its data folder (`Edunex Plus`):
//! - `v2/data/…`: the engine's files, one per key: what [`crate::data`]'s store reads, file for file.
//! - `v2/vault/<name>.bin`: each session as base64 of what `safeStorage` made of it, or, on a Mac with the keychain
//!   helper (ADR 0003), `k1:` + base64(iv 12 | tag 16 | AES-256-GCM sealed, bound to the name).
//! - `downloaded-files/`: where each download went (kept: opening a file again opens that copy).
//!
//! `safeStorage` is Chromium's `os_crypt`:
//! - **Linux** `v11`: AES-128-CBC, IV sixteen spaces, the key PBKDF2-HMAC-SHA1(the Secret Service password the
//!   schema `chrome_libsecret_os_crypt_password_v2` keeps for `application` = the app's name, salt `saltysalt`,
//!   1 round, 16 bytes). `v10`: the same with the password `peanuts` (no keyring then).
//! - **Windows** `v10`: AES-256-GCM (nonce 12 | sealed | tag 16), the key in `Local State`'s
//!   `os_crypt.encrypted_key`, base64 of `DPAPI` + a DPAPI blob for this Windows user.
//! - **macOS** `v10`: AES-128-CBC as Linux, the key PBKDF2 with 1003 rounds over the keychain's
//!   "Edunex Plus Safe Storage" password. Since ADR 0003 every session is sealed with the helper's key instead,
//!   which the helper hands only to an app signed as `id.edunexplus.desktop` with the project's certificate.
//!
//! Nothing is removed from the Electron folder: the Student can go back. A marker in the new folder makes it
//! run once.

use edunex_engine::store::Vault;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The Electron app's name: its data folder, and what its key is kept under.
pub const ELECTRON_NAME: &str = "Edunex Plus";
/// Written in the new data folder once the carry-over has run.
pub const MARKER: &str = "carried-over.json";

/// The Electron app's data folder on this computer (`EDUNEX_ELECTRON_DIR` instead, for tests).
pub fn electron_folder() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("EDUNEX_ELECTRON_DIR") {
        return Some(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join(ELECTRON_NAME))
}

/// Why a saved sign-in didn't come over: the window's sign-in screen says it (one line, then "Masuk").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The keyring (Secret Service, the keychain) is locked or said no.
    KeyringLocked,
    /// The key isn't on this computer (another user, another computer, a keyring reset).
    NoKey,
    /// The key is there but the session doesn't open with it (changed, or not whole).
    Unreadable,
    /// The new keyring wouldn't take it.
    NotSaved,
}

impl Why {
    pub fn as_str(&self) -> &'static str {
        match self {
            Why::KeyringLocked => "keyring-locked",
            Why::NoKey => "no-key",
            Why::Unreadable => "unreadable",
            Why::NotSaved => "not-saved",
        }
    }
}

/// Opens what `safeStorage` (or the Mac helper) locked.
pub trait SafeStorage {
    /// `name`: the vault entry's name (the Mac helper's seal is bound to it); `stored`: the file's text.
    fn open(&self, name: &str, stored: &str) -> Result<String, Why>;
}

/// What the carry-over did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Nothing to carry: no Electron folder, or it ran before.
    pub skipped: bool,
    /// Files of saved data copied.
    pub files: usize,
    /// Sessions now in the keyring, by name.
    pub sessions: Vec<String>,
    /// Sessions that didn't come over, and why.
    pub unread: Vec<(String, Why)>,
}

fn copy_tree(from: &Path, to: &Path, count: &mut usize) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let target = to.join(&name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            fs::create_dir_all(&target)?;
            copy_tree(&entry.path(), &target, count)?;
        } else if kind.is_file() && !name.to_string_lossy().ends_with(".tmp") && !target.exists() {
            // Never over what the new app has already saved.
            fs::copy(entry.path(), &target)?;
            *count += 1;
        }
    }
    Ok(())
}

/// Carries the Electron app's saved data from `electron` into `native` (the new data folder) and its sessions
/// into `vault`, once. Safe to call on every start.
pub fn carry_over(
    electron: &Path,
    native: &Path,
    vault: &dyn Vault,
    storage: &dyn SafeStorage,
) -> io::Result<Outcome> {
    let marker = native.join(MARKER);
    let data = electron.join("v2").join("data");
    if marker.exists() || !data.is_dir() {
        return Ok(Outcome {
            skipped: true,
            ..Outcome::default()
        });
    }
    fs::create_dir_all(native)?;
    let mut outcome = Outcome::default();
    copy_tree(&data, native, &mut outcome.files)?;
    let records = electron.join(super::files::DOWNLOADED_FILES_FOLDER);
    if records.is_dir() {
        let into = native.join(super::files::DOWNLOADED_FILES_FOLDER);
        fs::create_dir_all(&into)?;
        let mut n = 0;
        copy_tree(&records, &into, &mut n)?;
    }
    let mut names: Vec<(String, PathBuf)> = fs::read_dir(electron.join("v2").join("vault"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            Some((file.strip_suffix(".bin")?.to_string(), e.path()))
        })
        .collect();
    names.sort();
    for (name, path) in names {
        let Ok(stored) = fs::read_to_string(&path) else {
            outcome.unread.push((name, Why::Unreadable));
            continue;
        };
        match storage.open(&name, stored.trim()) {
            Ok(value) => match vault.set(&name, &value) {
                Ok(()) => outcome.sessions.push(name),
                Err(_) => outcome.unread.push((name, Why::NotSaved)),
            },
            Err(why) => outcome.unread.push((name, why)),
        }
    }
    let note = serde_json::json!({
        "from": electron.to_string_lossy(),
        "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
        "files": outcome.files,
        "sessions": outcome.sessions,
        "unread": outcome.unread.iter().map(|(n, w)| serde_json::json!({ "name": n, "why": w.as_str() })).collect::<Vec<_>>(),
    });
    fs::write(&marker, note.to_string())?;
    Ok(outcome)
}

/// What the window says on its first start, if a sign-in didn't come over (read from the marker).
pub fn unread_after_carry_over(native: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(native.join(MARKER)) else {
        return Vec::new();
    };
    let note: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    note["unread"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            Some((
                u["name"].as_str()?.to_string(),
                u["why"].as_str()?.to_string(),
            ))
        })
        .collect()
}

// ---------------------------------------------------------------- Chromium's os_crypt

pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// os_crypt's AES-128 key from a password (`rounds`: 1 on Linux, 1003 on macOS).
pub fn cbc_key(password: &[u8], rounds: u32) -> [u8; 16] {
    let mut key = [0u8; 16];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA1,
        std::num::NonZeroU32::new(rounds).expect("rounds"),
        b"saltysalt",
        password,
        &mut key,
    );
    key
}

/// AES-128-CBC with os_crypt's IV (sixteen spaces) and PKCS#7 padding, undone.
pub fn cbc_open(key: &[u8; 16], sealed: &[u8]) -> Option<Vec<u8>> {
    use aes::cipher::{BlockCipherDecrypt, KeyInit};
    if sealed.is_empty() || !sealed.len().is_multiple_of(16) {
        return None;
    }
    let cipher = aes::Aes128::new_from_slice(key).ok()?;
    let mut previous = [b' '; 16];
    let mut out = Vec::with_capacity(sealed.len());
    for chunk in sealed.chunks(16) {
        let mut block = aes::Block::try_from(chunk).ok()?;
        cipher.decrypt_block(&mut block);
        for (i, byte) in block.iter().enumerate() {
            out.push(byte ^ previous[i]);
        }
        previous.copy_from_slice(chunk);
    }
    let pad = *out.last()? as usize;
    if pad == 0
        || pad > 16
        || out.len() < pad
        || !out[out.len() - pad..].iter().all(|&b| b as usize == pad)
    {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

/// AES-128-CBC sealing as os_crypt does it (the tests make Electron's files with it).
pub fn cbc_seal(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    use aes::cipher::{BlockCipherEncrypt, KeyInit};
    let cipher = aes::Aes128::new_from_slice(key).expect("a 16-byte key");
    let pad = 16 - plain.len() % 16;
    let mut data = plain.to_vec();
    data.extend(std::iter::repeat_n(pad as u8, pad));
    let mut previous = [b' '; 16];
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut block = aes::Block::default();
        for i in 0..16 {
            block[i] = chunk[i] ^ previous[i];
        }
        cipher.encrypt_block(&mut block);
        previous.copy_from_slice(&block);
        out.extend_from_slice(&block);
    }
    out
}

/// AES-256-GCM opened: `nonce`, `aad`, and the sealed text with its tag at the end.
pub fn gcm_open(key: &[u8], nonce: &[u8], aad: &[u8], sealed_and_tag: &[u8]) -> Option<Vec<u8>> {
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut data = sealed_and_tag.to_vec();
    let plain = key.open_in_place(nonce, Aad::from(aad), &mut data).ok()?;
    Some(plain.to_vec())
}

/// Linux's `safeStorage`: `v11` with the Secret Service's password for the app, `v10` with `peanuts`.
pub struct LinuxSafeStorage {
    /// The Secret Service's password, once looked up: `Err` says why there's none.
    password: Result<Vec<u8>, Why>,
}

impl LinuxSafeStorage {
    /// With the password already in hand (tests), or why there's none.
    pub fn with_password(password: Result<Vec<u8>, Why>) -> Self {
        Self { password }
    }

    /// Looks the password up in the Secret Service, for the app named `application` (`Edunex Plus`).
    #[cfg(target_os = "linux")]
    pub fn from_secret_service(application: &str) -> Self {
        Self {
            password: secret_service::os_crypt_password(application),
        }
    }
}

impl SafeStorage for LinuxSafeStorage {
    fn open(&self, _name: &str, stored: &str) -> Result<String, Why> {
        let blob = base64_decode(stored).ok_or(Why::Unreadable)?;
        let (key, sealed) = if let Some(sealed) = blob.strip_prefix(b"v11") {
            (
                cbc_key(self.password.as_ref().map_err(Clone::clone)?, 1),
                sealed,
            )
        } else if let Some(sealed) = blob.strip_prefix(b"v10") {
            (cbc_key(b"peanuts", 1), sealed)
        } else {
            return Err(Why::Unreadable);
        };
        let plain = cbc_open(&key, sealed).ok_or(Why::Unreadable)?;
        String::from_utf8(plain).map_err(|_| Why::Unreadable)
    }
}

/// The Secret Service over D-Bus, as libsecret does it: search by the schema's attributes, open a plain session,
/// read the secret. A locked collection isn't unlocked here (that would ask the Student mid-start): it's named.
#[cfg(target_os = "linux")]
pub mod secret_service {
    use super::Why;
    use std::collections::HashMap;
    use zbus::blocking::Connection;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    /// Chromium's schema for its key.
    pub const SCHEMA: &str = "chrome_libsecret_os_crypt_password_v2";
    const DEST: &str = "org.freedesktop.secrets";
    const PATH: &str = "/org/freedesktop/secrets";
    const SERVICE: &str = "org.freedesktop.Secret.Service";

    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    fn attributes(application: &str) -> HashMap<&str, &str> {
        HashMap::from([("xdg:schema", SCHEMA), ("application", application)])
    }

    /// The password Chromium keeps for `application`, or why there's none.
    pub fn os_crypt_password(application: &str) -> Result<Vec<u8>, Why> {
        let bus = Connection::session().map_err(|_| Why::NoKey)?;
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = bus
            .call_method(
                Some(DEST),
                PATH,
                Some(SERVICE),
                "SearchItems",
                &(attributes(application),),
            )
            .and_then(|r| r.body().deserialize())
            .map_err(|_| Why::NoKey)?;
        let Some(item) = unlocked.first() else {
            return Err(if locked.is_empty() {
                Why::NoKey
            } else {
                Why::KeyringLocked
            });
        };
        let (_, session): (OwnedValue, OwnedObjectPath) = bus
            .call_method(
                Some(DEST),
                PATH,
                Some(SERVICE),
                "OpenSession",
                &("plain", Value::from("")),
            )
            .and_then(|r| r.body().deserialize())
            .map_err(|_| Why::NoKey)?;
        let secrets: HashMap<OwnedObjectPath, Secret> = bus
            .call_method(
                Some(DEST),
                PATH,
                Some(SERVICE),
                "GetSecrets",
                &(vec![item.as_ref()], session.as_ref()),
            )
            .and_then(|r| r.body().deserialize())
            .map_err(|_| Why::KeyringLocked)?;
        let _ = bus.call_method(
            Some(DEST),
            session.as_ref(),
            Some("org.freedesktop.Secret.Session"),
            "Close",
            &(),
        );
        secrets
            .into_values()
            .next()
            .map(|(_, _, value, _)| value)
            .ok_or(Why::NoKey)
    }

    /// Stores a password under Chromium's schema in the default collection (tests make a made-up app's key).
    pub fn store(application: &str, label: &str, password: &[u8]) -> zbus::Result<OwnedObjectPath> {
        let bus = Connection::session()?;
        let (_, session): (OwnedValue, OwnedObjectPath) = bus
            .call_method(
                Some(DEST),
                PATH,
                Some(SERVICE),
                "OpenSession",
                &("plain", Value::from("")),
            )?
            .body()
            .deserialize()?;
        let collection: OwnedObjectPath = bus
            .call_method(Some(DEST), PATH, Some(SERVICE), "ReadAlias", &("default",))?
            .body()
            .deserialize()?;
        let mut properties: HashMap<&str, Value> = HashMap::new();
        properties.insert("org.freedesktop.Secret.Item.Label", Value::from(label));
        properties.insert(
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(attributes(application)),
        );
        let secret = (
            session.as_ref(),
            Vec::<u8>::new(),
            password.to_vec(),
            "text/plain",
        );
        let (item, _prompt): (OwnedObjectPath, OwnedObjectPath) = bus
            .call_method(
                Some(DEST),
                collection.as_ref(),
                Some("org.freedesktop.Secret.Collection"),
                "CreateItem",
                &(properties, secret, true),
            )?
            .body()
            .deserialize()?;
        Ok(item)
    }

    /// Deletes an item (the tests' own, by the path `store` gave).
    pub fn delete(item: &ObjectPath<'_>) -> zbus::Result<()> {
        let bus = Connection::session()?;
        bus.call_method(
            Some(DEST),
            item,
            Some("org.freedesktop.Secret.Item"),
            "Delete",
            &(),
        )?;
        Ok(())
    }
}

/// The Mac keychain helper's seal (`k1:`), opened with its key (`src/desktop/vault.ts`'s `unseal`).
pub fn unseal_k1(key: &[u8], name: &str, stored: &str) -> Option<String> {
    let bytes = base64_decode(stored.strip_prefix("k1:")?)?;
    if bytes.len() < 28 {
        return None;
    }
    let (iv, rest) = bytes.split_at(12);
    let (tag, sealed) = rest.split_at(16);
    let mut joined = sealed.to_vec();
    joined.extend_from_slice(tag);
    String::from_utf8(gcm_open(key, iv, name.as_bytes(), &joined)?).ok()
}

/// macOS: the keychain helper's key (shipped in the bundle as Electron shipped it, ADR 0003), else the
/// keychain's "Edunex Plus Safe Storage" password for a session sealed before the helper.
pub struct MacSafeStorage {
    pub helper_key: Option<Vec<u8>>,
    pub safe_storage_password: Option<Vec<u8>>,
}

impl MacSafeStorage {
    /// Asks the helper in this bundle (`Contents/Helpers/Edunex Plus Keychain key`) for its key.
    pub fn from_helper(helper: &Path) -> Self {
        let key = std::process::Command::new(helper)
            .arg("key")
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                let hex = String::from_utf8(o.stdout).ok()?;
                let hex = hex.trim();
                (hex.len() == 64)
                    .then(|| {
                        (0..32)
                            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
                            .collect()
                    })
                    .flatten()
            });
        Self {
            helper_key: key,
            safe_storage_password: None,
        }
    }
}

impl SafeStorage for MacSafeStorage {
    fn open(&self, name: &str, stored: &str) -> Result<String, Why> {
        if stored.starts_with("k1:") {
            let key = self.helper_key.as_ref().ok_or(Why::KeyringLocked)?;
            return unseal_k1(key, name, stored).ok_or(Why::Unreadable);
        }
        let blob = base64_decode(stored).ok_or(Why::Unreadable)?;
        let sealed = blob.strip_prefix(b"v10").ok_or(Why::Unreadable)?;
        let password = self
            .safe_storage_password
            .as_ref()
            .ok_or(Why::KeyringLocked)?;
        let plain = cbc_open(&cbc_key(password, 1003), sealed).ok_or(Why::Unreadable)?;
        String::from_utf8(plain).map_err(|_| Why::Unreadable)
    }
}

/// Windows: `v10`, AES-256-GCM under the key `Local State` keeps, DPAPI-locked for this user.
pub struct WindowsSafeStorage {
    pub key: Result<Vec<u8>, Why>,
}

impl WindowsSafeStorage {
    /// The key from the Electron folder's `Local State`, unlocked with DPAPI.
    #[cfg(windows)]
    pub fn from_local_state(electron: &Path) -> Self {
        let key = (|| {
            let text = fs::read_to_string(electron.join("Local State")).map_err(|_| Why::NoKey)?;
            let state: serde_json::Value = serde_json::from_str(&text).map_err(|_| Why::NoKey)?;
            let wrapped = base64_decode(
                state["os_crypt"]["encrypted_key"]
                    .as_str()
                    .ok_or(Why::NoKey)?,
            )
            .ok_or(Why::NoKey)?;
            let blob = wrapped.strip_prefix(b"DPAPI").ok_or(Why::NoKey)?;
            dpapi::unprotect(blob).ok_or(Why::NoKey)
        })();
        Self { key }
    }
}

impl SafeStorage for WindowsSafeStorage {
    fn open(&self, _name: &str, stored: &str) -> Result<String, Why> {
        let blob = base64_decode(stored).ok_or(Why::Unreadable)?;
        let rest = blob.strip_prefix(b"v10").ok_or(Why::Unreadable)?;
        if rest.len() < 12 + 16 {
            return Err(Why::Unreadable);
        }
        let key = self.key.as_ref().map_err(Clone::clone)?;
        let plain = gcm_open(key, &rest[..12], b"", &rest[12..]).ok_or(Why::Unreadable)?;
        String::from_utf8(plain).map_err(|_| Why::Unreadable)
    }
}

#[cfg(windows)]
mod dpapi {
    #[repr(C)]
    struct Blob {
        size: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut core::ffi::c_void,
            prompt: *mut core::ffi::c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    /// DPAPI for this Windows user, with no prompt.
    pub fn unprotect(blob: &[u8]) -> Option<Vec<u8>> {
        let input = Blob {
            size: blob.len() as u32,
            data: blob.as_ptr() as *mut u8,
        };
        let mut output = Blob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        // SAFETY: `input` points at `blob` for the call; DPAPI allocates `output`, freed below with LocalFree.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0x1, // CRYPTPROTECT_UI_FORBIDDEN
                &mut output,
            )
        };
        if ok == 0 || output.data.is_null() {
            return None;
        }
        // SAFETY: DPAPI said `output.size` bytes at `output.data`.
        let bytes =
            unsafe { std::slice::from_raw_parts(output.data, output.size as usize) }.to_vec();
        unsafe { LocalFree(output.data.cast()) };
        Some(bytes)
    }
}

/// This computer's way of opening the Electron app's sessions.
pub fn system_safe_storage(electron: &Path) -> Box<dyn SafeStorage> {
    let _ = electron;
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxSafeStorage::from_secret_service(ELECTRON_NAME))
    }
    #[cfg(target_os = "macos")]
    {
        let helper = std::env::current_exe().ok().and_then(|exe| {
            Some(
                exe.parent()?
                    .parent()?
                    .join("Helpers")
                    .join("Edunex Plus Keychain"),
            )
        });
        Box::new(match helper {
            Some(helper) => MacSafeStorage::from_helper(&helper),
            None => MacSafeStorage {
                helper_key: None,
                safe_storage_password: None,
            },
        })
    }
    #[cfg(windows)]
    {
        Box::new(WindowsSafeStorage::from_local_state(electron))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Box::new(LinuxSafeStorage::with_password(Err(Why::NoKey)))
    }
}
