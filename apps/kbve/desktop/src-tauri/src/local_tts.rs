//! Local TTS Manager - Communicates with TTS sidecar process
//!
//! The TTS runs in a separate process to avoid ort version conflicts with vad-rs.
//! Communication is via JSON over stdin/stdout pipes.

use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Which backend synthesizes speech.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TtsEngine {
    /// piper ONNX via tts-sidecar (default)
    Piper,
    /// External OpenAI-compatible /v1/audio/speech server (mlx-audio, ...)
    OpenaiCompat,
    /// ZONOS3 Mini on the zonos3-server sidecar (ggml, Metal), started and stopped by the app
    Zonos,
}

impl TtsEngine {
    pub fn from_str_or_default(s: &str) -> Self {
        match s {
            "openai_compat" => Self::OpenaiCompat,
            "zonos" => Self::Zonos,
            _ => Self::Piper,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Piper => "piper",
            Self::OpenaiCompat => "openai_compat",
            Self::Zonos => "zonos",
        }
    }
}

/// TTS voice configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsVoiceConfig {
    pub name: String,
    pub language: String,
}

impl Default for TtsVoiceConfig {
    fn default() -> Self {
        Self {
            name: "en_US-amy-medium".to_string(),
            language: "en-US".to_string(),
        }
    }
}

/// Request types sent to the TTS sidecar
#[derive(Debug, Serialize)]
#[serde(tag = "type")]
enum SidecarRequest {
    #[serde(rename = "load")]
    Load { model_path: String },
    #[serde(rename = "unload")]
    Unload,
    #[serde(rename = "speak")]
    Speak {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_device: Option<String>,
        volume: f32,
    },
    #[serde(rename = "synthesize")]
    Synthesize { text: String },
    #[serde(rename = "list_devices")]
    ListDevices,
    #[allow(dead_code, reason = "sidecar protocol")]
    #[serde(rename = "status")]
    Status,
    #[serde(rename = "shutdown")]
    Shutdown,
}

/// Response types from the TTS sidecar
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum SidecarResponse {
    #[serde(rename = "ok")]
    Ok { message: String },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(rename = "devices")]
    Devices { devices: Vec<String> },
    #[allow(dead_code, reason = "sidecar protocol")]
    #[serde(rename = "status")]
    Status {
        loaded: bool,
        model_path: Option<String>,
    },
    #[serde(rename = "audio")]
    Audio {
        audio_base64: String,
        sample_rate: u32,
    },
}

/// Manages communication with the TTS sidecar process
struct TtsSidecarProcess {
    child: Child,
    model_path: Option<String>,
    binary: PathBuf,
}

impl TtsSidecarProcess {
    fn spawn(sidecar_path: &Path) -> Result<Self, String> {
        info!("Spawning TTS sidecar from: {:?}", sidecar_path);

        // espeak-ng-data lives next to the staged sidecar binaries; piper's
        // phonemizer aborts without it (the crate ships no compiled data).
        let espeak_data_parent = sidecar_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();

        let mut child = Command::new(sidecar_path)
            .env("PIPER_ESPEAKNG_DATA_DIRECTORY", &espeak_data_parent)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()) // Let stderr go to parent for debugging
            .spawn()
            .map_err(|e| crate::utils::sidecar_spawn_error("Local TTS", sidecar_path, e))?;

        // Wait for the ready message
        let stdout = child
            .stdout
            .as_mut()
            .ok_or_else(|| "Failed to get TTS sidecar stdout".to_string())?;
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("Failed to read TTS sidecar ready message: {}", e))?;

        let response: SidecarResponse = serde_json::from_str(&line)
            .map_err(|e| format!("Invalid TTS sidecar response: {}", e))?;

        match response {
            SidecarResponse::Ok { message } => {
                info!("TTS Sidecar ready: {}", message);
            }
            SidecarResponse::Error { message } => {
                return Err(format!("TTS Sidecar failed to start: {}", message));
            }
            _ => {
                return Err("Unexpected response from TTS sidecar".to_string());
            }
        }

        Ok(Self {
            child,
            model_path: None,
            binary: sidecar_path.to_path_buf(),
        })
    }

    fn send_request(&mut self, request: &SidecarRequest) -> Result<SidecarResponse, String> {
        let stdin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| "TTS sidecar stdin not available".to_string())?;

        let json = serde_json::to_string(request)
            .map_err(|e| format!("Failed to serialize request: {}", e))?;

        writeln!(stdin, "{}", json)
            .map_err(|e| format!("Failed to write to TTS sidecar: {}", e))?;
        stdin
            .flush()
            .map_err(|e| format!("Failed to flush TTS sidecar stdin: {}", e))?;

        // Read response
        let stdout = self
            .child
            .stdout
            .as_mut()
            .ok_or_else(|| "TTS sidecar stdout not available".to_string())?;
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("Failed to read TTS sidecar response: {}", e))?;

        // Check for empty response (sidecar likely crashed)
        if line.trim().is_empty() {
            return Err("TTS sidecar returned empty response (may have crashed)".to_string());
        }

        serde_json::from_str(&line).map_err(|e| {
            format!(
                "Invalid TTS sidecar response: {}",
                crate::utils::json_fault(&e)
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

    fn load_model(&mut self, model_path: &str) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::Load {
            model_path: model_path.to_string(),
        })?;

        match response {
            SidecarResponse::Ok { .. } => {
                self.model_path = Some(model_path.to_string());
                Ok(())
            }
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from TTS sidecar".to_string()),
        }
    }

    fn unload_model(&mut self) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::Unload)?;

        match response {
            SidecarResponse::Ok { .. } => {
                self.model_path = None;
                Ok(())
            }
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from TTS sidecar".to_string()),
        }
    }

    fn speak(
        &mut self,
        text: &str,
        output_device: Option<&str>,
        volume: f32,
    ) -> Result<(), String> {
        let response = self.send_request(&SidecarRequest::Speak {
            text: text.to_string(),
            output_device: output_device.map(|s| s.to_string()),
            volume,
        })?;

        match response {
            SidecarResponse::Ok { .. } => Ok(()),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from TTS sidecar".to_string()),
        }
    }

    /// Synthesize audio and return raw samples as base64
    fn synthesize(&mut self, text: &str) -> Result<(String, u32), String> {
        let response = self.send_request(&SidecarRequest::Synthesize {
            text: text.to_string(),
        })?;

        match response {
            SidecarResponse::Audio {
                audio_base64,
                sample_rate,
            } => Ok((audio_base64, sample_rate)),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from TTS sidecar".to_string()),
        }
    }

    fn list_devices(&mut self) -> Result<Vec<String>, String> {
        let response = self.send_request(&SidecarRequest::ListDevices)?;

        match response {
            SidecarResponse::Devices { devices } => Ok(devices),
            SidecarResponse::Error { message } => Err(message),
            _ => Err("Unexpected response from TTS sidecar".to_string()),
        }
    }

    fn shutdown(&mut self) {
        if let Err(e) = self.send_request(&SidecarRequest::Shutdown) {
            warn!("Error sending shutdown to TTS sidecar: {}", e);
        }
        if let Err(e) = self.child.wait() {
            warn!("Error waiting for TTS sidecar to exit: {}", e);
        }
    }

    fn is_loaded(&self) -> bool {
        self.model_path.is_some()
    }
}

