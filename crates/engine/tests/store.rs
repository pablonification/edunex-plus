//! The dataset store reads and writes the TypeScript store's files as they are (ADR 0019): the files in
//! `tests/ts-store` were written by the TS engine after a demo day against the pretend world
//! (`crates/core/gen/samples.mjs`).

use edunex_core::hash_of;
use edunex_core::models::datasets::{self, EdunexAccount, LocalOwner};
use edunex_core::models::{Account, LocalOwner as Owner};
use edunex_engine::store::{DatasetStore, FileStorage, MemoryStorage, Storage, StoreEvent};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn ts_store() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ts-store")
}

/// A fresh folder under the system's temp folder, holding a copy of `from` if given.
fn temp_folder(label: &str, from: Option<&Path>) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "edunex-store-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(folder.join("datasets")).unwrap();
    if let Some(from) = from {
        for entry in std::fs::read_dir(from.join("datasets")).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(
                entry.path(),
                folder.join("datasets").join(entry.file_name()),
            )
            .unwrap();
        }
    }
    folder
}

fn ts_files() -> Vec<(String, Value, String)> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(ts_store().join("datasets")).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let saved: Value = serde_json::from_str(&text).unwrap();
        files.push((saved["name"].as_str().unwrap().to_string(), saved, text));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

