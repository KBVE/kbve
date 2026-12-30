//! Long-term conversation memory in the local kbve-context store, on its own thread.

mod embed;
mod legacy;

pub use legacy::Legacy;

use crate::caught;
use embed::{OnnxEmbedder, DEFAULT_MODEL};
use embeddb::Embedder;
use kbve_context::{Memory, MemoryStore};
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const BACKFILL_BATCH: usize = 32;
const RETRY_LOAD_AFTER: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
pub struct EmbeddingModelInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub dimension: usize,
    pub size_mb: u32,
    pub is_downloaded: bool,
    pub is_loaded: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
pub struct MemoryUserInfo {
    pub user_id: String,
    pub memory_count: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
pub struct MemoryMessage {
    pub id: String,
    pub user_id: String,
    pub content: String,
    pub is_bot: bool,
    pub timestamp: i64,
    pub similarity: Option<f32>,
}

impl From<Memory> for MemoryMessage {
    fn from(m: Memory) -> Self {
        MemoryMessage {
            id: m.id.to_string(),
            user_id: m.speaker,
            content: m.content,
            is_bot: m.is_bot,
            timestamp: m.at,
            similarity: m.score,
        }
    }
}

struct Actor {
    rt: tokio::runtime::Runtime,
    dir: PathBuf,
    /// An error until it opens; every request tries again.
    store: Result<MemoryStore, String>,
    embedder: Option<OnnxEmbedder>,
    wanted: &'static embed::ModelSpec,
    failed_at: Option<Instant>,
    /// Set by an unload; only an explicit load brings the model back.
    unloaded: bool,
    backfill: bool,
    loaded: Arc<AtomicBool>,
}

impl Actor {
    fn store(&self) -> Result<&MemoryStore, String> {
        self.store.as_ref().map_err(Clone::clone)
    }

    fn open(&self) -> Result<MemoryStore, String> {
        self.rt
            .block_on(MemoryStore::open(&self.dir))
            .map_err(|e| format!("memory store at {}: {e}", self.dir.display()))
    }

    /// Runs one request. A panic in it costs that request, and the store is opened
    /// afresh for the next: its connection stopped at an unknown place.
    fn serve<T>(
        &mut self,
        step: &str,
        request: impl FnOnce(&mut Actor) -> Result<T, String>,
    ) -> Result<T, String> {
        let done = caught::run(step, || {
            if self.store.is_err() {
                self.store = self.open();
            }
            request(self)
        });
        done.unwrap_or_else(|e| {
            error!("{e}");
            self.store = Err(e.clone());
            Err(e)
        })
    }

    fn start(&mut self, legacy: Option<&Legacy>) -> Result<(), String> {
        let store = self.store()?;
        if let Some(legacy) = legacy {
            self.rt.block_on(legacy::carry_over_logged(legacy, store));
        }
        info!(
            "memory store open at {}: {} memories",
            self.dir.display(),
            self.rt.block_on(store.count()).unwrap_or(0)
        );
        Ok(())
    }

    fn load(&mut self, spec: &'static embed::ModelSpec) -> Result<(), String> {
        if self
            .embedder
            .as_ref()
            .is_some_and(|e| e.spec().id == spec.id)
        {
            return Ok(());
        }
        self.wanted = spec;
        self.unloaded = false;
        self.embedder = None;
        self.loaded.store(false, Ordering::SeqCst);
        // Caught here too, so a load that panics is not tried again by every request.
        match caught::run("Loading the embedding model", || OnnxEmbedder::load(spec))
            .and_then(|r| r)
        {
            Ok(e) => {
                info!("memory embeddings: {} on {}", spec.id, e.device().name());
                self.embedder = Some(e);
                self.failed_at = None;
                self.backfill = true;
                self.loaded.store(true, Ordering::SeqCst);
                Ok(())
            }
            Err(e) => {
                self.failed_at = Some(Instant::now());
                Err(e)
            }
        }
    }

    /// Loads the wanted model if it can be; recall and storing go on by words without it.
    fn ensure_model(&mut self) {
        let retry = self
            .failed_at
            .is_none_or(|t| t.elapsed() >= RETRY_LOAD_AFTER);
        if self.embedder.is_none() && !self.unloaded && retry {
            if let Err(e) = self.load(self.wanted) {
                warn!("embedding model {} not loaded: {e}", self.wanted.id);
            }
        }
    }

