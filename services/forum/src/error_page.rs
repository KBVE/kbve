use axum::{
    body::Body,
    http::{StatusCode, header},
    response::Response,
};

fn static_dir() -> String {
    std::env::var("STATIC_DIR").unwrap_or_else(|_| {
        ["templates/dist", "../astro/dist", "astro/dist"]
            .into_iter()
            .find(|c| std::path::Path::new(c).exists())
            .unwrap_or("templates/dist")
            .to_string()
    })
}

fn html(status: StatusCode, content: axum::body::Bytes, gzip: bool) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8");
    if gzip {
        builder = builder.header(header::CONTENT_ENCODING, "gzip");
    }
    builder
        .body(Body::from(content))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

struct Page {
    content: axum::body::Bytes,
    gzip: bool,
}

static PAGES: [tokio::sync::OnceCell<Option<Page>>; 3] = [
    tokio::sync::OnceCell::const_new(),
    tokio::sync::OnceCell::const_new(),
    tokio::sync::OnceCell::const_new(),
];

/// Read once per page for the life of the process: every 404 a scanner
/// provoked used to be one to four file reads.
async fn load(index: usize, name: &str) -> Option<&'static Page> {
    PAGES[index]
        .get_or_init(|| async move {
            let path = format!("{}/{name}", static_dir());
            // The plain file first: a `.gz` body sent to a client that did
            // not ask for gzip is unreadable to it, and an error page is too
            // small to need compressing.
            if let Ok(content) = tokio::fs::read(&path).await {
                return Some(Page {
                    content: content.into(),
                    gzip: false,
                });
            }
            tokio::fs::read(format!("{path}.gz"))
                .await
                .ok()
                .map(|content| Page {
                    content: content.into(),
                    gzip: true,
                })
        })
        .await
        .as_ref()
}

/// The site's own error page for `status`, else its 404 page, else the bare
/// reason phrase.
pub async fn site_error_page(status: StatusCode) -> Response {
    let (index, page) = match status {
        StatusCode::BAD_GATEWAY => (1, "502.html"),
        StatusCode::SERVICE_UNAVAILABLE => (2, "503.html"),
        _ => (0, "404.html"),
    };
    for (index, name) in [(index, page), (0, "404.html")] {
        if let Some(page) = load(index, name).await {
            return html(status, page.content.clone(), page.gzip);
        }
    }

    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(status.canonical_reason().unwrap_or("Error")))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}
