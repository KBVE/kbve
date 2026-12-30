//! Carries the old memory sidecar's LanceDB store over once, through that sidecar's own protocol.

use kbve_context::MemoryStore;
use log::{info, warn};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Deserialize)]
struct Row {
    user_id: String,
    content: String,
    is_bot: bool,
    timestamp: i64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum Reply {
    #[serde(rename = "ok")]
    Ok {},
    #[serde(rename = "count")]
    Count { total: usize },
    #[serde(rename = "results")]
    Results { messages: Vec<Row> },
    #[serde(rename = "error")]
    Error { message: String },
}

/// The old store and the sidecar binary that can read it.
#[derive(Debug, Clone)]
pub struct Legacy {
    /// `onichan_memory/lancedb` under the platform data directory.
    pub lancedb: PathBuf,
    pub sidecar: PathBuf,
}

impl Legacy {
    fn moved(&self) -> PathBuf {
        self.lancedb.with_extension("migrated")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    pub read: usize,
    pub kept: usize,
}

fn ask(
    stdin: &mut impl Write,
    stdout: &mut impl BufRead,
    request: &serde_json::Value,
) -> Result<Reply, String> {
    writeln!(stdin, "{request}").map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    stdout.read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| {
        format!(
            "old sidecar's answer not read: {}, {} bytes",
            crate::utils::json_fault(&e),
            line.len()
        )
    })
}

/// Every row of the old store, read by the old sidecar.
fn export(sidecar: &Path) -> Result<Vec<Row>, String> {
    if !sidecar.is_file() {
        return Err(format!(
            "the old memory-sidecar, which build-sidecars does not build, is not at {}",
            sidecar.display()
        ));
    }
    let mut child = Command::new(sidecar)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("old memory sidecar {}: {e}", sidecar.display()))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
    let result = (|| {
        let mut line = String::new();
        stdout.read_line(&mut line).map_err(|e| e.to_string())?;
        match serde_json::from_str::<Reply>(&line) {
            Ok(Reply::Ok {}) => {}
            Ok(Reply::Error { message }) => return Err(message),
            _ => return Err(format!("old sidecar did not start: {line:?}")),
        }
        let total = match ask(
            &mut stdin,
            &mut stdout,
            &serde_json::json!({"type": "count"}),
        )? {
            Reply::Count { total } => total,
            Reply::Error { message } => return Err(message),
            _ => return Err("unexpected reply".into()),
        };
        if total == 0 {
            return Ok(Vec::new());
        }
        let request = serde_json::json!({
            "type": "browse_recent", "limit": total, "user_id": null, "is_bot": null,
        });
        match ask(&mut stdin, &mut stdout, &request)? {
            Reply::Results { messages } if messages.len() == total => Ok(messages),
            Reply::Results { messages } => Err(format!(
                "old sidecar returned {} of {total} memories",
                messages.len()
            )),
            Reply::Error { message } => Err(message),
            _ => Err("unexpected reply".into()),
        }
    })();
    let _ = ask(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({"type": "shutdown"}),
    );
    drop(stdin);
    let _ = child.wait();
    result
}

/// Copies the old store into `store` once, then renames it to `lancedb.migrated`.
/// Does nothing when there is no old store; leaves it in place on any failure.
pub async fn carry_over(legacy: &Legacy, store: &MemoryStore) -> Result<Option<Carried>, String> {
    if !legacy.lancedb.is_dir() {
        return Ok(None);
    }
    let rows = export(&legacy.sidecar)?;
    let read = rows.len();
    let mut kept = 0;
    for r in rows {
        let done = store
            .remember_at(&r.user_id, &r.content, r.is_bot, r.timestamp)
            .await
            .map_err(|e| e.to_string())?;
        kept += usize::from(done.new);
    }
    std::fs::rename(&legacy.lancedb, legacy.moved()).map_err(|e| e.to_string())?;
    info!("carried {read} memories over from LanceDB, {kept} after deduplication");
    Ok(Some(Carried { read, kept }))
}

