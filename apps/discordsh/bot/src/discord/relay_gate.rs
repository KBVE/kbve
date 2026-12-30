//! Checks a Discord line against the KBVE firewall before it is relayed to IRC.
//! Until a `fw:snapshot` has been read, only the compiled-in send limit applies.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use jedi::state::kv::KvCache;
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect, FirewallCause, FirewallCheckRequest, FirewallLimitAction, FirewallLimitKind,
    FirewallLimitRule, FirewallLimitStep, FirewallSubject, FirewallSubjectKind, FirewallSurface,
    FirewallVerdict, FirewallWordCategory,
};
use shieldwall::{Counter, Firewall, REPEAT};

const SEND: &str = "send";
const SEND_WINDOW_SECS: u32 = 10;
const SEND_MAX: u32 = 5;
const REPEAT_WINDOW_SECS: u32 = 15;
const REPEAT_MAX: u32 = 3;

const REFRESH: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(5);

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

pub struct RelayGate {
    firewall: Firewall<Counts>,
    /// The last refusal of a snapshot, so each is logged once.
    refused: Mutex<Option<String>>,
}

fn limit(name: &str, window_secs: u32, max: u32) -> FirewallLimitRule {
    FirewallLimitRule {
        surface: FirewallSurface::Chat as i32,
        name: name.to_owned(),
        key: FirewallSubjectKind::Discord as i32,
        kind: FirewallLimitKind::Window as i32,
        window_secs,
        steps: vec![FirewallLimitStep {
            max,
            action: FirewallLimitAction::Throttle as i32,
        }],
        count_refused_only: false,
    }
}

impl RelayGate {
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

