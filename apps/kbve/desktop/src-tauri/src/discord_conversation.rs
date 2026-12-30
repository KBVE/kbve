//! Discord Conversation Manager
//!
//! Manages continuous conversation mode for Discord voice channels.
//! Listens for audio from Discord users and processes it through the Onichan pipeline
//! (Whisper transcription → LLM response → TTS playback to Discord).
//!
//! Features:
//! - Per-user audio buffering for parallel handling of multiple speakers
//! - Queued processing: while processing one user, other users' audio is buffered
//! - Only what the owner says to her, and her replies to it, are stored to memory

use crate::caught;
use crate::devops::voice::Speaker;
use crate::discord::DiscordManager;
use crate::managers::transcription::TranscriptionManager;
use crate::memory::{is_content_worth_storing, MemoryManager};
use crate::onichan::OnichanManager;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use log::{debug, error, info, warn};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Minimum audio samples to consider for transcription (~300ms at 16kHz)
/// Lowered from 8000 (0.5s) to 4800 (0.3s) to capture shorter utterances
const MIN_AUDIO_SAMPLES: usize = 4800;

/// One transcription's audio cap (30s at 16kHz, the speech model's window).
const MAX_AUDIO_SAMPLES: usize = 480_000;

/// Quiet after the sidecar's own 0.8s end-of-speech before her turn begins.
const TURN_GAP_MS: u64 = 1200;

/// Per-user audio buffer for parallel handling
#[derive(Debug)]
struct UserAudioBuffer {
    /// Accumulated audio samples (f32, 16kHz mono)
    samples: Vec<f32>,
    /// Sample rate of the audio
    sample_rate: u32,
}

impl UserAudioBuffer {
    fn new(samples: Vec<f32>, sample_rate: u32) -> Self {
        Self {
            samples,
            sample_rate,
        }
    }
}

/// Manages Discord voice conversation mode
pub struct DiscordConversationManager {
    app_handle: AppHandle,
    transcription_manager: Arc<TranscriptionManager>,
    onichan_manager: Arc<OnichanManager>,
    discord_manager: Arc<DiscordManager>,
    memory_manager: Arc<Mutex<Option<Arc<MemoryManager>>>>,
    is_running: Arc<AtomicBool>,
    is_processing: Arc<AtomicBool>,
    /// Timestamp (ms since epoch) when bot last finished speaking - used for cooldown
    last_speech_time: Arc<AtomicU64>,
    worker_handle: Arc<std::sync::Mutex<Option<thread::JoinHandle<()>>>>,
    /// Per-user audio queue for parallel handling
    /// Key: user_id, Value: queued audio buffers
    audio_queue: Arc<Mutex<HashMap<String, Vec<UserAudioBuffer>>>>,
}

/// How often the loop looks for a reply from the master waiting to be spoken.
const OUTBOX_EVERY: Duration = Duration::from_secs(1);

/// Whose voice this is, if Amy may hear it: the owner's, or staff's while that is switched on.
fn speaker_of(owner: &str, user_id: &str, staff_name: Option<String>) -> Option<Speaker> {
    if !owner.is_empty() && owner == user_id {
        return Some(Speaker::Owner);
    }
    staff_name.map(|name| Speaker::Staff {
        discord_id: user_id.to_string(),
        name,
    })
}

fn heard(owner: &str, user_id: &str) -> Option<Speaker> {
    speaker_of(owner, user_id, crate::amy_staff::name_of(user_id))
}

impl DiscordConversationManager {
    pub fn new(
        app_handle: &AppHandle,
        transcription_manager: Arc<TranscriptionManager>,
        onichan_manager: Arc<OnichanManager>,
        discord_manager: Arc<DiscordManager>,
    ) -> Self {
        Self {
            app_handle: app_handle.clone(),
            transcription_manager,
            onichan_manager,
            discord_manager,
            memory_manager: Arc::new(Mutex::new(None)),
            is_running: Arc::new(AtomicBool::new(false)),
            is_processing: Arc::new(AtomicBool::new(false)),
            last_speech_time: Arc::new(AtomicU64::new(0)),
            worker_handle: Arc::new(std::sync::Mutex::new(None)),
            audio_queue: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Set the memory manager for storing transcripts
    pub fn set_memory_manager(&self, manager: Arc<MemoryManager>) {
        *self.memory_manager.lock().unwrap() = Some(manager);
    }

    /// Start Discord conversation mode
    /// This enables listening on the Discord sidecar and starts processing audio
    pub fn start(&self, owner: String) -> Result<(), String> {
        if owner.is_empty() {
            return Err("Discord voice needs the owner's Discord user id".to_string());
        }
        if self.is_running.load(Ordering::Relaxed) {
            debug!("Discord conversation mode already running");
            return Ok(());
        }

        // Enable Onichan mode so process_input will work
        self.onichan_manager.enable();

        // Clear conversation history to start fresh
        self.onichan_manager.clear_discord_history();

        crate::amy_staff::forget();
        VOICES.lock().unwrap().0.clear();

        // Clear any old audio queue
        self.audio_queue.lock().unwrap().clear();

        // Load the transcription model in the background
        self.transcription_manager.initiate_model_load();

        // First, enable listening on the Discord sidecar
        self.discord_manager.enable_listening()?;
        self.discord_manager.set_interrupter(Some(owner.clone()));

        info!("Starting Discord conversation mode");
        self.is_running.store(true, Ordering::Relaxed);

        let voice = self.onichan_manager.clone();
        thread::spawn(move || {
            crate::holding_lines::forget();
            let n = crate::holding_lines::prefill(|t| voice.synthesize_speech(t));
            info!("{} holding lines voiced and kept", n);
        });

        let app_handle = self.app_handle.clone();
        let transcription_manager = self.transcription_manager.clone();
        let onichan_manager = self.onichan_manager.clone();
        let discord_manager = self.discord_manager.clone();
        let memory_manager = self.memory_manager.clone();
        let is_running = self.is_running.clone();
        let is_processing = self.is_processing.clone();
        let last_speech_time = self.last_speech_time.clone();
        let audio_queue = self.audio_queue.clone();

        let handle = thread::spawn(move || {
            if let Err(e) = run_discord_conversation_loop(
                owner,
                app_handle,
                transcription_manager,
                onichan_manager,
                discord_manager,
                memory_manager,
                is_running,
                is_processing,
                last_speech_time,
                audio_queue,
            ) {
                error!("Discord conversation loop error: {}", e);
            }
        });

        *self.worker_handle.lock().unwrap() = Some(handle);

        // Emit state change
        let _ = self
            .app_handle
            .emit("discord-conversation-state", "listening");

        Ok(())
    }

    /// Stop Discord conversation mode
    pub fn stop(&self) {
        if !self.is_running.load(Ordering::Relaxed) {
            return;
        }

        info!("Stopping Discord conversation mode");
        self.is_running.store(false, Ordering::Relaxed);
        self.discord_manager.set_interrupter(None);

        // Disable Onichan mode
        self.onichan_manager.disable();

        // Disable listening on the Discord sidecar
        let _ = self.discord_manager.disable_listening();

        // Wait for worker to finish (with timeout)
        if let Some(handle) = self.worker_handle.lock().unwrap().take() {
            let _ = handle.join();
        }
        self.onichan_manager.clear_discord_history();
        crate::devops::voice::forget_staff(None);

        let _ = self
            .app_handle
            .emit("discord-conversation-state", "stopped");
    }

    /// Check if conversation mode is running
    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::Relaxed)
    }

