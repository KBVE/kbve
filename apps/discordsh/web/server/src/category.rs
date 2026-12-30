//! `/c/{id}/`: a category's page, with its top servers written in.
//!
//! Astro builds one page per category with its heading and intro; the servers
//! are only known at request time. They are read from ballot's directory and
//! kept for five minutes per category; without them the page goes out as
//! built, and the grid island still loads them in the browser.

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use crate::seo;

const KEEP: Duration = Duration::from_secs(5 * 60);
const TOP: usize = 24;
const SLOT: &str = "data-category-ssr>";

type Kept = Mutex<HashMap<String, (Instant, Arc<Vec<Value>>)>>;

struct Pages {
    shells: HashMap<String, String>,
    not_found: Arc<String>,
    ballot: Option<(reqwest::Client, String)>,
    kept: Kept,
}

pub fn router(base: &FsPath, not_found: Arc<String>, ballot_url: Option<&str>) -> Router {
    // Read once: the build is fixed for the life of the process, and only the
    // directories Astro made can be asked for.
    let shells = std::fs::read_dir(base.join("c"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            seo::category_number(&id)?;
            let html = std::fs::read_to_string(entry.path().join("index.html")).ok()?;
            Some((id, html))
        })
        .collect();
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
    let pages = Arc::new(Pages {
        shells,
        not_found,
        ballot,
        kept: Mutex::new(HashMap::new()),
    });
    Router::new()
        .route("/c/{id}", get(page))
        .route("/c/{id}/", get(page))
        .with_state(pages)
}

async fn page(State(pages): State<Arc<Pages>>, Path(id): Path<String>) -> Response {
    let (Some(shell), Some(label), Some(n)) = (
        pages.shells.get(&id),
        seo::category_label(&id),
        seo::category_number(&id),
    ) else {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            (*pages.not_found).clone(),
        )
            .into_response();
    };
    let mut html = shell.clone();
    if let Some(rows) = top(&pages, &id, n).await {
        fill(&mut html, &id, label, &rows);
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

async fn top(pages: &Pages, id: &str, n: usize) -> Option<Arc<Vec<Value>>> {
    let (client, base) = pages.ballot.as_ref()?;
    let mut kept = pages.kept.lock().await;
    if let Some((at, rows)) = kept.get(id)
        && at.elapsed() < KEEP
    {
        return Some(Arc::clone(rows));
    }
    let url =
        format!("{base}/api/v1/ballot/listings?kind=server&category={n}&sort=votes&limit={TOP}");
    let fetched = async {
        let res = client.get(url).send().await.ok()?;
        if !res.status().is_success() {
            return None;
        }
        let body: Value = serde_json::from_slice(&res.bytes().await.ok()?).ok()?;
        body.get("listings")?.as_array().cloned()
    }
    .await;
    match fetched {
        Some(rows) => {
            let rows = Arc::new(rows);
            kept.insert(id.to_owned(), (Instant::now(), Arc::clone(&rows)));
            Some(rows)
        }
        // A stale list is still the category's servers.
        None => kept.get(id).map(|(_, rows)| Arc::clone(rows)),
    }
}

pub fn fill(html: &mut String, id: &str, label: &str, rows: &[Value]) {
    if let Some(at) = html.find(SLOT).map(|i| i + SLOT.len()) {
        html.insert_str(at, &seo::category_list(label, rows));
    }
    if let Some(at) = html.find("</head>") {
        html.insert_str(at, &seo::category_structured(id, label, rows));
    }
}