    /// The line as it may be relayed. The text lands in IRC, so it is held to
    /// the chat surface's rules; a discord.sh ban stops the relay too.
    pub async fn check(&self, discord_id: &str, content: String) -> Result<String, Refusal> {
        let subjects = vec![FirewallSubject {
            kind: FirewallSubjectKind::Discord as i32,
            value: discord_id.to_owned(),
        }];
        if let Some(r) = self.firewall.rules()
            && let Some(n) = r
                .bans
                .effect(&subjects, FirewallSurface::Discordsh, Timestamp::now())
            && (n.effect == FirewallBanEffect::Ban as i32
                || n.effect == FirewallBanEffect::Mute as i32)
        {
            return Err(Refusal::Muted);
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
    fn install(&self, raw: &str) {
        let first = self.firewall.rules().is_none();
        let took = shieldwall::decode(raw)
            .map_err(|e| e.to_string())
            .and_then(|s| self.firewall.install(&s).map_err(|e| e.to_string()));
        if first && took == Ok(true) {
            tracing::info!("relay rules now come from the firewall snapshot");
        }
        let error = took.err();
        let mut last = self.refused.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = &error
            && last.as_ref() != Some(e)
        {
            tracing::warn!(error = %e, "firewall snapshot refused, keeping the last one");
        }
        *last = error;
    }

    /// Keeps the rules fresh from Valkey for the life of the process.
    pub fn spawn_refresh(self: &Arc<Self>, kv: Arc<KvCache>) {
        let gate = self.clone();
        tokio::spawn(async move {
            loop {
                if let Some(raw) = kv.kv_get_str(shieldwall::SNAPSHOT_KEY).await {
                    gate.install(&raw);
                }
                let wait = if gate.firewall.rules().is_some() {
                    REFRESH
                } else {
                    RETRY
                };
                tokio::time::sleep(wait).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{
        FirewallBanEntry, FirewallMatchKind, FirewallSnapshot, FirewallWordAction, FirewallWordRule,
    };
    use shieldwall::NORMALIZATION;

    const ALICE: &str = "123456789012345678";
    const BOB: &str = "876543210987654321";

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

    fn loaded(s: &FirewallSnapshot) -> RelayGate {
        let gate = RelayGate::new(None);
        gate.install(&shieldwall::encode(s));
        gate
    }

    fn ban(value: &str, surface: FirewallSurface, effect: FirewallBanEffect) -> FirewallBanEntry {
        FirewallBanEntry {
            id: format!("{value}-{}", surface as i32),
            subject: Some(FirewallSubject {
                kind: FirewallSubjectKind::Discord as i32,
                value: value.into(),
            }),
            surface: surface as i32,
            effect: effect as i32,
            ..Default::default()
        }
    }

    async fn say(gate: &RelayGate, who: &str, text: &str) -> Result<String, Refusal> {
        gate.check(who, text.to_owned()).await
    }

    #[tokio::test]
    async fn without_a_snapshot_only_the_send_limit_applies() {
        let gate = RelayGate::new(None);
        for _ in 0..4 {
            assert!(say(&gate, ALICE, "see https://x badthing").await.is_ok());
        }
        assert_eq!(say(&gate, ALICE, "heck").await, Ok("heck".into()));
        assert_eq!(say(&gate, ALICE, "sixth").await, Err(Refusal::TooFast));
        assert!(say(&gate, BOB, "hello").await.is_ok());
    }

    #[tokio::test]
    async fn chat_words_and_links_are_refused_however_they_are_spelled() {
        let gate = loaded(&snapshot(1));
        for text in ["badthing", "B4DTH1NG", "b a d t h i n g"] {
            assert_eq!(say(&gate, ALICE, text).await, Err(Refusal::Word), "{text}");
        }
        assert_eq!(say(&gate, BOB, "go www.x").await, Err(Refusal::Link));
        assert_eq!(
            say(&gate, BOB, "what the heck").await,
            Ok("what the ****".into())
        );
        assert!(say(&gate, BOB, "forumonly").await.is_ok());
    }

    #[tokio::test]
    async fn the_same_line_again_is_a_repeat() {
        let gate = loaded(&snapshot(1));
        for _ in 0..3 {
            assert!(say(&gate, ALICE, "spam").await.is_ok());
        }
        assert_eq!(say(&gate, ALICE, "S P A M").await, Err(Refusal::Repeat));
    }

    #[tokio::test]
    async fn a_chat_or_discordsh_mute_stops_the_relay_and_hide_does_not() {
        use FirewallBanEffect::{Ban, Hide, Mute};
        use FirewallSurface::{Chat, Discordsh, Forum, Global};
        let cases = [
            (Chat, Mute, true),
            (Discordsh, Mute, true),
            (Discordsh, Ban, true),
            (Global, Ban, true),
            (Discordsh, Hide, false),
            (Forum, Ban, false),
        ];
        for (surface, effect, stopped) in cases {
            let mut s = snapshot(1);
            s.bans.push(ban(ALICE, surface, effect));
            let gate = loaded(&s);
            let got = say(&gate, ALICE, "hi").await;
            assert_eq!(
                got == Err(Refusal::Muted),
                stopped,
                "{surface:?} {effect:?}: {got:?}"
            );
            assert!(say(&gate, BOB, "hi").await.is_ok());
        }
    }

    #[tokio::test]
    async fn a_published_limit_replaces_the_default() {
        let mut s = snapshot(1);
        s.limits = vec![limit(SEND, 60, 1)];
        let gate = loaded(&s);
        assert!(say(&gate, ALICE, "one").await.is_ok());
        assert_eq!(say(&gate, ALICE, "two").await, Err(Refusal::TooFast));
    }

    #[tokio::test]
    async fn a_snapshot_that_does_not_read_keeps_the_last_good_one() {
        let gate = loaded(&snapshot(1));
        let mut bad = snapshot(2);
        bad.normalization = NORMALIZATION + 1;
        gate.install("%%%");
        gate.install(&shieldwall::encode(&bad));
        assert_eq!(say(&gate, ALICE, "badthing").await, Err(Refusal::Word));
    }
}