    /// Check if currently processing
    pub fn is_processing(&self) -> bool {
        self.is_processing.load(Ordering::Relaxed)
    }
}

impl Drop for DiscordConversationManager {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Transcription result from parallel processing
#[derive(Debug)]
struct TranscriptionResult {
    user_id: String,
    text: String,
}

/// Main conversation loop that processes Discord audio with parallel user handling
///
/// Architecture for parallel processing:
/// 1. Audio events are received and decoded immediately
/// 2. Transcription runs in parallel using tokio::spawn_blocking (CPU-bound)
/// 3. LLM responses are generated sequentially (one at a time)
/// 4. TTS playback is sequential (Discord can only play one audio at a time)
/// 5. Only what the owner says to her, and her replies to it, are stored to memory
#[allow(clippy::too_many_arguments)]
fn run_discord_conversation_loop(
    owner: String,
    app_handle: AppHandle,
    transcription_manager: Arc<TranscriptionManager>,
    onichan_manager: Arc<OnichanManager>,
    discord_manager: Arc<DiscordManager>,
    memory_manager: Arc<Mutex<Option<Arc<MemoryManager>>>>,
    is_running: Arc<AtomicBool>,
    is_processing: Arc<AtomicBool>,
    last_speech_time: Arc<AtomicU64>,
    audio_queue: Arc<Mutex<HashMap<String, Vec<UserAudioBuffer>>>>,
) -> Result<(), String> {
    // Create a tokio runtime for async operations
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(|e| format!("Failed to create tokio runtime: {}", e))?;

    rt.block_on(async {
        run_discord_conversation_loop_async(
            owner,
            app_handle,
            transcription_manager,
            onichan_manager,
            discord_manager,
            memory_manager,
            is_running,
            is_processing,
            last_speech_time,
            audio_queue,
        )
        .await
    })
}

/// Async version of the conversation loop using tokio for parallel transcription
#[allow(clippy::too_many_arguments)]
async fn run_discord_conversation_loop_async(
    owner: String,
    app_handle: AppHandle,
    transcription_manager: Arc<TranscriptionManager>,
    onichan_manager: Arc<OnichanManager>,
    discord_manager: Arc<DiscordManager>,
    memory_manager: Arc<Mutex<Option<Arc<MemoryManager>>>>,
    is_running: Arc<AtomicBool>,
    is_processing: Arc<AtomicBool>,
    last_speech_time: Arc<AtomicU64>,
    audio_queue: Arc<Mutex<HashMap<String, Vec<UserAudioBuffer>>>>,
) -> Result<(), String> {
    use crate::discord::SidecarResponse;
    use tokio::sync::mpsc;

    info!("Discord conversation loop started with parallel audio handling (tokio)");

    // Channel for transcription results - transcriptions happen in parallel,
    // but LLM responses are generated one at a time
    let (transcription_tx, mut transcription_rx) = mpsc::channel::<TranscriptionResult>(32);

    // Track active transcription tasks per user
    let active_transcriptions: Arc<Mutex<std::collections::HashSet<String>>> =
        Arc::new(Mutex::new(std::collections::HashSet::new()));

    // Unbounded channel for audio events - prevents drops when main loop is busy
    let (audio_event_tx, mut audio_event_rx) = mpsc::unbounded_channel::<(String, Vec<f32>, u32)>();

    // Spawn dedicated audio receiver task that continuously drains events from sidecar
    // This ensures we never miss audio even when the main loop is busy with transcription/LLM
    let dm = discord_manager.clone();
    let running_clone = is_running.clone();
    let app_clone = app_handle.clone();
    let listening_for = owner.clone();
    tokio::spawn(async move {
        let owner = listening_for;
        info!("Audio receiver task started");
        while running_clone.load(Ordering::Relaxed) {
            // Drain ALL available events each iteration (not just one)
            loop {
                match dm.recv_event_timeout(Duration::from_millis(5)) {
                    Some(SidecarResponse::UserAudio { user_id, .. })
                        if heard(&owner, &user_id).is_none() =>
                    {
                        debug!("Ignoring voice from {}: not one Amy hears", user_id);
                    }
                    Some(SidecarResponse::UserAudio {
                        user_id,
                        audio_base64,
                        sample_rate,
                    }) => {
                        VOICES.lock().unwrap().sound(&user_id, now_ms());
                        // Decode and forward to main loop via channel
                        match decode_audio(&audio_base64, sample_rate) {
                            Ok(samples) => {
                                if audio_event_tx
                                    .send((user_id, samples, sample_rate))
                                    .is_err()
                                {
                                    // Channel closed, main loop stopped
                                    break;
                                }
                            }
                            Err(e) => {
                                warn!("Failed to decode audio: {}", e);
                            }
                        }
                    }
                    Some(SidecarResponse::UserStartedSpeaking { user_id }) => {
                        debug!("User {} started speaking", user_id);
                        if user_id != owner {
                            crate::amy_staff::look_up(&app_clone, &user_id);
                        }
                        if heard(&owner, &user_id).is_some() {
                            VOICES.lock().unwrap().began(&user_id, now_ms());
                        }
                        let _ = app_clone.emit(
                            "discord-user-speaking",
                            serde_json::json!({ "user_id": user_id, "speaking": true }),
                        );
                    }
                    Some(SidecarResponse::UserStoppedSpeaking { user_id }) => {
                        debug!("User {} stopped speaking", user_id);
                        VOICES.lock().unwrap().ended(&user_id, now_ms());
                        let _ = app_clone.emit(
                            "discord-user-speaking",
                            serde_json::json!({ "user_id": user_id, "speaking": false }),
                        );
                    }
                    Some(_) => {}  // Ignore other events
                    None => break, // No more events available
                }
            }
            // Small sleep to prevent busy-loop when no events
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        info!("Audio receiver task stopped");
    });

    let mut last_outbox_check = std::time::Instant::now();
    let mut turns: HashMap<String, String> = HashMap::new();
    while is_running.load(Ordering::Relaxed) {
        // Check if we're in a voice channel
        let status = discord_manager.status();
        if !status.in_voice {
            debug!("Not in voice channel, waiting...");
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }

        // Non-blocking check for transcription results
        while let Ok(result) = transcription_rx.try_recv() {
            // Remove from active transcriptions
            {
                let mut active = active_transcriptions.lock().unwrap();
                active.remove(&result.user_id);
            }

            join_turn(turns.entry(result.user_id).or_default(), &result.text);
        }

        // Drain all buffered audio from the receiver task
        // This processes ALL audio that arrived while we were busy, preventing drops
        while let Ok((user_id, samples, sample_rate)) = audio_event_rx.try_recv() {
            // Queue the audio for this user
            let mut queue = audio_queue.lock().unwrap();
            let buffer = UserAudioBuffer::new(samples, sample_rate);
            queue.entry(user_id.clone()).or_default().push(buffer);
            debug!(
                "Queued audio for user {} ({} users in queue)",
                user_id,
                queue.len()
            );
        }

        // Spawn parallel transcription tasks for users with queued audio
        // (only if not already being transcribed)
        {
            let users_to_transcribe: Vec<(String, Vec<UserAudioBuffer>)> = {
                let mut queue = audio_queue.lock().unwrap();
                let active = active_transcriptions.lock().unwrap();

                let mut to_process = Vec::new();
                let users: Vec<String> = queue.keys().cloned().collect();

                for user_id in users {
                    if !active.contains(&user_id) {
                        if let Some(buffers) = queue.remove(&user_id) {
                            to_process.push((user_id, buffers));
                        }
                    }
                }
                to_process
            };

            for (user_id, buffers) in users_to_transcribe {
                // Mark as actively transcribing
                {
                    let mut active = active_transcriptions.lock().unwrap();
                    active.insert(user_id.clone());
                }

                // Merge buffers for this user
                let sample_rate = buffers.first().map(|b| b.sample_rate).unwrap_or(16000);
                let mut merged_samples = Vec::new();
                for buffer in buffers {
                    merged_samples.extend(buffer.samples);
                }

                // Chunk long audio to keep transcription fast
                // Only use the last MAX_AUDIO_SAMPLES if audio is too long
                let samples_to_transcribe = if merged_samples.len() > MAX_AUDIO_SAMPLES {
                    info!(
                        "Audio from user {} is {:.2}s, chunking to last {:.2}s",
                        user_id,
                        merged_samples.len() as f32 / sample_rate as f32,
                        MAX_AUDIO_SAMPLES as f32 / sample_rate as f32
                    );
                    // Take the last chunk (most recent speech)
                    merged_samples[merged_samples.len() - MAX_AUDIO_SAMPLES..].to_vec()
                } else {
                    merged_samples
                };

                info!(
                    "Starting parallel transcription for user {} ({:.2}s of audio)",
                    user_id,
                    samples_to_transcribe.len() as f32 / sample_rate as f32
                );

                // Spawn transcription task
                let tx = transcription_tx.clone();
                let tm = transcription_manager.clone();
                let uid = user_id.clone();
                let app = app_handle.clone();

                // Clone active_transcriptions for the spawned task to clean up on completion/error
                let active_transcriptions_clone = active_transcriptions.clone();

                tokio::spawn(async move {
                    let _ = app.emit("discord-conversation-state", "transcribing");

                    // Run transcription in blocking task (CPU-bound)
                    let transcription_result =
                        tokio::task::spawn_blocking(move || tm.transcribe(samples_to_transcribe))
                            .await;

                    match transcription_result {
                        Ok(Ok(text)) => {
                            if !text.trim().is_empty() {
                                debug!("Transcribed {} bytes for user {}", text.len(), uid);
                                let _ = tx
                                    .send(TranscriptionResult {
                                        user_id: uid.clone(),
                                        text,
                                    })
                                    .await;
                            } else {
                                debug!("Empty transcription for user {}", uid);
                            }
                        }
                        Ok(Err(e)) => {
                            error!("Transcription failed for user {}: {}", uid, e);
                        }
                        // The panic's message can quote what was said.
                        Err(_) => {
                            error!("Transcription task panicked for user {}", uid);
                        }
                    }

                    // Always remove user from active_transcriptions when done (success or failure)
                    // This ensures the user isn't blocked from future transcriptions
                    {
                        let mut active = active_transcriptions_clone.lock().unwrap();
                        active.remove(&uid);
                    }
                });
            }
        }

        let finished: Vec<String> = {
            let queue = audio_queue.lock().unwrap();
            let active = active_transcriptions.lock().unwrap();
            turns
                .keys()
                .filter(|u| {
                    let (voice_at, talking) = VOICES.lock().unwrap().of(u);
                    turn_over(
                        now_ms(),
                        voice_at,
                        talking,
                        active.contains(*u) || queue.contains_key(*u),
                    )
                })
                .cloned()
                .collect()
        };
        for user_id in finished {
            let Some(text) = turns.remove(&user_id) else {
                continue;
            };
            let Some(speaker) = heard(&owner, &user_id) else {
                continue;
            };
            is_processing.store(true, Ordering::Relaxed);
            let result = TranscriptionResult { user_id, text };
            let answered = caught::future(
                "Answer",
                process_transcription_result(
                    &app_handle,
                    &onichan_manager,
                    &discord_manager,
                    &memory_manager,
                    &last_speech_time,
                    &speaker,
                    &result,
                ),
            )
            .await;
            if let Err(e) = answered.and_then(|r| r) {
                error!(
                    "Failed to process transcription from {}: {}",
                    result.user_id, e
                );
            }
            is_processing.store(false, Ordering::Relaxed);
        }

        if turns.is_empty()
            && !VOICES.lock().unwrap().anyone()
            && !is_processing.load(Ordering::Relaxed)
            && last_outbox_check.elapsed() >= OUTBOX_EVERY
        {
            last_outbox_check = std::time::Instant::now();
            crate::devops::voice::forget_idle_staff();
            if let Some(line) = crate::devops::voice::next_from_master() {
                is_processing.store(true, Ordering::Relaxed);
                let _ = app_handle.emit(
                    "discord-bot-speech",
                    serde_json::json!({
                        "kind": "master",
                        "text": line
                            .trim_start_matches("[master]")
                            .trim_start_matches(crate::devops::voice::VERBATIM)
                            .trim(),
                    }),
                );
                let spoken = tokio::task::spawn_blocking(move || {
                    match line.strip_prefix(crate::devops::voice::VERBATIM) {
                        Some(text) => Ok(text.trim().to_string()),
                        None => ask_voice(&Speaker::Relay, &line),
                    }
                })
                .await
                .map_err(|_| "the voice layer panicked".to_string())
                .and_then(|r| r)
                .and_then(|reply| {
                    caught::run("Relay", || {
                        speak(
                            &app_handle,
                            &onichan_manager,
                            &discord_manager,
                            &last_speech_time,
                            "relay",
                            &reply,
                        )
                    })
                    .and_then(|r| r)
                });
                if let Err(e) = spoken {
                    warn!("master's reply not spoken: {}", e);
                }
                is_processing.store(false, Ordering::Relaxed);
            }
        }

        // Small yield to prevent busy-looping
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    info!("Discord conversation loop stopped");
    Ok(())
}

/// Her names as transcripts spell them; a split one comes before its first word alone.
const WAKE_NAMES: &[&[&str]] = &[
    &["oni", "chan"],
    &["omni", "chan"],
    &["onichan"],
    &["oni"],
    &["omni"],
    &["amy"],
    &["amyy"],
    &["aimee"],
    &["amie"],
];

/// Parakeet's spelling of "Amy" in the owner's turns. Real words too, so a greeting is no proof.
const WAKE_MISHEARINGS: &[&[&str]] = &[&["a", "b"]];

/// Said to someone: her name straight after one of these is a call.
const GREETINGS: &[&[&str]] = &[
    &["hey"],
    &["hi"],
    &["hello"],
    &["good", "morning"],
    &["good", "afternoon"],
    &["good", "evening"],
    &["good", "night"],
    &["thanks"],
    &["thank", "you"],
    &["bye"],
    &["goodbye"],
    &["that's", "it"],
    &["that's", "all"],
    &["stop", "listening"],
];

const FILLERS: &[&str] = &[
    "okay", "ok", "so", "um", "uh", "uhm", "hmm", "well", "alright", "right", "now", "wait",
    "please", "actually", "also", "just",
];

/// Orders she takes straight after her name. A verb is here only when its past tense
/// differs: "Amy put it back" may be a report, "Amy start it" cannot.
const ORDERS: &[&str] = &[
    "add",
    "approve",
    "ask",
    "assign",
    "bring",
    "bump",
    "call",
    "cancel",
    "change",
    "check",
    "clean",
    "close",
    "continue",
    "count",
    "create",
    "deploy",
    "describe",
    "disable",
    "do",
    "enable",
    "explain",
    "file",
    "find",
    "finish",
    "fix",
    "forget",
    "get",
    "give",
    "go",
    "have",
    "help",
    "hold",
    "join",
    "keep",
    "kill",
    "launch",
    "leave",
    "list",
    "look",
    "make",
    "merge",
    "move",
    "mute",
    "notify",
    "open",
    "pause",
    "play",
    "pull",
    "rebase",
    "release",
    "remind",
    "remove",
    "rename",
    "repeat",
    "rerun",
    "restart",
    "resume",
    "retry",
    "review",
    "run",
    "say",
    "search",
    "see",
    "send",
    "show",
    "skip",
    "spawn",
    "start",
    "status",
    "stop",
    "summarize",
    "switch",
    "take",
    "tell",
    "try",
    "turn",
    "update",
    "wake",
    "watch",
    "write",
];

/// After her name, these speak to her whatever follows.
const TO_HER: &[&str] = &[
    "any", "anyone", "anything", "are", "aren't", "don't", "haven't", "hello", "how's", "i", "i'd",
    "i'll", "i'm", "i've", "let's", "sorry", "thank", "thanks", "we", "we'll", "we're", "we've",
    "were", "what's", "when's", "where's", "you", "you'll", "you're", "you've",
];

/// "Amy can you" asks her and "Amy can be slow" does not: a subject has to follow.
const MODALS: &[&str] = &[
    "can",
    "can't",
    "could",
    "couldn't",
    "will",
    "won't",
    "would",
    "wouldn't",
    "should",
    "shouldn't",
    "may",
    "might",
    "must",
];

/// These agree with "Amy" as well, so "Amy is the problem" and "Amy is the build green" start alike.
const SINGULAR: &[&str] = &[
    "is", "isn't", "was", "wasn't", "has", "hasn't", "does", "doesn't", "did", "didn't", "had",
];

const PRONOUNS: &[&str] = &["i", "we", "he", "she", "they"];

const SUBJECTS: &[&str] = &[
    "you",
    "it",
    "the",
    "this",
    "that",
    "these",
    "those",
    "there",
    "a",
    "an",
    "my",
    "our",
    "your",
    "his",
    "her",
    "their",
    "any",
    "anyone",
    "anything",
    "everyone",
    "everything",
    "someone",
    "all",
];

/// What is said of her, or of a thing of hers: "Amy keeps failing", "Amy deploy failed".
const ABOUT_HER: &[&str] = &[
    "broke", "crashed", "died", "failed", "froze", "got", "keeps", "knows", "likes", "needs",
    "never", "runs", "said", "says", "seems", "sounds", "stopped", "still", "thinks", "told",
    "wants", "went", "works",
];

const TAGS: &[&str] = &["right", "huh", "yeah", "no", "eh"];

/// How long after she asks something the answer needs no name; any other turn needs one.
const CONVERSATION_MS: u64 = 20_000;

/// How long her answer may take before a holding line fills the wait.
const HOLDING_AFTER: Duration = Duration::from_millis(1500);

const CLOSINGS: &[&str] = &[
    "thanks amy",
    "thank you amy",
    "thats all",
    "thats it amy",
    "bye amy",
    "goodbye amy",
    "stop listening",
];

static LAST_EXCHANGE: AtomicU64 = AtomicU64::new(0);
/// The speaker she last asked something; only they may answer without her name.
static PARTNER: Mutex<String> = Mutex::new(String::new());
static VOICES: Mutex<Voices> = Mutex::new(Voices(std::collections::BTreeMap::new()));

/// Each heard speaker's last sound (ms) and whether they are talking now.
struct Voices(std::collections::BTreeMap<String, (u64, bool)>);

impl Voices {
    fn began(&mut self, user_id: &str, now: u64) {
        self.0.insert(user_id.to_string(), (now, true));
    }

    fn sound(&mut self, user_id: &str, now: u64) {
        self.0.entry(user_id.to_string()).or_default().0 = now;
    }

    fn ended(&mut self, user_id: &str, now: u64) {
        if let Some(v) = self.0.get_mut(user_id) {
            *v = (now, false);
        }
    }

    fn of(&self, user_id: &str) -> (u64, bool) {
        self.0.get(user_id).copied().unwrap_or_default()
    }

    fn anyone(&self) -> bool {
        self.0.values().any(|v| v.1)
    }
}

/// A turn is over once its speaker has been quiet for the gap with nothing left to transcribe.
fn turn_over(now: u64, voice_at: u64, talking: bool, transcribing: bool) -> bool {
    !talking && !transcribing && now.saturating_sub(voice_at) >= TURN_GAP_MS
}

fn join_turn(turn: &mut String, piece: &str) {
    let piece = piece.trim();
    if piece.is_empty() {
        return;
    }
    if !turn.is_empty() {
        turn.push(' ');
    }
    turn.push_str(piece);
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn in_conversation(now: u64, last_exchange: u64, partner: bool) -> bool {
    partner && last_exchange > 0 && now.saturating_sub(last_exchange) <= CONVERSATION_MS
}

fn asks(reply: &str) -> bool {
    reply
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | '\u{201d}'))
        .ends_with('?')
}

fn await_answer(user_id: &str) {
    *PARTNER.lock().unwrap() = user_id.to_string();
    LAST_EXCHANGE.store(now_ms(), Ordering::Relaxed);
}

/// "Thanks Amy", "that's all" and the like close the conversation.
fn closes(text: &str) -> bool {
    let plain: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let plain = format!(
        " {} ",
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    CLOSINGS.iter().any(|c| plain.contains(&format!(" {c} ")))
}

/// Why a turn was or was not taken as hers: by name, as the answer to her question, or neither.
fn why_heard(text: &str, now: u64, last_exchange: u64, partner: bool) -> &'static str {
    if addressed(text) {
        "name"
    } else if in_conversation(now, last_exchange, partner) {
        "conversation"
    } else {
        "none"
    }
}

/// Whether a turn goes to memory: only the owner's, and only when it was said to her.
fn keeps_words(speaker: &Speaker, why: &str) -> bool {
    *speaker == Speaker::Owner && why != "none"
}

struct Sentence {
    /// Lowercase.
    words: Vec<String>,
    /// The transcript ends it with "?".
    asked: bool,
    /// Where the words after its last comma start.
    last_comma: Option<usize>,
}

fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn sentences(text: &str) -> Vec<Sentence> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split_inclusive(['.', '?', '!'])
        .map(|s| Sentence {
            words: words_of(s),
            asked: s.ends_with('?'),
            last_comma: s.rfind(',').map(|at| words_of(&s[..at]).len()),
        })
        .filter(|s| !s.words.is_empty())
        .collect()
}

fn is_in(word: &str, list: &[&str]) -> bool {
    list.contains(&word)
}

fn after<'a>(words: &'a [String], phrases: &[&[&str]]) -> Option<&'a [String]> {
    phrases
        .iter()
        .find(|p| words.len() >= p.len() && p.iter().zip(words).all(|(a, b)| a == b))
        .map(|p| &words[p.len()..])
}

