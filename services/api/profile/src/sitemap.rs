//! `/sitemap-profiles.xml`: the member pages worth indexing, built at most once an hour.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tokio::sync::Mutex;

const FRESH: Duration = Duration::from_secs(3600);
/// A failed rebuild keeps serving the last list and tries again this soon.
const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Deserialize)]
pub struct SitemapEntry {
    pub username: String,
    pub lastmod: Option<String>,
}

type Built = (Instant, Arc<String>);

#[derive(Clone, Default)]
pub struct SitemapCache {
    slot: Arc<Mutex<Option<Built>>>,
}

impl SitemapCache {
    /// The lock is held through a rebuild, so concurrent misses share one query.
    pub async fn get_or_build<F, Fut>(&self, load: F) -> Option<Arc<String>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<SitemapEntry>, String>>,
    {
        let mut slot = self.slot.lock().await;
        if let Some((built, xml)) = slot.as_ref()
            && built.elapsed() < FRESH
        {
            return Some(xml.clone());
        }
        match load().await {
            Ok(entries) => {
                let xml = Arc::new(render(&entries));
                *slot = Some((Instant::now(), xml.clone()));
                Some(xml)
            }
            Err(e) => {
                tracing::warn!("profile sitemap rebuild failed: {e}");
                let stale = slot.as_ref().map(|(_, xml)| xml.clone())?;
                let retry_at = Instant::now().checked_sub(FRESH - RETRY);
                *slot = Some((retry_at.unwrap_or_else(Instant::now), stale.clone()));
                Some(stale)
            }
        }
    }
}

pub fn render(entries: &[SitemapEntry]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for e in entries {
        out.push_str("<url><loc>https://kbve.com/@");
        out.push_str(&escape(&e.username));
        out.push_str("</loc>");
        if let Some(at) = e.lastmod.as_deref().filter(|s| !s.is_empty()) {
            out.push_str("<lastmod>");
            out.push_str(&escape(at));
            out.push_str("</lastmod>");
        }
        out.push_str("</url>\n");
    }
    out.push_str("</urlset>\n");
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// `YYYY-MM-DDTHH:MM:SSZ` for now, for comparisons the database makes.
pub fn utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    iso_from_unix(secs)
}

/// Civil date from days since 1970-01-01, after Howard Hinnant's `civil_from_days`.
fn iso_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(u: &str, at: Option<&str>) -> SitemapEntry {
        SitemapEntry {
            username: u.into(),
            lastmod: at.map(String::from),
        }
    }

    #[test]
    fn renders_a_urlset_with_lastmod_where_known() {
        let xml = render(&[
            entry("h0lybyte", Some("2026-11-27T10:00:00+00:00")),
            entry("a&b", None),
        ]);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains(
            "<url><loc>https://kbve.com/@h0lybyte</loc><lastmod>2026-11-27T10:00:00+00:00</lastmod></url>"
        ));
        assert!(xml.contains("<url><loc>https://kbve.com/@a&amp;b</loc></url>"));
        assert!(xml.trim_end().ends_with("</urlset>"));
        assert_eq!(render(&[]).matches("<url>").count(), 0);
    }

    #[test]
    fn dates_are_utc_civil() {
        assert_eq!(iso_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_from_unix(1_795_867_200), "2026-11-28T12:00:00Z");
    }

    #[tokio::test]
    async fn builds_once_then_serves_the_cache_and_keeps_it_through_a_failure() {
        let cache = SitemapCache::default();
        let first = cache
            .get_or_build(|| async { Ok(vec![entry("one", None)]) })
            .await
            .unwrap();
        let second = cache
            .get_or_build(|| async { panic!("a fresh list was rebuilt") })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        let empty = SitemapCache::default();
        assert!(
            empty
                .get_or_build(|| async { Err("down".to_string()) })
                .await
                .is_none()
        );

        *cache.slot.lock().await = Some((
            Instant::now().checked_sub(FRESH * 2).unwrap(),
            first.clone(),
        ));
        let stale = cache
            .get_or_build(|| async { Err("down".to_string()) })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &stale));
        let held = cache
            .get_or_build(|| async { panic!("retried before RETRY") })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &held));
    }
}
