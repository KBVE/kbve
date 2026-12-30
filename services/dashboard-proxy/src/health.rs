//! Whether the Vibeshine host is usable, asked of it with each of the proxy's
//! tokens: once a minute, and at a read while it is not. In memory: a restart
//! forgets since when.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::{StatusCode, header};
use kbve_proto::kbve::platform::v1::{UpstreamCheck, UpstreamProbe, UpstreamState};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tracing::{info, warn};

use crate::forward::Cred;
use crate::gauges::{self, Hevc};

pub const EVERY: Duration = Duration::from_secs(60);
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// Between checks, however many read.
const GAP: Duration = Duration::from_secs(1);

/// Both only list what is running, and are in the scopes tokens.ps1 mints.
const STREAM_PATH: &str = "api/webrtc/sessions";
const CONTROL_PATH: &str = "api/session/status";

pub struct Health {
    now: watch::Receiver<Option<UpstreamProbe>>,
    again: mpsc::Sender<()>,
    hevc: Option<Hevc>,
}

struct Target {
    name: &'static str,
    url: String,
    token: Option<String>,
}

impl Target {
    fn new(name: &'static str, base: &str, path: &str, cred: Cred) -> Self {
        Self {
            name,
            url: format!("{base}/{path}"),
            token: match cred {
                Cred::Bearer(t) => Some(t),
                _ => None,
            },
        }
    }
}

struct Outcome {
    state: UpstreamState,
    status: Option<StatusCode>,
    error: Option<String>,
    latency: Duration,
}

impl Health {
    /// Checks in the background, so `since` is when the host changed rather
    /// than when someone next looked. Ends when dropped.
    pub fn start(
        client: reqwest::Client,
        base: &str,
        stream: Cred,
        control: Cred,
        every: Duration,
    ) -> Self {
        let base = base.trim_end_matches('/');
        let stream = Target::new("stream", base, STREAM_PATH, stream);
        let control = Target::new("control", base, CONTROL_PATH, control);
        let (tx, now) = watch::channel(None);
        let (again, mut asked) = mpsc::channel(1);
        let gap = GAP.min(every);
        tokio::spawn(async move {
            let mut last: Option<UpstreamProbe> = None;
            loop {
                let (s, c) = tokio::join!(ask(&client, &stream), ask(&client, &control));
                let at = unix_now();
                let (was_s, was_c) = last.map_or((None, None), |l| (l.stream, l.control));
                let probe = UpstreamProbe {
                    reachable: s.state == UpstreamState::Up,
                    upstream_status: s.status.map(code),
                    latency_ms: s.status.map(|_| millis(s.latency)),
                    error: s.error.clone(),
                    stream: Some(record(stream.name, was_s, s, at)),
                    control: Some(record(control.name, was_c, c, at)),
                };
                last = Some(probe.clone());
                // Whoever asked during this check is answered by it.
                let _ = asked.try_recv();
                if tx.send(Some(probe)).is_err() {
                    return;
                }
                tokio::time::sleep(gap).await;
                tokio::select! {
                    () = tokio::time::sleep(every - gap) => {}
                    ask = asked.recv() => if ask.is_none() { return },
                }
            }
        });
        Self {
            now,
            again,
            hevc: None,
        }
    }

    pub fn with_hevc(mut self, hevc: Option<Hevc>) -> Self {
        self.hevc = hevc;
        self
    }

    /// The last checks as Prometheus text; a scrape never asks the host.
    pub fn gauges(&self) -> String {
        gauges::render(
            self.now.borrow().as_ref().map(|p| p.reachable),
            self.hevc.as_ref().and_then(|h| *h.borrow()),
        )
    }

    /// The latest check while a stream can be opened; otherwise the next one,
    /// shared by every reader, or the latest if that takes longer than `wait`.
    pub async fn now(&self, wait: Duration) -> Option<UpstreamProbe> {
        let mut now = self.now.clone();
        let known = now.borrow_and_update().clone();
        match known {
            Some(up) if up.reachable => return Some(up),
            Some(_) => {
                let _ = self.again.try_send(());
            }
            None => {}
        }
        let _ = tokio::time::timeout(wait, now.changed()).await;
        now.borrow().clone()
    }
}