impl Drop for TtsSidecarProcess {
    fn drop(&mut self) {
        info!("Dropping TTS sidecar process");
        self.shutdown();
    }
}

/// Thread-safe manager for the TTS sidecar
pub enum SpeakingVoice {
    Server(String),
    Local(PathBuf),
}

pub struct LocalTtsManager {
    sidecar: Mutex<Option<TtsSidecarProcess>>,
    sidecar_path: PathBuf,
    kokoro_sidecar_path: PathBuf,
    output_device: Mutex<Option<String>>,
    /// Track the loaded model path so we can reload after crash
    loaded_model_path: Mutex<Option<PathBuf>>,
    engine: Mutex<TtsEngine>,
    /// Base URL for the OpenAI-compatible engine (e.g. http://localhost:8000/v1)
    endpoint_url: Mutex<String>,
    /// Model id sent to the OpenAI-compatible server
    http_model: Mutex<String>,
    /// Optional voice name sent to the OpenAI-compatible server
    http_voice: Mutex<String>,
    zonos_binary_path: PathBuf,
    zonos_dir: Mutex<Option<PathBuf>>,
    zonos_process: Mutex<Option<Child>>,
    /// Held for a whole start, so only one runs; a stop never takes it.
    zonos_starting: Mutex<()>,
    /// Bumped by each stop, so a start in flight gives up and its server goes.
    zonos_stops: AtomicU64,
    zonos_failed_at: Mutex<Option<Instant>>,
    zonos_voice_file: Mutex<String>,
}

const ZONOS_PORT: u16 = 18435;
const ZONOS_MODEL: &str = "zonos3";
/// Fields of `voice.json` in the model folder replace these, read on every line, so the voice
/// is tuned without a rebuild. Sakura from the release's default voices, calm (dose 4) in a
/// slightly cleaner room, as the studio voices her; the steering needs steer.gguf.
const ZONOS_VOICE_FILE: &str = "voice.json";

fn zonos_voice_default() -> serde_json::Value {
    serde_json::json!({
        "voice": "default_c5e098c322aae901",
        "seed": 42,
        "speaker_mode": "embedding",
        "controls": {"emotions.serene": 4, "room.clean": 1},
    })
}
const ZONOS_FILES: [&str; 4] = [
    "backbone-ptq.gguf",
    "zac-keep2.gguf",
    "spk-encoder.gguf",
    "steer.gguf",
];
const ZONOS_RETRY: Duration = Duration::from_secs(30);
const ZONOS_STARTUP: Duration = Duration::from_secs(90);
/// The server outlives a crashed or quit app unless something kills it: this shell holds the
/// app's pipe and kills the server when the pipe closes.
const ZONOS_WATCH: &str = r#"exec 3<&0; "$0" "$@" </dev/null >/dev/null 2>&1 & pid=$!; (read _ <&3; kill $pid 2>/dev/null; i=0; while kill -0 $pid 2>/dev/null && [ $i -lt 20 ]; do sleep 0.25; i=$((i+1)); done; kill -9 $pid 2>/dev/null) & wait $pid"#;

impl LocalTtsManager {
    pub fn new(
        sidecar_path: PathBuf,
        kokoro_sidecar_path: PathBuf,
        zonos_binary_path: PathBuf,
    ) -> Self {
        Self {
            sidecar: Mutex::new(None),
            sidecar_path,
            kokoro_sidecar_path,
            output_device: Mutex::new(None),
            loaded_model_path: Mutex::new(None),
            engine: Mutex::new(TtsEngine::Piper),
            endpoint_url: Mutex::new("http://localhost:8000/v1".to_string()),
            http_model: Mutex::new("mlx-community/chatterbox-turbo-fp16".to_string()),
            http_voice: Mutex::new(String::new()),
            zonos_binary_path,
            zonos_dir: Mutex::new(None),
            zonos_process: Mutex::new(None),
            zonos_starting: Mutex::new(()),
            zonos_stops: AtomicU64::new(0),
            zonos_failed_at: Mutex::new(None),
            zonos_voice_file: Mutex::new(String::new()),
        }
    }

    pub fn set_zonos_dir(&self, dir: PathBuf) {
        *self.zonos_dir.lock().unwrap() = Some(dir);
    }

