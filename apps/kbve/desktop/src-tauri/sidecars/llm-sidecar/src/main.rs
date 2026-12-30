//! LLM inference in its own process, apart from whisper-rs's GGML symbols.
//! One JSON request per stdin line; JSON responses, and streamed tokens, per stdout line.

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaChatMessage, LlamaChatTemplate, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::TokenToStringError;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Instant;

const DEFAULT_CTX_CAP: u32 = 8192;
const MAX_BATCH: u32 = 2048;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum Request {
    #[serde(rename = "load")]
    Load {
        model_path: String,
        #[serde(default)]
        n_ctx: Option<u32>,
    },
    #[serde(rename = "unload")]
    Unload,
    #[serde(rename = "chat")]
    Chat {
        #[serde(default)]
        messages: Vec<ChatMessage>,
        #[serde(default)]
        system_prompt: Option<String>,
        #[serde(default)]
        user_message: Option<String>,
        max_tokens: u32,
        #[serde(default)]
        stream: bool,
    },
    #[serde(rename = "generate")]
    Generate {
        prompt: String,
        max_tokens: u32,
        #[serde(default)]
        stream: bool,
    },
    #[serde(rename = "status")]
    Status,
    #[serde(rename = "shutdown")]
    Shutdown,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
enum Response {
    #[serde(rename = "ok")]
    Ok { message: String },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(rename = "token")]
    Token { text: String },
    #[serde(rename = "result")]
    Result { text: String },
    #[serde(rename = "status")]
    Status {
        loaded: bool,
        model_path: Option<String>,
    },
}

/// The conversation a chat request names: its `messages`, else the legacy system/user pair.
fn conversation(
    messages: Vec<ChatMessage>,
    system_prompt: Option<String>,
    user_message: Option<String>,
) -> Result<Vec<ChatMessage>, String> {
    let mut out = messages;
    if out.is_empty() {
        if let Some(content) = system_prompt.filter(|s| !s.is_empty()) {
            out.push(ChatMessage {
                role: "system".into(),
                content,
            });
        }
        if let Some(content) = user_message {
            out.push(ChatMessage {
                role: "user".into(),
                content,
            });
        }
    }
    if out.is_empty() {
        return Err("Chat request has no messages".into());
    }
    Ok(out)
}

/// Holds back the bytes of a character split across tokens until the rest arrives.
#[derive(Default)]
struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(s) => {
                    out.push_str(s);
                    self.pending.clear();
                    return out;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    out.push_str(std::str::from_utf8(&self.pending[..valid]).unwrap_or_default());
                    match e.error_len() {
                        Some(bad) => {
                            out.push(char::REPLACEMENT_CHARACTER);
                            self.pending.drain(..valid + bad);
                        }
                        None => {
                            self.pending.drain(..valid);
                            return out;
                        }
                    }
                }
            }
        }
    }

    fn finish(&mut self) -> String {
        let rest = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        rest
    }
}

/// Length of the prefix the cache can keep, leaving at least one token to decode for logits.
fn reusable_prefix(cached: &[LlamaToken], prompt: &[LlamaToken]) -> usize {
    let common = cached
        .iter()
        .zip(prompt)
        .take_while(|(a, b)| a == b)
        .count();
    common.min(prompt.len().saturating_sub(1))
}

struct Session {
    ctx: LlamaContext<'static>,
    /// Tokens whose KV entries the context holds, in position order.
    cached: Vec<LlamaToken>,
}

struct Loaded {
    // Declared before `model` so it drops first: the context borrows the model.
    session: Session,
    model: Box<LlamaModel>,
    path: String,
    template: Option<LlamaChatTemplate>,
}

struct LlmState {
    backend: LlamaBackend,
    loaded: Option<Loaded>,
}

impl LlmState {
    fn new() -> Result<Self, String> {
        let backend =
            LlamaBackend::init().map_err(|e| format!("Failed to init llama backend: {}", e))?;
        Ok(Self {
            backend,
            loaded: None,
        })
    }

