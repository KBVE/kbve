//! `kbve-desktop mcp`: the local context store (kbve-context) as a stdio MCP server.

use kbve_context::{ContextStore, EntryKind, Filter, Hit, Origin};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const PROTOCOL: &str = "2025-06-18";
const DEFAULT_LIMIT: u64 = 5;
const MAX_LIMIT: u64 = 20;
const DEFAULT_TIMEOUT: u64 = 120;
const MAX_TIMEOUT: u64 = 600;
/// Bytes of a failed command's tail returned when no query was given.
const FAIL_TAIL: usize = 1024;

const USAGE: &str =
    "usage: kbve-desktop mcp [--repo <owner/name>] [--dir <path>] [--session <name>]
  serves the local context store over stdio MCP
  repo     KBVE_CONTEXT_REPO, HANDY_REPO, else the origin remote
  dir      KBVE_CONTEXT_DIR, else ~/.kbve/context
  session  KBVE_CONTEXT_SESSION, HANDY_SESSION, else the worktree's name";

#[derive(Debug, Clone)]
pub struct Config {
    pub dir: PathBuf,
    pub repo: String,
    pub origin: Origin,
    pub cwd: PathBuf,
}

/// Runs the server when the process was started as `kbve-desktop mcp ...`.
pub fn run_from_args() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("mcp") {
        return None;
    }
    let config = match config(&args[1..]) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mcp: {e}");
            return Some(2);
        }
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("mcp: {e}");
            return Some(1);
        }
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = rt.block_on(handle(&config, &line)) {
            if writeln!(stdout, "{reply}")
                .and_then(|_| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    }
    Some(0)
}

fn config(args: &[String]) -> Result<Config, String> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let (mut repo, mut dir, mut session) = (None, None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--repo" => &mut repo,
            "--dir" => &mut dir,
            "--session" => &mut session,
            _ => return Err(USAGE.to_string()),
        };
        *slot = Some(it.next().ok_or(USAGE)?.clone());
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let top = git(&cwd, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    let worktree = top.clone().unwrap_or_else(|| cwd.clone());
    let repo = repo
        .or_else(|| env("KBVE_CONTEXT_REPO"))
        .or_else(|| env("HANDY_REPO"))
        .or_else(|| git(&cwd, &["remote", "get-url", "origin"]).and_then(|u| repo_from_url(&u)))
        .or_else(|| {
            worktree
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .ok_or("no repo: pass --repo")?;
    let dir = dir
        .map(PathBuf::from)
        .or_else(|| env("KBVE_CONTEXT_DIR").map(PathBuf::from))
        .or_else(kbve_context::default_dir)
        .ok_or("no store directory: pass --dir")?;
    let session = session
        .or_else(|| env("KBVE_CONTEXT_SESSION"))
        .or_else(|| env("HANDY_SESSION"))
        .or_else(|| {
            worktree
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "local".to_string());
    Ok(Config {
        dir,
        repo,
        origin: Origin {
            session,
            worktree: home_relative(&worktree),
        },
        cwd,
    })
}

fn git(cwd: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `git@gitlab.com:kbve/workspace.git` and `https://gitlab.com/kbve/workspace` give `kbve/workspace`.
fn repo_from_url(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => url.rsplit_once(':')?.1,
    };
    let path = path.trim_matches('/');
    (!path.is_empty()).then(|| path.to_string())
}

fn home_relative(path: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

/// One JSON-RPC message in, at most one out; notifications get no reply.
pub async fn handle(config: &Config, line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &e.to_string())),
    };
    let id = msg.get("id").cloned()?;
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    Some(match msg.get("method").and_then(Value::as_str) {
        Some("initialize") => reply(
            id,
            json!({
                "protocolVersion": params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "kbve-context", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Large command output and files go into a local store for this \
                    repo, shared by every session on the machine. Use ctx_run instead of printing \
                    long output, then ctx_search for the parts you need.",
            }),
        ),
        Some("ping") => reply(id, json!({})),
        Some("tools/list") => reply(id, json!({ "tools": tools() })),
        Some("tools/call") => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let (text, failed) = match call(config, name, &args).await {
                Ok(t) => (t, false),
                Err(e) => (e, true),
            };
            reply(
                id,
                json!({ "content": [{ "type": "text", "text": text }], "isError": failed }),
            )
        }
        _ => error(id, -32601, "method not found"),
    })
}