#[test]
fn loads_every_file_the_typescript_store_wrote_with_its_values_and_hashes() {
    let folder = temp_folder("load", Some(&ts_store()));
    let store = DatasetStore::new(Box::new(FileStorage::new(&folder)), |_| {}, None);
    store.load().unwrap();
    let files = ts_files();
    assert!(
        files.len() >= 30,
        "the TS store wrote {} files",
        files.len()
    );
    for (name, saved, _) in &files {
        assert_eq!(
            store.get_value(name).as_ref(),
            Some(&saved["value"]),
            "{name}"
        );
        let payload = store
            .snapshot()
            .into_iter()
            .find(|p| &p.name == name)
            .unwrap();
        assert_eq!(payload.hash, saved["hash"].as_str().unwrap(), "{name}");
        // The Rust hash of the value is the one TS saved.
        assert_eq!(
            hash_of(&saved["value"]),
            saved["hash"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(Some(payload.fetched_at), saved["fetchedAt"].as_f64());
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn writes_the_same_bytes_the_typescript_store_wrote() {
    let store = DatasetStore::new(Box::new(MemoryStorage::default()), |_| {}, None);
    for (name, saved, text) in ts_files() {
        let payload = edunex_core::models::DatasetPayload {
            name: name.clone(),
            value: saved["value"].clone(),
            fetched_at: saved["fetchedAt"].as_f64().unwrap(),
            hash: hash_of(&saved["value"]),
        };
        assert_eq!(store.file_text(&payload), text, "{name}");
    }
}

#[test]
fn set_says_whether_the_content_changed_and_tells_the_screens_only_then() {
    let folder = temp_folder("set", Some(&ts_store()));
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let store = DatasetStore::new(
        Box::new(FileStorage::new(&folder)),
        move |e| seen.lock().unwrap().push(e),
        None,
    );
    store.load().unwrap();
    let account: Account = store.get::<EdunexAccount>().unwrap().unwrap();

    // The same content (keys in another order) changes nothing but when it was read.
    let mut reordered = serde_json::Map::new();
    reordered.insert("nim".into(), account.nim.clone().into());
    reordered.insert("name".into(), account.name.clone().into());
    assert!(
        !store
            .set_value("edunex.account", Value::Object(reordered), 42.0)
            .unwrap()
    );
    assert_eq!(store.fetched_at("edunex.account"), Some(42.0));
    assert!(events.lock().unwrap().is_empty());

    let renamed = Account {
        name: format!("{} Putra", account.name),
        ..account
    };
    assert!(store.set::<EdunexAccount>(&renamed, 43.0).unwrap());
    assert!(
        matches!(&events.lock().unwrap()[0], StoreEvent::Dataset(p) if p.name == "edunex.account")
    );

    // Saved: a fresh store reads it back.
    let again = DatasetStore::new(Box::new(FileStorage::new(&folder)), |_| {}, None);
    again.load().unwrap();
    assert_eq!(again.get::<EdunexAccount>().unwrap().unwrap(), renamed);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn skips_what_it_cant_trust() {
    let storage = MemoryStorage::default();
    let write = |key: &str, text: &str| storage.write(key, text).unwrap();
    write(
        "datasets/edunex.account.json",
        r#"{"format":1,"name":"edunex.account","value":{"name":"A"},"fetchedAt":1,"hash":"x"}"#,
    );
    write(
        "datasets/six.student.json",
        r#"{"format":2,"name":"six.student","value":{},"fetchedAt":1,"hash":"x"}"#,
    );
    write(
        "datasets/nothing.json",
        r#"{"format":1,"name":"edunex.nothing","value":1,"fetchedAt":1,"hash":"x"}"#,
    );
    write("datasets/broken.json", "{not json");
    write(
        "datasets/local.owner.json",
        r#"{"format":1,"name":"local.owner","value":{"nim":"1"},"fetchedAt":5,"hash":"h"}"#,
    );
    let store = DatasetStore::new(Box::new(storage), |_| {}, None);
    store.load().unwrap();
    let names: Vec<String> = store.snapshot().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["local.owner"]);
    assert_eq!(
        store.get::<LocalOwner>().unwrap().unwrap(),
        Owner { nim: "1".into() }
    );
}

#[test]
fn a_file_stamped_by_this_build_loads_unchecked_and_others_are_restamped() {
    let storage = Arc::new(MemoryStorage::default());
    // Stamped with this build's shapes: not checked again (even a shape this build wouldn't read).
    storage
        .write("datasets/edunex.account.json", r#"{"format":1,"shapes":"v2","name":"edunex.account","value":{"odd":true},"fetchedAt":1,"hash":"a"}"#)
        .unwrap();
    // Saved without a stamp (an older build): checked, then saved again with the stamp.
    storage
        .write(
            "datasets/local.owner.json",
            r#"{"format":1,"name":"local.owner","value":{"nim":"1"},"fetchedAt":5,"hash":"h"}"#,
        )
        .unwrap();
    struct Shared(Arc<MemoryStorage>);
    impl Storage for Shared {
        fn read(&self, key: &str) -> std::io::Result<Option<String>> {
            self.0.read(key)
        }
        fn write(&self, key: &str, text: &str) -> std::io::Result<()> {
            self.0.write(key, text)
        }
        fn remove(&self, key: &str) -> std::io::Result<()> {
            self.0.remove(key)
        }
        fn list(&self, prefix: &str) -> std::io::Result<Vec<String>> {
            self.0.list(prefix)
        }
    }
    let store = DatasetStore::new(Box::new(Shared(storage.clone())), |_| {}, Some("v2".into()));
    store.load().unwrap();
    assert_eq!(store.snapshot().len(), 2);
    store.restamp().unwrap();
    assert_eq!(
        storage.read("datasets/local.owner.json").unwrap().unwrap(),
        r#"{"format":1,"shapes":"v2","name":"local.owner","value":{"nim":"1"},"fetchedAt":5,"hash":"h"}"#
    );
}

#[test]
fn remove_forgets_a_sources_datasets_and_their_files() {
    let folder = temp_folder("remove", Some(&ts_store()));
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let store = DatasetStore::new(
        Box::new(FileStorage::new(&folder)),
        move |e| seen.lock().unwrap().push(e),
        None,
    );
    store.load().unwrap();
    store.remove("edunex.").unwrap();
    assert!(
        store
            .snapshot()
            .iter()
            .all(|p| !p.name.starts_with("edunex."))
    );
    assert!(store.snapshot().iter().any(|p| p.name.starts_with("six.")));
    let left = FileStorage::new(&folder).list("datasets/edunex.").unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .all(|e| matches!(e, StoreEvent::Removed(n) if n.starts_with("edunex.")))
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_write_replaces_the_file_whole_and_leaves_no_temporary_file() {
    let folder = temp_folder("atomic", None);
    let storage = FileStorage::new(&folder);
    storage.write("datasets/a.json", "one").unwrap();
    storage.write("datasets/a.json", "two").unwrap();
    assert_eq!(
        storage.read("datasets/a.json").unwrap().as_deref(),
        Some("two")
    );
    assert_eq!(storage.list("").unwrap(), ["datasets/a.json"]);
    // A stray temporary file (a crash mid-write) is never listed, and is swept.
    std::fs::write(folder.join("datasets/a.json.0123456789ab.tmp"), "half").unwrap();
    assert_eq!(storage.list("datasets/").unwrap(), ["datasets/a.json"]);
    assert_eq!(storage.sweep(std::time::Duration::ZERO), 1);
    assert!(storage.write("../outside", "x").is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder.join("datasets/a.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn every_dataset_the_typescript_store_wrote_is_one_rust_knows() {
    for (name, _, _) in ts_files() {
        assert!(datasets::NAMES.contains(&name.as_str()), "{name}");
    }
}
