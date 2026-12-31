//! Checks a chat line against the KBVE firewall before it is relayed. Until a
//! `fw:snapshot` has been read, only the compiled-in send limit applies.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use jedi::state::kv::{KvCache, KvCacheConfig, connect_valkey_pool};
use kbve_proto::kbve::platform::v1::{
    FirewallCause, FirewallCheckRequest, FirewallLimitAction, FirewallLimitKind, FirewallLimitRule,
    FirewallLimitStep, FirewallSubject, FirewallSubjectKind, FirewallSurface, FirewallVerdict,
    FirewallWordCategory,
};
use shieldwall::{Counter, Firewall, REPEAT};

const SEND: &str = "send";
const SEND_WINDOW_SECS: u32 = 10;
const SEND_MAX: u32 = 5;
const REPEAT_WINDOW_SECS: u32 = 15;
const REPEAT_MAX: u32 = 3;

const REFRESH: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(5);

/// The Valkey database the snapshot is in, when it is not `KBVE_KV_URL`'s.
const RULES_URL: &str = "BBS_FIREWALL_KV_URL";

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    TooFast,
    Repeat,
    Muted,
    Link,
    Word,
}

struct Counts(Option<Arc<KvCache>>);

impl Counter for Counts {
    async fn add(&self, key: &str, by: u64, window: Duration) -> Option<u64> {
        self.0.as_ref()?.window_add(key, by, window).await
    }

    async fn left(&self, key: &str, window: Duration) -> Option<Duration> {
        self.0.as_ref()?.window_left(key, window).await
    }
}

pub struct Gate {
    firewall: Firewall<Counts>,
    /// The last refusal of a snapshot, so each is logged once.
    refused: Mutex<Option<String>>,
}

fn limit(name: &str, window_secs: u32, max: u32) -> FirewallLimitRule {
    FirewallLimitRule {
        surface: FirewallSurface::Chat as i32,
        name: name.to_owned(),
        key: FirewallSubjectKind::User as i32,
        kind: FirewallLimitKind::Window as i32,
        window_secs,
        steps: vec![FirewallLimitStep {
            max,
            action: FirewallLimitAction::Throttle as i32,
        }],
        count_refused_only: false,
    }
}

impl Gate {
    pub fn new(kv: Option<Arc<KvCache>>) -> Self {
        let defaults = [
            limit(SEND, SEND_WINDOW_SECS, SEND_MAX),
            limit(REPEAT, REPEAT_WINDOW_SECS, REPEAT_MAX),
        ];
        Self {
            firewall: Firewall::new(&defaults, Counts(kv)).expect("compiled-in limits"),
            refused: Mutex::new(None),
        }
    }

    /// The line as it may be sent. `nick` is checked too, because the web
    /// gateway knows a chatter only by nick and so do its bans.
    pub async fn check(
        &self,
        user_id: &str,
        nick: &str,
        content: String,
    ) -> Result<String, Refusal> {
        let subject = |kind: FirewallSubjectKind, value: &str| FirewallSubject {
            kind: kind as i32,
            value: value.to_owned(),
        };
        let mut subjects = vec![subject(FirewallSubjectKind::User, user_id)];
        // Callers whose profile cannot be read share this one.
        if nick != super::chat::ANON {
            subjects.push(subject(FirewallSubjectKind::Nick, nick));
        }
        let mut limits = vec![SEND.to_owned()];
        if self.firewall.rules().is_some() {
            limits.push(REPEAT.to_owned());
        }
        let result = self
            .firewall
            .check(&FirewallCheckRequest {
                surface: FirewallSurface::Chat as i32,
                subjects,
                write: true,
                limits,
                text: Some(content.clone()),
            })
            .await;
        if result.verdict == FirewallVerdict::Allow as i32 {
            return Ok(result.text.unwrap_or(content));
        }
        let cause = FirewallCause::try_from(result.cause).unwrap_or_default();
        let link = result.word_category == FirewallWordCategory::Link as i32;
        Err(match cause {
            FirewallCause::Ban => Refusal::Muted,
            FirewallCause::Repeat => Refusal::Repeat,
            FirewallCause::Word if link => Refusal::Link,
            FirewallCause::Word => Refusal::Word,
            _ => Refusal::TooFast,
        })
    }

    /// Takes a published snapshot; one that does not read keeps the last good.
    pub(super) fn install(&self, raw: &str) {
        let first = self.firewall.rules().is_none();
        let took = shieldwall::decode(raw)
            .map_err(|e| e.to_string())
            .and_then(|s| self.firewall.install(&s).map_err(|e| e.to_string()));
        if first && took == Ok(true) {
            tracing::info!("[bbs] chat rules now come from the firewall snapshot");
        }
        let error = took.err();
        let mut last = self.refused.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = &error
            && last.as_ref() != Some(e)
        {
            tracing::warn!(error = %e, "[bbs] firewall snapshot refused, keeping the last one");
        }
        *last = error;
    }

    /// Keeps the rules fresh from Valkey for the life of the process.
    pub async fn refresh(&self, shared: Option<Arc<KvCache>>) {
        let Some(kv) = rules_kv(shared).await else {
            return;
        };
        loop {
            if let Some(raw) = kv.kv_get_str(shieldwall::SNAPSHOT_KEY).await {
                self.install(&raw);
            }
            let wait = if self.firewall.rules().is_some() {
                REFRESH
            } else {
                RETRY
            };
            tokio::time::sleep(wait).await;
        }
    }
}

