use crate::error::{ApiError, pg_err};
use crate::state::AppState;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use std::sync::Arc;

const SITE: &str = "https://jobs.kbve.com";

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/sitemap.xml", get(sitemap))
        .route("/og/{kind}/{name}", get(og_svg))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

async fn sitemap(State(app): State<Arc<AppState>>) -> Result<Response, ApiError> {
    let conn = app.db.read().await?;
    let rows = conn
        .query(
            "SELECT t.name FROM jobboard.taxonomy t
             JOIN jobboard.verticals v ON v.id = t.vertical_id
             WHERE t.kind = 1 AND t.status > 0 AND v.status > 0
             ORDER BY v.sort_order, t.label",
            &[],
        )
        .await
        .map_err(pg_err)?;

    let mut urls: Vec<String> = vec!["/".into(), "/gigs".into(), "/talent".into(), "/post".into()];
    for r in &rows {
        let name: String = r.get(0);
        urls.push(format!("/gigs?discipline={name}"));
    }

    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for u in urls {
        body.push_str(&format!(
            "  <url><loc>{}{}</loc></url>\n",
            SITE,
            xml_escape(&u)
        ));
    }
    body.push_str("</urlset>\n");

    Ok((
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        body,
    )
        .into_response())
}

// Branded OG card (1200x630 SVG). Per-item titles will come once gigs/talent
// are served by Axum; for now it renders the section kind on the brand card.
async fn og_svg(Path((kind, name)): Path<(String, String)>) -> Response {
    let slug = name.strip_suffix(".svg").unwrap_or(&name);
    let label = match kind.as_str() {
        "gig" => "Gig",
        "talent" => "Talent",
        _ => "Jobs",
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#7c5cf0"/>
      <stop offset="100%" stop-color="#d946ef"/>
    </linearGradient>
  </defs>
  <rect width="1200" height="630" fill="#181a20"/>
  <rect x="40" y="40" width="1120" height="550" rx="28" fill="#20232b" stroke="#2c303b"/>
  <circle cx="150" cy="150" r="46" fill="url(#g)"/>
  <text x="220" y="165" font-family="system-ui,sans-serif" font-size="44" font-weight="700" fill="#e9eaf0">KBVE Jobs</text>
  <text x="100" y="360" font-family="system-ui,sans-serif" font-size="72" font-weight="800" fill="#ffffff">{label}</text>
  <text x="100" y="430" font-family="system-ui,sans-serif" font-size="34" fill="#a6acbb">{slug}</text>
  <text x="100" y="540" font-family="system-ui,sans-serif" font-size="28" fill="#6b7080">jobs.kbve.com</text>
</svg>"##,
        label = label,
        slug = xml_escape(slug),
    );
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        svg,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn og_body(kind: &str, name: &str) -> String {
        let response = og_svg(Path((kind.to_string(), name.to_string()))).await;
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// The ampersand has to go first, or the escapes this function just wrote
    /// get escaped again and the document says `&amp;lt;`.
    #[test]
    fn xml_escape_covers_the_five_entities_without_double_escaping() {
        assert_eq!(
            xml_escape(r#"a & b < c > d " e ' f"#),
            "a &amp; b &lt; c &gt; d &quot; e &apos; f"
        );
        assert_eq!(xml_escape("&amp;"), "&amp;amp;");
        assert_eq!(xml_escape("nothing to do"), "nothing to do");
    }

    /// The slug is a URL segment, so it is whatever the caller typed. The card
    /// is served as image/svg+xml, which browsers render: an unescaped slug
    /// would be markup inside the document.
    #[tokio::test]
    async fn the_og_card_escapes_the_slug_it_is_handed() {
        let svg = og_body("gig", "</text><script>alert(1)</script>").await;

        assert!(!svg.contains("<script>"));
        assert!(svg.contains("&lt;/text&gt;&lt;script&gt;"));
    }

    #[tokio::test]
    async fn the_og_card_drops_the_svg_suffix_and_labels_the_section() {
        assert!(
            og_body("gig", "rust-backend.svg")
                .await
                .contains(">rust-backend<")
        );
        assert!(og_body("gig", "x").await.contains(">Gig<"));
        assert!(og_body("talent", "x").await.contains(">Talent<"));
        assert!(og_body("anything-else", "x").await.contains(">Jobs<"));
    }

    #[tokio::test]
    async fn the_og_card_is_served_as_a_cacheable_svg() {
        let response = og_svg(Path(("gig".to_string(), "x".to_string()))).await;

        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml; charset=utf-8"
        );
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=3600"
        );
    }
}
