//! The online player list, polled over RCON, and the Mojang skin lookups
//! behind it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use dashmap::DashMap;
use futures_util::future::join_all;
use jedi::rcon::{RconClient, RconEndpoint};
use tokio::sync::RwLock;
use tracing::{debug, warn};

const REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const PLAYER_TTL: Duration = Duration::from_secs(3600);
const RCON_TIMEOUT: Duration = Duration::from_secs(5);
const CH_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// ClickHouse closes a connection idle for 30s; one it is just closing fails the write.
const CH_POOL_IDLE: Duration = Duration::from_secs(5);

const MOJANG_API: &str = "https://api.mojang.com/users/profiles/minecraft";
const MOJANG_SESSION: &str = "https://sessionserver.mojang.com/session/minecraft/profile";
const TEXTURES: &str = "https://textures.minecraft.net/texture";

/// Each maps to `MC_RCON_<NAME>_HOST` / `_PORT` / `_PASSWORD`.
const KNOWN_SERVERS: &[&str] = &["LOBBY", "SURVIVAL"];

pub use kbve_proto::kbve::mc::v1::{McPlayer, McPlayerList, McPosition, McServerStatus};

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub name: String,
    pub conn: RconEndpoint,
}

#[derive(Clone, Debug)]
struct CachedPlayer {
    uuid: String,
    skin_url: Option<String>,
    texture_bytes: Option<Vec<u8>>,
    resolved_at: Instant,
}

impl CachedPlayer {
    fn is_expired(&self) -> bool {
        self.resolved_at.elapsed() > PLAYER_TTL
    }
}

pub struct McService {
    endpoints: Vec<Endpoint>,
    http: reqwest::Client,
    clickhouse: Option<ClickHouseWriter>,
    player_list: RwLock<Option<McPlayerList>>,
    players: DashMap<String, CachedPlayer>,
}

impl McService {
    pub fn new(endpoints: Vec<Endpoint>, clickhouse: Option<ClickHouseWriter>) -> Self {
        Self {
            endpoints,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            clickhouse,
            player_list: RwLock::new(None),
            players: DashMap::new(),
        }
    }

    pub fn from_env() -> Self {
        let lookup = |k: &str| std::env::var(k).ok();
        Self::new(endpoints_from(lookup), ClickHouseWriter::from_env())
    }

    pub fn is_configured(&self) -> bool {
        !self.endpoints.is_empty()
    }

    pub async fn run_refresh_loop(self: Arc<Self>) {
        loop {
            let svc = self.clone();
            if let Err(e) = tokio::spawn(async move { svc.refresh_player_list().await }).await {
                warn!("MC refresh task recovered from panic: {e}");
            }
            tokio::time::sleep(REFRESH_INTERVAL).await;
        }
    }

    pub async fn get_players(&self) -> McPlayerList {
        self.player_list
            .read()
            .await
            .clone()
            .unwrap_or_else(|| McPlayerList {
                online: 0,
                max: 0,
                players: vec![],
                servers: vec![],
                cached_at: i64::try_from(now_epoch()).unwrap_or(i64::MAX),
            })
    }

    /// `hash` is validated by the caller. Bytes are kept on the online
    /// player whose skin it is.
    pub async fn fetch_texture(&self, hash: &str) -> Option<Vec<u8>> {
        let suffix = format!("/texture/{hash}");
        let owner = self.players.iter().find_map(|e| {
            e.skin_url
                .as_deref()
                .is_some_and(|u| u.ends_with(&suffix))
                .then(|| (e.key().clone(), e.texture_bytes.clone()))
        });
        if let Some((_, Some(bytes))) = &owner {
            return Some(bytes.clone());
        }

        let resp = self
            .http
            .get(format!("{TEXTURES}/{hash}"))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?.to_vec();
        if let Some((key, _)) = owner
            && let Some(mut entry) = self.players.get_mut(&key)
        {
            entry.texture_bytes = Some(bytes.clone());
        }
        Some(bytes)
    }

