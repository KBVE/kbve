//! Sentence embeddings on ONNX Runtime: CoreML on Apple hardware, the CPU otherwise.

use embeddb::{BoxFuture, EmbedError, Embedder};
use log::{info, warn};
use ort::execution_providers::coreml::{CoreMLComputeUnits, CoreMLModelFormat};
use ort::execution_providers::{CPUExecutionProvider, CoreMLExecutionProvider};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tokenizers::Tokenizer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub repo: &'static str,
    pub dimension: usize,
    pub size_mb: u32,
}

const ONNX_FILE: &str = "onnx/model.onnx";
const TOKENIZER_FILE: &str = "tokenizer.json";

pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: "minilm-l6",
        name: "MiniLM-L6-v2",
        description: "Fast, lightweight model (22M params). Good balance of speed and quality.",
        repo: "sentence-transformers/all-MiniLM-L6-v2",
        dimension: 384,
        size_mb: 90,
    },
    ModelSpec {
        id: "minilm-l12",
        name: "MiniLM-L12-v2",
        description: "More accurate than L6 (33M params). Better quality, slightly slower.",
        repo: "sentence-transformers/all-MiniLM-L12-v2",
        dimension: 384,
        size_mb: 120,
    },
    ModelSpec {
        id: "mpnet-base",
        name: "MPNet Base v2",
        description: "High quality embeddings (110M params). Best accuracy, slower.",
        repo: "sentence-transformers/all-mpnet-base-v2",
        dimension: 768,
        size_mb: 420,
    },
];

pub const DEFAULT_MODEL: &str = "minilm-l6";

pub fn spec(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    CoreMl,
    Cpu,
}

impl Device {
    /// `KBVE_MEMORY_DEVICE=coreml` on Apple hardware; the CPU otherwise, which measured
    /// faster for MiniLM on an M-series Mac (#375).
    pub fn preferred() -> Device {
        let coreml = std::env::var("KBVE_MEMORY_DEVICE").is_ok_and(|v| v == "coreml");
        if coreml && cfg!(target_vendor = "apple") {
            Device::CoreMl
        } else {
            Device::Cpu
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Device::CoreMl => "coreml",
            Device::Cpu => "cpu",
        }
    }
}

fn hf_cached(repo: &str, file: &str) -> Option<PathBuf> {
    let hub = match std::env::var_os("HF_HOME") {
        Some(h) => PathBuf::from(h).join("hub"),
        None => PathBuf::from(std::env::var_os("HOME")?)
            .join(".cache")
            .join("huggingface")
            .join("hub"),
    };
    let snapshots = hub
        .join(format!("models--{}", repo.replace('/', "--")))
        .join("snapshots");
    std::fs::read_dir(snapshots)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join(file))
        .find(|p| p.is_file())
}

fn models_dir() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join(".kbve")
            .join("models"),
    )
}

/// `file` of `repo`, from the Hugging Face cache or `~/.kbve/models`, downloading it there once.
fn model_file(repo: &str, file: &str) -> Result<PathBuf, String> {
    if let Some(p) = hf_cached(repo, file) {
        return Ok(p);
    }
    let dir = models_dir().ok_or("no home directory for models")?;
    let path = dir.join(repo).join(file);
    if path.is_file() {
        return Ok(path);
    }
    let url = format!("https://huggingface.co/{repo}/resolve/main/{file}");
    info!("downloading {url}");
    let bytes = reqwest::blocking::get(&url)
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| format!("download {url}: {e}"))?;
    let parent = path.parent().ok_or("bad model path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let part = path.with_extension("part");
    std::fs::write(&part, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn is_downloaded(spec: &ModelSpec) -> bool {
    let local = |file| {
        hf_cached(spec.repo, file).is_some()
            || models_dir().is_some_and(|d| d.join(spec.repo).join(file).is_file())
    };
    local(ONNX_FILE) && local(TOKENIZER_FILE)
}

fn session(model: &Path, device: Device) -> Result<Session, String> {
    let builder = Session::builder()
        .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3))
        .map_err(|e| e.to_string())?;
    let builder = match device {
        Device::CoreMl => {
            let mut ep = CoreMLExecutionProvider::default()
                .with_model_format(CoreMLModelFormat::MLProgram)
                .with_compute_units(CoreMLComputeUnits::CPUAndNeuralEngine);
            if let Some(cache) = models_dir().map(|d| d.join("coreml-cache")) {
                let _ = std::fs::create_dir_all(&cache);
                ep = ep.with_model_cache_dir(cache.display());
            }
            builder.with_execution_providers([
                ep.build().error_on_failure(),
                CPUExecutionProvider::default().build(),
            ])
        }
        Device::Cpu => builder.with_execution_providers([CPUExecutionProvider::default().build()]),
    }
    .map_err(|e| e.to_string())?;
    builder.commit_from_file(model).map_err(|e| e.to_string())
}