    /// Goes on only after a batch that worked, so one that panics is not repeated.
    fn backfill_once(&mut self) {
        self.backfill = false;
        let (Ok(store), Some(e)) = (self.store.as_ref(), self.embedder.as_ref()) else {
            return;
        };
        match self.rt.block_on(store.embed_pending(e, BACKFILL_BATCH)) {
            Ok(n) => self.backfill = n > 0,
            Err(err) => warn!("embedding stored memories failed: {err}"),
        }
    }

    fn run(mut self, jobs: mpsc::Receiver<Job>) {
        loop {
            let job = if self.backfill {
                match jobs.try_recv() {
                    Ok(job) => Some(job),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            } else {
                match jobs.recv() {
                    Ok(job) => Some(job),
                    Err(_) => return,
                }
            };
            match job {
                Some(job) => job(&mut self),
                None => {
                    let _ = self.serve("Embedding stored memories", |a| {
                        a.backfill_once();
                        Ok(())
                    });
                }
            }
        }
    }
}

type Job = Box<dyn FnOnce(&mut Actor) + Send>;

/// One thread owns the store and the model, so any caller, async or not, just waits its turn.
pub struct MemoryManager {
    jobs: mpsc::Sender<Job>,
    loaded: Arc<AtomicBool>,
}

impl MemoryManager {
    /// Opens the store in `dir`, carrying `legacy` over into it first.
    pub fn new(dir: PathBuf, legacy: Option<Legacy>) -> Self {
        let (jobs, rx) = mpsc::channel::<Job>();
        let loaded = Arc::new(AtomicBool::new(false));
        let flag = loaded.clone();
        let spawned = std::thread::Builder::new()
            .name("memory".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        warn!("memory runtime: {e}");
                        return;
                    }
                };
                let mut actor = Actor {
                    rt,
                    dir,
                    store: Err("memory store not open".into()),
                    embedder: None,
                    wanted: embed::spec(DEFAULT_MODEL).expect("default model is listed"),
                    failed_at: None,
                    unloaded: false,
                    backfill: false,
                    loaded: flag,
                };
                if let Err(e) =
                    actor.serve("Opening the memory store", |a| a.start(legacy.as_ref()))
                {
                    warn!("{e}");
                }
                actor.run(rx);
            });
        if let Err(e) = spawned {
            warn!("memory thread: {e}");
        }
        Self { jobs, loaded }
    }

    fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Actor) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        self.jobs
            .send(Box::new(move |a| {
                let _ = tx.send(a.serve("A memory request", f));
            }))
            .map_err(|_| "memory store stopped".to_string())?;
        rx.recv().map_err(|_| "memory store stopped".to_string())?
    }

    pub fn store_message(
        &self,
        user_id: &str,
        content: &str,
        is_bot: bool,
    ) -> Result<String, String> {
        let (speaker, content) = (user_id.to_string(), content.to_string());
        self.call(move |a| {
            a.ensure_model();
            let embedder = a.embedder.as_ref().map(|e| e as &dyn Embedder);
            a.rt.block_on(a.store()?.remember(&speaker, &content, is_bot, embedder))
                .map(|r| r.id.to_string())
                .map_err(|e| e.to_string())
        })
    }

    fn recall(
        &self,
        speaker: Option<String>,
        text: &str,
        limit: usize,
    ) -> Result<Vec<MemoryMessage>, String> {
        let text = text.to_string();
        self.call(move |a| {
            a.ensure_model();
            let embedder = a.embedder.as_ref().map(|e| e as &dyn Embedder);
            a.rt.block_on(
                a.store()?
                    .recall(&text, speaker.as_deref(), limit, embedder),
            )
            .map(|m| m.into_iter().map(MemoryMessage::from).collect())
            .map_err(|e| e.to_string())
        })
    }

    /// Memories of `user_id` relevant to `text`.
    pub fn query_context(
        &self,
        user_id: &str,
        text: &str,
        limit: usize,
    ) -> Result<Vec<MemoryMessage>, String> {
        self.recall(Some(user_id.to_string()), text, limit)
    }

    /// Memories of anyone relevant to `text`.
    pub fn query_all(&self, text: &str, limit: usize) -> Result<Vec<MemoryMessage>, String> {
        self.recall(None, text, limit)
    }

    pub fn browse_recent(
        &self,
        limit: usize,
        user_id: Option<String>,
        is_bot: Option<bool>,
    ) -> Result<Vec<MemoryMessage>, String> {
        self.call(move |a| {
            a.rt.block_on(a.store()?.recent(limit, user_id.as_deref(), is_bot))
                .map(|m| m.into_iter().map(MemoryMessage::from).collect())
                .map_err(|e| e.to_string())
        })
    }

    pub fn list_users(&self) -> Result<Vec<MemoryUserInfo>, String> {
        self.call(|a| {
            a.rt.block_on(a.store()?.speakers())
                .map(|s| {
                    s.into_iter()
                        .map(|(user_id, memory_count)| MemoryUserInfo {
                            user_id,
                            memory_count,
                        })
                        .collect()
                })
                .map_err(|e| e.to_string())
        })
    }

    pub fn get_total_count(&self) -> Result<usize, String> {
        self.call(|a| a.rt.block_on(a.store()?.count()).map_err(|e| e.to_string()))
    }

    pub fn clear_all(&self) -> Result<u32, String> {
        self.call(|a| {
            a.rt.block_on(a.store()?.clear())
                .map(|n| n as u32)
                .map_err(|e| e.to_string())
        })
    }

    pub fn list_models(&self) -> Result<Vec<EmbeddingModelInfo>, String> {
        self.call(|a| {
            let loaded = a.embedder.as_ref().map(|e| e.spec().id);
            Ok(embed::MODELS
                .iter()
                .map(|m| model_info(m, loaded == Some(m.id)))
                .collect())
        })
    }

    /// Loads `model_id` and embeds, in the background, the memories it has not seen.
    pub fn load_model(&self, model_id: &str) -> Result<String, String> {
        let spec = embed::spec(model_id).ok_or_else(|| format!("Unknown model ID: {model_id}"))?;
        self.call(move |a| a.load(spec).map(|()| spec.id.to_string()))
    }

    pub fn get_current_model(&self) -> Result<Option<EmbeddingModelInfo>, String> {
        self.call(|a| Ok(a.embedder.as_ref().map(|e| model_info(e.spec(), true))))
    }

    /// Whether an embedding model is loaded; never waits.
    pub fn is_running(&self) -> bool {
        self.loaded.load(Ordering::SeqCst)
    }

    /// Unloads the embedding model; the store stays open.
    pub fn shutdown(&self) {
        let _ = self.call(|a| {
            a.embedder = None;
            a.unloaded = true;
            a.backfill = false;
            a.loaded.store(false, Ordering::SeqCst);
            Ok(())
        });
    }
}