/// Her name opens a sentence or follows a greeting there, and what comes next speaks to her; or
/// it ends one. In doubt she stays silent, so a comma the transcript drops may only cost a wake.
fn addressed(text: &str) -> bool {
    let said = sentences(text);
    (0..said.len()).any(|i| calls_her(&said[i..], i == 0) || ends_with_her(&said[i]))
}

/// The words after any greetings and fillers, and whether there was a greeting.
fn past_opening(mut words: &[String]) -> (&[String], bool) {
    let mut greeted = false;
    loop {
        if let Some(rest) = after(words, GREETINGS) {
            (words, greeted) = (rest, true);
        } else if words.first().is_some_and(|w| is_in(w, FILLERS)) {
            words = &words[1..];
        } else {
            return (words, greeted);
        }
    }
}

fn calls_her(said: &[Sentence], opens_turn: bool) -> bool {
    let (words, greeted) = past_opening(&said[0].words);
    let (rest, by_name) = match (after(words, WAKE_NAMES), after(words, WAKE_MISHEARINGS)) {
        (Some(rest), _) => (rest, true),
        (None, Some(rest)) => (rest, false),
        (None, None) => return false,
    };
    let greeted = greeted && by_name;
    if !rest.is_empty() {
        return speaks_to_her(rest, said[0].asked) || (greeted && !reports_on_her(rest));
    }
    // "Who broke it? Amy." answers someone else; a lone name calls her only as the whole turn.
    greeted
        || (opens_turn
            && said
                .get(1)
                .map_or(by_name, |next| speaks_to_her(&next.words, next.asked)))
}