fn reply(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tools() -> Value {
    let scope = json!({
        "type": "string",
        "enum": ["repo", "worktree", "session"],
        "description": "repo (default): every session on this repo; worktree or session: only this one's",
    });
    let limit = json!({ "type": "integer", "minimum": 1, "maximum": MAX_LIMIT });
    json!([
        {
            "name": "ctx_run",
            "description": "Run a shell command, store its whole output, and return only the chunks matching query (or, without one, the exit status and size).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "query": { "type": "string", "description": "words to find in the output" },
                    "limit": limit,
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT },
                },
                "required": ["command"],
            },
        },
        {
            "name": "ctx_index",
            "description": "Store a file or a piece of text so it can be searched instead of read whole.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "text": { "type": "string" },
                    "source": { "type": "string", "description": "a name for it; defaults to path" },
                },
            },
        },
        {
            "name": "ctx_search",
            "description": "Full-text search (BM25) over stored output.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "scope": scope,
                    "source": { "type": "string", "description": "only output stored under this source" },
                    "limit": limit,
                },
                "required": ["query"],
            },
        },
        {
            "name": "ctx_summary",
            "description": "This session's journal in at most 2 KB, for after compaction.",
            "inputSchema": {
                "type": "object",
                "properties": { "session": { "type": "string" } },
            },
        },
        {
            "name": "ctx_savings",
            "description": "Bytes stored, bytes handed back by searches, and bytes kept out of context.",
            "inputSchema": { "type": "object", "properties": { "scope": scope } },
        },
    ])
}

async fn call(config: &Config, name: &str, args: &Value) -> Result<String, String> {
    let s = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    };
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LIMIT)
        .clamp(1, MAX_LIMIT) as u32;
    match name {
        "ctx_run" => {
            let command = s("command").ok_or("command is required")?;
            let timeout = args
                .get("timeout_secs")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_TIMEOUT)
                .clamp(1, MAX_TIMEOUT);
            run(config, command, s("query"), limit, timeout).await
        }
        "ctx_index" => {
            let (source, text) = match (s("path"), args.get("text").and_then(Value::as_str)) {
                (Some(path), None) => {
                    let full = config.cwd.join(path);
                    let text =
                        std::fs::read(&full).map_err(|e| format!("{}: {e}", full.display()))?;
                    (
                        s("source").unwrap_or(path),
                        String::from_utf8_lossy(&text).into_owned(),
                    )
                }
                (None, Some(text)) => (s("source").ok_or("text needs a source")?, text.to_string()),
                _ => return Err("give one of path or text".to_string()),
            };
            let store = open(config).await?;
            let done = store
                .index(&config.origin, source, &text)
                .await
                .map_err(|e| e.to_string())?;
            Ok(format!(
                "stored {} bytes of {source} in {} chunks",
                done.bytes, done.chunks
            ))
        }
        "ctx_search" => {
            let query = s("query").ok_or("query is required")?;
            let mut filter = scope(config, s("scope"))?;
            filter.source = s("source").map(str::to_string);
            let store = open(config).await?;
            let hits = store
                .search(&config.origin, query, &filter, limit)
                .await
                .map_err(|e| e.to_string())?;
            Ok(render(&hits))
        }
        "ctx_summary" => {
            let session = s("session").unwrap_or(&config.origin.session);
            let store = open(config).await?;
            let text = store.summary(session).await.map_err(|e| e.to_string())?;
            Ok(if text.is_empty() {
                format!("nothing journalled for {session}")
            } else {
                text
            })
        }
        "ctx_savings" => {
            let filter = scope(config, s("scope"))?;
            let store = open(config).await?;
            let saved = store.savings(&filter).await.map_err(|e| e.to_string())?;
            Ok(format!(
                "indexed {} bytes, served {} bytes, kept out {} bytes",
                saved.indexed,
                saved.served,
                saved.kept_out()
            ))
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

fn scope(config: &Config, scope: Option<&str>) -> Result<Filter, String> {
    match scope.unwrap_or("repo") {
        "repo" => Ok(Filter::default()),
        "worktree" => Ok(Filter::worktree(&config.origin.worktree)),
        "session" => Ok(Filter::session(&config.origin.session)),
        other => Err(format!("unknown scope {other}")),
    }
}

/// Opens the repo's store, waiting briefly while another session holds it.
async fn open(config: &Config) -> Result<ContextStore, String> {
    let mut last = String::new();
    for _ in 0..40 {
        match ContextStore::open(&config.dir, &config.repo).await {
            Ok(store) => return Ok(store),
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(format!("context store busy: {last}"))
}

async fn run(
    config: &Config,
    command: &str,
    query: Option<&str>,
    limit: u32,
    timeout: u64,
) -> Result<String, String> {
    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", command]);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", command]);
        c
    };
    let child = cmd
        .current_dir(&config.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{command}: {e}"))?;
    let (out, status) =
        match tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output()).await {
            Ok(Ok(out)) => {
                let status = out
                    .status
                    .code()
                    .map_or("killed by a signal".to_string(), |c| format!("exit {c}"));
                (out, status)
            }
            Ok(Err(e)) => return Err(format!("{command}: {e}")),
            Err(_) => return Err(format!("{command}: timed out after {timeout}s")),
        };
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    let failed = !out.status.success();
    let store = open(config).await?;
    let done = store
        .index(&config.origin, command, &text)
        .await
        .map_err(|e| e.to_string())?;
    let kind = if failed {
        EntryKind::Error
    } else {
        EntryKind::Command
    };
    store
        .record(&config.origin, kind, &format!("{command} ({status})"))
        .await
        .map_err(|e| e.to_string())?;
    let head = format!(
        "{status}; {} bytes stored in {} chunks under source `{command}`",
        done.bytes, done.chunks
    );
    match query {
        Some(query) => {
            let filter = Filter {
                session: Some(config.origin.session.clone()),
                worktree: Some(config.origin.worktree.clone()),
                source: Some(command.to_string()),
            };
            let hits = store
                .search(&config.origin, query, &filter, limit)
                .await
                .map_err(|e| e.to_string())?;
            Ok(format!("{head}\n\n{}", render(&hits)))
        }
        None if failed => Ok(format!("{head}\n\n{}", tail(&text, FAIL_TAIL))),
        None => Ok(format!("{head}; ctx_search it for what you need")),
    }
}