pub struct OnnxEmbedder {
    session: Mutex<(Session, Device)>,
    model: PathBuf,
    tokenizer: Tokenizer,
    spec: &'static ModelSpec,
}

impl OnnxEmbedder {
    /// Loads `spec` on [`Device::preferred`], falling back to the CPU.
    pub fn load(spec: &'static ModelSpec) -> Result<OnnxEmbedder, String> {
        let first = Device::preferred();
        match OnnxEmbedder::load_on(spec, first) {
            Err(e) if first == Device::CoreMl => {
                warn!("CoreML embeddings unavailable, using the CPU: {e}");
                OnnxEmbedder::load_on(spec, Device::Cpu)
            }
            other => other,
        }
    }

    pub fn load_on(spec: &'static ModelSpec, device: Device) -> Result<OnnxEmbedder, String> {
        let model = model_file(spec.repo, ONNX_FILE)?;
        let tokenizer = model_file(spec.repo, TOKENIZER_FILE)?;
        let tokenizer = Tokenizer::from_file(&tokenizer).map_err(|e| e.to_string())?;
        let session = session(&model, device)?;
        let me = OnnxEmbedder {
            session: Mutex::new((session, device)),
            model,
            tokenizer,
            spec,
        };
        me.embed_now(&[
            "warm up".to_string(),
            "and a longer one to warm up".to_string(),
        ])?;
        info!("embedding model {} on {}", spec.id, device.name());
        Ok(me)
    }

    pub fn spec(&self) -> &'static ModelSpec {
        self.spec
    }

    pub fn device(&self) -> Device {
        self.session.lock().map_or(Device::Cpu, |s| s.1)
    }

    /// Mean-pooled, L2-normalised embeddings of `texts`.
    pub fn embed_now(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let encodings = self
            .tokenizer
            .encode_batch(texts.to_vec(), true)
            .map_err(|e| e.to_string())?;
        let batch = encodings.len();
        let seq = encodings.iter().map(|e| e.len()).max().unwrap_or(0);
        let mut ids = Vec::with_capacity(batch * seq);
        let mut mask = Vec::with_capacity(batch * seq);
        for enc in &encodings {
            let (e_ids, e_mask) = (enc.get_ids(), enc.get_attention_mask());
            for i in 0..seq {
                ids.push(e_ids.get(i).map_or(0, |&v| i64::from(v)));
                mask.push(e_mask.get(i).map_or(0, |&v| i64::from(v)));
            }
        }
        let types = vec![0_i64; batch * seq];
        let shape = [batch, seq];
        let tensor = |data: Vec<i64>| Tensor::from_array((shape, data)).map_err(|e| e.to_string());
        let inputs = || -> Result<_, String> {
            Ok(ort::inputs![
                "input_ids" => tensor(ids.clone())?,
                "attention_mask" => tensor(mask.clone())?,
                "token_type_ids" => tensor(types.clone())?,
            ])
        };
        // A panic in an earlier run leaves the session itself usable.
        let mut guard = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.1 == Device::CoreMl && guard.0.run(inputs()?).is_err() {
            warn!("CoreML embedding failed, moving to the CPU");
            *guard = (session(&self.model, Device::Cpu)?, Device::Cpu);
        }
        let outputs = guard.0.run(inputs()?).map_err(|e| e.to_string())?;
        let output = outputs
            .get("last_hidden_state")
            .or_else(|| outputs.get("token_embeddings"))
            .ok_or("model has no token embeddings output")?;
        let (out_shape, data) = output
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let (out_seq, hidden) = (out_shape[1] as usize, out_shape[2] as usize);
        let mut result = Vec::with_capacity(batch);
        for b in 0..batch {
            let mut pooled = vec![0.0_f32; hidden];
            let mut count = 0.0_f32;
            for s in 0..out_seq.min(seq) {
                if mask[b * seq + s] == 0 {
                    continue;
                }
                let row = &data[(b * out_seq + s) * hidden..][..hidden];
                for (p, v) in pooled.iter_mut().zip(row) {
                    *p += v;
                }
                count += 1.0;
            }
            if count > 0.0 {
                pooled.iter_mut().for_each(|p| *p /= count);
            }
            let norm = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                pooled.iter_mut().for_each(|p| *p /= norm);
            }
            result.push(pooled);
        }
        Ok(result)
    }
}

