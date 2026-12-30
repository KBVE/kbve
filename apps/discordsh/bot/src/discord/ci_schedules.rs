//! dashboard-proxy's allowlisted pipeline schedules (`kbve.ci.v1`), called with the bot's ops:run key.

use std::time::Duration;

use kbve_proto::kbve::ci::v1::{
    ListSchedulesRequest, ListSchedulesResponse, RunScheduleRequest, RunScheduleResponse,
};
use reqwest::StatusCode;
use serde::{Serialize, de::DeserializeOwned};

use crate::discord::mc_control::{DEFAULT_STAFF_ROLES, parse_roles};

#[derive(Debug)]
pub enum CiError {
    Unreachable(reqwest::Error),
    Refused(String),
    BadReply(String),
}

impl std::fmt::Display for CiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(e) => write!(f, "dashboard-proxy did not answer: {e}"),
            Self::Refused(why) => write!(f, "{why}"),
            Self::BadReply(why) => write!(f, "dashboard-proxy sent something unreadable: {why}"),
        }
    }
}

impl std::error::Error for CiError {}

pub struct CiSchedules {
    base: String,
    key: String,
    http: reqwest::Client,
    pub staff_roles: Vec<u64>,
}

impl CiSchedules {
    pub fn from_env() -> Option<Self> {
        let key = std::env::var("KBVE_OPS_RUN_KEY").ok()?;
        if key.trim().is_empty() {
            return None;
        }
        let base = std::env::var("DASHBOARD_PROXY_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())?;
        let staff_roles = std::env::var("CI_STAFF_ROLES")
            .ok()
            .map(|s| parse_roles(&s))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| DEFAULT_STAFF_ROLES.to_vec());
        // The proxy waits a few seconds after a play for GitLab to name the pipeline.
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .ok()?;
        Some(Self {
            base: base.trim_end_matches('/').to_owned(),
            key: key.trim().to_owned(),
            http,
            staff_roles,
        })
    }

    pub async fn list(&self) -> Result<ListSchedulesResponse, CiError> {
        self.call("list", &ListSchedulesRequest {}).await
    }

    pub async fn run(&self, name: &str) -> Result<RunScheduleResponse, CiError> {
        let req = RunScheduleRequest {
            name: name.to_owned(),
        };
        self.call("run", &req).await
    }

    async fn call<Req: Serialize, Resp: DeserializeOwned>(
        &self,
        route: &str,
        body: &Req,
    ) -> Result<Resp, CiError> {
        let resp = self
            .http
            .post(format!("{}/dashboard/ci/schedules/{route}", self.base))
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .await
            .map_err(|e| CiError::Unreachable(e.without_url()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| CiError::Unreachable(e.without_url()))?;
        decode(status, &text)
    }
}

fn decode<Resp: DeserializeOwned>(status: StatusCode, text: &str) -> Result<Resp, CiError> {
    if status.is_success() {
        return serde_json::from_str(text).map_err(|e| CiError::BadReply(e.to_string()));
    }
    let why = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned))
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(CiError::Refused(why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_run_with_and_without_its_pipeline() {
        let r: RunScheduleResponse = decode(
            StatusCode::OK,
            r#"{"name":"windmill-watch","pipelines_url":"https://gl/-/pipelines","pipeline":{"id":8,"status":"created","web_url":"https://gl/p/8"}}"#,
        )
        .unwrap();
        assert_eq!(r.pipeline.map(|p| p.id), Some(8));
        let r: RunScheduleResponse = decode(
            StatusCode::OK,
            r#"{"name":"windmill-watch","pipelines_url":"https://gl/-/pipelines"}"#,
        )
        .unwrap();
        assert!(r.pipeline.is_none());
    }

    #[test]
    fn a_refusal_carries_the_proxys_reason() {
        let err = decode::<RunScheduleResponse>(
            StatusCode::CONFLICT,
            r#"{"error":"This schedule's last pipeline has not finished"}"#,
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "This schedule's last pipeline has not finished"
        );
        let err = decode::<RunScheduleResponse>(StatusCode::FORBIDDEN, "").unwrap_err();
        assert_eq!(err.to_string(), "HTTP 403 Forbidden");
    }

    #[test]
    fn a_run_goes_out_as_its_proto_fields() {
        let v = serde_json::to_value(RunScheduleRequest {
            name: "windmill-watch".into(),
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({"name": "windmill-watch"}));
    }
}