    fn zonos_base() -> String {
        format!("http://127.0.0.1:{}/v1", ZONOS_PORT)
    }

    /// Starts the ZONOS3 server unless it runs; a failed start is not retried for a while, so
    /// speech falls back to the local voice instead of waiting on every line.
    pub fn zonos_ensure(&self) -> Result<(), String> {
        let _starting = self.zonos_starting.lock().unwrap();
        {
            let mut guard = self.zonos_process.lock().unwrap();
            if let Some(child) = guard.as_mut() {
                if matches!(child.try_wait(), Ok(None)) {
                    return Ok(());
                }
                warn!("ZONOS3 server exited, restarting");
                *guard = None;
            }
        }
        if Self::answers(&Self::zonos_base()) {
            return Ok(());
        }
        if let Some(at) = *self.zonos_failed_at.lock().unwrap() {
            if at.elapsed() < ZONOS_RETRY {
                return Err("ZONOS3 server failed to start moments ago".to_string());
            }
        }
        let stops = self.zonos_stops.load(Ordering::SeqCst);
        let started = self.zonos_spawn(stops);
        if self.zonos_stops.load(Ordering::SeqCst) != stops {
            return Err("ZONOS3 was stopped while it started".to_string());
        }
        *self.zonos_failed_at.lock().unwrap() = started.is_err().then(Instant::now);
        let mut child = started?;
        let mut guard = self.zonos_process.lock().unwrap();
        if self.zonos_stops.load(Ordering::SeqCst) != stops {
            Self::zonos_kill(&mut child);
            return Err("ZONOS3 was stopped while it started".to_string());
        }
        *guard = Some(child);
        Ok(())
    }

    fn zonos_kill(child: &mut Child) {
        drop(child.stdin.take());
        let _ = child.wait();
    }

    fn zonos_spawn(&self, stops: u64) -> Result<Child, String> {
        let dir = self
            .zonos_dir
            .lock()
            .unwrap()
            .clone()
            .ok_or("ZONOS3 model folder is not set")?;
        if let Some(missing) = ZONOS_FILES.iter().find(|f| !dir.join(f).is_file()) {
            return Err(format!("ZONOS3 needs {} in {}", missing, dir.display()));
        }
        if let Some(why) = crate::utils::sidecar_missing("ZONOS3", &self.zonos_binary_path) {
            return Err(why);
        }
        info!("Starting ZONOS3 server from {}", dir.display());
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(ZONOS_WATCH)
            .arg(&self.zonos_binary_path)
            .arg(dir.join(ZONOS_FILES[0]))
            .arg("--zac")
            .arg(dir.join(ZONOS_FILES[1]))
            .arg("--tts-default-voices-dir")
            .arg(dir.join("voices"))
            .args(["--host", "127.0.0.1", "--port", &ZONOS_PORT.to_string()])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to spawn zonos3-server: {}", e))?;
        let deadline = Instant::now() + ZONOS_STARTUP;
        while !Self::answers(&Self::zonos_base()) {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("zonos3-server exited during startup: {}", status));
            }
            if self.zonos_stops.load(Ordering::SeqCst) != stops {
                Self::zonos_kill(&mut child);
                return Err("ZONOS3 was stopped while it started".to_string());
            }
            if Instant::now() > deadline {
                Self::zonos_kill(&mut child);
                return Err("zonos3-server did not answer within 90s".to_string());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        info!("ZONOS3 server ready on port {}", ZONOS_PORT);
        Ok(child)
    }

