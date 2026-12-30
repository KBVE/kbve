//! A file still downloading, over loopback HTTP, so ffmpeg can seek in it. The
//! torrent fetches the pieces under each read first.

use super::file_key;
use crate::engine::{Engine, MediaSource};
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};

/// Reads that broke off. ffmpeg takes one for the end of the file, pads to the
/// length it was promised and reports success, so whoever started it asks here.
#[derive(Clone, Default)]
pub struct Breaks {
    next: Arc<AtomicU64>,
    broken: Arc<Mutex<HashSet<u64>>>,
}

impl Breaks {
    /// `input` for one reader, and what to ask about it afterwards.
    pub fn watch(&self, input: &str) -> (String, Watched) {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let url = if input.starts_with("http://") {
            format!("{input}?reader={n}")
        } else {
            input.to_string()
        };
        (
            url,
            Watched {
                n,
                breaks: self.clone(),
            },
        )
    }

    pub(super) fn mark(&self, n: Option<u64>) {
        if let Some(n) = n {
            self.broken.lock().unwrap().insert(n);
        }
    }
}

pub struct Watched {
    n: u64,
    breaks: Breaks,
}

impl Watched {
    pub fn broke(&self) -> bool {
        self.breaks.broken.lock().unwrap().contains(&self.n)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.breaks.broken.lock().unwrap().remove(&self.n);
    }
}

struct Marking<R> {
    inner: R,
    reader: Option<u64>,
    breaks: Breaks,
}

impl<R: AsyncRead + Unpin> AsyncRead for Marking<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let got = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(got, Poll::Ready(Err(_))) {
            self.breaks.mark(self.reader);
        }
        got
    }
}

impl<R: AsyncSeek + Unpin> AsyncSeek for Marking<R> {
    fn start_seek(mut self: Pin<&mut Self>, at: std::io::SeekFrom) -> std::io::Result<()> {
        Pin::new(&mut self.inner).start_seek(at)
    }
    fn poll_complete(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<u64>> {
        Pin::new(&mut self.inner).poll_complete(cx)
    }
}

#[derive(Clone)]
pub struct Loopback {
    addr: SocketAddr,
    secret: Arc<str>,
}

impl Loopback {
    pub async fn start(engine: Engine, breaks: Breaks) -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let secret: Arc<str> = format!("{:032x}", rand()).into();
        let app = axum::Router::new()
            .route(
                "/{secret}/{id}/{key}",
                axum::routing::get(serve).head(serve),
            )
            .with_state((engine, secret.clone(), breaks));
        tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::error!(error = %e, "loopback source stopped");
            }
        });
        Ok(Self { addr, secret })
    }

    pub fn url(&self, id: &str, key: &str) -> String {
        format!("http://{}/{}/{id}/{key}", self.addr, self.secret)
    }
}

/// Random enough to keep another process on the pod from guessing a path.
fn rand() -> u128 {
    use std::hash::{BuildHasher, Hasher};
    let half = || {
        let h = std::collections::hash_map::RandomState::new().build_hasher();
        u128::from(h.finish())
    };
    half() << 64 | half()
}

async fn serve(
    State((engine, secret, breaks)): State<(Engine, Arc<str>, Breaks)>,
    Path((given, id, key)): Path<(String, String, String)>,
    RawQuery(query): RawQuery,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let reader = query
        .as_deref()
        .and_then(|q| q.strip_prefix("reader=")?.parse().ok());
    if given != *secret {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(Some(files)) = engine.entries(&id) else {
        breaks.mark(reader);
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(f) = files.into_iter().find(|f| file_key(&f.name) == key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let range = headers.get("range").and_then(|h| h.to_str().ok());
    let kind = crate::stream::content_type_for(&f.name);
    if method == Method::HEAD {
        return crate::stream::head_response(f.len, range, kind);
    }
    match engine.open(&id, f.index).await {
        Ok(inner) => {
            let marking = Marking {
                inner,
                reader,
                breaks,
            };
            crate::stream::serve_range(marking, f.len, range, kind).await
        }
        Err(_) => {
            breaks.mark(reader);
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    struct Breaking(u32);
    impl AsyncRead for Breaking {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if self.0 == 0 {
                return Poll::Ready(Err(std::io::Error::other("gone")));
            }
            self.0 -= 1;
            buf.put_slice(b"x");
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn a_broken_read_is_known_before_its_reader_sees_it() {
        let breaks = Breaks::default();
        let (url, w) = breaks.watch("http://127.0.0.1:1/s/id/key");
        let (_, other) = breaks.watch("http://127.0.0.1:1/s/id/key");
        assert!(url.ends_with("?reader=0"));
        let mut r = Marking {
            inner: Breaking(2),
            reader: Some(0),
            breaks: breaks.clone(),
        };
        let mut buf = [0; 1];
        r.read_exact(&mut buf).await.unwrap();
        assert!(!w.broke());
        r.read_exact(&mut buf).await.unwrap();
        assert!(r.read(&mut buf).await.is_err());
        assert!(w.broke() && !other.broke());
        drop(w);
        assert!(breaks.broken.lock().unwrap().is_empty());
        assert_eq!(breaks.watch("file:/a").0, "file:/a");
    }
}
