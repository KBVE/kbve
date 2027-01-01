//! An account's characters over HTTP: `GET saves`, and `PUT` or `DELETE
//! saves/{slot}?revision=&page=` with the revision last seen of it and the
//! page's own number; a page that another has played after may not `PUT`. `&adopts=1` asks that a guest's character comes along
//! with what it has.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::de::IgnoredAny;
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

use crate::account::Accounts;
use crate::live::Live;
use crate::saves::{Does, Kept, Put, SLOTS, Said};

/// Whose characters are asked for where the zone takes anyone.
pub const ANYONE: &str = "anyone";
/// Saves taken in at once, and how long one may be on its way.
pub const PUTS: usize = 16;
const SENT_WITHIN: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct Desk {
    pub live: Option<Arc<Live>>,
    pub accounts: Option<Accounts>,
    pub puts: Arc<Semaphore>,
}

#[derive(serde::Serialize)]
struct All {
    saves: Vec<Kept>,
}

#[derive(serde::Deserialize)]
pub struct Seen {
    revision: i64,
    #[serde(default)]
    adopts: u8,
    /// None for a page from before the zone held characters, which may not write.
    page: Option<u32>,
}

/// A save, for as long as it is one of the `PUTS`.
struct Sent(Bytes, #[expect(dead_code)] OwnedSemaphorePermit);

impl Desk {
    async fn asks(&self, headers: &HeaderMap) -> Result<(Arc<Live>, String), StatusCode> {
        let account = match &self.accounts {
            None => ANYONE.to_owned(),
            Some(accounts) => {
                let token = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
                    .ok_or(StatusCode::UNAUTHORIZED)?;
                let holder = accounts.holder(token).await;
                holder.ok_or(StatusCode::UNAUTHORIZED)?.account
            }
        };
        let live = self.live.clone().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        Ok((live, account))
    }

    /// Whose slot is written, or what to answer a page that may not.
    async fn writes(
        &self,
        headers: &HeaderMap,
        slot: u8,
        seen: &Seen,
    ) -> Result<(Arc<Live>, String), Box<Response>> {
        if slot >= SLOTS {
            return Err(no(StatusCode::NOT_FOUND));
        }
        let (live, account) = (self.asks(headers).await).map_err(no)?;
        if seen.page.unwrap_or(0) == 0 {
            let saves = live.saves.clone();
            let at = off(move || saves.revision(&account, slot)).await;
            return Err(at.map_or_else(no, |at| Box::new(behind(at))));
        }
        Ok((live, account))
    }

    async fn sent(&self, request: Request) -> Result<Sent, Box<Response>> {
        let full = |_| no(StatusCode::SERVICE_UNAVAILABLE);
        let one = self.puts.clone().try_acquire_owned().map_err(full)?;
        match timeout(SENT_WITHIN, Bytes::from_request(request, &())).await {
            Ok(Ok(save)) => Ok(Sent(save, one)),
            Ok(Err(e)) => Err(no(e)),
            Err(_) => Err(no(StatusCode::REQUEST_TIMEOUT)),
        }
    }
}

fn no(why: impl IntoResponse) -> Box<Response> {
    Box::new(why.into_response())
}

fn behind(revision: i64) -> Response {
    (StatusCode::CONFLICT, Json(json!({ "revision": revision }))).into_response()
}

async fn put(
    (live, account): (Arc<Live>, String),
    slot: u8,
    seen: Seen,
    save: Option<Sent>,
) -> Result<Response, StatusCode> {
    // A page that does not wait for the answer cannot leave it half done.
    let done = tokio::spawn(async move { done(&live, account, slot, seen, save).await });
    let put = done.await.map_err(|e| {
        tracing::error!("a save's task ended: {e}");
        StatusCode::INTERNAL_SERVER_ERROR
    })??;
    Ok(match put {
        Put::At(revision) | Put::Born(revision, _) => {
            Json(json!({ "revision": revision })).into_response()
        }
        Put::Behind(revision) => behind(revision),
    })
}

async fn done(
    live: &Arc<Live>,
    account: String,
    slot: u8,
    seen: Seen,
    save: Option<Sent>,
) -> Result<Put, StatusCode> {
    let key = (account, slot);
    let doomed = live.find(&key).filter(|_| save.is_none());
    if doomed.is_some()
        && let Err(e) = live.write().await
    {
        tracing::error!("a character is erased without its last changes: {e:#}");
    }
    let (saves, (account, slot)) = (live.saves.clone(), key.clone());
    let _putting = live.puts.read().await;
    if save.is_some() && live.passed(&key, seen.page.unwrap_or(0)) {
        let at = off(move || saves.revision(&account, slot)).await?;
        return Ok(Put::Behind(at));
    }
    let (put, said) = off(move || {
        let save = match &save {
            None => None,
            Some(sent) => match read(&sent.0) {
                None => return Ok(None),
                save => save,
            },
        };
        let does = match save {
            None => Does::Empty,
            Some(save) if seen.adopts > 0 => Does::Adopt(save),
            Some(save) => Does::Save(save),
        };
        let said = save.map(Said::of);
        let put = saves.put(&account, slot, seen.revision, does)?;
        Ok(Some((put, said)))
    })
    .await?
    .ok_or(StatusCode::BAD_REQUEST)?;
    match (&put, doomed) {
        (Put::At(_), Some(doomed)) => live.forget(&doomed),
        (Put::Born(_, adopted), _) => live.born(&key.0, slot, adopted.as_deref().cloned()),
        _ => {}
    }
    if let (Put::At(_) | Put::Born(..), Some(said)) = (&put, said) {
        live.saved(&key, said);
    }
    Ok(put)
}

/// A save as text, if it is an object in JSON.
fn read(save: &[u8]) -> Option<&str> {
    let save = std::str::from_utf8(save).ok()?;
    serde_json::from_str::<HashMap<String, IgnoredAny>>(save).ok()?;
    Some(save)
}

/// Runs what waits for the disk off the threads the valley is ticked by.
async fn off<T: Send + 'static>(
    does: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, StatusCode> {
    match tokio::task::spawn_blocking(does).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(e)) => {
            tracing::error!("the saves could not be read or written: {e:#}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
        Err(e) => {
            tracing::error!("a save's task ended: {e}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub async fn all(State(desk): State<Desk>, headers: HeaderMap) -> Result<Response, StatusCode> {
    let (live, account) = desk.asks(&headers).await?;
    if let Err(e) = live.unbinds(&account).await {
        tracing::error!("a trade could not be written before it was asked for: {e:#}");
    }
    drop(live.puts.write().await);
    let (saves, of) = (live.saves.clone(), account.clone());
    let mut all = off(move || saves.all(&of)).await?;
    live.over(&account, &mut all);
    let never = [(header::CACHE_CONTROL, "no-store")];
    Ok((never, Json(All { saves: all })).into_response())
}

pub async fn write(
    State(desk): State<Desk>,
    Path(slot): Path<u8>,
    Query(seen): Query<Seen>,
    request: Request,
) -> Response {
    let done = async {
        // Before the body, which a stranger is not to have read.
        let whose = desk.writes(request.headers(), slot, &seen).await?;
        let save = desk.sent(request).await?;
        put(whose, slot, seen, Some(save)).await.map_err(no)
    };
    done.await.unwrap_or_else(|why| *why)
}

pub async fn empty(
    State(desk): State<Desk>,
    Path(slot): Path<u8>,
    Query(seen): Query<Seen>,
    headers: HeaderMap,
) -> Response {
    let done = async {
        let whose = desk.writes(&headers, slot, &seen).await?;
        put(whose, slot, seen, None).await.map_err(no)
    };
    done.await.unwrap_or_else(|why| *why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nobody_has_characters_without_a_token_that_holds() {
        let accounts = Accounts::at("http://127.0.0.1:9");
        let desk = Desk {
            live: None,
            accounts: Some(accounts),
            puts: Arc::new(Semaphore::new(1)),
        };
        let mut headers = HeaderMap::new();
        let refused = Some(StatusCode::UNAUTHORIZED);
        assert_eq!(desk.asks(&headers).await.err(), refused);
        headers.insert(header::AUTHORIZATION, "Bearer x.y.z".parse().unwrap());
        assert_eq!(desk.asks(&headers).await.err(), refused);
    }

    #[tokio::test]
    async fn a_save_is_read_only_of_who_may_write_and_while_there_is_room() {
        let path = std::env::temp_dir().join(format!("psx-desk-{}", std::process::id()));
        _ = std::fs::remove_file(&path);
        let live = Live::new(crate::saves::Saves::open(&path).unwrap());
        let mut desk = Desk {
            live: Some(live),
            accounts: Some(Accounts::at("http://127.0.0.1:9")),
            puts: Arc::new(Semaphore::new(1)),
        };
        let puts = |desk: &Desk, page, body| {
            let seen = Seen {
                revision: 0,
                adopts: 0,
                page,
            };
            let done = write(
                State(desk.clone()),
                Path(0),
                Query(seen),
                Request::new(body),
            );
            async { done.await.status().as_u16() }
        };
        let unread = || {
            let never = futures_util::stream::once(async {
                panic!("it is read");
                #[expect(unreachable_code)]
                Ok::<Bytes, std::io::Error>(Bytes::new())
            });
            axum::body::Body::from_stream(never)
        };
        assert_eq!(puts(&desk, Some(7), unread()).await, 401);
        desk.accounts = None;
        assert_eq!(puts(&desk, None, unread()).await, 409);
        let one = desk.puts.clone().try_acquire_owned().unwrap();
        assert_eq!(puts(&desk, Some(7), unread()).await, 503);
        drop(one);
        assert_eq!(puts(&desk, Some(7), "[1]".into()).await, 400);
        assert_eq!(puts(&desk, Some(7), "{}".into()).await, 200);
        std::fs::remove_file(path).unwrap();
    }
}