    /// The default voice with `voice.json`'s fields over it; a changed file is a different
    /// voice, so the kept holding lines go.
    fn zonos_voice(&self) -> serde_json::Map<String, serde_json::Value> {
        let file = self
            .zonos_dir
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(ZONOS_VOICE_FILE)).ok())
            .unwrap_or_default();
        let mut last = self.zonos_voice_file.lock().unwrap();
        if *last != file {
            crate::holding_lines::forget();
            *last = file.clone();
        }
        drop(last);
        zonos_voice_over(&file)
    }

    pub fn zonos_voice_settings(&self) -> ZonosVoice {
        zonos_voice_of(&self.zonos_voice())
    }

    pub fn set_zonos_voice_settings(&self, voice: &ZonosVoice) -> Result<(), String> {
        let dir = self
            .zonos_dir
            .lock()
            .unwrap()
            .clone()
            .ok_or("ZONOS3 model folder is not set")?;
        let path = dir.join(ZONOS_VOICE_FILE);
        let file = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::write(&path, zonos_voice_file_with(&file, voice))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The server's voices, starting it if need be.
    pub fn zonos_speakers(&self) -> Result<Vec<ZonosSpeaker>, String> {
        self.zonos_ensure()?;
        let url = format!("http://127.0.0.1:{}/v2/speakers", ZONOS_PORT);
        let list: serde_json::Value = Self::http_client()?
            .get(&url)
            .send()
            .and_then(|r| r.json())
            .map_err(|e| format!("{url}: {e}"))?;
        Ok(list["speakers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some(ZonosSpeaker {
                    id: s["id"].as_str()?.to_string(),
                    label: s["label"].as_str()?.to_string(),
                })
            })
            .collect())
    }

    fn zonos_stop(&self) {
        self.zonos_stops.fetch_add(1, Ordering::SeqCst);
        let taken = self.zonos_process.lock().unwrap().take();
        if let Some(mut child) = taken {
            info!("Stopping ZONOS3 server");
            Self::zonos_kill(&mut child);
        }
    }

    pub fn engine(&self) -> TtsEngine {
        *self.engine.lock().unwrap()
    }

    /// The local voice stays loaded under the server: it speaks whenever the server is down.
    pub fn set_engine(&self, engine: TtsEngine) {
        let mut current = self.engine.lock().unwrap();
        if *current != engine {
            crate::holding_lines::forget();
        }
        let left_zonos = *current == TtsEngine::Zonos && engine != TtsEngine::Zonos;
        *current = engine;
        drop(current);
        if left_zonos {
            self.zonos_stop();
        }
    }

    pub fn endpoint_url(&self) -> String {
        self.endpoint_url.lock().unwrap().clone()
    }

    pub fn set_endpoint_url(&self, url: String) {
        Self::replace_voice_setting(&self.endpoint_url, url);
    }

    /// A changed server setting is a different voice, so lines kept in the old one go.
    fn replace_voice_setting(slot: &Mutex<String>, value: String) {
        let mut current = slot.lock().unwrap();
        if *current != value {
            crate::holding_lines::forget();
            *current = value;
        }
    }

    pub fn http_model(&self) -> String {
        self.http_model.lock().unwrap().clone()
    }

    pub fn set_http_model(&self, model: String) {
        Self::replace_voice_setting(&self.http_model, model);
    }

    pub fn http_voice(&self) -> String {
        self.http_voice.lock().unwrap().clone()
    }

    pub fn set_http_voice(&self, voice: String) {
        Self::replace_voice_setting(&self.http_voice, voice);
    }

    fn http_client() -> Result<reqwest::blocking::Client, String> {
        reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))
    }

    /// Fetch synthesized speech from the OpenAI-compatible server as WAV bytes.
    fn http_fetch_wav(&self, text: &str) -> Result<Vec<u8>, String> {
        let base = self.server_base();
        let zonos = self.engine() == TtsEngine::Zonos;
        let (model, voice) = if zonos {
            (ZONOS_MODEL.to_string(), String::new())
        } else {
            (self.http_model(), self.http_voice())
        };

        let mut body = serde_json::json!({
            "model": model,
            "input": text,
            "response_format": "wav",
        });
        if !voice.trim().is_empty() {
            body["voice"] = serde_json::json!(voice.trim());
        }
        if zonos {
            for (key, value) in self.zonos_voice() {
                body[key] = value;
            }
        }

        let resp = Self::http_client()?
            .post(format!("{}/audio/speech", base))
            .json(&body)
            .send()
            .map_err(|e| format!("TTS server request failed ({}): {}", base, e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            // A server's error body can quote the text it was sent.
            let detail = resp.text().unwrap_or_default();
            return Err(format!(
                "TTS server returned HTTP {}, {} bytes",
                status,
                detail.len()
            ));
        }

        resp.bytes()
            .map(|b| b.to_vec())
            .map_err(|e| format!("Failed to read TTS server response: {}", e))
    }

    /// Decode WAV bytes to mono f32 samples + sample rate.
    fn decode_wav_mono(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
        let mut reader = hound::WavReader::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("Invalid WAV from TTS server: {}", e))?;
        let spec = reader.spec();
        let channels = spec.channels.max(1) as usize;

        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("WAV decode error: {}", e))?,
            hound::SampleFormat::Int => {
                let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / scale))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("WAV decode error: {}", e))?
            }
        };

        let mono: Vec<f32> = if channels == 1 {
            interleaved
        } else {
            interleaved
                .chunks(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                .collect()
        };

        Ok((leveled(evened(mono, spec.sample_rate)), spec.sample_rate))
    }

    fn wav_bytes(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut out = std::io::Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut out, spec).map_err(|e| e.to_string())?;
        for s in samples {
            w.write_sample(*s).map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }

    fn play_wav_bytes(&self, bytes: Vec<u8>, volume: f32) -> Result<(), String> {
        use cpal::traits::{DeviceTrait, HostTrait};
        use rodio::OutputStreamBuilder;

        let selected = self.output_device.lock().unwrap().clone();
        let stream_builder = match selected.as_deref() {
            Some(name) if name != "Default" => {
                let host = crate::audio_toolkit::get_cpal_host();
                let device = host.output_devices().ok().and_then(|mut devices| {
                    devices.find(|d| d.name().map(|n| n == name).unwrap_or(false))
                });
                match device {
                    Some(device) => OutputStreamBuilder::from_device(device)
                        .map_err(|e| format!("Failed to open output device: {}", e))?,
                    None => {
                        warn!("Output device '{}' not found, using default", name);
                        OutputStreamBuilder::from_default_device()
                            .map_err(|e| format!("Failed to open default output: {}", e))?
                    }
                }
            }
            _ => OutputStreamBuilder::from_default_device()
                .map_err(|e| format!("Failed to open default output: {}", e))?,
        };

        let stream_handle = stream_builder
            .open_stream()
            .map_err(|e| format!("Failed to open audio stream: {}", e))?;
        let mixer = stream_handle.mixer();

        let sink = rodio::play(mixer, std::io::Cursor::new(bytes))
            .map_err(|e| format!("Failed to play TTS audio: {}", e))?;
        sink.set_volume(volume);
        sink.sleep_until_end();
        Ok(())
    }

    /// Kokoro and Paradee, its distilled form, both run in the Kokoro sidecar.
    fn is_kokoro_model(path: &Path) -> bool {
        let p = path.to_string_lossy().to_lowercase();
        p.contains("kokoro") || p.contains("paradee")
    }

    /// Which sidecar binary serves the given model.
    fn binary_for_model(&self, model_path: &Path) -> PathBuf {
        if Self::is_kokoro_model(model_path) {
            self.kokoro_sidecar_path.clone()
        } else {
            self.sidecar_path.clone()
        }
    }

    /// Which sidecar binary serves the currently loaded model.
    fn active_binary(&self) -> PathBuf {
        let guard = self.loaded_model_path.lock().unwrap();
        match guard.as_ref() {
            Some(p) if Self::is_kokoro_model(p) => self.kokoro_sidecar_path.clone(),
            _ => self.sidecar_path.clone(),
        }
    }

    /// Get the sidecar, spawning it if necessary or if it crashed
    fn ensure_sidecar(&self) -> Result<(), String> {
        self.ensure_sidecar_binary(&self.active_binary())
    }

    fn ensure_sidecar_binary(&self, binary: &Path) -> Result<(), String> {
        let mut guard = self.sidecar.lock().unwrap();

        // Respawn when dead, absent, or running the wrong backend binary
        let needs_respawn = match guard.as_mut() {
            Some(sidecar) => !sidecar.is_alive() || sidecar.binary != binary,
            None => true,
        };

        if needs_respawn {
            // Clear the old sidecar if any
            let was_running = guard.is_some();
            if let Some(mut old) = guard.take() {
                if old.is_alive() {
                    info!("Switching TTS sidecar backend, shutting down old process");
                    old.shutdown();
                } else {
                    warn!("TTS sidecar crashed, respawning...");
                }
            }

            info!("Starting TTS sidecar process: {:?}", binary);
            let mut sidecar = TtsSidecarProcess::spawn(binary)?;

            // If we had a model loaded before the crash, reload it — but only
            // when it belongs to this backend (not when switching backends)
            if was_running {
                let model_path_guard = self.loaded_model_path.lock().unwrap();
                if let Some(ref model_path) = *model_path_guard {
                    if self.binary_for_model(model_path) == binary {
                        info!("Reloading TTS model after crash: {:?}", model_path);
                        if let Err(e) = sidecar.load_model(&model_path.to_string_lossy()) {
                            error!("Failed to reload TTS model after crash: {}", e);
                            // Don't fail - the sidecar is running, just without a model
                        }
                    }
                }
            }

            *guard = Some(sidecar);
        }
        Ok(())
    }

    pub fn load_model(&self, model_path: &Path) -> Result<(), String> {
        info!(
            "LocalTtsManager::load_model() called with path: {:?}",
            model_path
        );

        // Verify the file exists first (check for both .onnx and .onnx.json)
        let onnx_path = model_path;
        let json_path = model_path.with_extension("onnx.json");

        if !onnx_path.exists() {
            let err = format!("Model file does not exist: {:?}", onnx_path);
            error!("{}", err);
            return Err(err);
        }

        // Piper models need a JSON config next to the onnx; kokoro does not
        // (its sidecar looks for a voices/ directory instead).
        if !Self::is_kokoro_model(model_path) && !json_path.exists() {
            // Try the alternate naming convention
            let alt_json_path = PathBuf::from(format!("{}.json", onnx_path.display()));
            if !alt_json_path.exists() {
                let err = format!(
                    "Model config file does not exist: {:?} or {:?}",
                    json_path, alt_json_path
                );
                error!("{}", err);
                return Err(err);
            }
        }

        self.ensure_sidecar_binary(&self.binary_for_model(model_path))?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "TTS sidecar not available".to_string())?;

        let result = sidecar.load_model(&model_path.to_string_lossy());

        // Track the loaded model path for crash recovery
        if result.is_ok() {
            crate::holding_lines::forget();
            let mut model_path_guard = self.loaded_model_path.lock().unwrap();
            *model_path_guard = Some(model_path.to_path_buf());
        }

        result
    }

    pub fn unload_model(&self) {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(ref mut sidecar) = *guard {
            if let Err(e) = sidecar.unload_model() {
                error!("Failed to unload TTS model: {}", e);
            }
        }
        // Clear the tracked model path
        let mut model_path_guard = self.loaded_model_path.lock().unwrap();
        *model_path_guard = None;
    }

    pub fn is_loaded(&self) -> bool {
        self.local_loaded() || (self.engine() != TtsEngine::Piper && self.http_server_reachable())
    }

    fn local_loaded(&self) -> bool {
        let guard = self.sidecar.lock().unwrap();
        guard.as_ref().map(|s| s.is_loaded()).unwrap_or(false)
    }

    /// The external server speaks when it is chosen, unless it is down and a local voice
    /// is loaded to stand in for it.
    fn uses_server(&self) -> bool {
        if self.engine() == TtsEngine::Zonos {
            if let Err(e) = self.zonos_ensure() {
                warn!("ZONOS3 unavailable: {}", e);
            }
        }
        self.engine() != TtsEngine::Piper && (!self.local_loaded() || self.http_server_reachable())
    }

    fn server_base(&self) -> String {
        match self.engine() {
            TtsEngine::Zonos => Self::zonos_base(),
            _ => self.endpoint_url().trim_end_matches('/').to_string(),
        }
    }

    fn http_server_reachable(&self) -> bool {
        Self::answers(&self.server_base())
    }

    /// Any HTTP response (even 404) means the server is up; only connection
    /// failures count as unreachable.
    fn answers(base: &str) -> bool {
        let client = match reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(3))
            .build()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        client.get(format!("{}/models", base)).send().is_ok()
    }

    /// The server's model name when it is what speaks, else the loaded local voice's file.
    /// Blocks on a reachability check, so it is called off the main thread.
    pub fn speaking_voice(&self) -> Option<SpeakingVoice> {
        if self.engine() == TtsEngine::Zonos && self.http_server_reachable() {
            return Some(SpeakingVoice::Server("ZONOS3".to_string()));
        }
        if self.engine() == TtsEngine::OpenaiCompat && self.uses_server() {
            let model = self.http_model();
            return (!model.is_empty()).then_some(SpeakingVoice::Server(model));
        }
        self.loaded_model_path
            .lock()
            .unwrap()
            .clone()
            .map(SpeakingVoice::Local)
    }

    /// Set the output device for TTS playback
    pub fn set_output_device(&self, device: Option<String>) {
        let mut guard = self.output_device.lock().unwrap();
        *guard = device;
    }

    /// Get the current output device
    pub fn get_output_device(&self) -> Option<String> {
        let guard = self.output_device.lock().unwrap();
        guard.clone()
    }

    /// Speak the given text
    pub fn speak(&self, text: &str, volume: f32) -> Result<(), String> {
        if self.uses_server() {
            let (samples, rate) = Self::decode_wav_mono(&self.http_fetch_wav(text)?)?;
            return self.play_wav_bytes(Self::wav_bytes(&samples, rate)?, volume);
        }

        self.ensure_sidecar()?;

        let output_device = self.output_device.lock().unwrap().clone();

        let result = {
            let mut guard = self.sidecar.lock().unwrap();
            let sidecar = guard
                .as_mut()
                .ok_or_else(|| "TTS sidecar not available".to_string())?;
            sidecar.speak(text, output_device.as_deref(), volume)
        };

        // If we got a broken pipe or empty response, the sidecar crashed - try to recover once
        if let Err(ref e) = result {
            if e.contains("Broken pipe") || e.contains("empty response") || e.contains("crashed") {
                warn!("TTS sidecar appears to have crashed during speak, attempting recovery...");

                // Force respawn by clearing the sidecar
                {
                    let mut guard = self.sidecar.lock().unwrap();
                    *guard = None;
                }

                // Try to respawn and retry
                self.ensure_sidecar()?;

                let output_device = self.output_device.lock().unwrap().clone();
                let mut guard = self.sidecar.lock().unwrap();
                let sidecar = guard
                    .as_mut()
                    .ok_or_else(|| "TTS sidecar not available after recovery".to_string())?;

                return sidecar.speak(text, output_device.as_deref(), volume);
            }
        }

        result
    }

    /// Synthesize audio and return as base64-encoded samples
    /// Returns (audio_base64, sample_rate)
    pub fn synthesize(&self, text: &str) -> Result<(String, u32), String> {
        if self.uses_server() {
            use base64::Engine as _;
            let wav = self.http_fetch_wav(text)?;
            let (samples, sample_rate) = Self::decode_wav_mono(&wav)?;
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let audio_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            return Ok((audio_base64, sample_rate));
        }

        self.ensure_sidecar()?;

        let result = {
            let mut guard = self.sidecar.lock().unwrap();
            let sidecar = guard
                .as_mut()
                .ok_or_else(|| "TTS sidecar not available".to_string())?;
            sidecar.synthesize(text)
        };

        // If we got a broken pipe or empty response, the sidecar crashed - try to recover once
        if let Err(ref e) = result {
            if e.contains("Broken pipe") || e.contains("empty response") || e.contains("crashed") {
                warn!(
                    "TTS sidecar appears to have crashed during synthesize, attempting recovery..."
                );

                // Force respawn by clearing the sidecar
                {
                    let mut guard = self.sidecar.lock().unwrap();
                    *guard = None;
                }

                // Try to respawn and retry
                self.ensure_sidecar()?;

                let mut guard = self.sidecar.lock().unwrap();
                let sidecar = guard
                    .as_mut()
                    .ok_or_else(|| "TTS sidecar not available after recovery".to_string())?;

                // Reload the model the fresh sidecar knows nothing about.
                let model_path = self.loaded_model_path.lock().unwrap().clone();
                if let Some(ref path) = model_path {
                    info!("Reloading TTS model after crash recovery: {:?}", path);
                    sidecar.load_model(&path.to_string_lossy())?;
                } else {
                    return Err("No TTS model was loaded before crash".to_string());
                }

                return sidecar.synthesize(text);
            }
        }

        result
    }

    /// List available output devices
    pub fn list_devices(&self) -> Result<Vec<String>, String> {
        self.ensure_sidecar()?;

        let mut guard = self.sidecar.lock().unwrap();
        let sidecar = guard
            .as_mut()
            .ok_or_else(|| "TTS sidecar not available".to_string())?;

        sidecar.list_devices()
    }

    /// Get sample rate (for compatibility)
    pub fn sample_rate(&self) -> u32 {
        22050 // Piper default sample rate
    }

    /// Shutdown the sidecar process
    pub fn shutdown(&self) {
        let mut guard = self.sidecar.lock().unwrap();
        if let Some(mut sidecar) = guard.take() {
            sidecar.shutdown();
        }
        drop(guard);
        self.zonos_stop();
    }
}

