//! What Amy says while an answer is being worked out: short, suited to what was asked,
//! not heard again for a while, and voiced once then kept so it plays at once.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// A line said within this many turns is not said again.
const SPACING: usize = 15;

static LOOKING: &[&str] = &[
    "Let me check.",
    "Let me verify.",
    "Checking now.",
    "Let me look.",
    "Let me see now.",
    "Looking it up.",
    "Searching now.",
    "One sec, checking.",
    "Pulling that up.",
    "Finding it now.",
    "Let me see.",
    "Having a look.",
    "Having a browse.",
    "Checking on that.",
    "Looking now.",
    "Let me find out.",
    "Taking a peek.",
    "Taking a glance.",
    "On it, checking.",
    "Let me pull it.",
    "Looking into it.",
    "Checking the board.",
    "Let me grab that.",
    "Peeking now.",
    "Looking that over.",
    "Fetching that.",
    "Let me dig in.",
    "Scanning now.",
    "Give me a look.",
    "Let me review.",
    "Reading it now.",
    "Bringing it up.",
    "Opening it now.",
    "Let me count.",
    "Asking around.",
    "Let me survey.",
    "Pulling the list.",
    "Checking in.",
];

static DOING: &[&str] = &[
    "Got it.",
    "Okay.",
    "Sure.",
    "Right.",
    "Heard you.",
    "Alright.",
    "Noted.",
    "Understood.",
    "Okay, got it.",
    "Sure thing.",
    "Copy that.",
    "Roger.",
    "On it.",
    "You got it.",
    "Will do.",
    "Okay, noted.",
    "Alright then.",
    "Gotcha.",
    "Understood, okay.",
    "Sounds good.",
    "Fair enough.",
    "Okay, hold on.",
    "Right, okay.",
    "Heard, one sec.",
    "Sure, one moment.",
    "Okay, lining it up.",
    "Okay, on my way.",
    "Got that.",
    "Alright, noted.",
    "Yep.",
    "Yes, okay.",
    "Mhm, okay.",
];

static THINKING: &[&str] = &[
    "One sec.",
    "Hmm.",
    "Good question.",
    "Give me a moment.",
    "Let me think.",
    "Let me ponder.",
    "Just a second.",
    "Mm, okay.",
    "Thinking.",
    "Hmm, let's see.",
    "Oh, okay.",
    "One moment.",
    "Hang on.",
    "Hold that thought.",
    "Let me mull it.",
    "Well, hmm.",
    "Okay, so.",
    "Ah, right.",
    "Fair question.",
    "Mm, one sec.",
    "Bear with me.",
    "Let me consider.",
    "Thinking it over.",
    "Oh, good one.",
    "Right, so.",
    "Okay, one sec.",
    "Huh, okay.",
    "Interesting.",
    "Hmm, alright.",
    "Okay, thinking.",
    "Just a moment.",
];

const ORDERS: &[&str] = &[
    "merge",
    "stop",
    "start",
    "close",
    "skip",
    "take over",
    "takeover",
    "spawn",
    "kill",
    "cancel",
    "approve",
    "restart",
    "send",
];

const LOOKUPS: &[&str] = &[
    "what", "which", "how many", "status", "work", "usage", "queue", "waiting", "running",
    "anything", "any ", "list", "show",
];

fn pool(said: &str) -> &'static [&'static str] {
    let s = said.to_lowercase();
    if ORDERS.iter().any(|w| s.contains(w)) {
        DOING
    } else if LOOKUPS.iter().any(|w| s.contains(w)) {
        LOOKING
    } else {
        THINKING
    }
}

fn all() -> impl Iterator<Item = &'static str> {
    LOOKING.iter().chain(DOING).chain(THINKING).copied()
}

/// The lines said lately, newest last.
static RECENT: Mutex<VecDeque<&'static str>> = Mutex::new(VecDeque::new());

fn pick(lines: &[&'static str], recent: &VecDeque<&'static str>, seed: usize) -> &'static str {
    let fresh: Vec<&'static str> = lines
        .iter()
        .copied()
        .filter(|l| !recent.contains(l))
        .collect();
    let from = if fresh.is_empty() {
        lines.to_vec()
    } else {
        fresh
    };
    from[seed % from.len()]
}

fn seed() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0)
}

/// The line to say for what the owner just said.
pub fn for_request(said: &str) -> &'static str {
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let line = pick(pool(said), &recent, seed());
    recent.push_back(line);
    while recent.len() > SPACING {
        recent.pop_front();
    }
    line
}

/// Base64 audio and its sample rate.
type Audio = (String, u32);

static VOICED: Mutex<Option<HashMap<&'static str, Audio>>> = Mutex::new(None);

/// The audio for `text`: a holding line's from the cache, voiced and kept on first use;
/// anything else voiced fresh.
pub fn audio(text: &str, voice: impl Fn(&str) -> Result<Audio, String>) -> Result<Audio, String> {
    let Some(line) = all().find(|l| *l == text) else {
        return voice(text);
    };
    if let Some(a) = VOICED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(line))
    {
        return Ok(a.clone());
    }
    let a = voice(line)?;
    VOICED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(line, a.clone());
    Ok(a)
}

/// Voices every holding line not yet kept; stops at the first failure, since the voice
/// is then not loaded.
pub fn prefill(voice: impl Fn(&str) -> Result<Audio, String>) -> usize {
    let mut done = 0;
    for line in all() {
        if audio(line, &voice).is_err() {
            break;
        }
        done += 1;
    }
    done
}

/// Forgets the voiced lines, for when the voice changes.
pub fn forget() {
    *VOICED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_suits_the_request() {
        assert!(std::ptr::eq(pool("Amy, merge eleven sixty-three"), DOING));
        assert!(std::ptr::eq(pool("Amy, what's at work?"), LOOKING));
        assert!(std::ptr::eq(pool("Amy, are you online?"), THINKING));
    }

    #[test]
    fn no_line_comes_back_within_the_spacing() {
        let mut recent: VecDeque<&'static str> = VecDeque::new();
        let mut said = Vec::new();
        for seed in 0..200 {
            let line = pick(LOOKING, &recent, seed * 7919);
            assert!(!recent.contains(&line), "{line} repeated within {SPACING}");
            said.push(line);
            recent.push_back(line);
            while recent.len() > SPACING {
                recent.pop_front();
            }
        }
        let distinct: std::collections::HashSet<_> = said.iter().collect();
        assert!(distinct.len() > 20);
    }

    #[test]
    fn every_line_is_short_and_said_once() {
        let mut seen = std::collections::HashSet::new();
        for line in all() {
            assert!(line.split_whitespace().count() <= 4, "{line}");
            assert!(seen.insert(line), "{line} is in two pools");
        }
        for p in [LOOKING, DOING, THINKING] {
            assert!(p.len() >= SPACING * 2);
        }
    }

    #[test]
    fn a_line_is_voiced_once_and_other_text_every_time() {
        forget();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let voice = |t: &str| {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok((t.to_string(), 24000))
        };
        audio("Got it.", voice).unwrap();
        audio("Got it.", voice).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        audio("Merge request eleven sixty-three is merged.", voice).unwrap();
        audio("Merge request eleven sixty-three is merged.", voice).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 3);
        assert_eq!(prefill(voice), all().count());
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::Relaxed),
            2 + all().count()
        );
        forget();
    }
}