/// "What broke, Amy?" calls her; without the comma it may be "Did you ask Amy?".
fn ends_with_her(said: &Sentence) -> bool {
    let Some(at) = said.last_comma else {
        return false;
    };
    let (before, _) = past_opening(&said.words[..at]);
    after(&said.words[at..], WAKE_NAMES).is_some_and(|rest| rest.is_empty())
        && !before.is_empty()
        && speaks_to_her(before, said.asked)
}

/// Whether the words after her name are said to her, told by the grammar alone.
fn speaks_to_her(words: &[String], asked: bool) -> bool {
    let skip = words.iter().take_while(|w| is_in(w, FILLERS)).count();
    if words[..skip].iter().any(|w| is_in(w, &["please", "wait"])) {
        return true;
    }
    let said = &words[skip..];
    let words: Vec<&str> = said.iter().map(String::as_str).collect();
    let Some(&first) = words.first() else {
        return true;
    };
    let next = words.get(1).copied().unwrap_or_default();
    let subject = is_in(next, PRONOUNS) || is_in(next, SUBJECTS);
    // The transcript's "?" settles what the words leave open, but not "Amy is the slow one, right?"
    let question = asked && !words.last().is_some_and(|w| is_in(w, TAGS));
    match first {
        "and" => words == ["and", "you"],
        "let" | "read" => is_in(next, &["me", "us"]),
        "what" | "how" | "why" => !is_in(next, &["", "a", "an", "she"]) || question,
        "when" | "where" => is_in(next, MODALS) || is_in(next, SINGULAR) || question,
        "who" | "who's" | "which" => question,
        w if is_in(w, MODALS) => subject,
        w if is_in(w, SINGULAR) => {
            is_in(next, PRONOUNS)
                || matches!((w, next), ("is" | "was", "it") | ("did" | "didn't", "you"))
                || (question && subject)
        }
        // "Amy status is wrong", "Amy release will be late": a noun, and about her.
        w if is_in(w, ORDERS) => {
            let noun = [MODALS, SINGULAR, ABOUT_HER].iter().any(|l| is_in(next, l));
            !noun || speaks_to_her(&said[1..], asked)
        }
        w => is_in(w, TO_HER),
    }
}

