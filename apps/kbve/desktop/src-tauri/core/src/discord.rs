//! Discord Bot Manager - Communicates with Discord sidecar process
//!
//! The Discord bot runs in a separate process to isolate dependencies.
//! Communication is via JSON over stdin/stdout pipes.

use log::{debug, error, info, warn};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

const WHAT: &str = "Discord voice";

/// Request types sent to the sidecar
#[derive(Debug, Serialize)]
#[serde(tag = "type")]
enum SidecarRequest {
    #[serde(rename = "connect")]
    Connect { token: String },
    #[serde(rename = "disconnect")]
    Disconnect,
    #[serde(rename = "join_voice")]
    JoinVoice {
        guild_id: String,
        channel_id: String,
    },
    #[serde(rename = "leave_voice")]
    LeaveVoice { guild_id: String },
    #[serde(rename = "get_guilds")]
    GetGuilds,
    #[serde(rename = "get_channels")]
    GetChannels { guild_id: String },
    #[serde(rename = "status")]
    Status,
    #[serde(rename = "enable_listening")]
    EnableListening,
    #[serde(rename = "disable_listening")]
    DisableListening,
    #[serde(rename = "play_audio")]
    PlayAudio {
        audio_base64: String,
        sample_rate: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        interrupt_by: Option<String>,
    },
    #[serde(rename = "shutdown")]
    Shutdown,
}

/// Response types from the sidecar
#[derive(Debug, Deserialize, Clone)]
#[serde(tag = "type")]
pub enum SidecarResponse {
    #[serde(rename = "ok")]
    Ok { message: String },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(rename = "status")]
    Status {
        connected: bool,
        in_voice: bool,
        listening: bool,
        guild_name: Option<String>,
        channel_name: Option<String>,
    },
    #[serde(rename = "guilds")]
    Guilds { guilds: Vec<GuildInfo> },
    #[serde(rename = "channels")]
    Channels { channels: Vec<ChannelInfo> },
    #[serde(rename = "user_audio")]
    UserAudio {
        user_id: String,
        audio_base64: String,
        sample_rate: u32,
    },
    #[serde(rename = "user_started_speaking")]
    UserStartedSpeaking { user_id: String },
    #[serde(rename = "user_stopped_speaking")]
    UserStoppedSpeaking { user_id: String },
}

#[derive(Debug, Deserialize, Serialize, Clone, specta::Type)]
pub struct GuildInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, specta::Type)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// Discord state for frontend
#[derive(Debug, Serialize, Clone, specta::Type, Default)]
pub struct DiscordState {
    pub connected: bool,
    pub in_voice: bool,
    pub listening: bool,
    pub guild_name: Option<String>,
    pub channel_name: Option<String>,
    pub error: Option<String>,
}

/// Channel message types for sidecar communication
#[derive(Debug)]
pub enum SidecarMessage {
    Response(SidecarResponse),
    Event(SidecarResponse), // Async events like UserAudio
}

/// A damaged line can hold someone's voice, so only its size and fault are told.
fn unreadable(line: &str, e: &serde_json::Error) -> String {
    format!(
        "Failed to parse sidecar message: {}, {} bytes",
        crate::sidecar::json_fault(e),
        line.len()
    )
}

/// Manages communication with the Discord sidecar process
struct SidecarProcess {
    child: Child,
    token: Option<String>,
    response_rx: mpsc::Receiver<SidecarResponse>,
    reader_running: Arc<AtomicBool>,
    _reader_handle: Option<thread::JoinHandle<()>>,
}

impl SidecarProcess {
    fn spawn(
        sidecar_path: &Path,
        event_tx: Option<mpsc::Sender<SidecarResponse>>,
    ) -> Result<Self, String> {
        info!("Spawning Discord sidecar from: {:?}", sidecar_path);

        let mut child = Command::new(sidecar_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| crate::sidecar::sidecar_spawn_error(WHAT, sidecar_path, e))?;

        // Take stdout for the reader thread
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to get sidecar stdout".to_string())?;

        // Create channels for response communication
        let (response_tx, response_rx) = mpsc::channel();
        let reader_running = Arc::new(AtomicBool::new(true));
        let reader_running_clone = reader_running.clone();
        let event_tx_clone = event_tx.clone();

        // Spawn reader thread
        let reader_handle = thread::spawn(move || {
            Self::reader_loop(stdout, response_tx, event_tx_clone, reader_running_clone);
        });

        // Wait for the ready message
        let response = response_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|e| format!("Failed to receive ready message: {}", e))?;