    fn load_model(&mut self, model_path: &str, n_ctx_cap: Option<u32>) -> Result<(), String> {
        let path = Path::new(model_path);
        if !path.exists() {
            return Err(format!("Model file does not exist: {}", model_path));
        }
        if self.loaded.as_ref().is_some_and(|l| l.path == model_path) {
            return Ok(());
        }
        self.loaded = None;

        // n_gpu_layers defaults to 0 (CPU only) even with Metal compiled in.
        let model_params = LlamaModelParams::default().with_n_gpu_layers(u32::MAX);
        let model = Box::new(
            LlamaModel::load_from_file(&self.backend, path, &model_params)
                .map_err(|e| format!("Failed to load model: {}", e))?,
        );

        let trained = model.n_ctx_train();
        let cap = n_ctx_cap.unwrap_or(DEFAULT_CTX_CAP).max(512);
        let n_ctx = if trained == 0 { cap } else { trained.min(cap) };
        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx))
            .with_n_batch(n_ctx.min(MAX_BATCH));

        // SAFETY: the model is boxed, so its address is fixed, and `Loaded` drops the
        // session (and with it this context) before the box.
        let model_ref: &'static LlamaModel = unsafe { &*(model.as_ref() as *const LlamaModel) };
        let ctx = model_ref
            .new_context(&self.backend, ctx_params)
            .map_err(|e| format!("Failed to create context: {}", e))?;

        let template = match model.chat_template(None) {
            Ok(t) => Some(t),
            Err(e) => {
                log::warn!("Model has no chat template ({}), using chatml", e);
                None
            }
        };
        log::info!(
            "Context {} tokens (trained {}, cap {})",
            n_ctx,
            trained,
            cap
        );

        self.loaded = Some(Loaded {
            session: Session {
                ctx,
                cached: Vec::new(),
            },
            model,
            path: model_path.to_string(),
            template,
        });
        Ok(())
    }

    fn unload_model(&mut self) {
        self.loaded = None;
    }

    fn chat(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: u32,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, String> {
        let loaded = self.loaded.as_mut().ok_or("No model loaded")?;
        let prompt = render_chat(&loaded.model, loaded.template.as_ref(), messages)?;
        log::debug!("Prompt: {} bytes", prompt.len());
        generate(loaded, &prompt, max_tokens, on_token)
    }

    fn generate(
        &mut self,
        prompt: &str,
        max_tokens: u32,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, String> {
        let loaded = self.loaded.as_mut().ok_or("No model loaded")?;
        generate(loaded, prompt, max_tokens, on_token)
    }
}

fn render_chat(
    model: &LlamaModel,
    template: Option<&LlamaChatTemplate>,
    messages: &[ChatMessage],
) -> Result<String, String> {
    let chat = messages
        .iter()
        .map(|m| LlamaChatMessage::new(m.role.clone(), m.content.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Bad chat message: {}", e))?;
    if let Some(template) = template {
        match model.apply_chat_template(template, &chat, true) {
            Ok(prompt) => return Ok(prompt + thinking_off(template.to_str().unwrap_or(""))),
            Err(e) => log::warn!("Model's chat template failed ({}), using chatml", e),
        }
    }
    let chatml = LlamaChatTemplate::new("chatml").map_err(|e| e.to_string())?;
    model
        .apply_chat_template(&chatml, &chat, true)
        .map_err(|e| format!("Failed to apply chat template: {}", e))
}

/// What the template itself emits when called with `enable_thinking=false`, which
/// llama.cpp's template engine has no way to pass.
fn thinking_off(template_src: &str) -> &'static str {
    if template_src.contains("enable_thinking") {
        "<think>\n\n</think>\n\n"
    } else {
        ""
    }
}

/// Drops a leading reasoning block from a reply.
fn strip_think(reply: &str) -> &str {
    let t = reply.trim_start();
    match t
        .strip_prefix("<think>")
        .and_then(|r| r.split_once("</think>"))
    {
        Some((_, rest)) => rest.trim_start(),
        None => reply,
    }
}

fn tokenize(model: &LlamaModel, prompt: &str) -> Result<Vec<LlamaToken>, String> {
    let mut tokens = model
        .str_to_token(prompt, AddBos::Always)
        .map_err(|e| format!("Failed to tokenize: {}", e))?;
    // A template that writes its own BOS text leaves llama.cpp's BOS doubled.
    let bos = model.token_bos();
    if tokens.len() > 1 && tokens[0] == bos && tokens[1] == bos {
        tokens.remove(0);
    }
    Ok(tokens)
}

fn token_bytes(model: &LlamaModel, token: LlamaToken) -> Vec<u8> {
    match model.token_to_piece_bytes(token, 32, false, None) {
        Err(TokenToStringError::InsufficientBufferSpace(n)) => model
            .token_to_piece_bytes(token, n.unsigned_abs() as usize, false, None)
            .unwrap_or_default(),
        r => r.unwrap_or_default(),
    }
}

fn sampler() -> LlamaSampler {
    LlamaSampler::chain_simple([
        LlamaSampler::penalties(128, 1.3, 0.1, 0.1),
        LlamaSampler::temp(0.9),
        LlamaSampler::top_p(0.92, 1),
        LlamaSampler::dist(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u32)
                .unwrap_or(42),
        ),
    ])
}

fn generate(
    loaded: &mut Loaded,
    prompt: &str,
    max_tokens: u32,
    on_token: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let started = Instant::now();
    let model: &LlamaModel = &loaded.model;
    let session = &mut loaded.session;
    let n_ctx = session.ctx.n_ctx() as usize;
    let n_batch = (session.ctx.n_batch() as usize).max(1);

    let tokens = tokenize(model, prompt)?;
    if tokens.is_empty() {
        return Err("Prompt is empty".into());
    }
    if tokens.len() >= n_ctx {
        return Err(format!(
            "Prompt is {} tokens; the context holds {}",
            tokens.len(),
            n_ctx
        ));
    }

    let keep = reusable_prefix(&session.cached, &tokens);
    if session
        .ctx
        .clear_kv_cache_seq(Some(0), Some(keep as u32), None)
        .unwrap_or(false)
    {
        session.cached.truncate(keep);
    } else {
        session.ctx.clear_kv_cache();
        session.cached.clear();
    }
    let start = session.cached.len();
    log::info!(
        "Prompt {} tokens, {} reused from cache",
        tokens.len(),
        start
    );

    let mut batch = LlamaBatch::new(n_batch, 1);
    let todo = &tokens[start..];
    for (chunk_idx, chunk) in todo.chunks(n_batch).enumerate() {
        batch.clear();
        let base = start + chunk_idx * n_batch;
        for (i, token) in chunk.iter().enumerate() {
            let pos = base + i;
            batch
                .add(*token, pos as i32, &[0], pos == tokens.len() - 1)
                .map_err(|e| format!("Failed to add token to batch: {}", e))?;
        }
        if let Err(e) = session.ctx.decode(&mut batch) {
            session.ctx.clear_kv_cache();
            session.cached.clear();
            return Err(format!("Failed to decode prompt: {}", e));
        }
        session.cached.extend_from_slice(chunk);
    }

    let mut sampler = sampler();
    let mut utf8 = Utf8Stream::default();
    let mut output = String::new();
    let mut first_token_at = None;

    for _ in 0..max_tokens {
        let token = sampler.sample(&session.ctx, batch.n_tokens() - 1);
        sampler.accept(token);
        if model.is_eog_token(token) {
            break;
        }

        let piece = utf8.push(&token_bytes(model, token));
        if !piece.is_empty() {
            first_token_at.get_or_insert_with(|| started.elapsed());
            on_token(&piece);
            output.push_str(&piece);
        }

        if session.cached.len() + 1 >= n_ctx {
            break;
        }
        batch.clear();
        batch
            .add(token, session.cached.len() as i32, &[0], true)
            .map_err(|e| format!("Failed to add token: {}", e))?;
        if let Err(e) = session.ctx.decode(&mut batch) {
            session.ctx.clear_kv_cache();
            session.cached.clear();
            return Err(format!("Failed to decode: {}", e));
        }
        session.cached.push(token);
    }

    let tail = utf8.finish();
    if !tail.is_empty() {
        on_token(&tail);
        output.push_str(&tail);
    }
    log::info!(
        "First token after {:?}, done after {:?}",
        first_token_at,
        started.elapsed()
    );
    Ok(strip_think(&output).trim().to_string())
}

fn send_response(response: &Response) {
    if let Ok(json) = serde_json::to_string(response) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{}", json);
        let _ = out.flush();
    }
}

