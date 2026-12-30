use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use std::path::{Path, PathBuf};

/// The Astro build: one html file per page, its assets under `_astro/`.
#[derive(RustEmbed)]
#[folder = "../astro/dist"]
struct Assets;

const NOT_FOUND_PAGE: &str = "404.html";

pub async fn handler(uri: Uri) -> Response {
    if let Some(dir) = std::env::var_os("JOBBOARD_WEB_DIR") {
        return serve_disk(Path::new(&dir), uri.path())
            .await
            .unwrap_or_else(not_found);
    }

    candidates(uri.path())
        .iter()
        .find_map(|p| serve_embedded(p))
        .or_else(|| serve_embedded(NOT_FOUND_PAGE).map(missing))
        .unwrap_or_else(not_found)
}

/// Where a request may be answered from, in order: the file, the page's index,
/// and the section's `-` shell for an id not built (`/gigs/<id>` → `gigs/-/`).
fn candidates(path: &str) -> Vec<String> {
    let path = path.trim_matches('/');
    if path.is_empty() {
        return vec!["index.html".to_owned()];
    }
    let mut out = vec![path.to_owned(), format!("{path}/index.html")];
    if let Some((section, id)) = path.split_once('/') {
        if !id.is_empty() && !id.contains('/') {
            out.push(format!("{section}/-/index.html"));
        }
    }
    out
}

fn serve_embedded(path: &str) -> Option<Response> {
    let asset = Assets::get(path)?;
    Some(with_mime(path, asset.data.into_owned()))
}

async fn serve_disk(dir: &Path, path: &str) -> Option<Response> {
    for candidate in candidates(path) {
        if let Some(body) = read_under(dir, &candidate).await {
            return Some(with_mime(&candidate, body));
        }
    }
    let body = read_under(dir, NOT_FOUND_PAGE).await?;
    Some(missing(with_mime(NOT_FOUND_PAGE, body)))
}

fn missing(mut response: Response) -> Response {
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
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
        let dir = std::env::temp_dir().join(format!("jobboard-site-{name}"));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(dir.join("assets")).await.unwrap();
        tokio::fs::write(dir.join(NOT_FOUND_PAGE), b"not found page")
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

    async fn body_of(response: Response) -> Vec<u8> {
        to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec()
    }

    #[tokio::test]
    async fn a_static_page_is_served_from_its_directory() {
        let dir = scratch_dir("page").await;
        tokio::fs::create_dir_all(dir.join("gigs")).await.unwrap();
        tokio::fs::write(dir.join("gigs/index.html"), b"gigs page")
            .await
            .unwrap();
        tokio::fs::write(dir.join("index.html"), b"home page")
            .await
            .unwrap();

        for (path, expected) in [
            ("/gigs", b"gigs page".as_slice()),
            ("/gigs/", b"gigs page"),
            ("/", b"home page"),
            ("", b"home page"),
        ] {
            let response = serve_disk(&dir, path).await.unwrap();
            assert_eq!(content_type(&response), "text/html", "{path}");
            assert_eq!(body_of(response).await, expected, "{path}");
        }
    }

    #[tokio::test]
    async fn an_id_not_built_gets_its_sections_shell() {
        let dir = scratch_dir("shell").await;
        tokio::fs::create_dir_all(dir.join("gigs/-")).await.unwrap();
        tokio::fs::create_dir_all(dir.join("gigs/built"))
            .await
            .unwrap();
        tokio::fs::write(dir.join("gigs/-/index.html"), b"gig shell")
            .await
            .unwrap();
        tokio::fs::write(dir.join("gigs/built/index.html"), b"built gig")
            .await
            .unwrap();

        for (path, expected) in [
            ("/gigs/live-id", b"gig shell".as_slice()),
            ("/gigs/built", b"built gig"),
            ("/gigs/a/b", b"not found page"),
            ("/talent/someone", b"not found page"),
        ] {
            let response = serve_disk(&dir, path).await.unwrap();
            assert_eq!(body_of(response).await, expected, "{path}");
        }
    }

    #[tokio::test]
    async fn an_unknown_path_is_the_404_page_with_its_status() {
        let dir = scratch_dir("missing").await;

        for path in ["/gigs/rust-backend", "/login", "/"] {
            let response = serve_disk(&dir, path).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
            assert_eq!(content_type(&response), "text/html", "{path}");
            assert_eq!(body_of(response).await, b"not found page", "{path}");
        }
    }

    #[tokio::test]
    async fn a_page_is_served_with_ok() {
        let dir = scratch_dir("ok").await;
        tokio::fs::write(dir.join("index.html"), b"home page")
            .await
            .unwrap();

        let response = serve_disk(&dir, "/").await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn an_empty_web_dir_serves_nothing() {
        let dir = std::env::temp_dir().join("jobboard-site-empty");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.unwrap();

        assert!(serve_disk(&dir, "/").await.is_none());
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