async fn rules_kv(shared: Option<Arc<KvCache>>) -> Option<Arc<KvCache>> {
    let Some(url) = std::env::var(RULES_URL).ok().filter(|u| !u.is_empty()) else {
        return shared;
    };
    match connect_valkey_pool(&url, 1).await {
        Ok(pool) => Some(KvCache::new(KvCacheConfig::from_env(), Some(pool))),
        Err(e) => {
            tracing::warn!(error = %e, "[bbs] {RULES_URL} unusable, chat keeps only its send limit");
            None
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{
        FirewallBanEffect, FirewallBanEntry, FirewallMatchKind, FirewallSnapshot,
        FirewallWordAction, FirewallWordRule,
    };
    use shieldwall::NORMALIZATION;

    const USER: &str = "7f1f1d5e-0c1b-4f0e-9c53-6b7f0e1a2b3c";
    const OTHER: &str = "0a527305-97fb-4ffa-a01f-c4d9e71229c5";

    fn word(
        pattern: &str,
        kind: FirewallMatchKind,
        category: FirewallWordCategory,
        action: FirewallWordAction,
        surface: FirewallSurface,
    ) -> FirewallWordRule {
        FirewallWordRule {
            id: pattern.into(),
            pattern: pattern.into(),
            match_kind: kind as i32,
            category: category as i32,
            action: action as i32,
            surfaces: vec![surface as i32],
            exceptions: vec![],
        }
    }

    fn snapshot(version: u64) -> FirewallSnapshot {
        use FirewallMatchKind::{Regex, Substring, Word};
        use FirewallSurface::{Chat, Forum};
        use FirewallWordAction::{Block, Mask};
        use FirewallWordCategory::{Link, Profanity};
        FirewallSnapshot {
            version,
            normalization: NORMALIZATION,
            words: vec![
                word(r"://|www\.", Regex, Link, Block, Chat),
                word("badthing", Substring, Profanity, Block, Chat),
                word("heck", Word, Profanity, Mask, Chat),
                word("forumonly", Substring, Profanity, Block, Forum),
            ],
            ..Default::default()
        }
    }

    pub fn published() -> String {
        shieldwall::encode(&snapshot(1))
    }

    fn loaded() -> Gate {
        let gate = Gate::new(None);
        gate.install(&published());
        gate
    }

    async fn say(gate: &Gate, user: &str, text: &str) -> Result<String, Refusal> {
        gate.check(user, "bob", text.to_owned()).await
    }

    #[tokio::test]
    async fn without_a_snapshot_only_the_send_limit_applies() {
        let gate = Gate::new(None);
        for _ in 0..4 {
            assert!(say(&gate, USER, "see https://x badthing").await.is_ok());
        }
        assert_eq!(say(&gate, USER, "heck").await, Ok("heck".into()));
        assert_eq!(say(&gate, USER, "sixth").await, Err(Refusal::TooFast));
        assert!(say(&gate, OTHER, "hello").await.is_ok());
    }

    #[tokio::test]
    async fn a_published_word_or_link_is_refused_however_it_is_spelled() {
        let gate = loaded();
        for text in ["badthing", "B4DTH1NG", "b a d t h i n g"] {
            assert_eq!(say(&gate, USER, text).await, Err(Refusal::Word), "{text}");
        }
        assert_eq!(say(&gate, USER, "go www.x").await, Err(Refusal::Link));
        assert_eq!(
            say(&gate, OTHER, "what the heck").await,
            Ok("what the ****".into())
        );
        assert!(say(&gate, OTHER, "forumonly").await.is_ok());
    }

    #[tokio::test]
    async fn the_same_line_again_is_a_repeat() {
        let gate = loaded();
        for _ in 0..3 {
            assert!(say(&gate, USER, "spam").await.is_ok());
        }
        assert_eq!(say(&gate, USER, "S P A M").await, Err(Refusal::Repeat));
    }

    #[tokio::test]
    async fn a_muted_user_or_nick_cannot_send() {
        let mut s = snapshot(1);
        for (kind, value) in [
            (FirewallSubjectKind::User, USER),
            (FirewallSubjectKind::Nick, "eve"),
            (FirewallSubjectKind::Nick, "anon"),
        ] {
            s.bans.push(FirewallBanEntry {
                id: value.into(),
                subject: Some(FirewallSubject {
                    kind: kind as i32,
                    value: value.into(),
                }),
                surface: FirewallSurface::Chat as i32,
                effect: FirewallBanEffect::Mute as i32,
                ..Default::default()
            });
        }
        let gate = Gate::new(None);
        gate.install(&shieldwall::encode(&s));
        assert_eq!(say(&gate, USER, "hi").await, Err(Refusal::Muted));
        for (nick, muted) in [("Eve", true), ("anon", false), ("bob", false)] {
            let got = gate.check(OTHER, nick, format!("hi {nick}")).await;
            assert_eq!(got == Err(Refusal::Muted), muted, "{nick}: {got:?}");
        }
    }

    #[tokio::test]
    async fn a_published_limit_replaces_the_default() {
        let mut s = snapshot(1);
        s.limits = vec![limit(SEND, 60, 1)];
        let gate = Gate::new(None);
        gate.install(&shieldwall::encode(&s));
        assert!(say(&gate, USER, "one").await.is_ok());
        assert_eq!(say(&gate, USER, "two").await, Err(Refusal::TooFast));
    }

    #[tokio::test]
    async fn a_snapshot_that_does_not_read_keeps_the_last_good_one() {
        let gate = loaded();
        let mut bad = snapshot(2);
        bad.normalization = NORMALIZATION + 1;
        gate.install("%%%");
        gate.install(&shieldwall::encode(&bad));
        assert_eq!(say(&gate, USER, "badthing").await, Err(Refusal::Word));
    }
}