fn stream_to_stdout(stream: bool) -> impl FnMut(&str) {
    move |text: &str| {
        if stream {
            send_response(&Response::Token {
                text: text.to_string(),
            });
        }
    }
}

fn reply(result: Result<String, String>) {
    match result {
        Ok(text) => send_response(&Response::Result { text }),
        Err(message) => send_response(&Response::Error { message }),
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp(None)
        .format_target(false)
        .init();

    let mut state = match LlmState::new() {
        Ok(s) => s,
        Err(e) => {
            send_response(&Response::Error {
                message: format!("Failed to initialize: {}", e),
            });
            std::process::exit(1);
        }
    };

    send_response(&Response::Ok {
        message: "LLM sidecar ready".to_string(),
    });

    for line in io::stdin().lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                log::error!("Failed to read stdin: {}", e);
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }

        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                send_response(&Response::Error {
                    message: format!("Invalid JSON: {}", e),
                });
                continue;
            }
        };

        match request {
            Request::Load { model_path, n_ctx } => {
                log::info!("Loading model: {}", model_path);
                match state.load_model(&model_path, n_ctx) {
                    Ok(()) => send_response(&Response::Ok {
                        message: "Model loaded".to_string(),
                    }),
                    Err(e) => {
                        log::error!("Failed to load model: {}", e);
                        send_response(&Response::Error { message: e });
                    }
                }
            }
            Request::Unload => {
                state.unload_model();
                send_response(&Response::Ok {
                    message: "Model unloaded".to_string(),
                });
            }
            Request::Chat {
                messages,
                system_prompt,
                user_message,
                max_tokens,
                stream,
            } => reply(
                conversation(messages, system_prompt, user_message).and_then(|messages| {
                    state.chat(&messages, max_tokens, &mut stream_to_stdout(stream))
                }),
            ),
            Request::Generate {
                prompt,
                max_tokens,
                stream,
            } => reply(state.generate(&prompt, max_tokens, &mut stream_to_stdout(stream))),
            Request::Status => send_response(&Response::Status {
                loaded: state.loaded.is_some(),
                model_path: state.loaded.as_ref().map(|l| l.path.clone()),
            }),
            Request::Shutdown => {
                send_response(&Response::Ok {
                    message: "Shutting down".to_string(),
                });
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_across_tokens_is_held_back() {
        let mut s = Utf8Stream::default();
        let bytes = "é漢🙂".as_bytes();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&s.push(std::slice::from_ref(b)));
        }
        out.push_str(&s.finish());
        assert_eq!(out, "é漢🙂");
    }

    #[test]
    fn utf8_partial_char_emits_nothing_yet() {
        let mut s = Utf8Stream::default();
        let crab = "🦀".as_bytes();
        assert_eq!(s.push(&[b'a', crab[0], crab[1]]), "a");
        assert_eq!(s.push(&crab[2..]), "🦀");
    }

    #[test]
    fn utf8_invalid_bytes_become_replacement() {
        let mut s = Utf8Stream::default();
        assert_eq!(s.push(&[b'a', 0xff, b'b']), "a\u{fffd}b");
        assert_eq!(s.finish(), "");
    }

    #[test]
    fn prefix_reuse_leaves_one_token_to_decode() {
        let t = |v: &[i32]| v.iter().map(|&i| LlamaToken::new(i)).collect::<Vec<_>>();
        assert_eq!(reusable_prefix(&t(&[1, 2, 3, 9]), &t(&[1, 2, 3, 4, 5])), 3);
        assert_eq!(reusable_prefix(&t(&[1, 2, 3]), &t(&[1, 2, 3])), 2);
        assert_eq!(reusable_prefix(&[], &t(&[1])), 0);
        assert_eq!(reusable_prefix(&t(&[7]), &t(&[1, 2])), 0);
    }

    #[test]
    fn chat_request_accepts_messages_or_legacy_pair() {
        let r: Request = serde_json::from_str(
            r#"{"type":"chat","messages":[{"role":"system","content":"s"},{"role":"user","content":"u"},{"role":"assistant","content":"a"},{"role":"user","content":"v"}],"max_tokens":5,"stream":true}"#,
        )
        .unwrap();
        let Request::Chat {
            messages,
            system_prompt,
            user_message,
            stream,
            ..
        } = r
        else {
            panic!("not chat");
        };
        assert!(stream);
        assert_eq!(
            conversation(messages, system_prompt, user_message)
                .unwrap()
                .len(),
            4
        );

        let r: Request = serde_json::from_str(
            r#"{"type":"chat","system_prompt":"s","user_message":"u","max_tokens":5}"#,
        )
        .unwrap();
        let Request::Chat {
            messages,
            system_prompt,
            user_message,
            stream,
            ..
        } = r
        else {
            panic!("not chat");
        };
        assert!(!stream);
        let conv = conversation(messages, system_prompt, user_message).unwrap();
        assert_eq!(conv[0].role, "system");
        assert_eq!(conv[1].content, "u");
    }

    #[test]
    fn thinking_is_switched_off_only_where_the_template_offers_it() {
        assert_eq!(
            thinking_off("{%- if enable_thinking is defined and enable_thinking is false %}"),
            "<think>\n\n</think>\n\n"
        );
        assert_eq!(thinking_off("{{ bos_token }}[INST]"), "");
    }

    #[test]
    fn leading_think_block_is_dropped() {
        assert_eq!(strip_think("<think>\nhmm\n</think>\n\nHello"), "Hello");
        assert_eq!(strip_think("<think>unfinished"), "<think>unfinished");
        assert_eq!(strip_think("Hi <think>x</think>"), "Hi <think>x</think>");
    }

    #[test]
    fn token_response_is_tagged() {
        let json = serde_json::to_string(&Response::Token { text: "hi".into() }).unwrap();
        assert_eq!(json, r#"{"type":"token","text":"hi"}"#);
    }
}
