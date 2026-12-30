//! `/s/{key}`: one Astro shell for every listing page.
//!
//! When `BALLOT_URL` is set the listing is written into the shell as the page
//! itself (`page.rs`), and its head names the listing, so neither a reader nor
//! a crawler waits on a script for it. A key ballot has nothing under, or a
//! ballot that answers with an error, is written as that page instead. A
//! lookup that is slow or gets no answer leaves the shell as it is, and the
//! island asks again from the browser.
//!
//! # Env
//!
//! - `BALLOT_URL` -- base URL of kbve-ballot, e.g. `http://ballot:4321`.

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;
use std::path::Path as FsPath;
use std::sync::Arc;
use std::time::Duration;

use crate::page::{self, Gone, Reviews};

const SITE: &str = "https://discord.sh";
const LOOKUP_TIMEOUT: Duration = Duration::from_millis(1500);
const REVIEWS_TIMEOUT: Duration = Duration::from_millis(600);
/// The island's page of reviews, so the first one it shows is the server's.
const REVIEWS_PAGE: u32 = 10;
/// The empty element the shell keeps for the listing's HTML.
const SSR_SLOT: &str = "data-listing-ssr>";
const VOTE_SLOT: &str = "data-vote-ssr>";

struct Shell {
    html: Option<String>,
    vote_html: Option<String>,
    not_found: Arc<String>,
    ballot: Option<(reqwest::Client, String)>,
}

/// What the head gets, read from ballot's listing.
#[derive(Debug, Default, PartialEq)]
pub struct Meta {
    pub path_key: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>,
}