fn reports_on_her(words: &[String]) -> bool {
    let first = words[0].as_str();
    is_in(first, &["and", "or", "who", "which"])
        || [MODALS, SINGULAR, ABOUT_HER]
            .iter()
            .any(|l| is_in(first, l))
}

fn ask_voice(speaker: &Speaker, said: &str) -> Result<String, String> {
    caught::run("Voice layer", || crate::devops::voice::ask(speaker, said)).and_then(|r| r)
}

/// Process a transcription result: check wake word, generate LLM response, play TTS
async fn process_transcription_result(
    app_handle: &AppHandle,
    onichan_manager: &OnichanManager,
    discord_manager: &DiscordManager,
    memory_manager: &Arc<Mutex<Option<Arc<MemoryManager>>>>,
    last_speech_time: &Arc<AtomicU64>,
    speaker: &Speaker,
    result: &TranscriptionResult,
) -> Result<(), String> {
    let text = &result.text;
    let user_id = &result.user_id;

    let partner = *PARTNER.lock().unwrap() == *user_id;
    let why = why_heard(
        text,
        now_ms(),
        LAST_EXCHANGE.load(Ordering::Relaxed),
        partner,
    );
    let has_wake_word = why != "none";

    if keeps_words(speaker, why) && is_content_worth_storing(text) {
        if let Some(mm) = memory_manager.lock().unwrap().as_ref() {
            if let Err(e) = mm.store_message(user_id, text, false) {
                warn!("Failed to store user message to memory: {}", e);
            } else {
                debug!("Stored transcript to memory for user {}", user_id);
            }
        }
    } else {
        debug!("Not kept in memory: short, filler, not the owner's, or not said to her");
    }

    let _ = app_handle.emit(
        "discord-user-speech",
        serde_json::json!({
            "user_id": user_id,
            "text": text,
            "skipped": !has_wake_word,
            "why": why,
        }),
    );

    if !has_wake_word {
        info!(
            "No wake word detected from user {}, skipping response",
            user_id
        );
        return Ok(());
    }

    if closes(text) {
        LAST_EXCHANGE.store(0, Ordering::Relaxed);
        crate::devops::voice::forget_staff(Some(user_id));
        return speak(
            app_handle,
            onichan_manager,
            discord_manager,
            last_speech_time,
            "reply",
            "Anytime.",
        );
    }
    LAST_EXCHANGE.store(0, Ordering::Relaxed);

    let _ = app_handle.emit("discord-conversation-state", "thinking");

    // Spoken DevOps queries short-circuit the LLM; the voice layer answers the rest, Onichan
    // when it cannot.
    let (response, kind) = if let Some(command) = crate::voice_commands::parse(text) {
        (crate::voice_commands::execute(command), "command")
    } else {
        let (said, who) = (text.to_string(), speaker.clone());
        let mut thinking = tokio::task::spawn_blocking(move || ask_voice(&who, &said));
        let answered = match tokio::time::timeout(HOLDING_AFTER, &mut thinking).await {
            Ok(quick) => quick,
            Err(_) => {
                if let Err(e) = speak(
                    app_handle,
                    onichan_manager,
                    discord_manager,
                    last_speech_time,
                    "holding",
                    crate::holding_lines::for_request(text),
                ) {
                    debug!("holding line not spoken: {}", e);
                }
                let _ = app_handle.emit("discord-conversation-state", "thinking");
                thinking.await
            }
        };
        let answered = answered.map_err(|_| "the voice layer panicked".to_string());
        match answered.and_then(|r| r) {
            Ok(reply) if !reply.is_empty() => (reply, "reply"),
            other if *speaker != Speaker::Owner => {
                if let Err(e) = other {
                    warn!("voice layer unavailable for staff: {}", e);
                }
                ("Sorry, I can't answer that just now.".to_string(), "reply")
            }
            other => {
                if let Err(e) = other {
                    warn!("voice layer unavailable, Onichan answers: {}", e);
                }
                (
                    onichan_manager
                        .process_input_from(user_id, text.to_string())
                        .await?,
                    "onichan",
                )
            }
        }
    };

    info!(
        "Answer for {} ({}): {} bytes",
        user_id,
        kind,
        response.len()
    );

    // Store bot response to memory (if meaningful)
    if keeps_words(speaker, why) && is_content_worth_storing(&response) {
        if let Some(mm) = memory_manager.lock().unwrap().as_ref() {
            if let Err(e) = mm.store_message(user_id, &response, true) {
                warn!("Failed to store bot response to memory: {}", e);
            }
        }
    }

    speak(
        app_handle,
        onichan_manager,
        discord_manager,
        last_speech_time,
        kind,
        &response,
    )?;
    if asks(&response) {
        await_answer(user_id);
    }
    Ok(())
}

