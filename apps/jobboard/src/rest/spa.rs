use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use std::path::{Path, PathBuf};

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct Assets;

pub async fn handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    if let Some(dir) = std::env::var_os("JOBBOARD_WEB_DIR") {
        return serve_disk(Path::new(&dir), path)
            .await
            .unwrap_or_else(not_found);
    }

    serve_embedded(path).unwrap_or_else(|| serve_embedded("index.html").unwrap_or_else(not_found))
}

fn serve_embedded(path: &str) -> Option<Response> {
    let asset = Assets::get(path)?;
    Some(with_mime(path, asset.data.into_owned()))
}

async fn serve_disk(dir: &Path, path: &str) -> Option<Response> {
    if let Some(body) = read_under(dir, path).await {
        return Some(with_mime(path, body));
    }
    let body = read_under(dir, "index.html").await?;
    Some(with_mime("index.html", body))
}

async fn read_under(dir: &Path, rel: &str) -> Option<Vec<u8>> {
    if rel.split('/').any(|seg| seg == "..") {
        return None;
    }
    let full: PathBuf = dir.join(rel);
    tokio::fs::read(full).await.ok()
}

fn with_mime(path: &str, body: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    ([(header::CONTENT_TYPE, mime.as_ref())], body).into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "frontend not built").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    fn content_type(response: &Response) -> &str {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
    }

    async fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jobboard-spa-{name}"));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(dir.join("assets")).await.unwrap();
        tokio::fs::write(dir.join("index.html"), b"<!doctype html>")
            .await
            .unwrap();
        tokio::fs::write(dir.join("assets/app.js"), b"export default 1")
            .await
            .unwrap();
        dir
    }

    #[tokio::test]
    async fn a_file_under_the_web_dir_is_served() {
        let dir = scratch_dir("served").await;

        let body = read_under(&dir, "assets/app.js").await.unwrap();

        assert_eq!(body, b"export default 1");
    }

    /// `JOBBOARD_WEB_DIR` is a directory this process serves verbatim, so the
    /// request path decides which file is read. A `..` segment in it would read
    /// whatever the process can reach -- the deployment's env file included.
    #[tokio::test]
    async fn a_traversing_path_reads_nothing() {
        let dir = scratch_dir("traversal").await;
        tokio::fs::write(dir.join("secret.env"), b"SUPABASE_JWT_SECRET=hunter2")
            .await
            .unwrap();
        let nested = dir.join("assets");

        for attempt in [
            "../secret.env",
            "assets/../../secret.env",
            "..",
            "a/../../b",
            "../../../../etc/passwd",
        ] {
            assert!(
                read_under(&nested, attempt).await.is_none(),
                "{attempt} was allowed to escape"
            );
        }
    }

    /// Only a whole `..` segment is an escape: a file whose name merely starts
    /// with dots is a file.
    #[tokio::test]
    async fn a_dotted_file_name_is_not_a_traversal() {
        let dir = scratch_dir("dotted").await;
        tokio::fs::write(dir.join("..hidden.js"), b"ok")
            .await
            .unwrap();

        assert_eq!(read_under(&dir, "..hidden.js").await, Some(b"ok".to_vec()));
    }

    #[tokio::test]
    async fn a_missing_file_falls_back_to_the_spa_entry_point() {
        let dir = scratch_dir("fallback").await;

        let response = serve_disk(&dir, "gigs/rust-backend").await.unwrap();

        assert_eq!(content_type(&response), "text/html");
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        assert_eq!(bytes.as_ref(), b"<!doctype html>");
    }

    /// The fallback is the SPA's client-side router, not a 404 handler: it only
    /// applies while there is an index.html to fall back to.
    #[tokio::test]
    async fn an_empty_web_dir_serves_nothing() {
        let dir = std::env::temp_dir().join("jobboard-spa-empty");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        assert!(serve_disk(&dir, "index.html").await.is_none());
    }

    /// The browser refuses a module script served as octet-stream, so the MIME
    /// comes from the path rather than from a default.
    #[test]
    fn assets_are_typed_from_their_extension() {
        for (path, expected) in [
            ("index.html", "text/html"),
            ("assets/app.js", "text/javascript"),
            ("assets/app.css", "text/css"),
            ("assets/logo.svg", "image/svg+xml"),
            ("assets/icon.png", "image/png"),
            ("assets/font.woff2", "font/woff2"),
        ] {
            let response = with_mime(path, b"x".to_vec());
            assert_eq!(content_type(&response), expected, "mime for {path}");
        }
    }

    #[test]
    fn an_unknown_extension_falls_back_to_octet_stream() {
        let response = with_mime("assets/build.manifest-xyz", b"x".to_vec());

        assert_eq!(content_type(&response), "application/octet-stream");
    }

    #[test]
    fn the_not_found_response_says_what_is_missing() {
        let response = not_found();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
