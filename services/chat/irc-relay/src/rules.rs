//! The firewall rules, held in process: the published snapshot, or the chat word
//! list until there is one. Nothing passes before either has loaded.

use std::sync::Arc;
use std::time::Duration;

use jedi::state::kv::KvCache;
use kbve_proto::kbve::platform::v1::{
    FirewallCheckRequest, FirewallLimitAction, FirewallLimitKind, FirewallLimitRule,
    FirewallLimitStep, FirewallSubject, FirewallSubjectKind, FirewallSurface, FirewallVerdict,
};
use shieldwall::{Firewall, NoStore, REPEAT, list};
use tracing::{info, warn};

const REFRESH: Duration = Duration::from_secs(15);

pub struct Rules(Firewall<NoStore>);

fn limit(name: &str, window_secs: u32, max: u32) -> FirewallLimitRule {
    FirewallLimitRule {
        surface: FirewallSurface::Chat as i32,
        name: name.into(),
        key: FirewallSubjectKind::Nick as i32,
        kind: FirewallLimitKind::Window as i32,
        window_secs,
        steps: vec![FirewallLimitStep {
            max,
            action: FirewallLimitAction::Refuse as i32,
        }],
        count_refused_only: false,
    }
}

impl Rules {
    pub fn new() -> anyhow::Result<Self> {
        let limits = [limit("send", 10, 10), limit(REPEAT, 15, 3)];
        Ok(Self(Firewall::new(&limits, NoStore)?))
    }

    /// The text as it may be sent, or `None` when it may not be.
    pub async fn pass(&self, nick: &str, text: &str) -> Option<String> {
        self.0.rules()?;
        let r = self
            .0
            .check(&FirewallCheckRequest {
                surface: FirewallSurface::Chat as i32,
                subjects: vec![FirewallSubject {
                    kind: FirewallSubjectKind::Nick as i32,
                    value: nick.to_owned(),
                }],
                write: true,
                limits: vec!["send".into(), REPEAT.into()],
                text: Some(text.to_owned()),
            })
            .await;
        (r.verdict == FirewallVerdict::Allow as i32)
            .then(|| r.text.unwrap_or_else(|| text.to_owned()))
    }

    /// Keeps the rules fresh from Valkey, for as long as the process runs.
    pub async fn refresh(self: Arc<Self>) {
        let kv = KvCache::from_env().await;
        let mut source = Source::default();
        let mut was = None;
        loop {
            let published = kv.kv_get_str(shieldwall::SNAPSHOT_KEY).await;
            let words = match published {
                None if !source.published => kv.kv_get_str(list::LIST_KEY).await,
                _ => None,
            };
            let now = self.take(&mut source, published.as_deref(), words.as_deref());
            if was != Some(now) {
                if now.starts_with("loaded") {
                    info!(state = now, "firewall rules read");
                } else {
                    warn!(
                        state = now,
                        held = self.0.rules().is_some(),
                        "firewall rules not read"
                    );
                }
                was = Some(now);
            }
            tokio::time::sleep(REFRESH).await;
        }
    }

    /// The first published snapshot replaces the list for good, whatever its version.
    fn take(
        &self,
        source: &mut Source,
        published: Option<&str>,
        words: Option<&str>,
    ) -> &'static str {
        if let Some(raw) = published {
            let Ok(s) = shieldwall::decode(raw) else {
                return "malformed snapshot";
            };
            let took = if source.published {
                self.0.install(&s).map(|_| ())
            } else {
                self.0.replace(&s)
            };
            if took.is_err() {
                return "refused snapshot";
            }
            source.published = true;
            return "loaded snapshot";
        }
        let Some(raw) = words else { return "missing" };
        let Some(words) = list::words(raw) else {
            return "malformed list";
        };
        if source.words.as_ref() != Some(&words) {
            if self.0.replace(&list::from_words(1, &words).0).is_err() {
                return "refused list";
            }
            source.words = Some(words);
        }
        "loaded list"
    }
}

/// What the held rules were read from.
#[derive(Default)]
struct Source {
    published: bool,
    words: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{
        FirewallMatchKind, FirewallSnapshot, FirewallWordAction, FirewallWordCategory,
        FirewallWordRule,
    };

    impl Rules {
        pub fn blocking_links() -> Self {
            let rules = Self::new().unwrap();
            let links = FirewallWordRule {
                id: "links".into(),
                pattern: "://".into(),
                match_kind: FirewallMatchKind::Regex as i32,
                category: FirewallWordCategory::Link as i32,
                action: FirewallWordAction::Block as i32,
                surfaces: vec![],
                exceptions: vec![],
            };
            let snapshot = FirewallSnapshot {
                version: 1,
                normalization: shieldwall::NORMALIZATION,
                words: vec![links],
                ..Default::default()
            };
            rules.0.install(&snapshot).unwrap();
            rules
        }
    }

    #[tokio::test]
    async fn nothing_passes_before_the_rules_load() {
        assert_eq!(Rules::new().unwrap().pass("lewdchat/ann", "hi").await, None);
    }

    #[tokio::test]
    async fn links_and_repeats_do_not_pass() {
        let rules = Rules::blocking_links();
        assert_eq!(
            rules.pass("lewdchat/ann", "hi").await.as_deref(),
            Some("hi")
        );
        assert_eq!(rules.pass("lewdchat/ann", "see https://x.test").await, None);
        for _ in 0..3 {
            assert!(rules.pass("lewdchat/bob", "spam").await.is_some());
        }
        assert_eq!(rules.pass("lewdchat/bob", "spam").await, None);
    }

    #[tokio::test]
    async fn the_word_list_holds_until_a_snapshot_is_published() {
        let rules = Rules::new().unwrap();
        let mut source = Source::default();
        assert_eq!(rules.take(&mut source, None, None), "missing");
        assert_eq!(
            rules.take(&mut source, None, Some("no json")),
            "malformed list"
        );
        assert_eq!(rules.pass("lewdchat/ann", "hi").await, None);

        assert_eq!(
            rules.take(&mut source, None, Some(r#"["badthing"]"#)),
            "loaded list"
        );
        assert_eq!(
            rules.pass("lewdchat/ann", "hi").await.as_deref(),
            Some("hi")
        );
        assert_eq!(rules.pass("lewdchat/ann", "a B4DTH1NG").await, None);
        assert_eq!(rules.pass("lewdchat/ann", "see https://x.test").await, None);

        let raw = shieldwall::encode(&list::from_words(1, &["other".into()]).0);
        assert_eq!(rules.take(&mut source, Some(&raw), None), "loaded snapshot");
        assert_eq!(
            rules.pass("lewdchat/ann", "badthing").await.as_deref(),
            Some("badthing")
        );
        assert_eq!(rules.pass("lewdchat/ann", "other").await, None);
        assert_eq!(rules.take(&mut source, None, None), "missing");
        assert_eq!(rules.pass("lewdchat/ann", "other").await, None);
    }
}