async fn ask(client: &reqwest::Client, target: &Target) -> Outcome {
    let started = Instant::now();
    // A kept-alive connection outlives a host that slept or rebooted.
    let mut req = client
        .get(&target.url)
        .timeout(TIMEOUT)
        .header(header::CONNECTION, "close");
    if let Some(token) = &target.token {
        req = req.bearer_auth(token);
    }
    let (state, status, error) = match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let (state, error) = judge(status, resp).await;
            (state, Some(status), error)
        }
        Err(e) if e.is_builder() => (
            UpstreamState::Erroring,
            None,
            Some("The proxy's token cannot be sent"),
        ),
        Err(_) => (
            UpstreamState::Unreachable,
            None,
            Some("The host did not answer"),
        ),
    };
    Outcome {
        state,
        status,
        error: error.map(|e| match status {
            Some(s) if state == UpstreamState::Erroring && !s.is_success() => {
                format!("{e} {}", s.as_u16())
            }
            _ => e.to_string(),
        }),
        latency: started.elapsed(),
    }
}

/// The host serves its web UI for a GET it has no route for, so only JSON
/// counts.
async fn judge(
    status: StatusCode,
    resp: reqwest::Response,
) -> (UpstreamState, Option<&'static str>) {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => (
            UpstreamState::Refused,
            Some("The host refused the proxy's token"),
        ),
        s if !s.is_success() => (UpstreamState::Erroring, Some("The host answered HTTP")),
        _ => match resp.json::<Value>().await {
            Ok(Value::Object(_)) => (UpstreamState::Up, None),
            _ => (
                UpstreamState::Erroring,
                Some("The host's answer was not Vibeshine's"),
            ),
        },
    }
}

fn record(name: &str, was: Option<UpstreamCheck>, got: Outcome, at: i64) -> UpstreamCheck {
    let state = got.state.as_str_name();
    let changed = changed(was.as_ref(), got.state);
    let now = next(was, got, at);
    if changed {
        let status = now.upstream_status;
        match &now.error {
            None => info!(check = name, state, "vibeshine host changed"),
            Some(error) => warn!(check = name, state, status, error, "vibeshine host changed"),
        }
    }
    now
}

fn changed(was: Option<&UpstreamCheck>, state: UpstreamState) -> bool {
    was.is_none_or(|w| w.state != state as i32)
}

fn next(was: Option<UpstreamCheck>, got: Outcome, at: i64) -> UpstreamCheck {
    let up = got.state == UpstreamState::Up;
    let same = was.as_ref().filter(|w| w.state == got.state as i32);
    let outage = was.as_ref().filter(|w| !up && w.down_since.is_some());
    UpstreamCheck {
        state: got.state as i32,
        since: same.map_or(at, |w| w.since),
        down_since: (!up).then(|| outage.and_then(|w| w.down_since).unwrap_or(at)),
        since_first_check: match &was {
            None => true,
            Some(_) => same.or(outage).is_some_and(|w| w.since_first_check),
        },
        checked_at: at,
        upstream_status: got.status.map(code),
        error: got.error,
    }
}

