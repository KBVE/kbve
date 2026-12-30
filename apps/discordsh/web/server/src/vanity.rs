//! discord.sh/<name>: a vanity name, sent on to the listing it points at.
//!
//! Asked only once the build has no file at the path, so a name can never
//! shadow a page. `/<name>` goes to the listing's page and `/<name>/join`
//! to its Discord invite; both are temporary redirects, since a name can be
//! pointed elsewhere or sold.

use axum::{
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use std::time::Duration;

use crate::listing::valid_key;

pub struct Vanity {
    ballot: Option<(reqwest::Client, String)>,
}

impl Vanity {
    pub fn new(ballot_url: Option<&str>) -> Self {
        let ballot = ballot_url
            .map(|u| u.trim().trim_end_matches('/'))
            .filter(|u| !u.is_empty())
            .and_then(|u| {
                reqwest::Client::builder()
                    .timeout(Duration::from_millis(1500))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .ok()
                    .map(|c| (c, u.to_owned()))
            });
        Self { ballot }
    }

    /// Where a path that is a name goes, if it is one and points anywhere.
    pub async fn redirect(&self, path: &str) -> Option<Response> {
        let (name, join) = parse(path)?;
        let (client, base) = self.ballot.as_ref()?;
        let res = client
            .get(format!("{base}/api/v1/ballot/vanities/{name}/resolve"))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        let row: Value = serde_json::from_slice(&res.bytes().await.ok()?).ok()?;
        let to = target(&row, join)?;
        Some((StatusCode::FOUND, [(header::LOCATION, to)]).into_response())
    }
}

/// `/mc`, `/mc/`, `/mc/join` and `/mc/join/`, any case; nothing else.
pub fn parse(path: &str) -> Option<(String, bool)> {
    let rest = path.strip_prefix('/')?.trim_end_matches('/');
    let (name, join) = match rest.split_once('/') {
        Some((name, "join")) => (name, true),
        Some(_) => return None,
        None => (rest, false),
    };
    let name = name.to_ascii_lowercase();
    let shaped = (2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-');
    shaped.then_some((name, join))
}

pub fn target(row: &Value, join: bool) -> Option<String> {
    let text = |k: &str| row.get(k).and_then(Value::as_str).map(str::trim);
    if join
        && let Some(code) = text("invite_code")
            .filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Some(format!("https://discord.gg/{code}"));
    }
    let key = text("slug")
        .filter(|s| valid_key(s))
        .or_else(|| text("listing_id").filter(|s| valid_key(s)))?;
    Some(format!("/s/{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_is_one_segment_or_its_join() {
        assert_eq!(parse("/MC"), Some(("mc".into(), false)));
        assert_eq!(parse("/mc/"), Some(("mc".into(), false)));
        assert_eq!(parse("/mc/join"), Some(("mc".into(), true)));
        assert_eq!(parse("/mc/join/"), Some(("mc".into(), true)));
        for path in [
            "/",
            "/m",
            "/-mc",
            "/mc-",
            "/favicon.ico",
            "/mc/other",
            "/a/b/join",
            "/_astro",
        ] {
            assert_eq!(parse(path), None, "{path}");
        }
    }

    #[test]
    fn it_goes_to_the_page_or_the_invite() {
        let row = json!({ "listing_id": "342732838598082562", "slug": "kbve", "invite_code": "z6cmz9rmy2" });
        assert_eq!(target(&row, false).as_deref(), Some("/s/kbve"));
        assert_eq!(
            target(&row, true).as_deref(),
            Some("https://discord.gg/z6cmz9rmy2")
        );

        let row =
            json!({ "listing_id": "342732838598082562", "slug": null, "invite_code": "x\"y" });
        assert_eq!(
            target(&row, false).as_deref(),
            Some("/s/342732838598082562")
        );
        // A bot has no invite code: join is its page.
        assert_eq!(target(&row, true).as_deref(), Some("/s/342732838598082562"));
        assert_eq!(target(&json!({}), false), None);
    }
}