impl Embedder for OnnxEmbedder {
    fn provider(&self) -> &str {
        "onnx"
    }

    fn model(&self) -> &str {
        self.spec.id
    }

    fn dim(&self) -> usize {
        self.spec.dimension
    }

    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, embeddb::Result<Vec<Vec<f32>>>> {
        let out = self.embed_now(texts).map_err(EmbedError::Embedder);
        Box::pin(async move { out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sentences(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| format!("Message {i}: we talked about the deploy pipeline and lunch plans"))
            .collect()
    }

    /// `cargo test --release embed_speed -- --ignored --nocapture`: needs the model files.
    #[test]
    #[ignore = "downloads a model and measures hardware"]
    fn embed_speed() {
        let spec = spec(DEFAULT_MODEL).unwrap();
        for device in [Device::CoreMl, Device::Cpu] {
            let t = Instant::now();
            let e = match OnnxEmbedder::load_on(spec, device) {
                Ok(e) => e,
                Err(err) => {
                    println!("{}: unavailable: {err}", device.name());
                    continue;
                }
            };
            let load = t.elapsed();
            let one = sentences(1);
            let t = Instant::now();
            for _ in 0..50 {
                e.embed_now(&one).unwrap();
            }
            let single = t.elapsed() / 50;
            let many = sentences(32);
            let t = Instant::now();
            for _ in 0..10 {
                e.embed_now(&many).unwrap();
            }
            let batch = t.elapsed() / 10;
            println!(
                "{} (ran on {}): load {:?}, 1 text {:?}, 32 texts {:?} ({:?} each)",
                device.name(),
                e.device().name(),
                load,
                single,
                batch,
                batch / 32
            );
        }
    }

    #[test]
    #[ignore = "downloads a model"]
    fn coreml_and_cpu_agree() {
        let spec = spec(DEFAULT_MODEL).unwrap();
        let texts = sentences(3);
        let cpu = OnnxEmbedder::load_on(spec, Device::Cpu).unwrap();
        let Ok(coreml) = OnnxEmbedder::load_on(spec, Device::CoreMl) else {
            return;
        };
        let (a, b) = (
            cpu.embed_now(&texts).unwrap(),
            coreml.embed_now(&texts).unwrap(),
        );
        for (x, y) in a.iter().zip(&b) {
            let cos: f32 = x.iter().zip(y).map(|(p, q)| p * q).sum();
            assert!(cos > 0.99, "cosine {cos}");
        }
    }
}