/// Says `text` in the voice channel and starts the cooldown that keeps the bot from
/// hearing itself. Synthesis and playback block, so they run off the async workers.
/// `kind` says what the line is for the feed: holding, reply, command, onichan or relay.
fn speak(
    app_handle: &AppHandle,
    onichan_manager: &OnichanManager,
    discord_manager: &DiscordManager,
    last_speech_time: &AtomicU64,
    kind: &str,
    text: &str,
) -> Result<(), String> {
    let heard = crate::devops::voice::speakable(text);
    let text = heard.as_str();
    let _ = app_handle.emit(
        "discord-bot-speech",
        serde_json::json!({ "kind": kind, "text": text }),
    );
    let _ = app_handle.emit("discord-conversation-state", "speaking");
    tokio::task::block_in_place(|| {
        let (tts_base64, tts_sample_rate) =
            crate::holding_lines::audio(text, |t| onichan_manager.synthesize_speech(t))?;
        discord_manager.play_audio(&tts_base64, tts_sample_rate)
    })?;
    if discord_manager.was_interrupted() {
        let _ = app_handle.emit(
            "discord-bot-interrupted",
            serde_json::json!({ "kind": kind }),
        );
    }

    last_speech_time.store(now_ms(), Ordering::Relaxed);
    info!("Bot finished speaking");

    let _ = app_handle.emit("discord-conversation-state", "listening");

    Ok(())
}