impl Default for LocalTtsManager {
    fn default() -> Self {
        // Default path - will be set properly from tauri config
        Self::new(
            PathBuf::from("tts-sidecar"),
            PathBuf::from("kokoro-sidecar"),
            PathBuf::from("zonos3-server"),
        )
    }
}

impl Drop for LocalTtsManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The local voice Discord replies use when none is loaded and the last one chosen is not
/// installed.
const WARM_VOICE: &str = "paradee-8m";

/// Loads the downloaded Paradee voice when no voice is loaded, so the first spoken reply
/// does not wait on, or fail for, a model nobody loaded.
pub fn warm_voice(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(tts) = app.try_state::<std::sync::Arc<LocalTtsManager>>() else {
        warn!("voice not warmed: no TTS manager yet");
        return;
    };
    if tts.engine() == TtsEngine::Zonos {
        match tts.zonos_ensure() {
            Ok(()) => return info!("voice warmed: ZONOS3 server"),
            Err(e) => warn!("ZONOS3 not started, warming the local voice: {e}"),
        }
    }
    if tts.engine() == TtsEngine::OpenaiCompat && tts.http_server_reachable() {
        info!("voice not warmed: the external speech server answers");
        return;
    }
    if tts.local_loaded() {
        info!("voice already loaded");
        return;
    }
    let Some(models) =
        app.try_state::<std::sync::Arc<crate::onichan_models::OnichanModelManager>>()
    else {
        warn!("voice not warmed: no model manager yet");
        return;
    };
    let chosen = crate::commands::sidecar_config::get_sidecar_quick_config(app.clone())
        .last_tts_model_id
        .filter(|id| models.get_tts_models().iter().any(|m| &m.id == id));
    let path = match chosen
        .iter()
        .map(String::as_str)
        .chain([WARM_VOICE])
        .find_map(|id| models.get_model_path(id).ok())
    {
        Some(p) => p,
        None => {
            info!("voice not warmed: no local voice installed");
            return;
        }
    };
    match tts.load_model(&path) {
        Ok(()) => info!("voice warmed: {}", path.display()),
        Err(e) => warn!("voice not warmed: {e}"),
    }
}

