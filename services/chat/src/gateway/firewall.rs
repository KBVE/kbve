//! Every outbound line goes through shieldwall at the client-to-ergo
//! chokepoint, so a refused one never broadcasts or enters history.
//!
//! The rules are the snapshot services/firewall writes to `fw:snapshot`.
//! Until a pod has seen one, they are the link markers plus the word list the
//! discordsh bot mirrors to `chat:filter:words`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use kbve_proto::kbve::platform::v1::{
    FirewallCause, FirewallCheckRequest, FirewallLimitAction, FirewallLimitKind, FirewallLimitRule,
    FirewallLimitStep, FirewallSnapshot, FirewallSubject, FirewallSubjectKind, FirewallSurface,
    FirewallVerdict, FirewallWordCategory, FirewallWordRule,
};
use shieldwall::{Counter, Firewall, NORMALIZATION, REPEAT, list};
use tracing::{info, warn};

use crate::gateway::kv;

/// A ban or rule change reaches chat within this plus the publisher's poll.
const BLOCKLIST_REFRESH: Duration = Duration::from_secs(15);
const BLOCKLIST_RETRY: Duration = Duration::from_secs(5);
/// How long a new pod holds back readiness waiting for its first list, so a
/// rolling update keeps the filtered pod serving without wedging on a Valkey outage.
const READY_GRACE: Duration = Duration::from_secs(30);

/// Counts in the gateway's Valkey once it is up, and per process before.
pub struct GatewayKv;

impl Counter for GatewayKv {
    async fn add(&self, key: &str, by: u64, window: Duration) -> Option<u64> {
        kv::get()?.window_add(key, by, window).await
    }

    async fn left(&self, key: &str, window: Duration) -> Option<Duration> {
        kv::get()?.window_left(key, window).await
    }
}

fn limit(name: &str, window_secs: u32, steps: &[(u32, FirewallLimitAction)]) -> FirewallLimitRule {
    FirewallLimitRule {
        surface: FirewallSurface::Chat as i32,
        name: name.into(),
        key: FirewallSubjectKind::Nick as i32,
        kind: FirewallLimitKind::Window as i32,
        window_secs,
        steps: steps
            .iter()
            .map(|&(max, a)| FirewallLimitStep {
                max,
                action: a as i32,
            })
            .collect(),
        count_refused_only: false,
    }
}

static FIREWALL: LazyLock<Firewall<GatewayKv>> = LazyLock::new(|| {
    let defaults = [
        limit(
            "send",
            10,
            &[
                (10, FirewallLimitAction::Throttle),
                (30, FirewallLimitAction::Kick),
            ],
        ),
        limit(REPEAT, 15, &[(3, FirewallLimitAction::Refuse)]),
    ];
    let fw = Firewall::new(&defaults, GatewayKv).expect("compiled-in limits");
    fw.install(&list::from_words(1, &[]).0)
        .expect("compiled-in link rule");
    fw
});

/// What the gate does with one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Forward,
    /// Dropped; the sender is told `reason`.
    Block(&'static str),
    Kick,
}