/// Decode base64 audio into f32 samples
fn decode_audio(audio_base64: &str, sample_rate: u32) -> Result<Vec<f32>, String> {
    let audio_bytes = BASE64
        .decode(audio_base64)
        .map_err(|e| format!("Failed to decode audio: {}", e))?;

    let samples: Vec<f32> = audio_bytes
        .chunks(4)
        .filter_map(|chunk| {
            if chunk.len() == 4 {
                Some(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            } else {
                None
            }
        })
        .collect();

    if samples.len() < MIN_AUDIO_SAMPLES {
        return Err(format!(
            "Audio too short: {} samples (min {})",
            samples.len(),
            MIN_AUDIO_SAMPLES
        ));
    }

    // Resample to 16kHz if needed
    let samples_16k = if sample_rate != 16000 {
        resample(&samples, sample_rate, 16000)
    } else {
        samples
    };

    Ok(samples_16k)
}

/// Simple linear resampling
fn resample(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate {
        return samples.to_vec();
    }

    let ratio = from_rate as f64 / to_rate as f64;
    let new_len = (samples.len() as f64 / ratio) as usize;

    (0..new_len)
        .map(|i| {
            let src_idx = (i as f64 * ratio) as usize;
            samples.get(src_idx).copied().unwrap_or(0.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        addressed, asks, closes, in_conversation, join_turn, turn_over, why_heard, CONVERSATION_MS,
        TURN_GAP_MS,
    };

    #[test]
    fn a_pause_mid_thought_does_not_end_the_turn() {
        let spoke = 1_000_000;
        assert!(!turn_over(spoke + 500, spoke, false, false));
        assert!(!turn_over(spoke + TURN_GAP_MS, spoke, true, false));
        assert!(!turn_over(spoke + TURN_GAP_MS, spoke, false, true));
        assert!(turn_over(spoke + TURN_GAP_MS, spoke, false, false));
    }

    #[test]
    fn one_speaker_stopping_does_not_end_another() {
        let mut v = Voices(Default::default());
        v.began("a", 10);
        v.began("b", 20);
        v.ended("a", 30);
        assert_eq!((v.of("a"), v.of("b")), ((30, false), (20, true)));
        assert!(v.anyone());
        v.sound("b", 40);
        assert_eq!(v.of("b"), (40, true));
        v.ended("b", 50);
        v.ended("stranger", 60);
        assert!(!v.anyone() && !v.0.contains_key("stranger"));
    }

    #[test]
    fn pieces_of_one_turn_are_heard_as_one_sentence() {
        let mut turn = String::new();
        join_turn(&mut turn, " Amy, can you look at ");
        join_turn(&mut turn, "");
        join_turn(&mut turn, "the failed pipeline? ");
        assert_eq!(turn, "Amy, can you look at the failed pipeline?");
    }

    #[test]
    fn only_an_answer_to_her_question_needs_no_name() {
        assert!(asks("Shall I start it? "));
        assert!(!asks("Is it up? Yes, the master is running."));
        let last = 1_000_000;
        assert!(in_conversation(last + CONVERSATION_MS / 2, last, true));
        assert!(in_conversation(last + CONVERSATION_MS, last, true));
        assert!(!in_conversation(last + CONVERSATION_MS + 1, last, true));
        assert!(!in_conversation(last, 0, true));
        assert_eq!(why_heard("Amy, status?", last + 1, 0, false), "name");
        assert_eq!(
            why_heard("and the reviewers?", last + 1, last, true),
            "conversation"
        );
        assert_eq!(why_heard("and the reviewers?", last + 1, 0, true), "none");
    }

    #[test]
    fn the_open_conversation_is_only_with_the_one_she_answered() {
        let last = 1_000_000;
        assert!(!in_conversation(last + 1, last, false));
        assert_eq!(
            why_heard("and the reviewers?", last + 1, last, false),
            "none"
        );
        assert_eq!(why_heard("Amy, and you?", last + 1, last, false), "name");
    }

    #[test]
    fn thanks_closes_the_conversation_but_a_sentence_about_it_does_not() {
        assert!(closes("Thanks, Amy."));
        assert!(closes("Okay, that's all."));
        assert!(closes("thank you amy"));
        assert!(!closes("Amy, thanks for the update, now start two workers"));
        assert!(!closes("is that all the merge requests?"));
    }

    fn wakes(said: &[&str]) {
        for s in said {
            assert!(addressed(s), "should wake her: {s}");
        }
    }

    fn sleeps(said: &[&str]) {
        for s in said {
            assert!(!addressed(s), "should not wake her: {s}");
        }
    }

    #[test]
    fn only_a_whole_name_wakes_her() {
        sleeps(&[
            "Proactive by rejuvenating him whenever you get a chance.",
            "chop the onion, the omnibus is late",
            "Okay, I mean, what's the situation?",
            "chan, look at this",
            "yuki, look at this",
        ]);
    }

    #[test]
    fn her_name_first_or_after_a_greeting_wakes_her() {
        wakes(&[
            "Amy, what broke?",
            "Amy",
            "Hey Amy.",
            "hey Amy the build is red",
            "Okay, so, Amy, start two workers",
            "Amy. Can you look at the build?",
            "Good morning Amy",
            "Thanks, Amy.",
            "That's it, Amy.",
            "The build is red. Amy, can you look?",
        ]);
    }

    #[test]
    fn a_passing_mention_does_not_wake_her() {
        sleeps(&[
            "I asked Amy about it yesterday",
            "the thing with Amy is she hears everything",
            "hey, Amy's here",
            "hey Amy's here",
            "hey Amy is broken again",
            "hey guys Amy can you believe it",
            "Amy and Bob are on call",
            "Amy and the reviewers are slow",
            "Amy status is wrong",
            "Amy put it back",
            "Amy, the bot, is slow",
            "Who broke it? Amy.",
            "Who's slow? Amy. I knew it.",
        ]);
    }

    #[test]
    fn asking_her_is_told_from_talking_about_her_without_commas() {
        for (to_her, about_her) in [
            ("Amy can you", "Amy can be slow"),
            ("Amy will it build", "Amy will break it"),
            ("Amy are the workers up", "Amy is slow today"),
            ("Amy is it up", "Amy is up"),
            ("Amy is the build green?", "Amy is the problem"),
            ("Amy did the tests pass?", "Amy did the tests"),
            ("Amy does the master know?", "Amy does the reviews"),
            ("Amy did you merge it", "Amy did it again"),
            ("Amy start two workers", "Amy starts two workers"),
            ("Amy you did well", "Amy did well"),
            ("Amy when is the release", "Amy when she is slow"),
            ("Amy who is on call?", "Amy who is on call"),
        ] {
            wakes(&[to_her]);
            sleeps(&[about_her]);
        }
        sleeps(&["Amy is the slow one, right?"]);
    }

    #[test]
    fn a_comma_changes_nothing() {
        wakes(&["Amy, can you", "Amy can you"]);
        sleeps(&["Amy, can be slow", "Amy can be slow"]);
    }

    #[test]
    fn mishearings_of_her_name_follow_the_same_rule() {
        wakes(&[
            "Okay, A B. What's the situation with the workers and masters?",
            "A B can you check the build",
            "oni-chan look at this",
            "Aimee, what broke?",
            "hey Amie",
        ]);
        sleeps(&[
            "Okay, the plan is A B testing. What's the situation?",
            "A B testing is on",
            "hey a b test the page",
            "I told Aimee about it",
        ]);
    }

    #[test]
    fn orders_please_a_final_name_and_a_greeted_mishearing() {
        for (to_her, about_her) in [
            // An order, and the same word told of her.
            ("Amy fix the build", "Amy fixed the build"),
            ("Amy deploy the site", "Amy deploy failed again"),
            ("Amy release the desktop app", "Amy release will be late"),
            ("Amy retry the pipeline", "Amy retried the pipeline"),
            ("Amy rebase that one", "Amy rebased that one"),
            ("Amy watch the pipeline", "Amy watches the pipeline"),
            ("Amy change the voice", "Amy change was reverted"),
            ("Amy continue", "Amy continued"),
            ("Amy join the channel", "Amy joined the channel"),
            ("Amy search the issues", "Amy search is broken"),
            ("Amy wait for the build", "Amy waits for the build"),
            ("Amy stop can you hear me", "Amy set the timer"),
            // "Please" straight after her name.
            ("Amy please fix the build", "Amy fixes the build"),
            ("Amy please reindex the graph", "Amy reindexed the graph"),
            ("Amy, please put it back", "Amy put it back"),
            // Her name at the end, after a comma.
            ("Can you check the build, Amy?", "Can you check with Amy?"),
            (
                "Can you check the build, Amy?",
                "Can you check the build Amy?",
            ),
            ("What broke, Amy?", "What broke Amy?"),
            ("Start two workers, Amy.", "Start two workers for Amy."),
            ("Hey, can you look, Amy?", "Did you ask Amy?"),
            ("Is the build green, Amy?", "Where is Amy?"),
            ("Look at this, oni-chan", "It was the other one, Amy."),
            ("It is red. What broke, Amy?", "Who broke it? Well, Amy."),
            // A mishearing gets no help from a greeting or a comma.
            ("hey Amy", "hey a b"),
            ("thanks Amy", "thanks a b"),
            ("It is late. Good night, Amy", "It is late. Good night, a b"),
            ("hey a b can you check the build", "Did you pick one, a b?"),
        ] {
            wakes(&[to_her]);
            sleeps(&[about_her]);
        }
    }

    #[test]
    fn banter_right_after_an_exchange_is_not_hers() {
        let now = 1_000_000;
        for s in [
            "yeah it does that sometimes",
            "Amy is quick today",
            "did you see the game?",
        ] {
            assert_eq!(why_heard(s, now, 0, true), "none", "{s}");
            assert_eq!(why_heard(s, now, now - 1, false), "none", "{s}");
        }
    }

    use super::{keeps_words, speaker_of, Speaker, Voices};

    const NOW: u64 = 1_000_000;

    #[test]
    fn the_owners_words_that_did_not_wake_her_are_not_kept() {
        for s in [
            "did you see the game last night?",
            "Amy is quick today",
            "let's order the pizza at seven",
        ] {
            let why = why_heard(s, NOW, 0, true);
            assert!(!keeps_words(&Speaker::Owner, why), "{s}");
            let why = why_heard(s, NOW, NOW - 1, false);
            assert!(!keeps_words(&Speaker::Owner, why), "{s}");
        }
    }

    #[test]
    fn the_owners_words_by_name_are_kept() {
        let why = why_heard("Amy, what is at work today?", NOW, 0, false);
        assert!(keeps_words(&Speaker::Owner, why));
    }

    #[test]
    fn the_owners_answer_to_her_question_is_kept() {
        let answer = "the second one please";
        let why = why_heard(answer, NOW, NOW - CONVERSATION_MS, true);
        assert!(keeps_words(&Speaker::Owner, why));
        let late = why_heard(answer, NOW, NOW - CONVERSATION_MS - 1, true);
        assert!(!keeps_words(&Speaker::Owner, late));
    }

    #[test]
    fn staff_words_are_never_kept() {
        let staff = Speaker::Staff {
            discord_id: "999".into(),
            name: "ranger".into(),
        };
        for (s, last) in [
            ("Amy, what is at work today?", 0),
            ("the second one please", NOW - 1),
            ("did you see the game last night?", 0),
        ] {
            assert!(!keeps_words(&staff, why_heard(s, NOW, last, true)), "{s}");
        }
    }

    #[test]
    fn the_owner_is_heard_and_others_only_as_staff() {
        let owner = "184405311681986560";
        assert_eq!(speaker_of(owner, owner, None), Some(Speaker::Owner));
        assert_eq!(speaker_of(owner, "999", None), None);
        assert_eq!(speaker_of("", "", None), None);
        assert_eq!(
            speaker_of(owner, "999", Some("ranger".into())),
            Some(Speaker::Staff {
                discord_id: "999".into(),
                name: "ranger".into()
            })
        );
    }
}