fn code(status: StatusCode) -> i32 {
    i32::from(status.as_u16())
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, Uri};
    use axum::response::{Html, IntoResponse};

    use super::*;

    const QUICK: Duration = Duration::from_millis(20);

    #[derive(Clone, Copy, PartialEq)]
    enum As {
        Well,
        Revoked,
        ControlRevoked,
        Broken,
        Page,
    }

    #[derive(Clone)]
    struct Fake {
        mode: Arc<Mutex<As>>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn new(mode: As) -> Self {
            Self {
                mode: Arc::new(Mutex::new(mode)),
                calls: Arc::default(),
            }
        }

        fn set(&self, mode: As) {
            *self.mode.lock().unwrap() = mode;
        }

        async fn serve(&self, at: &str) -> (SocketAddr, tokio::task::JoinHandle<()>) {
            let fake = self.clone();
            let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
                let fake = fake.clone();
                async move {
                    let auth = headers.get(header::AUTHORIZATION).unwrap();
                    let call = format!("{uri} {}", auth.to_str().unwrap());
                    let control = call == "/api/session/status Bearer control-token";
                    assert!(control || call == "/api/webrtc/sessions Bearer stream-token");
                    fake.calls.lock().unwrap().push(call);
                    match *fake.mode.lock().unwrap() {
                        As::Revoked => StatusCode::FORBIDDEN.into_response(),
                        As::ControlRevoked if control => StatusCode::UNAUTHORIZED.into_response(),
                        As::Broken => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                        As::Page => Html("<html>").into_response(),
                        _ => axum::Json(serde_json::json!({"sessions": []})).into_response(),
                    }
                }
            });
            let listener = tokio::net::TcpListener::bind(at).await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            (addr, task)
        }

        fn calls(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    fn watch(addr: SocketAddr, every: Duration) -> Health {
        let client = crate::vibeshine_client(None, TIMEOUT).unwrap();
        Health::start(
            client,
            &format!("http://{addr}"),
            Cred::Bearer("stream-token".into()),
            Cred::Bearer("control-token".into()),
            every,
        )
    }

    async fn until(h: &Health, stream: UpstreamState, control: UpstreamState) -> UpstreamProbe {
        let mut now = h.now.clone();
        let seen = now.wait_for(|p| {
            p.as_ref().is_some_and(|p| {
                p.stream.as_ref().unwrap().state() == stream
                    && p.control.as_ref().unwrap().state() == control
            })
        });
        tokio::time::timeout(Duration::from_secs(10), seen)
            .await
            .expect("the state came")
            .unwrap()
            .clone()
            .unwrap()
    }

    #[tokio::test]
    async fn each_state_is_told_apart_and_left_again() {
        use UpstreamState::{Erroring, Refused, Unreachable, Up};
        let fake = Fake::new(As::Well);
        let (addr, server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, QUICK);

        let p = until(&h, Up, Up).await;
        assert!(p.reachable && p.error.is_none() && p.latency_ms.is_some());
        assert_eq!(p.upstream_status, Some(200));

        fake.set(As::Revoked);
        let p = until(&h, Refused, Refused).await;
        assert!(!p.reachable);
        assert_eq!(p.upstream_status, Some(403));
        assert_eq!(
            p.error.as_deref(),
            Some("The host refused the proxy's token")
        );

        fake.set(As::ControlRevoked);
        let p = until(&h, Up, Refused).await;
        assert!(p.reachable, "a stream still opens");
        assert_eq!(p.control.unwrap().upstream_status, Some(401));

        fake.set(As::Broken);
        let p = until(&h, Erroring, Erroring).await;
        assert!(!p.reachable);
        assert_eq!(p.error.as_deref(), Some("The host answered HTTP 500"));

        fake.set(As::Well);
        until(&h, Up, Up).await;
        fake.set(As::Page);
        let p = until(&h, Erroring, Erroring).await;
        assert!(!p.reachable);
        assert_eq!(p.upstream_status, Some(200));

        server.abort();
        let _ = server.await;
        let p = until(&h, Unreachable, Unreachable).await;
        assert!(!p.reachable && p.upstream_status.is_none() && p.latency_ms.is_none());
        assert_eq!(p.error.as_deref(), Some("The host did not answer"));

        fake.set(As::Well);
        let (_, _server) = fake.serve(&addr.to_string()).await;
        let p = until(&h, Up, Up).await;
        assert!(p.reachable);
        assert_eq!(p.stream.unwrap().down_since, None);
    }

    #[tokio::test]
    async fn readers_share_one_check() {
        let fake = Fake::new(As::Well);
        let (addr, _server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, EVERY);
        let readers = futures_util::future::join_all((0..50).map(|_| h.now(TIMEOUT))).await;
        assert!(readers.iter().all(|p| p.as_ref().unwrap().reachable));
        h.now(TIMEOUT).await.unwrap();
        assert_eq!(fake.calls(), 2, "one call a token");
    }

    #[tokio::test]
    async fn a_host_back_up_is_seen_by_the_next_read() {
        let fake = Fake::new(As::Broken);
        let (addr, _server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, EVERY);
        assert!(!h.now(TIMEOUT).await.unwrap().reachable);
        fake.set(As::Well);
        assert!(h.now(TIMEOUT).await.unwrap().reachable);
        fake.set(As::Broken);
        assert!(
            h.now(TIMEOUT).await.unwrap().reachable,
            "up is served as kept"
        );
        assert_eq!(fake.calls(), 4);
    }

    #[tokio::test]
    async fn a_crowd_at_a_down_host_shares_one_more_check() {
        let fake = Fake::new(As::Broken);
        let (addr, _server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, EVERY);
        h.now(TIMEOUT).await.unwrap();
        for crowd in 1..=2 {
            let readers = futures_util::future::join_all((0..200).map(|_| h.now(TIMEOUT))).await;
            assert!(readers.iter().all(|p| !p.as_ref().unwrap().reachable));
            assert_eq!(fake.calls(), 2 + 2 * crowd);
        }
    }

    #[tokio::test]
    async fn polling_pages_cannot_hammer_a_host_that_is_down() {
        let fake = Fake::new(As::Revoked);
        let (addr, _server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, EVERY);
        let started = Instant::now();
        while started.elapsed() < GAP * 3 {
            // Pages that leave as soon as they have asked.
            let _ = tokio::time::timeout(Duration::from_millis(1), h.now(TIMEOUT)).await;
        }
        tokio::time::sleep(GAP * 2).await;
        let calls = fake.calls();
        assert!((6..=10).contains(&calls), "{calls} calls in five seconds");
        tokio::time::sleep(GAP * 2).await;
        assert_eq!(fake.calls(), calls, "none once no one asks");
    }

    #[tokio::test]
    async fn a_reader_is_not_kept_past_its_wait_by_a_silent_host() {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let h = watch(silent.local_addr().unwrap(), EVERY);
        assert!(!h.now(TIMEOUT * 2).await.unwrap().reachable);
        let started = Instant::now();
        let p = h.now(Duration::from_millis(100)).await.unwrap();
        assert!(!p.reachable && started.elapsed() < TIMEOUT);
    }

    #[tokio::test]
    async fn checking_ends_with_whoever_asked_for_it() {
        let fake = Fake::new(As::Well);
        let (addr, _server) = fake.serve("127.0.0.1:0").await;
        let h = watch(addr, QUICK);
        h.now(TIMEOUT).await.unwrap();
        drop(h);
        tokio::time::sleep(QUICK * 5).await;
        let calls = fake.calls();
        tokio::time::sleep(QUICK * 10).await;
        assert_eq!(fake.calls(), calls);
    }

    #[test]
    fn since_holds_through_a_state_and_down_since_through_an_outage() {
        use UpstreamState::{Erroring, Unreachable, Up};
        let got = |state| Outcome {
            state,
            status: None,
            error: None,
            latency: Duration::ZERO,
        };
        let mut was = None;
        for (at, state, since, down_since, first) in [
            (10, Unreachable, 10, Some(10), true),
            (70, Unreachable, 10, Some(10), true),
            (130, Erroring, 130, Some(10), true),
            (190, Up, 190, None, false),
            (250, Up, 190, None, false),
            (310, Unreachable, 310, Some(310), false),
            (370, Erroring, 370, Some(310), false),
            (430, Up, 430, None, false),
        ] {
            assert_eq!(changed(was.as_ref(), state), since == at, "logged at {at}");
            let now = next(was, got(state), at);
            assert_eq!(
                (
                    now.state(),
                    now.since,
                    now.down_since,
                    now.since_first_check
                ),
                (state, since, down_since, first),
                "at {at}"
            );
            assert_eq!(now.checked_at, at);
            was = Some(now);
        }
        let up = next(None, got(Up), 10);
        assert!(up.since_first_check);
        assert!(!next(Some(up), got(Unreachable), 70).since_first_check);
    }
}
