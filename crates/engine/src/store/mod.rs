//! What the engine keeps on disk: [`storage`] (files, written atomically) and the [`datasets`] store.

pub mod datasets;
pub mod storage;

pub use datasets::{DatasetStore, StoreEvent};
pub use storage::{FileStorage, MemoryStorage, Storage};
