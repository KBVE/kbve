//! `/sitemap-listings.xml`: every live server and bot, for crawlers.
//!
//! The Astro build cannot know the listings, so its sitemap index names this
//! one. It is read from ballot's public directory a page at a time and kept for
//! an hour; when ballot fails, the last good copy goes out instead.

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use crate::seo::path_key;

const SITE: &str = "https://discord.sh";
const KEEP: Duration = Duration::from_secs(60 * 60);
const PAGE: usize = 50;
// A sitemap file holds at most 50,000 URLs.
const MAX_URLS: usize = 50_000;

struct Sitemap {
    ballot: Option<(reqwest::Client, String)>,
    kept: Mutex<Option<(Instant, Arc<String>)>>,
}

pub fn router(ballot_url: Option<&str>) -> Router {
    let ballot = ballot_url
        .map(|u| u.trim().trim_end_matches('/'))
        .filter(|u| !u.is_empty())
        .and_then(|u| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
                .map(|c| (c, u.to_owned()))
        });
    Router::new()
        .route("/sitemap-listings.xml", get(serve))
        .with_state(Arc::new(Sitemap {
            ballot,
            kept: Mutex::new(None),
        }))
}

async fn serve(State(map): State<Arc<Sitemap>>) -> Response {
    let Some((client, base)) = &map.ballot else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    // Held across the fetch, so a crawler's burst costs ballot one walk.
    let mut kept = map.kept.lock().await;
    let fresh = kept.as_ref().filter(|(at, _)| at.elapsed() < KEEP);
    let body = match fresh {
        Some((_, body)) => Arc::clone(body),
        None => match fetch(client, base).await {
            Some(entries) => {
                let body = Arc::new(render(&entries));
                *kept = Some((Instant::now(), Arc::clone(&body)));
                body
            }
            None => match kept.as_ref() {
                Some((_, body)) => Arc::clone(body),
                None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            },
        },
    };
    (
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        (*body).clone(),
    )
        .into_response()
}

/// A listing's page, and the day it last moved when ballot says.
pub struct Entry {
    pub key: String,
    pub lastmod: Option<String>,
}

async fn fetch(client: &reqwest::Client, base: &str) -> Option<Vec<Entry>> {
    let mut keys = Vec::new();
    for kind in ["server", "bot"] {
        for page in 1.. {
            let url = format!(
                "{base}/api/v1/ballot/listings?kind={kind}&sort=newest&limit={PAGE}&page={page}"
            );
            let res = client.get(url).send().await.ok()?;
            if !res.status().is_success() {
                return None;
            }
            let body: Value = serde_json::from_slice(&res.bytes().await.ok()?).ok()?;
            let rows = body.get("listings")?.as_array()?;
            keys.extend(rows.iter().filter_map(entry));
            if rows.len() < PAGE || keys.len() >= MAX_URLS {
                break;
            }
        }
    }
    keys.truncate(MAX_URLS);
    Some(keys)
}

fn entry(row: &Value) -> Option<Entry> {
    let key = path_key(row)?;
    let lastmod = ["bumped_at", "created_at"]
        .iter()
        .filter_map(|k| row.get(*k).and_then(Value::as_str).and_then(day))
        .max();
    Some(Entry { key, lastmod })
}

/// `YYYY-MM-DD` from an RFC 3339 time, a form a sitemap accepts.
fn day(at: &str) -> Option<String> {
    let d = at.get(..10)?;
    let shaped = d.bytes().enumerate().all(|(i, c)| {
        if i == 4 || i == 7 {
            c == b'-'
        } else {
            c.is_ascii_digit()
        }
    });
    shaped.then(|| d.to_owned())
}

/// A key is only `[a-z0-9-]` and a day only digits and dashes, so neither
/// needs escaping.
pub fn render(entries: &[Entry]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for Entry { key, lastmod } in entries {
        match lastmod {
            Some(day) => out.push_str(&format!(
                "<url><loc>{SITE}/s/{key}</loc><lastmod>{day}</lastmod></url>\n"
            )),
            None => out.push_str(&format!("<url><loc>{SITE}/s/{key}</loc></url>\n")),
        }
    }
    out.push_str("</urlset>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_slug_wins_over_the_id() {
        let row = json!({ "listing_id": "342732838598082562", "slug": "kbve" });
        assert_eq!(path_key(&row).as_deref(), Some("kbve"));
        let row = json!({ "listing_id": "342732838598082562", "slug": null });
        assert_eq!(path_key(&row).as_deref(), Some("342732838598082562"));
        let row = json!({ "listing_id": "<x>", "slug": "Not A Slug" });
        assert_eq!(path_key(&row), None);
    }

    #[test]
    fn the_urlset_lists_each_page() {
        let xml = render(&[
            Entry {
                key: "kbve".into(),
                lastmod: Some("2026-11-20".into()),
            },
            Entry {
                key: "1".into(),
                lastmod: None,
            },
        ]);
        assert!(xml.starts_with("<?xml"));
        assert!(xml.contains(
            "<url><loc>https://discord.sh/s/kbve</loc><lastmod>2026-11-20</lastmod></url>"
        ));
        assert!(xml.contains("<url><loc>https://discord.sh/s/1</loc></url>"));
        assert!(xml.trim_end().ends_with("</urlset>"));
    }

    #[test]
    fn a_listing_is_dated_by_its_latest_move() {
        let row = json!({
            "listing_id": "1",
            "created_at": "2026-10-01T09:00:00+00:00",
            "bumped_at": "2026-11-20T18:30:00.123Z",
        });
        assert_eq!(entry(&row).unwrap().lastmod.as_deref(), Some("2026-11-20"));
        let row =
            json!({ "listing_id": "1", "created_at": "2026-10-01T09:00:00Z", "bumped_at": null });
        assert_eq!(entry(&row).unwrap().lastmod.as_deref(), Some("2026-10-01"));
        let row = json!({ "listing_id": "1", "created_at": "soon" });
        assert_eq!(entry(&row).unwrap().lastmod, None);
    }
}
