//! Chat rules for a service with no published snapshot: links, and the word
//! list the discordsh bot mirrors to Valkey.

use kbve_proto::kbve::platform::v1::{
    FirewallMatchKind, FirewallSnapshot, FirewallSurface, FirewallWordAction, FirewallWordCategory,
    FirewallWordRule,
};

use crate::{Filter, NORMALIZATION};

/// Holds a JSON array of words.
pub const LIST_KEY: &str = "chat:filter:words";

/// The link markers `firewall.words` was seeded with.
const LINKS: &str = r"://|www\.|discord\.gg|\.gg/|t\.me/|bit\.ly|tinyurl";

/// The words of a raw list: lowercase, sorted, each once. `None` when malformed.
pub fn words(raw: &str) -> Option<Vec<String>> {
    let mut words: Vec<String> = serde_json::from_str(raw).ok()?;
    words.retain(|w| !w.is_empty());
    for w in &mut words {
        *w = w.to_lowercase();
    }
    words.sort_unstable();
    words.dedup();
    Some(words)
}

/// The list as a snapshot: one SUBSTRING rule per alphanumeric word. The other
/// rows are username regexes (`a$$`, `f*ck`) that misfire on chat text; they
/// are left out and counted.
pub fn from_words(version: u64, words: &[String]) -> (FirewallSnapshot, usize) {
    let rule = |id: String, pattern: &str, kind, category| FirewallWordRule {
        id,
        pattern: pattern.to_owned(),
        match_kind: kind as i32,
        category: category as i32,
        action: FirewallWordAction::Block as i32,
        surfaces: vec![FirewallSurface::Chat as i32],
        exceptions: vec![],
    };
    let mut rules = vec![rule(
        "0-links".into(),
        LINKS,
        FirewallMatchKind::Regex,
        FirewallWordCategory::Link,
    )];
    let mut dropped = 0;
    for (i, w) in words.iter().enumerate() {
        let r = rule(
            format!("1-{i:06}"),
            w,
            FirewallMatchKind::Substring,
            FirewallWordCategory::Profanity,
        );
        if w.chars().all(char::is_alphanumeric) && Filter::new(std::slice::from_ref(&r)).is_ok() {
            rules.push(r);
        } else {
            dropped += 1;
        }
    }
    (
        FirewallSnapshot {
            version,
            normalization: NORMALIZATION,
            words: rules,
            ..Default::default()
        },
        dropped,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_cleaned_and_only_plain_words_become_rules() {
        let list = words(r#"["BadThing", "", "badthing", "x(y"]"#).unwrap();
        assert_eq!(list, ["badthing", "x(y"]);
        let (snapshot, dropped) = from_words(3, &list);
        assert_eq!((snapshot.version, snapshot.words.len(), dropped), (3, 2, 1));
        assert!(words("not json").is_none());
    }
}