pub fn router(base: &FsPath, not_found: Arc<String>, ballot_url: Option<&str>) -> Router {
    let ballot = ballot_url
        .map(|u| u.trim().trim_end_matches('/'))
        .filter(|u| !u.is_empty())
        .and_then(|u| {
            reqwest::Client::builder()
                .timeout(LOOKUP_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
                .map(|c| (c, u.to_owned()))
        });
    let shell = Arc::new(Shell {
        html: std::fs::read_to_string(base.join("s/index.html")).ok(),
        vote_html: std::fs::read_to_string(base.join("v/index.html")).ok(),
        not_found,
        ballot,
    });
    Router::new()
        .route("/s/{key}", get(page))
        .route("/s/{key}/", get(page))
        .route("/v/{key}", get(vote_page))
        .route("/v/{key}/", get(vote_page))
        .with_state(shell)
}

/// A slug as the database allows one, which also covers every snowflake.
pub fn valid_key(key: &str) -> bool {
    (1..=32).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn page(State(shell): State<Arc<Shell>>, Path(key): Path<String>) -> Response {
    let html = match shell.html.as_deref() {
        Some(html) if valid_key(&key) => html,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                (*shell.not_found).clone(),
            )
                .into_response();
        }
    };
    let found = match &shell.ballot {
        Some((client, base)) => lookup(client, base, &key, true).await,
        None => Lookup::Silent,
    };
    let meta = match &found {
        Lookup::Found(f) => Some(&f.meta),
        _ => None,
    };
    let mut html = render(html, &key, meta);
    fill(&mut html, &found, now());
    let status = if matches!(found, Lookup::Missing) {
        if let Some(at) = html.find("</head>") {
            html.insert_str(at, r#"<meta name="robots" content="noindex">"#);
        }
        StatusCode::NOT_FOUND
    } else {
        StatusCode::OK
    };
    (
        status,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

/// A vote link is shared into Discord, so its preview names the listing; its
/// canonical is the listing's own page, which is the one to index.
async fn vote_page(State(shell): State<Arc<Shell>>, Path(key): Path<String>) -> Response {
    let html = match shell.vote_html.as_deref() {
        Some(html) if valid_key(&key) => html,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                (*shell.not_found).clone(),
            )
                .into_response();
        }
    };
    let found = match &shell.ballot {
        Some((client, base)) => lookup(client, base, &key, false).await,
        None => Lookup::Silent,
    };
    let meta = match &found {
        Lookup::Found(f) => Some(&f.meta),
        _ => None,
    };
    let mut html = render(html, &key, meta);
    if let Some(meta) = meta {
        let title = escape(&format!("Vote for {} | Discord.sh", clip(&meta.name, 100)));
        set_title(&mut html, &title);
        for marker in [
            r#"<meta property="og:title" content=""#,
            r#"<meta name="twitter:title" content=""#,
        ] {
            set_attr(&mut html, marker, &title);
        }
    }
    let body = match &found {
        Lookup::Found(f) => Some(page::vote(&f.row, &f.meta.path_key)),
        Lookup::Missing => Some(page::vote_missing()),
        Lookup::Unavailable | Lookup::Silent => None,
    };
    if let Some(body) = body
        && let Some(at) = html.find(VOTE_SLOT).map(|i| i + VOTE_SLOT.len())
    {
        html.insert_str(at, &body);
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

/// A listing as ballot has it, and the first page of its reviews when ballot
/// gave it in time.
pub struct Found {
    pub meta: Meta,
    pub row: Value,
    pub reviews: Option<Reviews>,
}

/// What a lookup came to.
pub enum Lookup {
    Found(Box<Found>),
    /// Ballot has no listing under the key, for an anonymous asker.
    Missing,
    /// Ballot answered, with an error.
    Unavailable,
    /// No ballot, or no answer in time: the island asks for itself.
    Silent,
}

enum Reply {
    Ok(Value),
    Refused(StatusCode, Value),
    Silent,
}

async fn ask(client: &reqwest::Client, url: String) -> Reply {
    let Ok(res) = client.get(url).send().await else {
        return Reply::Silent;
    };
    let status = res.status();
    let Ok(bytes) = res.bytes().await else {
        return Reply::Silent;
    };
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    match (status.is_success(), body) {
        (true, Value::Null) => Reply::Silent,
        (true, body) => Reply::Ok(body),
        (false, body) => Reply::Refused(status, body),
    }
}

async fn get_json(client: &reqwest::Client, url: String) -> Option<Value> {
    match ask(client, url).await {
        Reply::Ok(v) => Some(v),
        _ => None,
    }
}

async fn lookup(client: &reqwest::Client, base: &str, key: &str, with_reviews: bool) -> Lookup {
    let row = match ask(client, format!("{base}/api/v1/ballot/listings/{key}")).await {
        Reply::Ok(row) => row,
        // The island's own test: a 404 from a missing route is not a missing
        // listing.
        Reply::Refused(StatusCode::NOT_FOUND, body)
            if body.get("error").and_then(Value::as_str) == Some("Listing not found") =>
        {
            return Lookup::Missing;
        }
        Reply::Refused(..) => return Lookup::Unavailable,
        Reply::Silent => return Lookup::Silent,
    };
    let Some(meta) = meta_from(&row) else {
        return Lookup::Silent;
    };
    let rated = row
        .get("rating_count")
        .and_then(Value::as_u64)
        .is_some_and(|n| n > 0);
    let id = row
        .get("listing_id")
        .and_then(Value::as_str)
        .filter(|id| valid_key(id));
    // Reviews are a nicety: the page goes out without them rather than late,
    // and the island fetches them itself. Unrated means none to fetch.
    if !with_reviews {
        return Lookup::Found(Box::new(Found {
            meta,
            row,
            reviews: None,
        }));
    }
    let reviews = match id.filter(|_| rated) {
        Some(id) => tokio::time::timeout(
            REVIEWS_TIMEOUT,
            get_json(
                client,
                format!("{base}/api/v1/ballot/listings/{id}/reviews?page=1&limit={REVIEWS_PAGE}"),
            ),
        )
        .await
        .ok()
        .flatten()
        .and_then(|v| {
            let list = v.get("reviews").and_then(Value::as_array)?.clone();
            let total = v
                .get("total")
                .and_then(Value::as_u64)
                .unwrap_or(list.len() as u64);
            Some(Reviews { list, total })
        }),
        None => id.map(|_| Reviews {
            list: Vec::new(),
            total: 0,
        }),
    };
    Lookup::Found(Box::new(Found { meta, row, reviews }))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The page into the shell's empty slot, and a live listing's schema.org data
/// into the head. A listing that is not live is only shown to its owner and
/// staff, whom the server cannot see, so the island asks for it.
pub fn fill(html: &mut String, found: &Lookup, now: i64) {
    let body = match found {
        Lookup::Found(f) if f.row.get("status").and_then(Value::as_i64) == Some(1) => {
            page::listing(&f.row, f.reviews.as_ref(), now)
        }
        Lookup::Missing => page::gone(Gone::Missing),
        Lookup::Unavailable => page::gone(Gone::Unavailable),
        Lookup::Found(_) | Lookup::Silent => return,
    };
    if let Some(at) = html.find(SSR_SLOT).map(|i| i + SSR_SLOT.len()) {
        html.insert_str(at, &body);
    }
    if let Lookup::Found(f) = found
        && let Some(at) = html.find("</head>")
    {
        html.insert_str(at, &crate::seo::structured(&f.row, &f.meta.path_key));
    }
}

pub fn meta_from(row: &Value) -> Option<Meta> {
    let text = |k: &str| row.get(k).and_then(Value::as_str).map(str::trim);
    let name = text("name").filter(|s| !s.is_empty())?;
    let path_key = text("slug")
        .filter(|s| valid_key(s))
        .or_else(|| text("listing_id").filter(|s| valid_key(s)))?;
    Some(Meta {
        path_key: path_key.to_owned(),
        name: name.to_owned(),
        summary: text("summary").unwrap_or_default().to_owned(),
        icon: text("icon_url")
            .filter(|u| u.starts_with("https://"))
            .map(str::to_owned),
    })
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Below this a summary says too little for a search result on its own.
const SHORT_SUMMARY: usize = 60;

fn describe(meta: &Meta) -> String {
    let summary = meta.summary.trim();
    if summary.chars().count() >= SHORT_SUMMARY {
        return clip(summary, 200);
    }
    let invite = format!(
        "Vote for {} and join it on Discord.sh, the directory of Discord servers and bots.",
        clip(&meta.name, 60)
    );
    let lead = summary.trim_end_matches(['.', '!', '?']);
    if lead.is_empty() {
        invite
    } else {
        clip(&format!("{lead}. {invite}"), 200)
    }
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_owned(),
    }
}

/// Replaces the value of the first `marker"..."`, where `marker` ends at the
/// opening quote. Absent markers are left alone: a shell without one is still
/// a working page.
fn set_attr(html: &mut String, marker: &str, value: &str) {
    if let Some(start) = html.find(marker).map(|i| i + marker.len())
        && let Some(len) = html[start..].find('"')
    {
        html.replace_range(start..start + len, value);
    }
}

fn set_title(html: &mut String, value: &str) {
    if let Some(start) = html.find("<title>").map(|i| i + "<title>".len())
        && let Some(len) = html[start..].find("</title>")
    {
        html.replace_range(start..start + len, value);
    }
}

/// The shell's head, rewritten for one listing. Without one only the canonical
/// moves -- every listing pointing its canonical at the bare shell would tell a
/// crawler they are all one page.
pub fn render(shell: &str, key: &str, meta: Option<&Meta>) -> String {
    let mut html = shell.to_owned();
    let path_key = meta.map_or(key, |m| m.path_key.as_str());
    let url = format!("{SITE}/s/{path_key}");
    set_attr(&mut html, r#"<link rel="canonical" href=""#, &url);
    set_attr(&mut html, r#"<meta property="og:url" content=""#, &url);

    let Some(meta) = meta else { return html };
    let title = escape(&format!("{} | Discord.sh", clip(&meta.name, 100)));
    let description = escape(&describe(meta));
    set_title(&mut html, &title);
    for marker in [
        r#"<meta property="og:title" content=""#,
        r#"<meta name="twitter:title" content=""#,
    ] {
        set_attr(&mut html, marker, &title);
    }
    for marker in [
        r#"<meta name="description" content=""#,
        r#"<meta property="og:description" content=""#,
        r#"<meta name="twitter:description" content=""#,
    ] {
        set_attr(&mut html, marker, &description);
    }
    if let Some(icon) = &meta.icon {
        let icon = escape(icon);
        for marker in [
            r#"<meta property="og:image" content=""#,
            r#"<meta name="twitter:image" content=""#,
        ] {
            set_attr(&mut html, marker, &icon);
        }
        // An icon is square and small; the large card would stretch it.
        set_attr(
            &mut html,
            r#"<meta name="twitter:card" content=""#,
            "summary",
        );
    }
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHELL: &str = concat!(
        r#"<head><meta name="description" content="A listing."><link rel="canonical" href="https://discord.sh/s/">"#,
        r#"<title>Listing | Discord.sh</title><meta property="og:url" content="https://discord.sh/s/">"#,
        r#"<meta property="og:title" content="Listing | Discord.sh"><meta property="og:description" content="A listing.">"#,
        r#"<meta property="og:image" content="https://discord.sh/og.png"><meta name="twitter:card" content="summary_large_image">"#,
        r#"<meta name="twitter:title" content="Listing | Discord.sh"><meta name="twitter:description" content="A listing.">"#,
        r#"<meta name="twitter:image" content="https://discord.sh/og.png"></head>"#,
    );

    #[test]
    fn keys_are_slugs_or_snowflakes() {
        assert!(valid_key("anime-lounge"));
        assert!(valid_key("900000000000000001"));
        assert!(!valid_key(""));
        assert!(!valid_key("Anime"));
        assert!(!valid_key("a_b"));
        assert!(!valid_key("../etc"));
        assert!(!valid_key(&"a".repeat(33)));
    }

    #[test]
    fn a_listing_is_read_by_slug_first() {
        let meta = meta_from(&json!({
            "listing_id": "900000000000000001",
            "slug": "anime-lounge",
            "name": " Anime Lounge ",
            "summary": "Chill",
            "icon_url": "https://cdn.discordapp.com/icons/1/a.png",
        }))
        .unwrap();
        assert_eq!(meta.path_key, "anime-lounge");
        assert_eq!(meta.name, "Anime Lounge");
        assert_eq!(
            meta.icon.as_deref(),
            Some("https://cdn.discordapp.com/icons/1/a.png")
        );

        let meta = meta_from(&json!({
            "listing_id": "900000000000000001",
            "slug": null,
            "name": "X",
            "icon_url": "http://insecure/a.png",
        }))
        .unwrap();
        assert_eq!(meta.path_key, "900000000000000001");
        assert_eq!(meta.icon, None);

        assert_eq!(meta_from(&json!({ "error": "Listing not found" })), None);
    }

    /// Everything from the listing is text its owner typed, so it is escaped
    /// before it lands in an attribute.
    #[test]
    fn the_head_says_the_listing_and_escapes_it() {
        let meta = Meta {
            path_key: "anime-lounge".into(),
            name: r#"<script>"Anime" & co"#.into(),
            summary: "Line one\nline two".into(),
            icon: Some("https://cdn.example/a.png?x=1&y=2".into()),
        };
        let html = render(SHELL, "900000000000000001", Some(&meta));
        let title = "&lt;script&gt;&quot;Anime&quot; &amp; co | Discord.sh";
        assert!(html.contains(&format!("<title>{title}</title>")));
        assert!(html.contains(&format!(r#"<meta property="og:title" content="{title}">"#)));
        assert!(html.contains(&format!(r#"<meta name="twitter:title" content="{title}">"#)));
        let description = "Line one line two. Vote for &lt;script&gt;&quot;Anime&quot; &amp; co and join it on Discord.sh, the directory of Discord servers and bots.";
        assert!(html.contains(&format!(
            r#"<meta name="description" content="{description}">"#
        )));
        assert!(html.contains(&format!(
            r#"<meta property="og:description" content="{description}">"#
        )));
        assert!(
            html.contains(r#"<link rel="canonical" href="https://discord.sh/s/anime-lounge">"#)
        );
        assert!(
            html.contains(
                r#"<meta property="og:url" content="https://discord.sh/s/anime-lounge">"#
            )
        );
        assert!(html.contains(
            r#"<meta property="og:image" content="https://cdn.example/a.png?x=1&amp;y=2">"#
        ));
        assert!(html.contains(r#"<meta name="twitter:card" content="summary">"#));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn without_a_listing_only_the_canonical_moves() {
        let html = render(SHELL, "some-key", None);
        assert_eq!(
            html,
            SHELL.replace("https://discord.sh/s/\"", "https://discord.sh/s/some-key\"")
        );
    }

    #[test]
    fn a_short_or_missing_summary_is_filled_out() {
        let meta = |summary: &str| Meta {
            path_key: "kbve".into(),
            name: "KBVE".into(),
            summary: summary.into(),
            icon: None,
        };
        let tail =
            "Vote for KBVE and join it on Discord.sh, the directory of Discord servers and bots.";
        assert_eq!(
            describe(&meta("KBVE Community")),
            format!("KBVE Community. {tail}")
        );
        assert_eq!(
            describe(&meta("Come hang out!")),
            format!("Come hang out. {tail}")
        );
        assert_eq!(describe(&meta("  ")), tail);
        let long = "A friendly community for gamers, artists and developers of every kind.";
        assert_eq!(describe(&meta(long)), long);
    }

    #[test]
    fn a_long_summary_is_clipped() {
        let meta = Meta {
            path_key: "x".into(),
            name: "X".into(),
            summary: "word ".repeat(100),
            icon: None,
        };
        let html = render(SHELL, "x", Some(&meta));
        let start = html.find(r#"<meta name="description" content=""#).unwrap();
        let tag = &html[start..html[start..].find('>').unwrap() + start];
        assert!(tag.ends_with("…\""));
        assert!(tag.chars().count() < 260);
        assert!(html.contains(r#"content="https://discord.sh/og.png""#));
    }
}