/// [`carry_over`], logging instead of failing.
pub async fn carry_over_logged(legacy: &Legacy, store: &MemoryStore) {
    if let Err(e) = carry_over(legacy, store).await {
        warn!(
            "LanceDB memories not carried over, kept at {}: {e}",
            legacy.lancedb.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for the old sidecar, answering its protocol from canned lines.
    fn fake_sidecar(dir: &Path, rows: &str) -> PathBuf {
        let path = dir.join("memory-sidecar");
        let script = format!(
            "#!/bin/sh\necho '{{\"type\":\"ok\",\"message\":\"ready\"}}'\n\
             while read -r line; do case \"$line\" in\n\
             *count*) echo '{{\"type\":\"count\",\"total\":3}}' ;;\n\
             *browse_recent*) echo '{{\"type\":\"results\",\"messages\":{rows}}}' ;;\n\
             *shutdown*) echo '{{\"type\":\"ok\",\"message\":\"bye\"}}'; exit 0 ;;\n\
             esac; done\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    const ROWS: &str = r#"[
        {"id":"a","user_id":"alice","content":"My cat is called Biscuit and sleeps","is_bot":false,"timestamp":1700000000,"similarity":null},
        {"id":"b","user_id":"alice","content":"my cat is called biscuit and sleeps.","is_bot":false,"timestamp":1600000000,"similarity":null},
        {"id":"c","user_id":"bot","content":"Biscuit sounds like a lovely cat","is_bot":true,"timestamp":1700000100,"similarity":null}
    ]"#;

    #[tokio::test]
    async fn the_old_store_is_carried_over_once() {
        let dir = tempfile::tempdir().unwrap();
        let lancedb = dir.path().join("onichan_memory").join("lancedb");
        std::fs::create_dir_all(&lancedb).unwrap();
        let rows = ROWS.replace('\n', " ");
        let legacy = Legacy {
            lancedb: lancedb.clone(),
            sidecar: fake_sidecar(dir.path(), &rows),
        };
        let store = MemoryStore::open(dir.path().join("context")).await.unwrap();

        let carried = carry_over(&legacy, &store).await.unwrap().unwrap();
        assert_eq!(carried, Carried { read: 3, kept: 2 });
        assert!(!lancedb.exists());
        assert!(legacy.moved().is_dir());

        let recent = store.recent(10, None, None).await.unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].speaker, "bot");
        assert_eq!(recent[1].at, 1_700_000_000);
        let hits = store
            .recall("biscuit", Some("alice"), 3, None)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);

        assert_eq!(carry_over(&legacy, &store).await.unwrap(), None);
        assert_eq!(store.count().await.unwrap(), 2);
    }

    #[tokio::test]
    async fn a_failed_carry_over_leaves_the_old_store() {
        let dir = tempfile::tempdir().unwrap();
        let lancedb = dir.path().join("lancedb");
        std::fs::create_dir_all(&lancedb).unwrap();
        let legacy = Legacy {
            lancedb: lancedb.clone(),
            sidecar: dir.path().join("missing-sidecar"),
        };
        let store = MemoryStore::open(dir.path().join("context")).await.unwrap();
        assert!(carry_over(&legacy, &store).await.is_err());
        assert!(lancedb.is_dir());
        assert_eq!(store.count().await.unwrap(), 0);
    }

    /// `LEGACY_SIDECAR=<old memory-sidecar> HOME=<a copy of a home with the store>`, `--ignored`.
    #[tokio::test]
    #[ignore = "needs the old sidecar binary and a copy of its store"]
    async fn a_real_lancedb_store_is_carried_over() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let lancedb = home.join("Library/Application Support/onichan_memory/lancedb");
        let legacy = Legacy {
            lancedb,
            sidecar: PathBuf::from(std::env::var("LEGACY_SIDECAR").unwrap()),
        };
        let rows = export(&legacy.sidecar).unwrap();
        let store = MemoryStore::open(home.join("context")).await.unwrap();
        let carried = carry_over(&legacy, &store).await.unwrap().unwrap();
        assert_eq!(carried.read, rows.len());
        assert_eq!(store.count().await.unwrap(), carried.kept);
        let speakers: std::collections::HashSet<&str> =
            rows.iter().map(|r| r.user_id.as_str()).collect();
        assert_eq!(store.speakers().await.unwrap().len(), speakers.len());
        let newest = rows.iter().max_by_key(|r| r.timestamp).unwrap();
        let recent = store.recent(1, None, None).await.unwrap();
        assert_eq!(recent[0].at, newest.timestamp);
        let e = crate::memory::embed::OnnxEmbedder::load(
            crate::memory::embed::spec(crate::memory::embed::DEFAULT_MODEL).unwrap(),
        )
        .unwrap();
        while store.embed_pending(&e, 64).await.unwrap() > 0 {}
        let probes: Vec<&Row> = rows
            .iter()
            .filter(|r| r.content.split_whitespace().count() >= 6)
            .take(20)
            .collect();
        let mut found = 0;
        for r in &probes {
            let hits = store
                .recall(&r.content, Some(&r.user_id), 3, Some(&e))
                .await
                .unwrap();
            let want = r.content.trim().to_lowercase();
            found += usize::from(hits.iter().any(|h| h.content.trim().to_lowercase() == want));
        }
        println!(
            "read {} rows from {} speakers, kept {}; {found} of {} recalled by their own words",
            carried.read,
            speakers.len(),
            carried.kept,
            probes.len()
        );
        assert_eq!(found, probes.len());
    }
}