/// Server voices differ in loudness (ZONOS3 peaks near 0.25, Kokoro near 0.95), so a line from
/// the server is brought to one peak; gain is capped so near-silence is not raised into noise.
const LEVEL_PEAK: f32 = 0.9;
const LEVEL_MAX_GAIN: f32 = 8.0;

/// ZONOS3 opens a line on its loudest word (about four times the rest with a calm mood), so
/// any 20 ms stretch above 1.8 times the line's median voiced level is turned down, falling
/// at once and recovering over about 150 ms, a window early so the drop lands before the word.
const EVEN_WINDOW_PER_SEC: u32 = 50;
const EVEN_CEILING: f32 = 1.8;
const EVEN_VOICED: f32 = 0.01;
const EVEN_RELEASE: f32 = 0.15;

fn evened(mut samples: Vec<f32>, rate: u32) -> Vec<f32> {
    let win = (rate / EVEN_WINDOW_PER_SEC).max(1) as usize;
    let env: Vec<f32> = samples
        .chunks(win)
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let mut voiced: Vec<f32> = env.iter().copied().filter(|e| *e > EVEN_VOICED).collect();
    if voiced.is_empty() {
        return samples;
    }
    voiced.sort_by(f32::total_cmp);
    let ceiling = voiced[voiced.len() / 2] * EVEN_CEILING;
    let mut g = 1.0f32;
    let smooth: Vec<f32> = env
        .iter()
        .map(|e| {
            let want = if *e > 0.0 {
                (ceiling / e).min(1.0)
            } else {
                1.0
            };
            g = if want < g {
                want
            } else {
                g + (want - g) * EVEN_RELEASE
            };
            g
        })
        .collect();
    let gains: Vec<f32> = (0..smooth.len())
        .map(|i| {
            smooth[i..(i + 3).min(smooth.len())]
                .iter()
                .copied()
                .fold(1.0, f32::min)
        })
        .collect();
    let last = gains.len() - 1;
    for (i, s) in samples.iter_mut().enumerate() {
        let at = i as f32 / win as f32;
        let j = (at as usize).min(last);
        let (g0, g1) = (gains[j], gains[(j + 1).min(last)]);
        *s *= g0 + (g1 - g0) * (at - j as f32);
    }
    samples
}

