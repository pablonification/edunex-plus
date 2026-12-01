//! What the engine keeps on disk: [`storage`] (files, written atomically), the [`datasets`] store, and the
//! [`vault`] for sessions.

pub mod datasets;
pub mod storage;
pub mod vault;

pub use datasets::{DatasetStore, StoreEvent};
pub use storage::{FileStorage, MemoryStorage, Storage};
pub use vault::{MemoryVault, Vault};