fn tail(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

fn render(hits: &[Hit]) -> String {
    if hits.is_empty() {
        return "no match".to_string();
    }
    hits.iter()
        .map(|h| {
            let title = if h.title.is_empty() {
                String::new()
            } else {
                format!(" | {}", h.title)
            };
            format!(
                "## {}{title} ({}, {})\n{}",
                h.source, h.session, h.worktree, h.body
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(dir: &std::path::Path, session: &str) -> Config {
        Config {
            dir: dir.to_path_buf(),
            repo: "kbve/workspace".to_string(),
            origin: Origin {
                session: session.to_string(),
                worktree: format!("~/{session}"),
            },
            cwd: dir.to_path_buf(),
        }
    }

    async fn tool(c: &Config, name: &str, args: Value) -> (String, bool) {
        let req = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": name, "arguments": args },
        });
        let out = handle(c, &req.to_string()).await.unwrap();
        let r = &out["result"];
        (
            r["content"][0]["text"].as_str().unwrap().to_string(),
            r["isError"].as_bool().unwrap(),
        )
    }

    #[test]
    fn repo_comes_from_the_remote() {
        for url in [
            "git@gitlab.com:kbve/workspace.git",
            "https://gitlab.com/kbve/workspace",
            "ssh://git@gitlab.com/kbve/workspace.git/",
        ] {
            assert_eq!(repo_from_url(url).as_deref(), Some("kbve/workspace"));
        }
        assert_eq!(repo_from_url("nothing"), None);
    }

    #[tokio::test]
    async fn speaks_the_protocol() {
        let dir = tempfile::tempdir().unwrap();
        let c = config(dir.path(), "master");
        let init = handle(
            &c,
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .await
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(handle(
            &c,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .await
        .is_none());
        let list = handle(&c, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .await
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "ctx_run",
                "ctx_index",
                "ctx_search",
                "ctx_summary",
                "ctx_savings"
            ]
        );
        let bad = handle(&c, r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#)
            .await
            .unwrap();
        assert_eq!(bad["error"]["code"], -32601);
        assert_eq!(handle(&c, "{").await.unwrap()["error"]["code"], -32700);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn master_finds_what_a_worker_ran() {
        let dir = tempfile::tempdir().unwrap();
        let worker = config(dir.path(), "issue-367");
        let master = config(dir.path(), "master");

        let (text, failed) = tool(
            &worker,
            "ctx_run",
            json!({
                "command": "for i in $(seq 1 4000); do echo compiling crate $i; done; echo 'panicked at src/lib.rs:42' >&2; exit 3",
                "query": "panicked",
            }),
        )
        .await;
        assert!(!failed, "{text}");
        assert!(text.starts_with("exit 3;"), "{text}");
        assert!(text.contains("src/lib.rs:42"), "{text}");
        assert!(text.len() < 9000, "returned {} bytes", text.len());

        let (text, failed) = tool(&master, "ctx_search", json!({ "query": "panicked" })).await;
        assert!(!failed);
        assert!(
            text.contains("issue-367") && text.contains("src/lib.rs:42"),
            "{text}"
        );
        let (text, _) = tool(
            &master,
            "ctx_search",
            json!({ "query": "panicked", "scope": "session" }),
        )
        .await;
        assert_eq!(text, "no match");

        std::fs::write(
            dir.path().join("notes.md"),
            "# Plan\n\nthe frobnicator lives here\n",
        )
        .unwrap();
        let (text, failed) = tool(&master, "ctx_index", json!({ "path": "notes.md" })).await;
        assert!(!failed && text.contains("notes.md"), "{text}");
        let (text, _) = tool(&worker, "ctx_search", json!({ "query": "frobnicator" })).await;
        assert!(text.contains("## notes.md"), "{text}");
        let (_, failed) = tool(&master, "ctx_index", json!({ "text": "x" })).await;
        assert!(failed);

        let (text, _) = tool(&worker, "ctx_summary", json!({})).await;
        assert!(text.contains("exit 3"), "{text}");
        let (text, _) = tool(&master, "ctx_savings", json!({})).await;
        assert!(text.starts_with("indexed "), "{text}");
        assert!(!text.contains("kept out 0 "), "{text}");
    }
}