    async fn refresh_player_list(&self) {
        let polls = self.endpoints.iter().map(|ep| async move {
            let result = rcon_list(ep).await;
            (ep, result)
        });
        let results = join_all(polls).await;

        let mut players: Vec<McPlayer> = Vec::new();
        let mut servers: Vec<McServerStatus> = Vec::new();

        for (ep, result) in results {
            match result {
                Ok((names, max)) => {
                    servers.push(McServerStatus {
                        server: ep.name.clone(),
                        online: i64::try_from(names.len()).unwrap_or(i64::MAX),
                        max: i64::try_from(max).unwrap_or(i64::MAX),
                        reachable: true,
                    });
                    // The lobby is a proxy with no entities to ask about.
                    let positions = if ep.name == "survival" {
                        rcon_positions(ep, &names).await
                    } else {
                        Vec::new()
                    };
                    let resolved = join_all(names.iter().map(|n| self.resolve_player(n))).await;
                    for (name, cached) in names.into_iter().zip(resolved) {
                        let position = positions
                            .iter()
                            .find(|(n, _)| n.eq_ignore_ascii_case(&name))
                            .map(|(_, p)| p.clone());
                        players.push(McPlayer {
                            name,
                            uuid: cached.as_ref().map(|c| c.uuid.clone()),
                            skin_url: cached.and_then(|c| c.skin_url),
                            server: ep.name.clone(),
                            position,
                        });
                    }
                }
                Err(e) => {
                    warn!(server = %ep.name, error = %e, "RCON list failed");
                    servers.push(McServerStatus {
                        server: ep.name.clone(),
                        online: 0,
                        max: 0,
                        reachable: false,
                    });
                }
            }
        }

        let list = McPlayerList {
            online: servers.iter().map(|s| s.online).sum(),
            max: servers.iter().map(|s| s.max).sum(),
            players,
            servers,
            cached_at: i64::try_from(now_epoch()).unwrap_or(i64::MAX),
        };
        debug!(
            "MC refresh: {} players across {} servers",
            list.players.len(),
            list.servers.len()
        );

        *self.player_list.write().await = Some(list.clone());
        self.players.retain(|_, v| !v.is_expired());

        if let Some(ch) = &self.clickhouse
            && let Err(e) = ch.write_snapshot(&list.servers, &list.players).await
        {
            warn!(error = %e, "ClickHouse snapshot write failed");
        }
    }

    async fn resolve_player(&self, name: &str) -> Option<CachedPlayer> {
        let lower = name.to_lowercase();
        if let Some(entry) = self.players.get(&lower)
            && !entry.is_expired()
        {
            return Some(entry.clone());
        }

        let resp = self
            .http
            .get(format!("{MOJANG_API}/{name}"))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: serde_json::Value = resp.json().await.ok()?;
        let uuid = body.get("id")?.as_str()?.to_string();
        let skin_url = self.fetch_skin_url(&uuid).await;

        let texture_bytes = self
            .players
            .get(&lower)
            .filter(|old| old.skin_url == skin_url)
            .and_then(|old| old.texture_bytes.clone());

        let player = CachedPlayer {
            uuid,
            skin_url,
            texture_bytes,
            resolved_at: Instant::now(),
        };
        self.players.insert(lower, player.clone());
        Some(player)
    }

    async fn fetch_skin_url(&self, uuid: &str) -> Option<String> {
        let resp = self
            .http
            .get(format!("{MOJANG_SESSION}/{uuid}"))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: serde_json::Value = resp.json().await.ok()?;
        extract_skin_url(&body)
    }
}

async fn rcon_list(ep: &Endpoint) -> anyhow::Result<(Vec<String>, usize)> {
    let mut client = RconClient::connect(&ep.conn, RCON_TIMEOUT).await?;
    let body = client.exec("list").await?;
    Ok(parse_list_response(&body))
}

