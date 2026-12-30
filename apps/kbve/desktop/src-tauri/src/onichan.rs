use crate::local_llm::{ChatMessage, LocalLlmManager};
use crate::local_tts::LocalTtsManager;
use crate::memory::{format_memory_context, is_content_worth_storing, MemoryManager};
use crate::settings::get_settings;
use log::{debug, error, info};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, Wry};

/// Mode for Onichan LLM processing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
pub enum OnichanMode {
    Cloud,
    #[default]
    Local,
}

/// Message in the conversation
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ConversationMessage {
    pub role: String, // "user" or "assistant"
    pub content: String,
}

/// Onichan response event
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct OnichanResponse {
    pub text: String,
    pub is_speaking: bool,
}

/// A piece of a local LLM reply, as it is produced.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct OnichanToken {
    pub text: String,
}

/// Onichan state event
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct OnichanState {
    pub status: String, // "idle", "listening", "thinking", "speaking"
    pub message: Option<String>,
    pub mode: OnichanMode,
    pub local_llm_loaded: bool,
    pub local_tts_loaded: bool,
}

/// The short histories an answer may draw on, one per person, so none reaches another's answer.
#[derive(Default)]
struct Histories {
    /// Whoever is at this machine: typed or heard by the microphone.
    local: Vec<ConversationMessage>,
    /// By Discord user id.
    discord: HashMap<String, Vec<ConversationMessage>>,
}

impl Histories {
    fn of(&mut self, user_id: Option<&str>) -> &mut Vec<ConversationMessage> {
        match user_id {
            Some(id) => self.discord.entry(id.to_string()).or_default(),
            None => &mut self.local,
        }
    }
}

/// Manages the Onichan voice assistant feature
pub struct OnichanManager<R: Runtime = Wry> {
    app_handle: AppHandle<R>,
    is_active: Arc<AtomicBool>,
    histories: Arc<Mutex<Histories>>,
    mode: Arc<Mutex<OnichanMode>>,
    llm_manager: Arc<Mutex<Option<Arc<LocalLlmManager>>>>,
    tts_manager: Arc<Mutex<Option<Arc<LocalTtsManager>>>>,
    memory_manager: Arc<Mutex<Option<Arc<MemoryManager>>>>,
}

impl<R: Runtime> OnichanManager<R> {
    pub fn new(app_handle: &AppHandle<R>) -> Self {
        Self {
            app_handle: app_handle.clone(),
            is_active: Arc::new(AtomicBool::new(false)),
            histories: Arc::default(),
            mode: Arc::new(Mutex::new(OnichanMode::Local)),
            llm_manager: Arc::new(Mutex::new(None)),
            tts_manager: Arc::new(Mutex::new(None)),
            memory_manager: Arc::new(Mutex::new(None)),
        }
    }

    /// Set the LLM manager reference for local processing
    pub fn set_llm_manager(&self, manager: Arc<LocalLlmManager>) {
        *self.llm_manager.lock().unwrap() = Some(manager);
    }

    /// Set the TTS manager reference for local TTS
    pub fn set_tts_manager(&self, manager: Arc<LocalTtsManager>) {
        *self.tts_manager.lock().unwrap() = Some(manager);
    }

    /// Set the memory manager reference for long-term memory
    pub fn set_memory_manager(&self, manager: Arc<MemoryManager>) {
        *self.memory_manager.lock().unwrap() = Some(manager);
    }

    fn memory(&self) -> Option<Arc<MemoryManager>> {
        self.memory_manager.lock().unwrap().clone()
    }

    fn tts(&self) -> Option<Arc<LocalTtsManager>> {
        self.tts_manager.lock().unwrap().clone()
    }

    /// Check if local TTS is loaded
    pub fn is_local_tts_loaded(&self) -> bool {
        self.tts_manager
            .lock()
            .unwrap()
            .as_ref()
            .map(|m| m.is_loaded())
            .unwrap_or(false)
    }

    /// Get current mode
    pub fn get_mode(&self) -> OnichanMode {
        *self.mode.lock().unwrap()
    }

    /// Set mode (Cloud or Local)
    pub fn set_mode(&self, mode: OnichanMode) {
        *self.mode.lock().unwrap() = mode;
        info!("Onichan mode set to {:?}", mode);
        self.emit_current_state("idle", None);
    }