fn leveled(mut samples: Vec<f32>) -> Vec<f32> {
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let gain = (LEVEL_PEAK / peak).min(LEVEL_MAX_GAIN);
        samples.iter_mut().for_each(|s| *s *= gain);
    }
    samples
}

#[cfg(test)]
mod level_tests {
    use super::*;

    #[test]
    fn a_quiet_server_line_is_brought_up_and_a_loud_one_down() {
        let up = leveled(vec![0.1, -0.25, 0.05]);
        assert!((up[1] + LEVEL_PEAK).abs() < 1e-6);
        let down = leveled(vec![1.3, -0.2]);
        assert!((down[0] - LEVEL_PEAK).abs() < 1e-6);
        let hiss = leveled(vec![0.001, -0.002]);
        assert!((hiss[1] + 0.002 * LEVEL_MAX_GAIN).abs() < 1e-6);
        assert_eq!(leveled(vec![0.0; 3]), vec![0.0; 3]);
    }

    #[test]
    fn a_loud_opening_word_is_brought_near_the_rest() {
        let rate = 1000;
        let tone =
            |amp: f32, ms: usize| (0..ms).map(move |i| amp * if i % 2 == 0 { 1.0 } else { -1.0 });
        let line: Vec<f32> = tone(0.8, 400).chain(tone(0.2, 1600)).collect();
        let out = evened(line.clone(), rate);
        let rms = |s: &[f32]| (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
        assert!(rms(&out[100..300]) < 0.2 * EVEN_CEILING + 0.01);
        assert!(
            (rms(&out[1000..1800]) - 0.2).abs() < 0.01,
            "the body is left alone"
        );
        assert_eq!(evened(vec![0.0; 100], rate), vec![0.0; 100]);
    }

    #[test]
    fn leveled_audio_survives_a_wav_round_trip() {
        let bytes = LocalTtsManager::wav_bytes(&[0.1, -0.2, 0.05], 44100).unwrap();
        let (back, rate) = LocalTtsManager::decode_wav_mono(&bytes).unwrap();
        assert_eq!(rate, 44100);
        assert!((back[1] + LEVEL_PEAK).abs() < 1e-6);
    }
}

const CALM: &str = "emotions.serene";
const ROOM: &str = "room.clean";
const PACE: &str = "delivery.tempo";

/// The ZONOS3 voice as the Discord settings tune it: one of the server's voices, a seed, and
/// the studio's calm (0..8), room (-4..6, phone to studio) and pace (-3..3) controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ZonosVoice {
    pub voice: String,
    pub seed: u32,
    pub calm: f32,
    pub room: f32,
    pub pace: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct ZonosSpeaker {
    pub id: String,
    pub label: String,
}

fn zonos_voice_of(map: &serde_json::Map<String, serde_json::Value>) -> ZonosVoice {
    let control = |key: &str| map["controls"][key].as_f64().unwrap_or(0.0) as f32;
    ZonosVoice {
        voice: map["voice"].as_str().unwrap_or_default().to_string(),
        seed: map["seed"].as_u64().unwrap_or(42) as u32,
        calm: control(CALM),
        room: control(ROOM),
        pace: control(PACE),
    }
}

/// `voice.json` after the tuned fields are written into it; anything else in it is kept.
fn zonos_voice_file_with(file: &str, v: &ZonosVoice) -> String {
    let mut map = match serde_json::from_str::<serde_json::Value>(file) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    map.insert("voice".into(), serde_json::json!(v.voice));
    map.insert("seed".into(), serde_json::json!(v.seed));
    let mut controls = zonos_voice_over(file)["controls"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (key, value) in [(CALM, v.calm), (ROOM, v.room), (PACE, v.pace)] {
        controls.insert(key.into(), serde_json::json!(value));
    }
    map.insert("controls".into(), serde_json::Value::Object(controls));
    serde_json::to_string_pretty(&map).unwrap_or_default()
}

fn zonos_voice_over(file: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut voice = match zonos_voice_default() {
        serde_json::Value::Object(m) => m,
        _ => unreachable!(),
    };
    match serde_json::from_str::<serde_json::Value>(file) {
        Ok(serde_json::Value::Object(over)) => voice.extend(over),
        _ if file.trim().is_empty() => {}
        _ => warn!("{ZONOS_VOICE_FILE} is not a JSON object; using the default voice"),
    }
    voice
}

#[cfg(all(test, unix))]
mod zonos_tests {
    use super::*;

    fn alive(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .status()
            .is_ok_and(|s| s.success())
    }

    #[test]
    fn the_server_dies_with_the_pipe_and_ends_its_watch() {
        let pid_file = std::env::temp_dir().join(format!("zonos-watch-{}", std::process::id()));
        let mut watch = Command::new("/bin/sh")
            .arg("-c")
            .arg(ZONOS_WATCH)
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!("echo $$ > {}; exec sleep 30", pid_file.display()))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pid = String::new();
        for _ in 0..50 {
            pid = std::fs::read_to_string(&pid_file)
                .unwrap_or_default()
                .trim()
                .to_string();
            if !pid.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(alive(&pid));
        assert!(matches!(watch.try_wait(), Ok(None)));
        drop(watch.stdin.take());
        watch.wait().unwrap();
        assert!(!alive(&pid));
        let _ = std::fs::remove_file(pid_file);
    }

    #[test]
    fn a_server_that_ignores_term_is_killed() {
        let mut watch = Command::new("/bin/sh")
            .arg("-c")
            .arg(ZONOS_WATCH)
            .arg("/bin/sh")
            .arg("-c")
            .arg("trap '' TERM; while :; do sleep 1; done")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let left = Instant::now();
        LocalTtsManager::zonos_kill(&mut watch);
        assert!(left.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn voice_json_fields_replace_the_default() {
        let v = zonos_voice_over(r#"{"controls": {"delivery.tempo": 1}, "seed": 7}"#);
        assert_eq!(v["seed"], 7);
        assert_eq!(v["controls"], serde_json::json!({"delivery.tempo": 1}));
        assert_eq!(v["voice"], zonos_voice_default()["voice"]);
        assert_eq!(zonos_voice_over("not json")["seed"], 42);
        assert_eq!(zonos_voice_over("")["seed"], 42);
    }

    #[test]
    fn tuned_fields_go_into_voice_json_and_the_rest_stays() {
        let v = ZonosVoice {
            voice: "default_x".into(),
            seed: 7,
            calm: 2.0,
            room: 2.0,
            pace: 1.0,
        };
        let file = zonos_voice_file_with(
            r#"{"speaker_mode": "reference", "controls": {"texture.soft": 3}}"#,
            &v,
        );
        let back = zonos_voice_over(&file);
        assert_eq!(zonos_voice_of(&back), v);
        assert_eq!(back["speaker_mode"], "reference");
        assert_eq!(back["controls"]["texture.soft"], 3);
        let fresh = zonos_voice_over(&zonos_voice_file_with("", &v));
        assert_eq!(fresh["speaker_mode"], "embedding");
        assert_eq!(zonos_voice_of(&zonos_voice_over("")).calm, 4.0);
    }

    #[test]
    fn leaving_zonos_does_not_wait_on_a_slow_start() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::Arc;
        if LocalTtsManager::answers(&LocalTtsManager::zonos_base()) {
            return;
        }
        let dir = std::env::temp_dir().join(format!("zonos-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ZONOS_FILES {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let server = dir.join("server");
        std::fs::write(&server, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tts = Arc::new(LocalTtsManager::new(
            PathBuf::from("tts-sidecar"),
            PathBuf::from("kokoro-sidecar"),
            server,
        ));
        tts.set_zonos_dir(dir.clone());
        tts.set_engine(TtsEngine::Zonos);
        let starting = Arc::clone(&tts);
        let start = std::thread::spawn(move || starting.zonos_ensure());
        std::thread::sleep(Duration::from_millis(500));
        let left = Instant::now();
        tts.set_engine(TtsEngine::Piper);
        assert!(left.elapsed() < Duration::from_secs(1));
        assert!(start.join().unwrap().is_err());
        assert!(left.elapsed() < Duration::from_secs(3));
        assert!(tts.zonos_process.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn engine_names_round_trip() {
        for e in [TtsEngine::Piper, TtsEngine::OpenaiCompat, TtsEngine::Zonos] {
            assert_eq!(TtsEngine::from_str_or_default(e.as_str()), e);
        }
    }
}
