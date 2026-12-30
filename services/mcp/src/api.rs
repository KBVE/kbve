//! A client for one KBVE service API, called as the caller; requests and answers are kbve-proto messages.

use std::time::Duration;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Clone)]
pub struct Api {
    name: &'static str,
    base: String,
    http: reqwest::Client,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The service answered with an error status; the reason is its `error` field.
    Refused(&'static str, u16, String),
    Unreachable(&'static str, String),
    /// The service answered with something that is not the expected message.
    Contract(&'static str, String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Refused(name, status, reason) => {
                write!(f, "{name} refused ({status}): {reason}")
            }
            Failure::Unreachable(name, why) => write!(f, "{name} unreachable: {why}"),
            Failure::Contract(name, why) => write!(f, "{name} answered off contract: {why}"),
        }
    }
}

/// Who a tool call is for: their credential, and the headers a service needs to
/// see the same client address the gateway did.
pub struct Caller {
    pub token: String,
    pub forwarded: http::HeaderMap,
}

/// What the gateway says about the client; services only believe the last hop.
const FORWARDED: [&str; 2] = ["x-forwarded-for", "cf-connecting-ip"];

impl Caller {
    pub fn new(token: String, headers: &http::HeaderMap) -> Self {
        let mut forwarded = http::HeaderMap::new();
        for name in FORWARDED {
            for v in headers.get_all(name) {
                forwarded.append(name, v.clone());
            }
        }
        Self { token, forwarded }
    }
}

impl Api {
    pub fn new(name: &'static str, base: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client");
        Self {
            name,
            base: base.into().trim_end_matches('/').to_string(),
            http,
        }
    }

    pub async fn get<Q: Serialize, T: DeserializeOwned>(
        &self,
        caller: &Caller,
        path: &str,
        query: &Q,
    ) -> Result<T, Failure> {
        let req = self
            .http
            .get(format!("{}{path}", self.base))
            .bearer_auth(&caller.token)
            .headers(caller.forwarded.clone())
            .query(query);
        self.send(req).await
    }

    pub async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        caller: &Caller,
        path: &str,
        body: &B,
    ) -> Result<T, Failure> {
        let req = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(&caller.token)
            .headers(caller.forwarded.clone())
            .json(body);
        self.send(req).await
    }

    async fn send<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T, Failure> {
        let res = req
            .send()
            .await
            .map_err(|e| Failure::Unreachable(self.name, e.without_url().to_string()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return serde_json::from_value(body)
                .map_err(|e| Failure::Contract(self.name, e.to_string()));
        }
        let reason = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("no reason given")
            .to_string();
        Err(Failure::Refused(self.name, status.as_u16(), reason))
    }
}

/// A thread id is interpolated into a path, so only a UUID is let through.
pub fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.chars().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uuids_reach_a_path() {
        assert!(is_uuid("0a1b2c3d-0000-4000-8000-000000000001"));
        for bad in [
            "",
            "../send",
            "0a1b2c3d-0000-4000-8000-00000000000g",
            "0a1b2c3d00004000800000000000000001xx",
        ] {
            assert!(!is_uuid(bad), "{bad}");
        }
    }
}