fn model_info(m: &embed::ModelSpec, is_loaded: bool) -> EmbeddingModelInfo {
    EmbeddingModelInfo {
        id: m.id.to_string(),
        name: m.name.to_string(),
        description: m.description.to_string(),
        dimension: m.dimension,
        size_mb: m.size_mb,
        is_downloaded: embed::is_downloaded(m),
        is_loaded,
    }
}

/// Minimum word count for content to be worth storing in memory
const MIN_WORDS_FOR_STORAGE: usize = 4;

/// Minimum character count for content to be worth storing
const MIN_CHARS_FOR_STORAGE: usize = 15;

/// Common filler/acknowledgment phrases that shouldn't be stored
const SKIP_PHRASES: &[&str] = &[
    "yeah",
    "yes",
    "no",
    "okay",
    "ok",
    "uh",
    "um",
    "hmm",
    "hm",
    "mhm",
    "uh-huh",
    "sure",
    "right",
    "alright",
    "yep",
    "nope",
    "hey",
    "hi",
    "hello",
    "bye",
    "goodbye",
    "thanks",
    "thank you",
    "cool",
    "nice",
    "great",
    "good",
    "fine",
    "amen",
    "what",
    "huh",
    "oh",
    "ah",
];

/// Check if content is meaningful enough to store in long-term memory.
/// Returns true if the content should be stored, false if it should be skipped.
pub fn is_content_worth_storing(content: &str) -> bool {
    let trimmed = content.trim();

    // Skip empty content
    if trimmed.is_empty() {
        return false;
    }

    // Skip very short content
    if trimmed.len() < MIN_CHARS_FOR_STORAGE {
        return false;
    }

    // Count words (split on whitespace)
    let word_count = trimmed.split_whitespace().count();
    if word_count < MIN_WORDS_FOR_STORAGE {
        return false;
    }

    // Check if it's just a common filler phrase
    let lower = trimmed.to_lowercase();
    for phrase in SKIP_PHRASES {
        // Exact match or phrase with punctuation
        if lower == *phrase
            || lower == format!("{}.", phrase)
            || lower == format!("{}!", phrase)
            || lower == format!("{}?", phrase)
        {
            return false;
        }
    }

    // Check if content is mostly filler words (> 75% filler)
    let filler_count = trimmed
        .split_whitespace()
        .filter(|word| {
            let w = word.to_lowercase();
            let clean = w.trim_matches(|c: char| !c.is_alphabetic());
            SKIP_PHRASES.contains(&clean)
        })
        .count();

    !(word_count > 0 && (filler_count as f32 / word_count as f32) > 0.75)
}