        match response {
            SidecarResponse::Ok { message } => {
                info!("Discord sidecar ready: {}", message);
            }
            SidecarResponse::Error { message } => {
                return Err(format!("Discord sidecar failed to start: {}", message));
            }
            _ => {
                return Err("Unexpected response from Discord sidecar".to_string());
            }
        }

        Ok(Self {
            child,
            token: None,
            response_rx,
            reader_running,
            _reader_handle: Some(reader_handle),
        })
    }

    /// Reader thread that processes all stdout messages
    fn reader_loop(
        stdout: ChildStdout,
        response_tx: mpsc::Sender<SidecarResponse>,
        event_tx: Option<mpsc::Sender<SidecarResponse>>,
        running: Arc<AtomicBool>,
    ) {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();

        while running.load(Ordering::Relaxed) {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    // EOF
                    debug!("Sidecar stdout closed");
                    break;
                }
                Ok(_) => {
                    if line.trim().is_empty() {
                        continue;
                    }

                    match serde_json::from_str::<SidecarResponse>(&line) {
                        Ok(response) => {
                            // Check if this is an async event or a response
                            match &response {
                                SidecarResponse::UserAudio { .. }
                                | SidecarResponse::UserStartedSpeaking { .. }
                                | SidecarResponse::UserStoppedSpeaking { .. } => {
                                    // These are async events - send to event channel
                                    if let Some(ref tx) = event_tx {
                                        if let Err(e) = tx.send(response.clone()) {
                                            debug!("Failed to send event: {}", e);
                                        }
                                    }
                                }
                                _ => {
                                    // This is a response to a request
                                    if let Err(e) = response_tx.send(response) {
                                        debug!("Failed to send response: {}", e);
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let fault = unreadable(&line, &e);
                            warn!("{fault}");
                        }
                    }
                }
                Err(e) => {
                    if running.load(Ordering::Relaxed) {
                        error!("Error reading from sidecar: {}", e);
                    }
                    break;
                }
            }
        }
        debug!("Reader thread exiting");
    }

    fn send_request(&mut self, request: &SidecarRequest) -> Result<SidecarResponse, String> {
        let stdin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| "Sidecar stdin not available".to_string())?;

        let json = serde_json::to_string(request)
            .map_err(|e| format!("Failed to serialize request: {}", e))?;

        // Drain any stale responses left over from a previous request that
        // timed out client-side but later resolved sidecar-side.
        while self.response_rx.try_recv().is_ok() {
            warn!("Discarding a stale sidecar response");
        }

        writeln!(stdin, "{}", json).map_err(|e| format!("Failed to write to sidecar: {}", e))?;
        stdin
            .flush()
            .map_err(|e| format!("Failed to flush sidecar stdin: {}", e))?;

        // Wait for response from the reader thread via channel
        self.response_rx
            .recv_timeout(std::time::Duration::from_secs(35))
            .map_err(|e| {
                format!(
                    "Failed to receive response (sidecar may have crashed): {}",
                    e
                )
            })
    }

    /// Check if the sidecar process is still alive
    fn is_alive(&mut self) -> bool {
        match self.child.try_wait() {
            Ok(Some(_)) => false, // Process has exited
            Ok(None) => true,     // Process is still running
            Err(_) => false,      // Error checking - assume dead
        }
    }

    fn connect(&mut self, token: &str) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::Connect {
            token: token.to_string(),
        })?;

        match response {
            SidecarResponse::Ok { .. } => {
                self.token = Some(token.to_string());
                Ok(())
            }
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn disconnect(&mut self) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::Disconnect)?;

        match response {
            SidecarResponse::Ok { .. } => {
                self.token = None;
                Ok(())
            }
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn join_voice(&mut self, guild_id: &str, channel_id: &str) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::JoinVoice {
            guild_id: guild_id.to_string(),
            channel_id: channel_id.to_string(),
        })?;

        match response {
            SidecarResponse::Ok { .. } => Ok(()),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn leave_voice(&mut self, guild_id: &str) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::LeaveVoice {
            guild_id: guild_id.to_string(),
        })?;

        match response {
            SidecarResponse::Ok { .. } => Ok(()),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn get_guilds(&mut self) -> Result<Vec<GuildInfo>, String> {
        let response = self.send_request(&SidecarRequest::GetGuilds)?;

        match response {
            SidecarResponse::Guilds { guilds } => Ok(guilds),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn get_channels(&mut self, guild_id: &str) -> Result<Vec<ChannelInfo>, String> {
        let response = self.send_request(&SidecarRequest::GetChannels {
            guild_id: guild_id.to_string(),
        })?;

        match response {
            SidecarResponse::Channels { channels } => Ok(channels),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn status(&mut self) -> Result<DiscordState, String> {
        let response = self.send_request(&SidecarRequest::Status)?;

        match response {
            SidecarResponse::Status {
                connected,
                in_voice,
                listening,
                guild_name,
                channel_name,
            } => Ok(DiscordState {
                connected,
                in_voice,
                listening,
                guild_name,
                channel_name,
                error: None,
            }),
            SidecarResponse::Error { message } => Ok(DiscordState {
                connected: false,
                in_voice: false,
                listening: false,
                guild_name: None,
                channel_name: None,
                error: Some(message),
            }),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn enable_listening(&mut self) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::EnableListening)?;

        match response {
            SidecarResponse::Ok { .. } => Ok(()),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn disable_listening(&mut self) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::DisableListening)?;

        match response {
            SidecarResponse::Ok { .. } => Ok(()),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn play_audio(
        &mut self,
        audio_base64: &str,
        sample_rate: u32,
        interrupt_by: Option<String>,
    ) -> Result<bool, String> {
        let response = self.send_request(&SidecarRequest::PlayAudio {
            audio_base64: audio_base64.to_string(),
            sample_rate,
            interrupt_by,
        })?;

        match response {
            SidecarResponse::Ok { message } => Ok(message == "Audio playback interrupted"),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from sidecar".to_string()),
        }
    }

    fn shutdown(&mut self) {
        // Stop the reader thread first
        self.reader_running.store(false, Ordering::Relaxed);

        if let Err(e) = self.send_request(&SidecarRequest::Shutdown) {
            warn!("Error sending shutdown to Discord sidecar: {}", e);
        }
        if let Err(e) = self.child.wait() {
            warn!("Error waiting for Discord sidecar to exit: {}", e);
        }
    }
}

impl Drop for SidecarProcess {
    fn drop(&mut self) {
        info!("Dropping Discord sidecar process");
        self.shutdown();
    }
}

/// Connection state for crash recovery
#[derive(Debug, Clone, Default)]
struct DiscordConnectionState {
    was_connected: bool,
    guild_id: Option<String>,
    channel_id: Option<String>,
    was_listening: bool,
}

/// Thread-safe manager for the Discord sidecar
pub struct DiscordManager {
    sidecar: Mutex<Option<SidecarProcess>>,
    sidecar_path: PathBuf,
    bot_token: Mutex<Option<String>>,
    event_tx: Mutex<Option<mpsc::Sender<SidecarResponse>>>,
    event_rx: Mutex<Option<mpsc::Receiver<SidecarResponse>>>,
    /// Track connection state for crash recovery
    connection_state: Mutex<DiscordConnectionState>,
    last_status: Mutex<DiscordState>,
    /// The listener whose voice stops the bot mid-line.
    interrupter: Mutex<Option<String>>,
    interrupted: AtomicBool,
}

impl DiscordManager {
    pub fn new(sidecar_path: PathBuf) -> Self {
        // Create event channel
        let (event_tx, event_rx) = mpsc::channel();

        Self {
            sidecar: Mutex::new(None),
            sidecar_path,
            bot_token: Mutex::new(None),
            event_tx: Mutex::new(Some(event_tx)),
            event_rx: Mutex::new(Some(event_rx)),
            connection_state: Mutex::new(DiscordConnectionState::default()),
            last_status: Mutex::new(DiscordState::default()),
            interrupter: Mutex::new(None),
            interrupted: AtomicBool::new(false),
        }
    }

    /// Whether the last line played was cut off by the interrupter talking over it.
    pub fn was_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::Relaxed)
    }

    pub fn set_interrupter(&self, user_id: Option<String>) {
        *self.interrupter.lock().unwrap() = user_id;
    }

    fn unavailable(&self) -> Option<String> {
        crate::sidecar::sidecar_missing(WHAT, &self.sidecar_path)
    }

    /// Get the sidecar, spawning it if necessary or if it crashed
    fn ensure_sidecar(&self) -> Result<(), String> {
        let mut guard = self.sidecar.lock().unwrap();

        // Check if existing sidecar is still alive
        let needs_respawn = match guard.as_mut() {
            Some(sidecar) => !sidecar.is_alive(),
            None => true,
        };

        if needs_respawn {
            // Clear the dead sidecar if any
            let was_running = guard.is_some();
            if was_running {
                warn!("Discord sidecar crashed, respawning...");
                *guard = None;
            }

            if let Some(why) = self.unavailable() {
                return Err(why);
            }

            info!("Starting Discord sidecar process...");

            // We need to recreate the event channel when respawning
            let (new_event_tx, new_event_rx) = mpsc::channel();
            {
                let mut event_tx_guard = self.event_tx.lock().unwrap();
                *event_tx_guard = Some(new_event_tx.clone());
            }
            {
                let mut event_rx_guard = self.event_rx.lock().unwrap();
                *event_rx_guard = Some(new_event_rx);
            }

            let mut sidecar = SidecarProcess::spawn(&self.sidecar_path, Some(new_event_tx))?;

            // If we were connected before the crash, try to reconnect
            if was_running {
                let state = self.connection_state.lock().unwrap().clone();
                let token = self.bot_token.lock().unwrap().clone();

                if state.was_connected {
                    if let Some(token) = token {
                        info!("Reconnecting to Discord after crash...");
                        if let Err(e) = sidecar.connect(&token) {
                            error!("Failed to reconnect to Discord after crash: {}", e);
                        } else {
                            // Try to rejoin voice if we were in a channel
                            if let (Some(guild_id), Some(channel_id)) =
                                (state.guild_id, state.channel_id)
                            {
                                info!("Rejoining voice channel after crash...");
                                if let Err(e) = sidecar.join_voice(&guild_id, &channel_id) {
                                    error!("Failed to rejoin voice after crash: {}", e);
                                } else if state.was_listening {
                                    // Re-enable listening if it was enabled
                                    if let Err(e) = sidecar.enable_listening() {
                                        error!("Failed to re-enable listening after crash: {}", e);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            *guard = Some(sidecar);
        }
        Ok(())
    }

    /// Receive a pending event (non-blocking)
    /// Returns None if no event is available
    pub fn try_recv_event(&self) -> Option<SidecarResponse> {
        let rx_guard = self.event_rx.lock().unwrap();
        if let Some(ref rx) = *rx_guard {
            rx.try_recv().ok()
        } else {
            None
        }
    }

    /// Receive a pending event (blocking with timeout)
    pub fn recv_event_timeout(&self, timeout: std::time::Duration) -> Option<SidecarResponse> {
        let rx_guard = self.event_rx.lock().unwrap();
        if let Some(ref rx) = *rx_guard {
            rx.recv_timeout(timeout).ok()
        } else {
            None
        }
    }

    pub fn set_token(&self, token: String) -> Result<(), String> {
        let mut token_guard = self.bot_token.lock().unwrap();
        *token_guard = Some(token);
        Ok(())
    }

    pub fn get_token(&self) -> Option<String> {
        self.bot_token.lock().unwrap().clone()
    }

    pub fn connect(&self) -> Result<(), String> {
        let token = self
            .bot_token
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "No bot token set".to_string())?;

        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        let result = sidecar.connect(&token);

        // Track connection state for crash recovery
        if result.is_ok() {
            let mut state = self.connection_state.lock().unwrap();
            state.was_connected = true;
        }

        result
    }

    pub fn disconnect(&self) -> Result<(), String> {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(ref mut sidecar) = *guard {
            sidecar.disconnect()?;
        }
        // Clear connection state
        let mut state = self.connection_state.lock().unwrap();
        *state = DiscordConnectionState::default();
        Ok(())
    }

    pub fn join_voice(&self, guild_id: &str, channel_id: &str) -> Result<(), String> {
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        let result = sidecar.join_voice(guild_id, channel_id);

        // Track voice state for crash recovery
        if result.is_ok() {
            let mut state = self.connection_state.lock().unwrap();
            state.guild_id = Some(guild_id.to_string());
            state.channel_id = Some(channel_id.to_string());
        }

        result
    }

    pub fn leave_voice(&self, guild_id: &str) -> Result<(), String> {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(ref mut sidecar) = *guard {
            sidecar.leave_voice(guild_id)?;
        }
        // Clear voice state
        let mut state = self.connection_state.lock().unwrap();
        state.guild_id = None;
        state.channel_id = None;
        state.was_listening = false;
        Ok(())
    }

    pub fn get_guilds(&self) -> Result<Vec<GuildInfo>, String> {
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        sidecar.get_guilds()
    }

    pub fn get_channels(&self, guild_id: &str) -> Result<Vec<ChannelInfo>, String> {
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        sidecar.get_channels(guild_id)
    }

    /// Never waits on a request in flight (a connect can take 35s): a busy
    /// sidecar answers with the last state it reported.
    pub fn status(&self) -> DiscordState {
        let Ok(mut guard) = self.sidecar.try_lock() else {
            return self.last_status.lock().unwrap().clone();
        };
        let state = match guard.as_mut() {
            Some(sidecar) => sidecar.status().unwrap_or_default(),
            None => DiscordState {
                error: self.unavailable(),
                ..Default::default()
            },
        };
        *self.last_status.lock().unwrap() = state.clone();
        state
    }

    pub fn enable_listening(&self) -> Result<(), String> {
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        let result = sidecar.enable_listening();

        // Track listening state for crash recovery
        if result.is_ok() {
            let mut state = self.connection_state.lock().unwrap();
            state.was_listening = true;
        }

        result
    }

    pub fn disable_listening(&self) -> Result<(), String> {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(ref mut sidecar) = *guard {
            sidecar.disable_listening()?;
        }
        // Track listening state
        let mut state = self.connection_state.lock().unwrap();
        state.was_listening = false;
        Ok(())
    }

    pub fn play_audio(&self, audio_base64: &str, sample_rate: u32) -> Result<(), String> {
        let (audio_base64, sample_rate) = at_discord_rate(audio_base64, sample_rate)?;
        let audio_base64 = audio_base64.as_str();
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "Sidecar not available".to_string())?;

        let interrupt_by = self.interrupter.lock().unwrap().clone();
        let cut = sidecar.play_audio(audio_base64, sample_rate, interrupt_by)?;
        self.interrupted.store(cut, Ordering::Relaxed);
        Ok(())
    }

    pub fn speak(&self, _text: &str) -> Result<(), String> {
        // TODO: This should use the TTS system to convert text to audio,
        // then call play_audio with the result
        Err("speak() not yet implemented - use play_audio() with TTS output".to_string())
    }

    pub fn shutdown(&self) {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(mut sidecar) = guard.take() {
            sidecar.shutdown();
        }
    }
}

impl Default for DiscordManager {
    fn default() -> Self {
        Self::new(PathBuf::from("discord-sidecar"))
    }
}

impl Drop for DiscordManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn a_damaged_line_is_told_by_size_and_fault_only() {
        for line in [
            r#"{"type":"user_audio","user_id":"7","audio_base64":"c2VjcmV0"#,
            r#"{"type":"c2VjcmV0"}"#,
            r#"{"type":"user_audio","user_id":"7","audio_base64":"x","sample_rate":"c2VjcmV0"}"#,
            "c2VjcmV0",
        ] {
            let e = serde_json::from_str::<SidecarResponse>(line).unwrap_err();
            let told = unreadable(line, &e);
            assert!(!told.contains("c2VjcmV0"), "{told}");
            assert!(told.contains(&format!("{} bytes", line.len())), "{told}");
        }
    }

    #[test]
    fn status_answers_while_a_request_holds_the_sidecar() {
        let manager = DiscordManager::new(PathBuf::from("missing-sidecar"));
        manager.last_status.lock().unwrap().connected = true;
        let _busy = manager.sidecar.lock().unwrap();
        let started = std::time::Instant::now();
        assert!(manager.status().connected);
        assert!(started.elapsed() < std::time::Duration::from_millis(100));
    }

    #[test]
    fn a_missing_sidecar_is_a_state_that_names_the_build_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("discord-sidecar");
        let manager = DiscordManager::new(path.clone());
        let why = manager.status().error.unwrap();
        assert!(why.starts_with("Discord voice unavailable"), "{why}");
        assert!(why.contains("build-sidecars"), "{why}");
        assert_eq!(manager.get_guilds().unwrap_err(), why);

        std::fs::write(&path, "").unwrap();
        assert_eq!(manager.status().error, None);
    }
}

/// Discord plays 48 kHz. The sidecar gets there by repeating the nearest sample, which is
/// harmless for a whole ratio (24 kHz) and audible hiss for 44.1 kHz, so the app resamples
/// properly first and the sidecar passes the audio through.
const DISCORD_RATE: u32 = 48_000;

fn at_discord_rate(audio_base64: &str, sample_rate: u32) -> Result<(String, u32), String> {
    use base64::Engine as _;
    use rubato::{FftFixedIn, Resampler};
    if sample_rate == DISCORD_RATE || sample_rate == 0 {
        return Ok((audio_base64.to_string(), sample_rate));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(audio_base64)
        .map_err(|e| format!("bad audio: {e}"))?;
    let samples: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let chunk = 1024;
    let mut resampler =
        FftFixedIn::<f32>::new(sample_rate as usize, DISCORD_RATE as usize, chunk, 2, 1)
            .map_err(|e| format!("resampler: {e}"))?;
    let delay = resampler.output_delay();
    let want = (samples.len() as u64 * DISCORD_RATE as u64 / sample_rate as u64) as usize;
    let mut out = Vec::with_capacity(want + delay + chunk * 2);
    let mut rest = &samples[..];
    while out.len() < want + delay {
        let block: Vec<f32> = if rest.len() >= chunk {
            let (head, tail) = rest.split_at(chunk);
            rest = tail;
            head.to_vec()
        } else {
            let mut padded = rest.to_vec();
            padded.resize(chunk, 0.0);
            rest = &[];
            padded
        };
        let done = resampler
            .process(&[&block[..]], None)
            .map_err(|e| format!("resample: {e}"))?;
        out.extend_from_slice(&done[0]);
    }
    let out = &out[delay..delay + want];
    let bytes: Vec<u8> = out.iter().flat_map(|s| s.to_le_bytes()).collect();
    Ok((
        base64::engine::general_purpose::STANDARD.encode(bytes),
        DISCORD_RATE,
    ))
}

#[cfg(test)]
mod rate_tests {
    use super::*;
    use base64::Engine as _;

    fn encode(s: &[f32]) -> String {
        base64::engine::general_purpose::STANDARD
            .encode(s.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
    }

    fn decode(b: &str) -> Vec<f32> {
        base64::engine::general_purpose::STANDARD
            .decode(b)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    #[test]
    fn a_tone_keeps_its_length_and_pitch_at_48k() {
        let rate = 44_100;
        let tone: Vec<f32> = (0..rate)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.5)
            .collect();
        let (b, r) = at_discord_rate(&encode(&tone), rate).unwrap();
        assert_eq!(r, DISCORD_RATE);
        let out = decode(&b);
        assert_eq!(out.len(), DISCORD_RATE as usize);
        let crossings = out[4800..43200]
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        assert!(
            (350..=354).contains(&crossings),
            "{crossings} rising crossings in 0.8 s"
        );
        let worst = out[4800..43200]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let t = (i + 4800) as f32 / DISCORD_RATE as f32;
                (s - (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.5).abs()
            })
            .fold(0.0, f32::max);
        assert!(worst < 0.01, "worst error {worst}");
    }

    #[test]
    fn audio_already_at_48k_passes_through() {
        let b = encode(&[0.1, 0.2]);
        assert_eq!(
            at_discord_rate(&b, DISCORD_RATE).unwrap(),
            (b, DISCORD_RATE)
        );
    }
}
