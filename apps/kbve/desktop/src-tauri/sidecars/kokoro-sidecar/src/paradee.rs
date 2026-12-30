//! Paradee-8M: Kokoro distilled to 8M parameters, one ONNX graph from Kokoro v1.0 token
//! ids to 24 kHz audio, its voice picked by index rather than a style vector.

use kokoro_en::{chunk_phonemes, g2p, get_token_ids, split_sentences, MAX_PHONEME_CHARS};
use ndarray::Array;
use ort::{inputs, session::Session, value::TensorRef};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DEFAULT_VOICE: &str = "bf_isabella";
/// The graph's input limit, the two pad tokens included.
const MAX_TOKENS: usize = 512;

#[derive(Deserialize)]
struct Config {
    voices: Vec<String>,
    #[serde(default)]
    languages: HashMap<String, String>,
}

pub struct Paradee {
    session: Mutex<Session>,
    config: Config,
}

pub fn is_paradee(model_path: &str) -> bool {
    Path::new(model_path)
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().contains("paradee"))
}

/// `config.json` sits beside the graph or one level up, as in the repo's `onnx/` layout.
fn config_path(model: &Path) -> Option<PathBuf> {
    let dir = model.parent()?;
    [dir.join("config.json"), dir.parent()?.join("config.json")]
        .into_iter()
        .find(|p| p.is_file())
}

impl Paradee {
    pub fn load(model_path: &str) -> Result<Self, String> {
        let model = Path::new(model_path);
        let cfg = config_path(model)
            .ok_or_else(|| format!("No config.json beside {model_path} or above it"))?;
        let config: Config = serde_json::from_str(
            &std::fs::read_to_string(&cfg).map_err(|e| format!("{}: {e}", cfg.display()))?,
        )
        .map_err(|e| format!("{}: {e}", cfg.display()))?;
        let session = Session::builder()
            .and_then(|mut b| b.commit_from_file(model))
            .map_err(|e| format!("Failed to load Paradee model: {e}"))?;
        Ok(Self {
            session: Mutex::new(session),
            config,
        })
    }

    fn voice(&self, name: Option<&str>) -> Result<(i64, bool), String> {
        let name = name.unwrap_or(DEFAULT_VOICE);
        let at = self
            .config
            .voices
            .iter()
            .position(|v| v == name)
            .ok_or_else(|| {
                format!(
                    "Paradee has no voice {name}; it has {}",
                    self.config.voices.join(", ")
                )
            })?;
        let british = self
            .config
            .languages
            .get(name)
            .map_or(name.starts_with('b'), |l| l.eq_ignore_ascii_case("en-gb"));
        Ok((at as i64, british))
    }

    pub fn synthesize(&self, text: &str, voice: Option<&str>) -> Result<Vec<f32>, String> {
        let (index, british) = self.voice(voice)?;
        // kokoro-en's g2p reads its accent from the environment; requests are handled one at a time.
        std::env::set_var("KOKORO_G2P_LANG", if british { "b" } else { "a" });
        let mut audio = Vec::new();
        for sentence in split_sentences(text) {
            let phonemes = g2p(&sentence, false).map_err(|e| format!("g2p: {e}"))?;
            for chunk in chunk_phonemes(&phonemes, MAX_PHONEME_CHARS) {
                let ids = padded(get_token_ids(&chunk, false));
                if ids.len() > 2 {
                    audio.extend(self.run(ids, index)?);
                }
            }
        }
        Ok(audio)
    }

    fn run(&self, ids: Vec<i64>, voice: i64) -> Result<Vec<f32>, String> {
        let len = ids.len();
        let input_ids = Array::from_shape_vec((1, len), ids).map_err(|e| e.to_string())?;
        let speed = Array::from_vec(vec![1.0f32]);
        let voice = Array::from_vec(vec![voice]);
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Paradee session poisoned")?;
        let out = session
            .run(inputs![
                "input_ids" => TensorRef::from_array_view(&input_ids).map_err(|e| e.to_string())?,
                "speed" => TensorRef::from_array_view(&speed).map_err(|e| e.to_string())?,
                "voice" => TensorRef::from_array_view(&voice).map_err(|e| e.to_string())?,
            ])
            .map_err(|e| format!("Paradee: {e}"))?;
        let (_, wave) = out["waveform"]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Paradee waveform: {e}"))?;
        Ok(wave.to_vec())
    }
}

/// kokoro-en hands a phrase to espeak-ng on stdin without a final newline, and espeak-ng then
/// drops the end of the last word ("peek" is read "pee"); its dictionary path reads them whole.
pub fn read_words_from_the_dictionary() {
    std::env::set_var("KOKORO_G2P_SEGMENT_ESPEAK", "0");
}

/// Wrapped in one 0 token each side and cut to the graph's limit; `get_token_ids` adds the pads.
fn padded(ids: Vec<i64>) -> Vec<i64> {
    let inner = ids.strip_prefix(&[0]).unwrap_or(&ids);
    let inner = inner.strip_suffix(&[0]).unwrap_or(inner);
    let mut out = Vec::with_capacity(inner.len().min(MAX_TOKENS - 2) + 2);
    out.push(0);
    out.extend_from_slice(&inner[..inner.len().min(MAX_TOKENS - 2)]);
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_word_is_read_whole() {
        read_words_from_the_dictionary();
        std::env::set_var("KOKORO_G2P_LANG", "b");
        assert_eq!(g2p("Taking a peek.", false).unwrap(), "tˈeɪkɪŋ ɐ pˈiːk.");
        assert!(g2p("Hi, I'm Amy.", false).unwrap().ends_with("ˈAmi."));
    }

    #[test]
    fn one_pad_each_side() {
        assert_eq!(padded(get_token_ids("ab", false)), vec![0, 43, 44, 0]);
        assert_eq!(padded(vec![5; MAX_TOKENS + 9]).len(), MAX_TOKENS);
    }

    #[test]
    fn ids_are_wrapped_and_capped() {
        assert_eq!(padded(vec![5, 6]), vec![0, 5, 6, 0]);
        let long = padded(vec![1; 900]);
        assert_eq!(long.len(), MAX_TOKENS);
        assert_eq!((long[0], long[MAX_TOKENS - 1]), (0, 0));
    }

    #[test]
    fn a_paradee_model_is_known_by_its_file() {
        assert!(is_paradee("/m/Paradee-8M-v1.3/onnx/paradee_int8.onnx"));
        assert!(!is_paradee("/m/Kokoro-82M/model.onnx"));
    }

    #[test]
    fn british_english_text_turns_into_tokens() {
        std::env::set_var("KOKORO_G2P_LANG", "b");
        let ps = g2p("Hello, the master is waiting on you.", false).unwrap();
        let ids = padded(get_token_ids(&ps, false));
        assert!(ids.len() > 10, "{ps}");
        assert!(ids.iter().all(|&i| (0..178).contains(&i)));
    }
}