/// Format memory context for inclusion in a prompt
pub fn format_memory_context(memories: &[MemoryMessage]) -> String {
    if memories.is_empty() {
        return String::new();
    }

    let mut result = String::new();
    for memory in memories {
        let speaker = if memory.is_bot { "You" } else { "User" };
        let timestamp = chrono::DateTime::from_timestamp(memory.timestamp, 0)
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "unknown".to_string());
        result.push_str(&format!(
            "[{}] {}: {}\n",
            timestamp, speaker, memory.content
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use embeddb::BoxFuture;

    const TEA: &str = "Green tea is what I drink in the morning";
    const LOST: &str = "My doctor called about the r\u{e9}sults";

    /// Embeds, then panics with the words it was given when they are being written.
    struct PanicsWhileWriting;

    impl Embedder for PanicsWhileWriting {
        fn provider(&self) -> &str {
            panic!("{LOST}")
        }
        fn model(&self) -> &str {
            "test"
        }
        fn dim(&self) -> usize {
            2
        }
        fn embed<'a>(
            &'a self,
            texts: &'a [String],
        ) -> BoxFuture<'a, embeddb::Result<Vec<Vec<f32>>>> {
            Box::pin(async { Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect()) })
        }
    }

    fn opened() -> (tempfile::TempDir, MemoryManager) {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryManager::new(dir.path().to_path_buf(), None);
        // Keeps the store from loading its embedding model.
        memory.shutdown();
        (dir, memory)
    }

    fn recalled(memory: &MemoryManager, words: &str) -> Vec<String> {
        let hits = memory.query_context("owner", words, 5).unwrap();
        hits.into_iter().map(|m| m.content).collect()
    }

    fn tells_the_place_only(e: &str) {
        assert!(e.starts_with("A memory request panicked at "), "{e}");
        assert!(e.contains("memory.rs:"), "{e}");
        assert!(!e.contains("doctor"), "{e}");
    }

    #[test]
    fn a_panic_costs_one_request() {
        let (_dir, memory) = opened();
        memory.store_message("owner", TEA, false).unwrap();
        let cut = LOST.find('\u{e9}').unwrap() + 1;
        let e = memory.call(move |_| Ok(LOST[..cut].len())).unwrap_err();
        tells_the_place_only(&e);

        let next = "The parcel comes on Thursday after lunch";
        memory.store_message("owner", next, false).unwrap();
        assert_eq!(recalled(&memory, "parcel Thursday"), [next]);
        assert_eq!(recalled(&memory, "green tea"), [TEA]);
    }

    #[test]
    fn a_store_that_panics_half_way_leaves_nothing() {
        let (dir, memory) = opened();
        memory.store_message("owner", TEA, false).unwrap();
        let e = memory
            .call(|a| {
                let store = a.store()?;
                a.rt.block_on(store.remember("owner", LOST, false, Some(&PanicsWhileWriting)))
                    .map_err(|e| e.to_string())
            })
            .unwrap_err();
        tells_the_place_only(&e);
        assert_eq!(memory.get_total_count(), Ok(1));
        assert!(recalled(&memory, "doctor called").is_empty());

        memory.store_message("owner", LOST, false).unwrap();
        assert_eq!(recalled(&memory, "doctor called"), [LOST]);
        drop(memory);
        let memory = MemoryManager::new(dir.path().to_path_buf(), None);
        assert_eq!(memory.get_total_count(), Ok(2));
    }
}