/// One chat line from `nick`: counted against `send`, and against `repeat`
/// when `repeat` is set (a game legitimately sends the same event twice),
/// then filtered.
pub async fn gate(nick: &str, content: &str, repeat: bool) -> Gate {
    let mut limits = vec!["send".to_owned()];
    if repeat {
        limits.push(REPEAT.to_owned());
    }
    let r = FIREWALL
        .check(&FirewallCheckRequest {
            surface: FirewallSurface::Chat as i32,
            subjects: vec![FirewallSubject {
                kind: FirewallSubjectKind::Nick as i32,
                value: nick.to_owned(),
            }],
            write: true,
            limits,
            text: Some(content.to_owned()),
        })
        .await;
    let cause = FirewallCause::try_from(r.cause).unwrap_or_default();
    match FirewallVerdict::try_from(r.verdict).unwrap_or_default() {
        FirewallVerdict::Allow => Gate::Forward,
        FirewallVerdict::Kick => Gate::Kick,
        FirewallVerdict::Throttle => Gate::Block("rate limit"),
        _ => Gate::Block(match cause {
            FirewallCause::Repeat => "repeated message",
            FirewallCause::Limit => "rate limit",
            FirewallCause::Ban => "muted",
            _ if r.word_category == FirewallWordCategory::Link as i32 => "link",
            _ => "blocked word",
        }),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Refresh {
    Waiting,
    Loaded,
    NoValkey,
    Missing,
    Malformed,
    Refused,
}

impl Refresh {
    fn as_str(self) -> &'static str {
        match self {
            Refresh::Waiting => "waiting",
            Refresh::Loaded => "loaded",
            Refresh::NoValkey => "no_valkey",
            Refresh::Missing => "missing",
            Refresh::Malformed => "malformed",
            Refresh::Refused => "refused",
        }
    }
}

static EVER_LOADED: AtomicBool = AtomicBool::new(false);
/// Set once a published snapshot is held; the legacy list is not read again.
static PUBLISHED: AtomicBool = AtomicBool::new(false);
static LAST_REFRESH: Mutex<Refresh> = Mutex::new(Refresh::Waiting);
/// The list last installed, so an unchanged one does not bump the version.
static LAST_LIST: Mutex<Option<Vec<String>>> = Mutex::new(None);
static LIST_WORDS: AtomicU64 = AtomicU64::new(0);
static LIST_DROPPED: AtomicU64 = AtomicU64::new(0);
static NEXT_VERSION: AtomicU64 = AtomicU64::new(2);

fn apply(raw: &str) -> Refresh {
    let Some(words) = list::words(raw) else {
        return Refresh::Malformed;
    };
    let mut last = LAST_LIST.lock().unwrap_or_else(|p| p.into_inner());
    if last.as_ref() == Some(&words) {
        let _ = FIREWALL.install(&FirewallSnapshot {
            version: FIREWALL.health().version,
            normalization: NORMALIZATION,
            ..Default::default()
        });
    } else {
        let version = NEXT_VERSION.fetch_add(1, Ordering::Relaxed);
        let (s, dropped) = list::from_words(version, &words);
        if let Err(e) = FIREWALL.install(&s) {
            warn!(error = %e, "chat word list refused; keeping the last one");
            return Refresh::Refused;
        }
        if dropped > 0 {
            warn!(
                dropped,
                "chat word list rows that are not plain words were left out"
            );
        }
        LIST_WORDS.store((s.words.len() - 1) as u64, Ordering::Relaxed);
        LIST_DROPPED.store(dropped as u64, Ordering::Relaxed);
        *last = Some(words);
    }
    EVER_LOADED.store(true, Ordering::Relaxed);
    Refresh::Loaded
}

/// A snapshot from the publisher. The first one replaces the legacy rules
/// whatever its version, since the two sources number theirs apart.
fn apply_published(raw: &str) -> Refresh {
    let Ok(s) = shieldwall::decode(raw) else {
        return Refresh::Malformed;
    };
    let took = if PUBLISHED.load(Ordering::Relaxed) {
        FIREWALL.install(&s)
    } else {
        FIREWALL.replace(&s).map(|()| true)
    };
    let took = match took {
        Ok(t) => t,
        Err(e) => {
            warn!(error = %e, version = s.version, "firewall snapshot refused; keeping the last one");
            return Refresh::Refused;
        }
    };
    if !PUBLISHED.swap(true, Ordering::Relaxed) {
        info!(
            version = s.version,
            "chat rules now come from the firewall snapshot"
        );
    }
    let on_chat = |w: &FirewallWordRule| {
        w.surfaces.is_empty() || w.surfaces.contains(&(FirewallSurface::Chat as i32))
    };
    let words = s
        .words
        .iter()
        .filter(|w| on_chat(w) && w.category != FirewallWordCategory::Link as i32)
        .count();
    if took {
        LIST_WORDS.store(words as u64, Ordering::Relaxed);
        LIST_DROPPED.store(0, Ordering::Relaxed);
    }
    EVER_LOADED.store(true, Ordering::Relaxed);
    Refresh::Loaded
}

async fn reload() -> Refresh {
    let Some(cache) = kv::get() else {
        return Refresh::NoValkey;
    };
    if let Some(raw) = cache.kv_get_str(shieldwall::SNAPSHOT_KEY).await {
        let r = apply_published(&raw);
        if r == Refresh::Loaded || PUBLISHED.load(Ordering::Relaxed) {
            return r;
        }
    } else if PUBLISHED.load(Ordering::Relaxed) {
        return Refresh::Missing;
    }
    match cache.kv_get_str(list::LIST_KEY).await {
        Some(raw) => apply(&raw),
        None => Refresh::Missing,
    }
}

/// Logs only when the outcome changes.
fn note(now: Refresh) {
    let before = std::mem::replace(
        &mut *LAST_REFRESH.lock().unwrap_or_else(|p| p.into_inner()),
        now,
    );
    if before == now {
        return;
    }
    let words = LIST_WORDS.load(Ordering::Relaxed);
    match now {
        Refresh::Loaded => info!(count = words, "chat word list loaded from Valkey"),
        Refresh::Waiting => {}
        _ if EVER_LOADED.load(Ordering::Relaxed) => warn!(
            state = now.as_str(),
            count = words,
            "chat word list refresh failed; keeping the last list"
        ),
        _ => warn!(
            state = now.as_str(),
            "chat word list not loaded; chat filters links only"
        ),
    }
}

/// Keeps the word list fresh from Valkey. Call once at startup.
pub fn spawn_refresher() {
    LazyLock::force(&FIREWALL);
    tokio::spawn(async {
        loop {
            note(reload().await);
            let wait = if EVER_LOADED.load(Ordering::Relaxed) {
                BLOCKLIST_REFRESH
            } else {
                BLOCKLIST_RETRY
            };
            tokio::time::sleep(wait).await;
        }
    });
}

pub fn health() -> serde_json::Value {
    let h = FIREWALL.health();
    serde_json::json!({
        "state": LAST_REFRESH.lock().unwrap_or_else(|p| p.into_inner()).as_str(),
        "loaded": EVER_LOADED.load(Ordering::Relaxed),
        "source": if PUBLISHED.load(Ordering::Relaxed) { "snapshot" } else { "list" },
        "words": LIST_WORDS.load(Ordering::Relaxed),
        "dropped": LIST_DROPPED.load(Ordering::Relaxed),
        "snapshot_version": h.version,
    })
}

/// Ready once the list has loaded, or once [`READY_GRACE`] has passed without it.
pub fn ready(uptime: Duration) -> bool {
    EVER_LOADED.load(Ordering::Relaxed) || uptime >= READY_GRACE
}

pub fn metrics() -> String {
    let words = LIST_WORDS.load(Ordering::Relaxed);
    let loaded = u8::from(EVER_LOADED.load(Ordering::Relaxed));
    let h = FIREWALL.health();
    let mut out = format!(
        "# HELP irc_gateway_blocklist_loaded 1 once the word blocklist has loaded.\n\
         # TYPE irc_gateway_blocklist_loaded gauge\n\
         irc_gateway_blocklist_loaded {loaded}\n\
         # HELP irc_gateway_blocklist_words Words in the loaded blocklist.\n\
         # TYPE irc_gateway_blocklist_words gauge\n\
         irc_gateway_blocklist_words {words}\n\
         # HELP irc_gateway_blocklist_dropped List rows left out as not plain words.\n\
         # TYPE irc_gateway_blocklist_dropped gauge\n\
         irc_gateway_blocklist_dropped {}\n\
         # HELP irc_gateway_rules_published 1 once the rules come from fw:snapshot.\n\
         # TYPE irc_gateway_rules_published gauge\n\
         irc_gateway_rules_published {}\n\
         # HELP fw_snapshot_loaded 1 once the rules have loaded.\n\
         # TYPE fw_snapshot_loaded gauge\n\
         fw_snapshot_loaded {}\n\
         # HELP fw_snapshot_age_seconds Since a snapshot as new as the held one was seen.\n\
         # TYPE fw_snapshot_age_seconds gauge\n\
         fw_snapshot_age_seconds {}\n\
         # HELP fw_words Word rules in the held snapshot.\n\
         # TYPE fw_words gauge\n\
         fw_words {}\n\
         # HELP fw_verdicts_total Checks decided, by surface and verdict.\n\
         # TYPE fw_verdicts_total counter\n",
        LIST_DROPPED.load(Ordering::Relaxed),
        u8::from(PUBLISHED.load(Ordering::Relaxed)),
        loaded,
        h.age.map_or(0, |a| a.as_secs()),
        h.words,
    );
    for (surface, verdict, n) in FIREWALL.verdicts() {
        out.push_str(&format!(
            "fw_verdicts_total{{surface=\"{}\",verdict=\"{}\"}} {n}\n",
            shieldwall::subject::surface_name(surface),
            verdict_name(verdict),
        ));
    }
    out
}

fn verdict_name(v: FirewallVerdict) -> &'static str {
    match v {
        FirewallVerdict::Unspecified => "unspecified",
        FirewallVerdict::Allow => "allow",
        FirewallVerdict::Throttle => "throttle",
        FirewallVerdict::Refuse => "refuse",
        FirewallVerdict::Kick => "kick",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{FirewallMatchKind, FirewallWordAction};
    use serial_test::serial;

    #[tokio::test]
    #[serial]
    async fn links_are_blocked_whatever_the_list_holds() {
        assert_eq!(
            gate("t1", "see https://evil.test", true).await,
            Gate::Block("link")
        );
        assert_eq!(
            gate("t1", "join discord.gg/abcd", true).await,
            Gate::Block("link")
        );
        assert_eq!(
            gate("t1", "www.spam.test now", false).await,
            Gate::Block("link")
        );
        assert_eq!(gate("t1", "hello there friend", true).await, Gate::Forward);
    }

    #[tokio::test]
    #[serial]
    async fn a_loaded_list_blocks_its_words_however_they_are_spelled() {
        assert_eq!(
            apply(r#"["BadThing", "", "badthing", "x(y", "shit"]"#),
            Refresh::Loaded
        );
        assert_eq!(
            gate("t2", "a B4DTH1NG here, b a d t h i n g", true).await,
            Gate::Block("blocked word")
        );
        assert_eq!(
            gate("t2", "a ЬаdThing here", true).await,
            Gate::Block("blocked word")
        );
        assert_eq!(gate("t2", "fine", true).await, Gate::Forward);
        assert_eq!(gate("t2", "x(y", true).await, Gate::Forward);
        assert_eq!(
            gate("t2", "push it, a bad thing", true).await,
            Gate::Forward
        );
        assert_eq!(health()["words"], 2);
        assert_eq!(health()["dropped"], 1);
        assert!(metrics().contains("irc_gateway_blocklist_words 2\n"));
        assert!(metrics().contains("irc_gateway_blocklist_dropped 1\n"));
        assert!(metrics().contains("irc_gateway_blocklist_loaded 1\n"));
        let version = FIREWALL.health().version;
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            apply(r#"["badthing", "X(Y", "Shit", "BadThing"]"#),
            Refresh::Loaded
        );
        assert!(FIREWALL.health().age.unwrap() < Duration::from_millis(30));
        assert_eq!(
            FIREWALL.health().version,
            version,
            "same list, same version"
        );
        assert_eq!(apply("not json"), Refresh::Malformed);
        assert_eq!(
            gate("t2", "badthing", true).await,
            Gate::Block("blocked word")
        );
        assert_eq!(apply("[]"), Refresh::Loaded);
        assert_eq!(gate("t2", "badthing", true).await, Gate::Forward);
        assert!(gate("t2", "https://x", true).await == Gate::Block("link"));
    }

    #[tokio::test]
    #[serial]
    async fn a_flood_is_dropped_then_kicked() {
        for i in 0..10 {
            assert_eq!(gate("t3", &format!("line {i}"), true).await, Gate::Forward);
        }
        assert_eq!(gate("t3", "line 10", true).await, Gate::Block("rate limit"));
        for i in 0..19 {
            gate("t3", &format!("more {i}"), true).await;
        }
        assert_eq!(gate("t3", "last", true).await, Gate::Kick);
        assert_eq!(gate("calm", "hi", true).await, Gate::Forward);
    }

    #[tokio::test]
    #[serial]
    async fn the_same_line_again_is_a_repeat_but_not_for_game_events() {
        for _ in 0..3 {
            assert_eq!(gate("t4", "spam", true).await, Gate::Forward);
        }
        assert_eq!(
            gate("t4", "S P A M", true).await,
            Gate::Block("repeated message")
        );
        for _ in 0..5 {
            assert_eq!(gate("t5", "event", false).await, Gate::Forward);
        }
    }

    #[tokio::test]
    #[serial]
    async fn a_published_snapshot_takes_over_from_the_list() {
        assert_eq!(apply(r#"["badthing"]"#), Refresh::Loaded);
        assert!(FIREWALL.health().version > 1);
        let (mut s, _) = list::from_words(1, &["otherword".into()]);
        s.words.push(FirewallWordRule {
            id: "forum".into(),
            pattern: "forumonly".into(),
            match_kind: FirewallMatchKind::Substring as i32,
            category: FirewallWordCategory::Profanity as i32,
            action: FirewallWordAction::Block as i32,
            surfaces: vec![FirewallSurface::Forum as i32],
            exceptions: vec![],
        });
        assert_eq!(apply_published(&shieldwall::encode(&s)), Refresh::Loaded);
        assert_eq!(FIREWALL.health().version, 1);
        assert_eq!(gate("t6", "badthing", true).await, Gate::Forward);
        assert_eq!(
            gate("t6", "otherword", true).await,
            Gate::Block("blocked word")
        );
        assert_eq!(gate("t6", "forumonly", true).await, Gate::Forward);
        assert_eq!(health()["source"], "snapshot");
        assert_eq!(health()["words"], 1);
        assert!(metrics().contains("irc_gateway_rules_published 1\n"));

        let mut newer = s.clone();
        newer.version = 2;
        newer.words.retain(|w| w.pattern != "otherword");
        assert_eq!(
            apply_published(&shieldwall::encode(&newer)),
            Refresh::Loaded
        );
        assert_eq!(gate("t6", "otherword", true).await, Gate::Forward);
        assert_eq!(health()["words"], 0);
        assert_eq!(apply_published(&shieldwall::encode(&s)), Refresh::Loaded);
        assert_eq!(
            FIREWALL.health().version,
            2,
            "an older snapshot is not taken"
        );
        assert_eq!(health()["words"], 0);
        assert_eq!(apply_published("%%%"), Refresh::Malformed);
        let mut bad = newer.clone();
        bad.version = 3;
        bad.normalization = NORMALIZATION + 1;
        assert_eq!(apply_published(&shieldwall::encode(&bad)), Refresh::Refused);
        assert_eq!(FIREWALL.health().version, 2);

        PUBLISHED.store(false, Ordering::Relaxed);
        *LAST_LIST.lock().unwrap() = None;
        FIREWALL.replace(&list::from_words(1, &[]).0).unwrap();
    }

    #[test]
    #[serial]
    fn a_pod_waits_for_its_list_but_not_forever() {
        EVER_LOADED.store(false, Ordering::Relaxed);
        assert!(!ready(Duration::from_secs(1)));
        assert!(ready(READY_GRACE));
        assert!(metrics().contains("irc_gateway_blocklist_loaded 0\n"));
        EVER_LOADED.store(true, Ordering::Relaxed);
        assert!(ready(Duration::ZERO));
    }
}
