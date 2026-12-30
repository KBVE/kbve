//! Pieces the public gig and talent listings share: keyset cursors, page size,
//! and taxonomy rows split by kind the way the site renders them.

use crate::auth::{AuthUser, authenticate, bearer_token};
use crate::error::{ApiError, pg_err};
use crate::state::AppState;
use axum::http::HeaderMap;
use std::collections::HashMap;
use uuid::Uuid;

pub const PAGE_DEFAULT: i64 = 20;
pub const PAGE_MAX: i64 = 50;

/// Renders a timestamptz column as the ISO-8601 the site's `Date.parse` reads
/// in every browser.
macro_rules! iso {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
        )
    };
}
pub(crate) use iso;

pub fn page_size(limit: Option<i64>) -> i64 {
    limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX)
}

pub fn encode_cursor(key: i64, id: Uuid) -> String {
    format!("{key}.{id}")
}

pub fn decode_cursor(cursor: Option<&str>) -> Result<(Option<i64>, Option<Uuid>), ApiError> {
    let Some(raw) = cursor.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok((None, None));
    };
    let bad = || ApiError::BadRequest("invalid cursor".into());
    let (key, id) = raw.split_once('.').ok_or_else(bad)?;
    let key = key.parse::<i64>().map_err(|_| bad())?;
    let id = Uuid::parse_str(id).map_err(|_| bad())?;
    Ok((Some(key), Some(id)))
}

/// A blank filter is no filter: the site drops empty params, other callers may not.
pub fn filter(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn like_pattern(q: &str) -> String {
    let escaped = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// The caller, when a valid bearer came with a public request. A bad or
/// expired token reads as anonymous so a public page never fails on it.
pub async fn viewer(app: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
    let token = bearer_token(headers)?;
    authenticate(app, token).await.ok()
}

#[derive(Default)]
pub struct Tags {
    pub disciplines: Vec<serde_json::Value>,
    pub tools: Vec<serde_json::Value>,
    pub skills: Vec<serde_json::Value>,
}

impl Tags {
    fn push(&mut self, kind: i32, item: serde_json::Value) {
        match kind {
            1 => self.disciplines.push(item),
            2 => self.tools.push(item),
            3 => self.skills.push(item),
            _ => {}
        }
    }
}

pub fn taxonomy_item(
    id: i64,
    vertical_id: i64,
    kind: i32,
    name: &str,
    label: &str,
    status: i32,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "vertical_id": vertical_id,
        "kind": kind,
        "name": name,
        "label": label,
        "status": status,
    })
}

/// Taxonomy for many owners in one query. `sql` takes the owner ids as `$1`
/// and returns `owner, id, vertical_id, kind, name, label, status`.
pub async fn tags_by_owner(
    conn: &impl tokio_postgres::GenericClient,
    sql: &str,
    owners: &[Uuid],
) -> Result<HashMap<Uuid, Tags>, ApiError> {
    let mut out: HashMap<Uuid, Tags> = HashMap::new();
    if owners.is_empty() {
        return Ok(out);
    }
    let rows = conn.query(sql, &[&owners]).await.map_err(pg_err)?;
    for r in rows {
        let kind: i32 = r.get(3);
        let item = taxonomy_item(
            r.get(1),
            r.get(2),
            kind,
            r.get::<_, &str>(4),
            r.get::<_, &str>(5),
            r.get(6),
        );
        out.entry(r.get(0)).or_default().push(kind, item);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_round_trips() {
        let id = Uuid::parse_str("019a1b2c-3d4e-7f00-8a9b-0c1d2e3f4a5b").unwrap();
        let c = encode_cursor(1_765_843_200_123_000, id);
        assert_eq!(
            decode_cursor(Some(&c)).unwrap(),
            (Some(1_765_843_200_123_000), Some(id))
        );
    }

    #[test]
    fn no_cursor_is_the_first_page() {
        assert_eq!(decode_cursor(None).unwrap(), (None, None));
        assert_eq!(decode_cursor(Some("  ")).unwrap(), (None, None));
    }

    #[test]
    fn a_cursor_that_is_not_ours_is_a_bad_request() {
        for bad in [
            "abc",
            "12",
            "12.not-a-uuid",
            "x.019a1b2c-3d4e-7f00-8a9b-0c1d2e3f4a5b",
        ] {
            let err = decode_cursor(Some(bad)).unwrap_err();
            assert!(matches!(err, ApiError::BadRequest(_)), "{bad}");
        }
    }

    #[test]
    fn page_size_stays_in_bounds() {
        assert_eq!(page_size(None), PAGE_DEFAULT);
        assert_eq!(page_size(Some(0)), 1);
        assert_eq!(page_size(Some(500)), PAGE_MAX);
        assert_eq!(page_size(Some(7)), 7);
    }

    #[test]
    fn like_pattern_matches_wildcards_literally() {
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }

    #[test]
    fn a_blank_filter_is_no_filter() {
        assert_eq!(filter(Some("  ".into())), None);
        assert_eq!(filter(Some(" pixel-art ".into())), Some("pixel-art".into()));
        assert_eq!(filter(None), None);
    }
}