/// One connection for the batch; a player whose lookup fails is left out
/// of this poll rather than failing it.
async fn rcon_positions(ep: &Endpoint, names: &[String]) -> Vec<(String, McPosition)> {
    let mut client = match RconClient::connect(&ep.conn, RCON_TIMEOUT).await {
        Ok(c) => c,
        Err(e) => {
            warn!(server = %ep.name, error = %e, "RCON connect for positions failed");
            return Vec::new();
        }
    };
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let pos = client
            .exec(&format!("data get entity {name} Pos"))
            .await
            .ok()
            .and_then(|b| parse_pos_response(&b));
        let dim = client
            .exec(&format!("data get entity {name} Dimension"))
            .await
            .ok()
            .and_then(|b| parse_dimension_response(&b));
        if let (Some((x, y, z)), Some(dimension)) = (pos, dim) {
            out.push((name.clone(), McPosition { x, y, z, dimension }));
        }
    }
    out
}

/// `MC_RCON_<SERVER>_*` for each known server, or else the single
/// `MC_RCON_HOST` reported as "default".
fn endpoints_from(env: impl Fn(&str) -> Option<String>) -> Vec<Endpoint> {
    let endpoint = |prefix: &str, name: String| {
        let host = env(&format!("{prefix}_HOST"))?;
        let port = env(&format!("{prefix}_PORT"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(25575);
        let password = env(&format!("{prefix}_PASSWORD")).unwrap_or_default();
        Some(Endpoint {
            name,
            conn: RconEndpoint::new(host, port, password),
        })
    };
    let named: Vec<Endpoint> = KNOWN_SERVERS
        .iter()
        .filter_map(|s| endpoint(&format!("MC_RCON_{s}"), s.to_lowercase()))
        .collect();
    if !named.is_empty() {
        return named;
    }
    endpoint("MC_RCON", "default".to_string())
        .into_iter()
        .collect()
}

/// Rows for `mc.player_snapshots_distributed`, one per online player per poll.
pub struct ClickHouseWriter {
    endpoint: String,
    user: String,
    password: String,
    client: reqwest::Client,
}

impl ClickHouseWriter {
    fn from_env() -> Option<Self> {
        let endpoint = std::env::var("CLICKHOUSE_ENDPOINT").ok()?;
        let user = std::env::var("CLICKHOUSE_USER").ok()?;
        let password = std::env::var("CLICKHOUSE_PASSWORD").unwrap_or_default();
        Self::new(&endpoint, user, password)
    }

    fn new(endpoint: &str, user: String, password: String) -> Option<Self> {
        let client = reqwest::Client::builder()
            .timeout(CH_WRITE_TIMEOUT)
            .pool_idle_timeout(CH_POOL_IDLE)
            .build()
            .ok()?;
        Some(Self {
            endpoint: endpoint.trim_end_matches('/').to_string(),
            user,
            password,
            client,
        })
    }

    async fn write_snapshot(
        &self,
        servers: &[McServerStatus],
        players: &[McPlayer],
    ) -> anyhow::Result<()> {
        if players.is_empty() {
            return Ok(());
        }
        let timestamp = clickhouse_time(jiff::Timestamp::now());
        let payload = snapshot_rows(&timestamp, servers, players);
        let url = format!(
            "{}/?query=INSERT+INTO+mc.player_snapshots_distributed+FORMAT+JSONEachRow",
            self.endpoint
        );
        let resp = self
            .client
            .post(&url)
            .basic_auth(&self.user, Some(&self.password))
            .body(payload)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("ClickHouse insert failed: status={status} body={body}");
        }
        Ok(())
    }
}

/// `at` in UTC as ClickHouse's `DateTime64(3)` reads it from JSON.
fn clickhouse_time(at: jiff::Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

fn snapshot_rows(timestamp: &str, servers: &[McServerStatus], players: &[McPlayer]) -> String {
    let mut payload = String::with_capacity(players.len() * 128);
    for p in players {
        let status = servers.iter().find(|s| s.server == p.server);
        let row = serde_json::json!({
            "timestamp": timestamp,
            "server": p.server,
            "name": p.name,
            "uuid": p.uuid.clone().unwrap_or_default(),
            "online_count": status.map_or(0, |s| s.online),
            "max_slots": status.map_or(0, |s| s.max),
        });
        payload.push_str(&row.to_string());
        payload.push('\n');
    }
    payload
}

/// `There are N of a max of M players online: a, b, c`
fn parse_list_response(response: &str) -> (Vec<String>, usize) {
    let max = response
        .split("max of ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let names = response
        .split(':')
        .nth(1)
        .map(|after| {
            after
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    (names, max)
}

/// `Name has the following entity data: [-12.5d, 64.0d, 8.2d]`
fn parse_pos_response(response: &str) -> Option<(f64, f64, f64)> {
    let body = response.split_once(':')?.1.trim();
    let inner = body.strip_prefix('[')?.strip_suffix(']')?;
    let mut parts = inner.split(',').map(|p| {
        p.trim()
            .trim_end_matches(['d', 'D', 'f', 'F'])
            .parse::<f64>()
            .ok()
    });
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// `Name has the following entity data: "minecraft:overworld"`
fn parse_dimension_response(response: &str) -> Option<String> {
    let body = response.split_once(':')?.1.trim();
    let unquoted = body.strip_prefix('"')?.strip_suffix('"')?;
    (!unquoted.is_empty()).then(|| unquoted.to_string())
}

/// The skin URL inside a session profile's base64 `textures` property.
fn extract_skin_url(profile: &serde_json::Value) -> Option<String> {
    let value = profile
        .get("properties")?
        .as_array()?
        .iter()
        .find(|p| p.get("name").and_then(|n| n.as_str()) == Some("textures"))?
        .get("value")?
        .as_str()?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    json.get("textures")?
        .get("SKIN")?
        .get("url")?
        .as_str()
        .map(String::from)
}

pub fn is_texture_hash(hash: &str) -> bool {
    (60..=64).contains(&hash.len()) && hash.chars().all(|c| c.is_ascii_hexdigit())
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn list_with_players() {
        let (names, max) =
            parse_list_response("There are 3 of a max of 20 players online: Alice, Bob, Charlie");
        assert_eq!(max, 20);
        assert_eq!(names, vec!["Alice", "Bob", "Charlie"]);
    }

    #[test]
    fn list_empty() {
        let (names, max) = parse_list_response("There are 0 of a max of 20 players online:");
        assert_eq!(max, 20);
        assert!(names.is_empty());
    }

    #[test]
    fn list_garbage_is_empty() {
        assert_eq!(parse_list_response("Unknown command"), (vec![], 0));
    }

    #[test]
    fn position_parses_doubles() {
        assert_eq!(
            parse_pos_response("KbveCEO has the following entity data: [-12.5d, 64.0d, 8.2d]"),
            Some((-12.5, 64.0, 8.2))
        );
        assert_eq!(
            parse_pos_response("No entity was found"),
            None,
            "no colon, no position"
        );
        assert_eq!(
            parse_pos_response("X has the following entity data: [1.0d, 2.0d]"),
            None
        );
    }

    #[test]
    fn dimension_keeps_its_namespace() {
        assert_eq!(
            parse_dimension_response(
                "KbveCEO has the following entity data: \"minecraft:the_nether\""
            )
            .as_deref(),
            Some("minecraft:the_nether")
        );
        assert_eq!(
            parse_dimension_response("X has the following entity data: \"\""),
            None
        );
    }

    #[test]
    fn skin_url_from_session_profile() {
        let textures =
            r#"{"textures":{"SKIN":{"url":"https://textures.minecraft.net/texture/abc123"}}}"#;
        let b64 = base64::engine::general_purpose::STANDARD.encode(textures);
        let profile = serde_json::json!({
            "id": "abc",
            "name": "Test",
            "properties": [{ "name": "textures", "value": b64 }]
        });
        assert_eq!(
            extract_skin_url(&profile).as_deref(),
            Some("https://textures.minecraft.net/texture/abc123")
        );
        assert_eq!(extract_skin_url(&serde_json::json!({"id": "abc"})), None);
    }

    #[test]
    fn texture_hash_shape() {
        assert!(is_texture_hash(&"a".repeat(64)));
        assert!(is_texture_hash(&"0F".repeat(30)));
        assert!(!is_texture_hash(&"a".repeat(59)));
        assert!(!is_texture_hash(&"a".repeat(65)));
        assert!(!is_texture_hash(&format!("{}g", "a".repeat(63))));
    }

    #[test]
    fn named_servers_win_over_the_single_host() {
        let env: HashMap<&str, &str> = [
            ("MC_RCON_LOBBY_HOST", "lobby.svc"),
            ("MC_RCON_SURVIVAL_HOST", "survival.svc"),
            ("MC_RCON_SURVIVAL_PORT", "25580"),
            ("MC_RCON_SURVIVAL_PASSWORD", "pw"),
            ("MC_RCON_HOST", "legacy.svc"),
        ]
        .into();
        let eps = endpoints_from(|k| env.get(k).map(|v| v.to_string()));
        assert_eq!(eps.len(), 2);
        assert_eq!(eps[0].name, "lobby");
        assert_eq!(eps[0].conn.port, 25575);
        assert_eq!(eps[1].name, "survival");
        assert_eq!(eps[1].conn.port, 25580);
        assert_eq!(eps[1].conn.password, "pw");
    }

    #[test]
    fn the_single_host_is_the_default_server() {
        let eps = endpoints_from(|k| (k == "MC_RCON_HOST").then(|| "legacy.svc".to_string()));
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].name, "default");
        assert_eq!(eps[0].conn.host, "legacy.svc");
        assert!(endpoints_from(|_| None).is_empty());
    }

    #[test]
    fn a_snapshot_is_stamped_in_utc_to_the_millisecond() {
        let at: jiff::Timestamp = "2026-12-12T03:04:05.678912Z".parse().unwrap();
        assert_eq!(clickhouse_time(at), "2026-12-12 03:04:05.678");
        let whole: jiff::Timestamp = "2026-01-02T00:00:00Z".parse().unwrap();
        assert_eq!(clickhouse_time(whole), "2026-01-02 00:00:00.000");
    }

    #[test]
    fn snapshot_rows_carry_their_server_counts() {
        let servers = vec![McServerStatus {
            server: "survival".into(),
            online: 1,
            max: 20,
            reachable: true,
        }];
        let players = vec![McPlayer {
            name: "Alice".into(),
            uuid: None,
            skin_url: None,
            server: "survival".into(),
            position: None,
        }];
        let rows = snapshot_rows("2026-12-04 00:00:00.000", &servers, &players);
        let row: serde_json::Value = serde_json::from_str(rows.trim()).unwrap();
        assert_eq!(row["online_count"], 1);
        assert_eq!(row["max_slots"], 20);
        assert_eq!(row["uuid"], "");
    }

    #[tokio::test]
    async fn an_idle_clickhouse_connection_is_not_reused() {
        use axum::{Router, extract::ConnectInfo, routing::post};
        use std::net::SocketAddr;
        use std::sync::Mutex;

        let peers: Arc<Mutex<Vec<SocketAddr>>> = Arc::default();
        let seen = peers.clone();
        let app = Router::new().route(
            "/",
            post(
                move |ConnectInfo(peer): ConnectInfo<SocketAddr>, _body: String| async move {
                    seen.lock().unwrap().push(peer);
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });

        let writer = ClickHouseWriter::new(&url, "writer".into(), String::new()).unwrap();
        let players = [McPlayer {
            name: "Alice".into(),
            uuid: None,
            skin_url: None,
            server: "survival".into(),
            position: None,
        }];
        writer.write_snapshot(&[], &players).await.unwrap();
        writer.write_snapshot(&[], &players).await.unwrap();
        tokio::time::sleep(CH_POOL_IDLE + Duration::from_millis(300)).await;
        writer.write_snapshot(&[], &players).await.unwrap();

        let peers = peers.lock().unwrap();
        assert_eq!(peers[0], peers[1], "a busy one is reused");
        assert_ne!(peers[1], peers[2], "an idle one is not");
    }

    #[test]
    fn a_player_without_a_position_reads_null() {
        let p = McPlayer {
            name: "Bob".into(),
            uuid: Some("u".into()),
            skin_url: None,
            server: "lobby".into(),
            position: None,
        };
        let v = serde_json::to_value(p).unwrap();
        assert!(v["position"].is_null());
        assert_eq!(v["uuid"], "u");
        assert!(v["skin_url"].is_null());
    }
}
