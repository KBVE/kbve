//! Raw tool output kept on the machine, so agents search it instead of reading it whole.

mod chunk;
mod journal;
#[cfg(feature = "memory")]
mod memory;
mod store;

pub use chunk::{Chunk, MAX_CHUNK, chunk, chunk_with};
pub use journal::{Entry, EntryKind, MAX_ENTRY, MAX_SUMMARY, clip, summarize};
#[cfg(feature = "memory")]
pub use memory::{MEMORY_STEM, Memory, MemoryStore, Remembered};
pub use store::{ContextStore, Filter, Hit, Indexed, Origin, Savings, default_dir, file_stem};