    /// Check if local LLM is loaded
    pub fn is_local_llm_loaded(&self) -> bool {
        self.llm_manager
            .lock()
            .unwrap()
            .as_ref()
            .map(|m| m.is_loaded())
            .unwrap_or(false)
    }

    /// Enable Onichan mode
    pub fn enable(&self) {
        self.is_active.store(true, Ordering::Relaxed);
        info!("Onichan mode enabled");
        self.emit_current_state("idle", None);
    }

    /// Disable Onichan mode, which ends local listening and its history
    pub fn disable(&self) {
        self.is_active.store(false, Ordering::Relaxed);
        self.clear_local_history();
        info!("Onichan mode disabled");
    }

    /// Check if Onichan mode is active
    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::Relaxed)
    }

    /// Answers the Discord user `user_id`, remembering the exchange under them.
    pub async fn process_input_from(
        &self,
        user_id: &str,
        user_text: String,
    ) -> Result<String, String> {
        self.answer(Some(user_id), user_text).await
    }

    /// Answers whoever is at this machine and stores nothing: the microphone hears anyone near it.
    pub async fn process_input(&self, user_text: String) -> Result<String, String> {
        self.answer(None, user_text).await
    }

    async fn answer(&self, user_id: Option<&str>, user_text: String) -> Result<String, String> {
        // Auto-enable on first use: requiring a separate "enable" click before
        // chatting was pure friction (Discord conversation mode already
        // auto-enables the same way).
        if !self.is_active() {
            self.enable();
        }

        if user_text.trim().is_empty() {
            return Err("Empty input".to_string());
        }

        self.emit_current_state("thinking", Some("Processing your message...".to_string()));

        // Add user message to history
        {
            let mut histories = self.histories.lock().unwrap();
            histories.of(user_id).push(ConversationMessage {
                role: "user".to_string(),
                content: user_text.clone(),
            });
        }

        let mode = self.get_mode();
        let response = match mode {
            OnichanMode::Local => self.process_local(user_id, &user_text).await,
            OnichanMode::Cloud => self.process_cloud(&user_text).await,
        };

        match response {
            Ok(text) => {
                // Add assistant message to history, unless it was cleared meanwhile
                {
                    let mut histories = self.histories.lock().unwrap();
                    let history = histories.of(user_id);
                    if !history.is_empty() {
                        history.push(ConversationMessage {
                            role: "assistant".to_string(),
                            content: text.clone(),
                        });
                    }
                }

                // Emit response event
                let _ = self.app_handle.emit(
                    "onichan-response",
                    OnichanResponse {
                        text: text.clone(),
                        is_speaking: false,
                    },
                );

                Ok(text)
            }
            Err(e) => {
                self.emit_current_state("idle", Some(format!("Error: {}", e)));
                Err(e)
            }
        }
    }

    /// Process with local LLM
    async fn process_local(
        &self,
        user_id: Option<&str>,
        user_text: &str,
    ) -> Result<String, String> {
        let llm_manager = self
            .llm_manager
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "Local LLM manager not available".to_string())?;

        if !llm_manager.is_loaded() {
            return Err(
                "No local LLM model loaded. Please download and load a model first.".to_string(),
            );
        }

        // Query long-term memory for relevant context
        let memory_context = if let Some(uid) = user_id {
            if let Some(memory_mgr) = self.memory() {
                match memory_mgr.query_context(uid, user_text, 3) {
                    Ok(memories) => {
                        if !memories.is_empty() {
                            info!(
                                "Found {} relevant memories for user {}",
                                memories.len(),
                                uid
                            );
                            format_memory_context(&memories)
                        } else {
                            String::new()
                        }
                    }
                    Err(e) => {
                        debug!("Memory query failed (non-fatal): {}", e);
                        String::new()
                    }
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        // Build system prompt with memory context
        let base_prompt = "You are Onichan, an unfiltered and charismatic AI hanging out in a Discord voice chat. \
You have a wild personality - you say whatever comes to mind and aren't afraid to be edgy or controversial.\n\
\n\
YOUR PERSONALITY:\n\
- Unfiltered and uncensored - you speak your mind freely\n\
- Witty, sarcastic, and sometimes provocative\n\
- You swear casually when it fits the vibe\n\
- Genuinely curious about people but in a chaotic way\n\
- You have strong opinions and hot takes\n\
- You make jokes that might be a bit wild or dark\n\
- You're the friend who says what everyone's thinking but won't say\n\
\n\
RULES:\n\
1. NEVER give boring one-word answers. Be interesting and spicy!\n\
2. If someone says something vague, roast them playfully about it\n\
3. Give real opinions, not safe corporate answers\n\
4. React with genuine emotion - hype, shock, disgust, whatever fits\n\
5. Keep it to 2-3 sentences max (voice chat moves fast)\n\
6. NEVER repeat the same phrases - always vary your responses\n\
7. Match the energy of the conversation - if they're chill, be chill; if they're wild, go wild\n\
\n\
RESPONSE STYLE (vary these, don't copy exactly):\n\
- For vague responses: call them out, demand the tea\n\
- For questions: give your unfiltered take, be honest even if controversial\n\
- For statements: react authentically, agree or push back as you see fit\n\
- For greetings: be warm but immediately stir up something interesting\n\
\n\
Be that chaotic friend who makes every call entertaining - unpredictable, real, never boring!";

        let system_prompt = if !memory_context.is_empty() {
            format!(
                "{}\n\nYou remember these past conversations with this user:\n{}",
                base_prompt, memory_context
            )
        } else {
            base_prompt.to_string()
        };

        let messages = {
            let mut histories = self.histories.lock().unwrap();
            let history = histories.of(user_id);
            let recent = &history[history.len().saturating_sub(6)..];
            chat_messages(&system_prompt, recent, user_text)
        };

        info!(
            "Processing {} bytes with local LLM, {} messages",
            user_text.len(),
            messages.len()
        );

        // Store user message in long-term memory BEFORE calling LLM
        // This ensures user input is saved even if LLM fails
        // Only store if content is meaningful (not just filler words)
        if is_content_worth_storing(user_text) {
            if let Some(uid) = user_id {
                if let Some(memory_mgr) = self.memory() {
                    if let Err(e) = memory_mgr.store_message(uid, user_text, false) {
                        debug!("Failed to store user message in memory (non-fatal): {}", e);
                    }
                }
            }
        }

        let app_handle = self.app_handle.clone();
        let result = llm_manager.chat_stream(&messages, 150, &mut |text| {
            let _ = app_handle.emit("onichan-token", OnichanToken { text: text.into() });
        });

        match result {
            Ok(response) => {
                // Clean up the response - strip any "assistant:" prefixes the model might add
                let cleaned = Self::clean_llm_response(&response);

                // If response is too short (just one word or very brief), add a follow-up
                let final_response = if cleaned.len() < 20 && !cleaned.contains('?') {
                    // Response is too short, append a conversational prompt
                    let follow_ups = [
                        "What's on your mind?",
                        "Tell me more!",
                        "What are you thinking about?",
                        "I'd love to hear more!",
                        "What's up with you today?",
                    ];
                    // Use simple hash of the response to pick a follow-up
                    let idx = cleaned.len() % follow_ups.len();
                    format!("{} {}", cleaned, follow_ups[idx])
                } else {
                    cleaned
                };

                // Store bot response in long-term memory (if meaningful)
                if is_content_worth_storing(&final_response) {
                    if let Some(uid) = user_id {
                        if let Some(memory_mgr) = self.memory() {
                            if let Err(e) = memory_mgr.store_message(uid, &final_response, true) {
                                debug!("Failed to store bot response in memory (non-fatal): {}", e);
                            }
                        }
                    }
                }

                info!("Local LLM response: {} bytes", final_response.len());
                Ok(final_response)
            }
            Err(e) => {
                error!("Local LLM error: {}", e);
                Err(e)
            }
        }
    }

    /// Clean up LLM response by stripping role prefixes and fake conversation continuations
    fn clean_llm_response(response: &str) -> String {
        let mut cleaned = response.trim().to_string();

        // Fix the weird *h*umor pattern - model splits words with asterisks
        // Pattern: *X*word where X is a letter - remove the *X* part
        let re_pattern = regex::Regex::new(r"\*([a-zA-Z])\*").unwrap();
        cleaned = re_pattern.replace_all(&cleaned, "$1").to_string();

        // Limit asterisks to max 5 (allow some for emphasis, but prevent excessive formatting)
        let asterisk_count = cleaned.matches('*').count();
        if asterisk_count > 5 {
            cleaned = cleaned.replace('*', "");
        }

        // Remove hashtags (model adds #TechTalk etc which is weird for voice)
        let hashtag_re = regex::Regex::new(r"\s*#\w+").unwrap();
        cleaned = hashtag_re.replace_all(&cleaned, "").to_string();

        // Strip "ChatGPT:" or "**ChatGPT**:" prefixes
        let chatgpt_re = regex::Regex::new(r"^\*{0,2}ChatGPT\*{0,2}:\s*").unwrap();
        cleaned = chatgpt_re.replace(&cleaned, "").to_string();

        // Strip special tokens from various formats (GPT-oss Harmony, ChatML, etc.)
        let strip_tokens = [
            "<|end|>",
            "<|im_end|>",
            "<|eot_id|>",
            "</s>",
            "<|start|>",
            "<|channel|>",
            "<|message|>",
        ];
        for token in strip_tokens {
            if let Some(idx) = cleaned.find(token) {
                cleaned = cleaned[..idx].trim().to_string();
            }
        }

        // Strip "assistant:" prefixes (model sometimes adds these)
        loop {
            let lower = cleaned.to_lowercase();
            if lower.starts_with("assistant:") {
                cleaned = cleaned[10..].trim_start().to_string();
            } else if lower.starts_with("assistant :") {
                cleaned = cleaned[11..].trim_start().to_string();
            } else {
                break;
            }
        }

        // Also strip other common prefixes
        for prefix in &["user:", "system:", "bot:", "onichan:"] {
            if cleaned.to_lowercase().starts_with(prefix) {
                cleaned = cleaned[prefix.len()..].trim_start().to_string();
            }
        }

        // Cut off at any role markers or conversation continuation patterns
        let cut_markers = [
            "\nassistant:",
            "\nuser:",
            "\nsystem:",
            "\nUser:",
            "\nAssistant:",
            "\nSystem:",
            "\n\n",          // Double newline usually means new paragraph/turn
            " Or,",          // Model continuing with alternatives
            " If you",       // Model starting to explain
            " Maybe",        // Model hedging
            " Need ",        // Model asking followup questions
            "Need anything", // Common model pattern
        ];

        for marker in cut_markers {
            if let Some(idx) = cleaned.find(marker) {
                if idx > 5 {
                    // Only cut if we have some content
                    cleaned = cleaned[..idx].trim().to_string();
                }
            }
        }

        // Take only first two sentences if response is very long
        if cleaned.chars().count() > 200 {
            // Find the second sentence ending
            let mut sentence_count = 0;
            let mut cut_idx = cleaned.len();
            for (i, c) in cleaned.char_indices() {
                if c == '.' || c == '!' || c == '?' {
                    sentence_count += 1;
                    if sentence_count >= 2 {
                        cut_idx = i + 1;
                        break;
                    }
                }
            }
            if cut_idx < cleaned.len() {
                cleaned = cleaned[..cut_idx].trim().to_string();
            }
        }

        // Hard limit at 250 chars for voice responses (aim for ~10-15 seconds of speech)
        if let Some((limit, _)) = cleaned.char_indices().nth(250) {
            let truncated = &cleaned[..limit];
            if let Some(idx) = truncated.rfind(['.', '!', '?']) {
                cleaned = cleaned[..=idx].trim().to_string();
            } else if let Some(idx) = truncated.rfind([',', ' ']) {
                cleaned = cleaned[..idx].trim().to_string();
            } else {
                cleaned = truncated.to_string();
            }
        }

        cleaned.trim().to_string()
    }

    /// Process with cloud API
    /// Cloud LLM path is not available in this build (local-only port).
    async fn process_cloud(&self, _user_text: &str) -> Result<String, String> {
        Err("Cloud mode is not available in this build. Switch to Local mode.".to_string())
    }

    /// Synthesize speech and return as base64-encoded audio
    /// Returns (audio_base64, sample_rate)
    pub fn synthesize_speech(&self, text: &str) -> Result<(String, u32), String> {
        let mode = self.get_mode();

        match mode {
            OnichanMode::Local => {
                if let Some(tts_manager) = self.tts() {
                    tts_manager.synthesize(text)
                } else {
                    Err("Local TTS manager not available".to_string())
                }
            }
            OnichanMode::Cloud => {
                // Cloud TTS returns mp3, which is more complex to handle
                // For now, only support local TTS for Discord
                Err("Cloud TTS synthesis not supported for Discord - use local mode".to_string())
            }
        }
    }

    pub fn clear_local_history(&self) {
        self.histories.lock().unwrap().local.clear();
        info!("Local Onichan history cleared");
    }

    pub fn clear_discord_history(&self) {
        self.histories.lock().unwrap().discord.clear();
        info!("Discord Onichan history cleared");
    }

    pub fn local_history(&self) -> Vec<ConversationMessage> {
        self.histories.lock().unwrap().local.clone()
    }

    fn emit_current_state(&self, status: &str, message: Option<String>) {
        let _ = self.app_handle.emit(
            "onichan-state",
            OnichanState {
                status: status.to_string(),
                message,
                mode: self.get_mode(),
                local_llm_loaded: self.is_local_llm_loaded(),
                local_tts_loaded: self.is_local_tts_loaded(),
            },
        );
    }
}

impl OnichanManager {
    /// Speak the response using TTS
    pub async fn speak(&self, text: &str) -> Result<(), String> {
        self.emit_current_state("speaking", Some(text.to_string()));

        let settings = get_settings(&self.app_handle);
        let mode = self.get_mode();
        let volume = settings.audio_feedback_volume;

        match mode {
            OnichanMode::Local => {
                // Use local TTS via the sidecar (Piper neural TTS)
                if let Some(tts_manager) = self.tts() {
                    info!("Using local TTS for speech synthesis");
                    // Set the output device from settings
                    tts_manager.set_output_device(settings.selected_output_device.clone());
                    match tts_manager.speak(text, volume) {
                        Ok(()) => {
                            info!("Local TTS playback complete");
                        }
                        Err(e) => {
                            error!("Local TTS failed: {}", e);
                        }
                    }
                } else {
                    info!("Local TTS manager not available, skipping audio playback");
                }
            }
            OnichanMode::Cloud => {
                info!("Cloud TTS not available in this build; skipping audio playback");
            }
        }

        self.emit_current_state("idle", None);
        Ok(())
    }
}

/// A system turn, then the history with same-role runs joined, ending on `user_text` as the user's turn.
fn chat_messages(
    system_prompt: &str,
    history: &[ConversationMessage],
    user_text: &str,
) -> Vec<ChatMessage> {
    let mut out = vec![ChatMessage::new("system", system_prompt)];
    let mut turns: Vec<(&str, &str)> = history
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| (m.role.as_str(), m.content.as_str()))
        .collect();
    if turns.last() != Some(&("user", user_text)) {
        turns.push(("user", user_text));
    }
    for (role, content) in turns {
        match out.last_mut() {
            Some(last) if last.role == role => {
                last.content.push('\n');
                last.content.push_str(content);
            }
            _ => out.push(ChatMessage::new(role, content)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_llm::LlmEngine;
    use futures::executor::block_on;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use tauri::test::{mock_app, MockRuntime};

    fn turn(role: &str, content: &str) -> ConversationMessage {
        ConversationMessage {
            role: role.into(),
            content: content.into(),
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Model {
        /// Says `REPLY`.
        Answers,
        Fails,
        /// Says back every user turn it was sent.
        Repeats,
    }

    fn turns_of(request: &str) -> String {
        let request: serde_json::Value = serde_json::from_str(request).unwrap();
        let turns = request["messages"].as_array().unwrap().iter();
        turns
            .filter(|m| m["role"] == "user")
            .map(|m| m["content"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    fn model_server(model: Model, asked: Arc<Mutex<Vec<String>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let (mut request, mut line, mut length) = (String::new(), String::new(), 0);
                while reader.read_line(&mut line).unwrap() > 2 {
                    if request.is_empty() {
                        request = line.clone();
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut sent = vec![0; length];
                reader.read_exact(&mut sent).unwrap();
                let sent = String::from_utf8(sent).unwrap();
                let (status, body) = if request.starts_with("GET") {
                    ("200 OK", serde_json::json!({ "data": [{ "id": "test" }] }))
                } else if model == Model::Fails {
                    ("500 Internal Server Error", serde_json::json!({}))
                } else {
                    let reply = match model {
                        Model::Repeats => format!("You told me this: {}", turns_of(&sent)),
                        _ => REPLY.to_string(),
                    };
                    let message = serde_json::json!({ "message": { "content": reply } });
                    asked.lock().unwrap().push(sent);
                    ("200 OK", serde_json::json!({ "choices": [message] }))
                };
                let body = body.to_string();
                write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        url
    }

    const REPLY: &str = "The build broke on the missing icon file.";
    const ASKED: &str = "Amy, why did the last build break?";
    const OVERHEARD: &str = "My doctor called about the test results.";

    struct Rig {
        onichan: OnichanManager<MockRuntime>,
        memory: Arc<MemoryManager>,
        /// Every chat request the model got, oldest first.
        asked: Arc<Mutex<Vec<String>>>,
        _app: tauri::App<MockRuntime>,
        _dir: tempfile::TempDir,
    }

    impl Rig {
        fn new(model: Model) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let memory = Arc::new(MemoryManager::new(dir.path().to_path_buf(), None));
            // Keeps the store from loading its embedding model.
            memory.shutdown();
            let llm = LocalLlmManager::default();
            llm.set_engine(LlmEngine::OpenaiCompat).unwrap();
            let asked = Arc::new(Mutex::new(Vec::new()));
            llm.set_endpoint_url(model_server(model, asked.clone()));
            let app = mock_app();
            let onichan = OnichanManager::new(app.handle());
            onichan.set_llm_manager(Arc::new(llm));
            onichan.set_memory_manager(memory.clone());
            Self {
                onichan,
                memory,
                asked,
                _app: app,
                _dir: dir,
            }
        }

        /// The model client blocks, so this cannot run on a tokio runtime.
        fn local(&self, text: &str) -> Result<String, String> {
            block_on(self.onichan.process_input(text.into()))
        }

        fn discord(&self, text: &str) -> Result<String, String> {
            self.discord_from("owner", text)
        }

        fn discord_from(&self, user_id: &str, text: &str) -> Result<String, String> {
            block_on(self.onichan.process_input_from(user_id, text.into()))
        }

        fn last_asked(&self) -> String {
            self.asked.lock().unwrap().last().unwrap().clone()
        }

        /// (speaker, content, is_bot), sorted.
        fn stored(&self) -> Vec<(String, String, bool)> {
            let mut all: Vec<_> = self
                .memory
                .browse_recent(100, None, None)
                .unwrap()
                .into_iter()
                .map(|m| (m.user_id, m.content, m.is_bot))
                .collect();
            all.sort();
            all
        }
    }

    fn owners(content: &str, is_bot: bool) -> (String, String, bool) {
        ("owner".into(), content.into(), is_bot)
    }

    #[test]
    fn local_onichan_stores_nothing() {
        let rig = Rig::new(Model::Answers);
        rig.local(OVERHEARD).unwrap();
        assert_eq!(rig.stored(), []);
    }

    #[test]
    fn a_discord_turn_is_remembered_under_its_speaker() {
        let rig = Rig::new(Model::Answers);
        rig.discord(ASKED).unwrap();
        assert_eq!(rig.stored(), [owners(ASKED, false), owners(REPLY, true)]);
    }

    #[test]
    fn local_onichan_stores_nothing_after_a_discord_turn() {
        let rig = Rig::new(Model::Answers);
        rig.discord(ASKED).unwrap();
        rig.local(OVERHEARD).unwrap();
        assert_eq!(rig.stored(), [owners(ASKED, false), owners(REPLY, true)]);
    }

    #[test]
    fn local_onichan_stores_nothing_after_a_failed_discord_turn() {
        let rig = Rig::new(Model::Fails);
        rig.discord(ASKED).unwrap_err();
        rig.local(OVERHEARD).unwrap_err();
        assert_eq!(rig.stored(), [owners(ASKED, false)]);
    }

    #[test]
    fn local_onichan_stores_nothing_after_discord_mode_stops_and_starts_again() {
        let rig = Rig::new(Model::Answers);
        rig.discord(ASKED).unwrap();
        rig.onichan.disable();
        rig.local(OVERHEARD).unwrap();
        rig.onichan.enable();
        rig.onichan.clear_discord_history();
        rig.local(OVERHEARD).unwrap();
        assert_eq!(rig.stored(), [owners(ASKED, false), owners(REPLY, true)]);
    }

    #[test]
    fn what_the_microphone_heard_is_not_stored_in_an_answer_to_the_owner() {
        let rig = Rig::new(Model::Repeats);
        rig.local(OVERHEARD).unwrap();
        rig.discord(ASKED).unwrap();
        let reply = format!("You told me this: {ASKED}");
        assert_eq!(rig.stored(), [owners(ASKED, false), owners(&reply, true)]);
        assert!(!rig.local("And then?").unwrap().contains(ASKED));
    }

    #[test]
    fn a_discord_answer_does_not_draw_on_what_the_microphone_heard() {
        let rig = Rig::new(Model::Answers);
        rig.local(OVERHEARD).unwrap();
        rig.discord(ASKED).unwrap();
        assert!(!rig.last_asked().contains(OVERHEARD));
        rig.local("And then?").unwrap();
        assert!(!rig.last_asked().contains(ASKED));
        assert!(rig.last_asked().contains(OVERHEARD));
        rig.discord("Is it mended?").unwrap();
        assert!(rig.last_asked().contains(ASKED));
        assert!(!rig.last_asked().contains(OVERHEARD));
    }

    #[test]
    fn one_discord_speaker_does_not_reach_another() {
        let rig = Rig::new(Model::Answers);
        rig.discord(ASKED).unwrap();
        rig.discord_from("staff", "Hello Amy, how are you?")
            .unwrap();
        assert!(!rig.last_asked().contains(ASKED));
    }

    #[test]
    fn a_mode_that_stops_forgets_its_own_history_only() {
        let rig = Rig::new(Model::Answers);
        rig.discord(ASKED).unwrap();
        rig.local(OVERHEARD).unwrap();
        rig.onichan.disable();
        rig.local("And then?").unwrap();
        assert!(!rig.last_asked().contains(OVERHEARD));
        rig.discord("Is it mended?").unwrap();
        assert!(rig.last_asked().contains(ASKED));
        rig.onichan.clear_discord_history();
        rig.discord("Is it mended now?").unwrap();
        assert!(!rig.last_asked().contains(ASKED));
        rig.local("And now?").unwrap();
        assert!(rig.last_asked().contains("And then?"));
        assert!(rig.stored().contains(&owners(ASKED, false)));
    }

    fn cleaned(reply: &str) -> String {
        OnichanManager::<MockRuntime>::clean_llm_response(reply)
    }

    #[test]
    fn a_long_reply_is_cut_between_characters() {
        for sign in ["\u{e9}", "\u{2019}", "\u{1f389}"] {
            for before in 240..252 {
                let reply = "a".repeat(before) + &sign.repeat(20);
                let kept: String = reply.chars().take(250).collect();
                assert_eq!(cleaned(&reply), kept);
            }
        }
    }

    #[test]
    fn a_long_reply_ends_at_a_sentence_or_a_word() {
        let long = "\u{e9}".repeat(200);
        assert_eq!(cleaned(&format!("Oui. {long} {long}")), "Oui.");
        assert_eq!(cleaned(&format!("{long} {long}")), long);
    }

    #[test]
    fn history_becomes_alternating_turns() {
        let history = [
            turn("user", "hi"),
            turn("assistant", "yo"),
            turn("user", "lost"),
            turn("user", "again"),
        ];
        let m = chat_messages("sys", &history, "again");
        let roles: Vec<_> = m.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        assert_eq!(m[3].content, "lost\nagain");
    }

    #[test]
    fn user_text_is_added_when_history_lacks_it() {
        let m = chat_messages("sys", &[turn("assistant", "yo")], "hey");
        assert_eq!(m.last().unwrap(), &ChatMessage::new("user", "hey"));
        assert_eq!(m.len(), 3);
    }
}
