//! Spoken feedback for DevOps agent activity.
//!
//! Routes announcement text through the `VoiceEngine`: into the connected
//! Discord voice channel when the bot is in one, otherwise onto the local
//! output device. Disabled by default; toggled from the DevOps view and
//! persisted in settings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use log::{error, info, warn};
use tauri::{AppHandle, Emitter, Manager};

use crate::discord::DiscordManager;
use crate::settings::{get_settings, write_settings};
use crate::voice::VoiceEngine;

pub struct AgentVoiceManager {
    app_handle: AppHandle,
    voice: Arc<dyn VoiceEngine>,
    discord: Arc<DiscordManager>,
    enabled: AtomicBool,
}

impl AgentVoiceManager {
    pub fn new(
        app_handle: &AppHandle,
        voice: Arc<dyn VoiceEngine>,
        discord: Arc<DiscordManager>,
    ) -> Self {
        let enabled = get_settings(app_handle).agent_voice_enabled;
        Self {
            app_handle: app_handle.clone(),
            voice,
            discord,
            enabled: AtomicBool::new(enabled),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        let mut settings = get_settings(&self.app_handle);
        settings.agent_voice_enabled = enabled;
        write_settings(&self.app_handle, settings);
        info!("Agent voice announcements enabled: {}", enabled);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Speak an announcement without blocking the caller. No-op unless
    /// enabled; never fails the caller's workflow.
    pub fn announce(self: &Arc<Self>, text: &str) {
        if !self.is_enabled() {
            return;
        }
        let this = self.clone();
        let text = text.to_string();
        std::thread::spawn(move || this.announce_blocking(&text));
    }

    /// Says a typed line in the voice channel now, and returns why when nobody heard it all.
    pub fn say(&self, text: &str) -> Result<(), String> {
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Err("There is nothing to say.".to_string());
        }
        let line = crate::devops::voice::speakable(&crate::devops::voice::line_of(&words)?);
        if !self.discord.status().in_voice {
            return Err("Amy is not in a voice channel. Press Join first.".to_string());
        }
        let audio = self
            .voice
            .synthesize(&line)
            .inspect_err(|e| error!("Typed line synthesis failed: {}", e))?;
        self.discord
            .play_audio(&audio.base64, audio.sample_rate)
            .inspect_err(|e| error!("Typed line playback failed: {}", e))?;
        let _ = self.app_handle.emit(
            "discord-bot-speech",
            serde_json::json!({ "kind": "typed", "text": line }),
        );
        if self.discord.was_interrupted() {
            return Err("You talked over her, so she stopped.".to_string());
        }
        Ok(())
    }

    /// Into Amy's queue while she runs in Discord, so an announcement never talks over her;
    /// else played straight into the voice channel, or on the local output device.
    fn announce_blocking(&self, text: &str) {
        let _ = self.app_handle.emit("agent-voice-announcement", text);
        let amy_runs = self
            .app_handle
            .try_state::<Arc<crate::discord_conversation::DiscordConversationManager>>()
            .is_some_and(|c| c.is_running());
        if amy_runs {
            let line = format!("{} {text}", crate::devops::voice::VERBATIM);
            if let Err(e) = crate::devops::voice::say_later(&line) {
                warn!("Agent voice announcement not queued: {}", e);
            }
            return;
        }
        let heard = crate::devops::voice::speakable(text);
        let text = heard.as_str();
        if !self.voice.tts_ready() {
            warn!("Agent voice announcement skipped, TTS model not loaded");
            return;
        }
        let in_voice = self.discord.status().in_voice;
        if in_voice {
            match self.voice.synthesize(text) {
                Ok(audio) => {
                    if let Err(e) = self.discord.play_audio(&audio.base64, audio.sample_rate) {
                        error!("Agent voice Discord playback failed: {}", e);
                    }
                    return;
                }
                Err(e) => error!("Agent voice synthesis failed: {}", e),
            }
        }
        if let Err(e) = self.voice.speak_local(text, 1.0) {
            error!("Agent voice local playback failed: {}", e);
        }
    }
}

/// Announce via the managed `AgentVoiceManager`, if initialized. For use
/// inside commands that only have an `AppHandle`.
pub fn announce_from_app(app: &AppHandle, text: &str) {
    if let Some(manager) = app.try_state::<Arc<AgentVoiceManager>>() {
        manager.announce(text);
    }
}

/// Announces a voice_lines.txt event, if announcements are on; for the CI watcher, which has
/// no `AppHandle`.
pub fn announce_event(event: &str, fields: &[(&str, String)]) {
    let Some(manager) = MANAGER.get() else {
        return;
    };
    match crate::devops::voice::event_line_for(event, fields) {
        Ok(text) => manager.announce(&text),
        Err(e) => warn!("announcement @{event}: {e}"),
    }
}

static MANAGER: std::sync::OnceLock<Arc<AgentVoiceManager>> = std::sync::OnceLock::new();

/// Makes `announce_event` reach this manager.
pub fn register(manager: Arc<AgentVoiceManager>) {
    let _ = MANAGER.set(manager);
}
