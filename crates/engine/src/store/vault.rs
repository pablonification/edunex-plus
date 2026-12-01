//! Secrets (sessions), kept by the OS keyring in the app (`Vault` in `src/engine/store/storage.ts`); tests
//! keep them in memory.

use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;

pub trait Vault: Send + Sync {
    fn get(&self, name: &str) -> io::Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> io::Result<()>;
    fn delete(&self, name: &str) -> io::Result<()>;
}

/// The keyring in memory (`test/pretend/memory.ts`).
#[derive(Default)]
pub struct MemoryVault {
    pub secrets: Mutex<BTreeMap<String, String>>,
}

impl Vault for MemoryVault {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.secrets.lock().expect("secrets").get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        self.secrets
            .lock()
            .expect("secrets")
            .insert(name.into(), value.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.secrets.lock().expect("secrets").remove(name);
        Ok(())
    }
}

impl<V: Vault + ?Sized> Vault for std::sync::Arc<V> {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        (**self).get(name)
    }
    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        (**self).set(name, value)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        (**self).delete(name)
    }
}
