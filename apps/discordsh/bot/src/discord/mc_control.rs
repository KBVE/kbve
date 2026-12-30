//! Client for the Velocity proxy's control endpoint (`kbve.platform.v1` game ops messages).

/// The `game` every request carries: the Velocity proxy serves Minecraft only.
pub const GAME: &str = "mc";

use std::time::Duration;

use kbve_proto::kbve::platform::v1::{
    GameControlAck, GameExecRequest, GameExecResult, GameRoster, GameSayRequest, GameTellRequest,
};
use prost::{Message, Name};
use reqwest::StatusCode;

pub(crate) const DEFAULT_STAFF_ROLES: [u64; 2] = [733334418747555918, 647866541790068746];

#[derive(Debug)]
pub enum McError {
    Unreachable(reqwest::Error),
    Refused(String),
    BadReply(String),
}

impl std::fmt::Display for McError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(e) => write!(f, "the proxy did not answer: {e}"),
            Self::Refused(why) => write!(f, "{why}"),
            Self::BadReply(why) => write!(f, "the proxy sent something unreadable: {why}"),
        }
    }
}

impl std::error::Error for McError {}

pub struct McControl {
    base: String,
    token: String,
    http: reqwest::Client,
    pub staff_roles: Vec<u64>,
}

impl McControl {
    pub fn from_env() -> Option<Self> {
        let base = std::env::var("MC_CONTROL_URL")
            .ok()?
            .trim_end_matches('/')
            .to_owned();
        let token = std::env::var("MC_CONTROL_TOKEN").ok()?;
        if base.is_empty() || token.trim().is_empty() {
            return None;
        }
        let staff_roles = std::env::var("MC_STAFF_ROLES")
            .ok()
            .map(|s| parse_roles(&s))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| DEFAULT_STAFF_ROLES.to_vec());
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .ok()?;
        Some(Self {
            base,
            token,
            http,
            staff_roles,
        })
    }

    pub async fn roster(&self) -> Result<GameRoster, McError> {
        self.call::<(), GameRoster>("/v1/roster", None).await
    }

    pub async fn exec(&self, req: &GameExecRequest) -> Result<GameExecResult, McError> {
        self.call("/v1/exec", Some(req)).await
    }

    pub async fn tell(&self, req: &GameTellRequest) -> Result<GameControlAck, McError> {
        self.call("/v1/tell", Some(req)).await
    }

    pub async fn say(&self, req: &GameSayRequest) -> Result<GameControlAck, McError> {
        self.call("/v1/say", Some(req)).await
    }

    async fn call<Req, Resp>(&self, path: &str, body: Option<&Req>) -> Result<Resp, McError>
    where
        Req: Message + Name,
        Resp: Message + Name + Default,
    {
        let url = format!("{}{path}", self.base);
        let builder = match body {
            Some(req) => {
                let json = kbve_proto::json::to_value(req)
                    .map_err(|e| McError::BadReply(e.to_string()))?;
                self.http.post(url).json(&json)
            }
            None => self.http.get(url),
        };
        let resp = builder
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(McError::Unreachable)?;
        let status = resp.status();
        let text = resp.text().await.map_err(McError::Unreachable)?;
        decode(status, &text)
    }
}

fn decode<Resp: Message + Name + Default>(status: StatusCode, text: &str) -> Result<Resp, McError> {
    if status.is_success() {
        return kbve_proto::json::from_str(text).map_err(|e| McError::BadReply(e.to_string()));
    }
    let why = kbve_proto::json::from_str::<GameControlAck>(text)
        .ok()
        .map(|ack| ack.error)
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(McError::Refused(why))
}

pub(crate) fn parse_roles(csv: &str) -> Vec<u64> {
    csv.split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The exact bodies kbve-mc-relay's ControlServerTest pins on the Kotlin side.
    #[test]
    fn reads_the_proxys_roster() {
        let roster: GameRoster = decode(
            StatusCode::OK,
            r#"{"servers":[{"server":"lobby","players":["Alex"]},{"server":"mc","players":[]}],"game":"mc"}"#,
        )
        .unwrap();
        assert_eq!(roster.servers.len(), 2);
        assert_eq!(roster.servers[0].players, vec!["Alex".to_owned()]);
    }

    #[test]
    fn reads_an_exec_result() {
        let r: GameExecResult = decode(
            StatusCode::OK,
            r#"{"ok":true,"output":"done","target":"lobby"}"#,
        )
        .unwrap();
        assert!(r.ok);
        assert_eq!(r.target, "lobby");
    }

    #[test]
    fn a_refusal_carries_the_proxys_reason() {
        let err = decode::<GameControlAck>(
            StatusCode::NOT_FOUND,
            r#"{"ok":false,"error":"Steve is not online"}"#,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Steve is not online");
        let err = decode::<GameControlAck>(StatusCode::UNAUTHORIZED, "").unwrap_err();
        assert_eq!(err.to_string(), "HTTP 401 Unauthorized");
    }

    #[test]
    fn requests_go_out_in_proto_field_names() {
        let v = kbve_proto::json::to_value(&GameExecRequest {
            target: "@Alex".into(),
            command: "kick Alex".into(),
            actor: "h0lybyte (1)".into(),
            game: GAME.into(),
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"target":"@Alex","command":"kick Alex","actor":"h0lybyte (1)","game":"mc"})
        );
    }

    #[test]
    fn staff_roles_parse_from_csv() {
        assert_eq!(parse_roles(" 1, 2 ,x,"), vec![1, 2]);
    }
}
