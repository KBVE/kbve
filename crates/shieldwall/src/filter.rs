//! A snapshot's word rules, matched in one scan per match kind.

use std::collections::HashMap;
use std::ops::Range;

use aho_corasick::AhoCorasick;
use kbve_proto::kbve::platform::v1::{
    FirewallMatchKind, FirewallSnapshot, FirewallSurface, FirewallWordAction, FirewallWordCategory,
    FirewallWordRule,
};
use regex::{Regex, RegexSet};

use unicode_normalization::char::is_combining_mark;

use crate::normalize::{NORMALIZATION, is_invisible, normalize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("word rule {id}: {why}")]
    Rule { id: String, why: &'static str },
    #[error("word rule {id}: {source}")]
    Regex { id: String, source: regex::Error },
    #[error("word automaton: {0}")]
    Automaton(#[from] aho_corasick::BuildError),
    #[error("regex set: {0}")]
    RegexSet(regex::Error),
    #[error("snapshot normalisation {0}, this reader applies {NORMALIZATION}")]
    Normalization(u32),
}

/// What a text gets from the word rules of one surface.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Outcome {
    /// The strongest action matched; `None` lets the text through untouched.
    pub action: Option<FirewallWordAction>,
    /// The first matching rule's of that action, in id order.
    pub category: Option<FirewallWordCategory>,
    /// The text as it may be sent, when a MASK rule changed it and none blocked.
    pub text: Option<String>,
    pub flagged: bool,
}

struct Rule {
    action: FirewallWordAction,
    category: FirewallWordCategory,
    /// One bit per `FirewallSurface`; 0 is every surface.
    surfaces: u64,
    exceptions: Box<[Box<str>]>,
}

/// One automaton over distinct normalised patterns, each owned by its rules.
struct Patterns {
    automaton: AhoCorasick,
    owners: Vec<Vec<u32>>,
}

impl Patterns {
    fn build(patterns: HashMap<String, Vec<u32>>) -> Result<Option<Self>, Error> {
        if patterns.is_empty() {
            return Ok(None);
        }
        let (keys, owners): (Vec<String>, Vec<Vec<u32>>) = patterns.into_iter().unzip();
        Ok(Some(Self {
            automaton: AhoCorasick::new(&keys)?,
            owners,
        }))
    }
}

pub struct Filter {
    rules: Vec<Rule>,
    words: Option<Patterns>,
    substrings: Option<Patterns>,
    regex_set: RegexSet,
    regexes: Vec<(Regex, u32)>,
}

/// Action strength; lower decides.
fn rank(a: FirewallWordAction) -> usize {
    match a {
        FirewallWordAction::Block => 0,
        FirewallWordAction::Mask => 1,
        _ => 2,
    }
}

fn surface_bit(s: FirewallSurface) -> u64 {
    1u64.checked_shl(s as i32 as u32).unwrap_or(0)
}

const NEVER_FOLDED: &str =
    "regex literal that never occurs in folded text (capitals, 0 1 3 4 5 7 8, @, $)";

impl Filter {
    /// Refuses a snapshot normalised another way than [`NORMALIZATION`].
    pub fn from_snapshot(s: &FirewallSnapshot) -> Result<Self, Error> {
        if s.normalization != NORMALIZATION {
            return Err(Error::Normalization(s.normalization));
        }
        Self::new(&s.words)
    }

    /// Refuses the whole list on one bad rule, so a reader keeps its last good one.
    pub fn new(rules: &[FirewallWordRule]) -> Result<Self, Error> {
        let mut order: Vec<&FirewallWordRule> = rules.iter().collect();
        order.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let mut out = Vec::with_capacity(order.len());
        let mut words: HashMap<String, Vec<u32>> = HashMap::new();
        let mut substrings: HashMap<String, Vec<u32>> = HashMap::new();
        let mut regex_src = Vec::new();
        let mut regexes = Vec::new();
        for (i, r) in order.into_iter().enumerate() {
            let i = i as u32;
            let bad = |why| Error::Rule {
                id: r.id.clone(),
                why,
            };
            let action = FirewallWordAction::try_from(r.action)
                .ok()
                .filter(|a| *a != FirewallWordAction::Unspecified)
                .ok_or_else(|| bad("unknown action"))?;
            let category = FirewallWordCategory::try_from(r.category)
                .ok()
                .filter(|c| *c != FirewallWordCategory::Unspecified)
                .ok_or_else(|| bad("unknown category"))?;
            let mut surfaces = 0;
            for &s in &r.surfaces {
                match FirewallSurface::try_from(s) {
                    Ok(FirewallSurface::Unspecified | FirewallSurface::Global) | Err(_) => {
                        return Err(bad("surface must be a named one"));
                    }
                    Ok(s) => surfaces |= surface_bit(s),
                }
            }
            let mut exceptions = Vec::with_capacity(r.exceptions.len());
            for e in &r.exceptions {
                let w = normalize(e).words;
                if w.is_empty() || w.contains(' ') {
                    return Err(bad("an exception is not one word"));
                }
                exceptions.push(w.into_boxed_str());
            }
            match FirewallMatchKind::try_from(r.match_kind) {
                Ok(FirewallMatchKind::Word) => {
                    let p = normalize(&r.pattern).words;
                    if p.is_empty() {
                        return Err(bad("pattern normalises to nothing"));
                    }
                    words.entry(p).or_default().push(i);
                }
                Ok(FirewallMatchKind::Substring) => {
                    let p = normalize(&r.pattern).joined;
                    if p.is_empty() {
                        return Err(bad("pattern normalises to nothing"));
                    }
                    substrings.entry(p).or_default().push(i);
                }
                Ok(FirewallMatchKind::Regex) => {
                    portable(&r.pattern).map_err(bad)?;
                    let re = Regex::new(&r.pattern).map_err(|source| Error::Regex {
                        id: r.id.clone(),
                        source,
                    })?;
                    if re.is_match("") {
                        return Err(bad("regex matches empty text"));
                    }
                    regex_src.push(r.pattern.as_str());
                    regexes.push((re, i));
                }
                _ => return Err(bad("unknown match kind")),
            }
            out.push(Rule {
                action,
                category,
                surfaces,
                exceptions: exceptions.into_boxed_slice(),
            });
        }
        Ok(Self {
            rules: out,
            words: Patterns::build(words)?,
            substrings: Patterns::build(substrings)?,
            regex_set: RegexSet::new(regex_src).map_err(Error::RegexSet)?,
            regexes,
        })
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn check(&self, surface: FirewallSurface, text: &str) -> Outcome {
        let n = normalize(text);
        let bit = surface_bit(surface);
        let applies = |rule: u32| {
            let s = self.rules[rule as usize].surfaces;
            s == 0 || s & bit != 0
        };
        let mut first: [Option<u32>; 3] = [None; 3];
        let mut masks: Vec<Range<usize>> = Vec::new();
        // Whether the match counted: on the surface and not inside an exception.
        let mut hit = |rule: u32, tokens: Range<usize>, span: Range<usize>| -> bool {
            if !applies(rule) {
                return false;
            }
            let r = &self.rules[rule as usize];
            if !tokens.is_empty()
                && !r.exceptions.is_empty()
                && tokens
                    .clone()
                    .all(|t| r.exceptions.iter().any(|e| **e == *n.token_text(t)))
            {
                return false;
            }
            let slot = &mut first[rank(r.action)];
            *slot = Some(slot.map_or(rule, |f| f.min(rule)));
            if r.action == FirewallWordAction::Mask {
                if !span.is_empty() {
                    masks.push(span);
                }
                masks.extend(tokens.map(|t| n.tokens[t].source.clone()));
            }
            true
        };
        if let Some(p) = &self.words {
            let w = n.words.as_bytes();
            for m in p.automaton.find_overlapping_iter(&n.words) {
                if (m.start() > 0 && w[m.start() - 1] != b' ')
                    || (m.end() < w.len() && w[m.end()] != b' ')
                {
                    continue;
                }
                let tokens = n.tokens_in_words(m.range());
                for &rule in &p.owners[m.pattern().as_usize()] {
                    hit(rule, tokens.clone(), 0..0);
                }
            }
        }
        if let Some(p) = &self.substrings {
            for m in p.automaton.find_overlapping_iter(&n.joined) {
                let tokens = n.tokens_in_joined(m.range());
                for &rule in &p.owners[m.pattern().as_usize()] {
                    hit(rule, tokens.clone(), 0..0);
                }
            }
        }
        for i in self.regex_set.matches(&n.folded).iter() {
            let (re, rule) = &self.regexes[i];
            if !applies(*rule) {
                continue;
            }
            let masking = self.rules[*rule as usize].action == FirewallWordAction::Mask;
            for m in re.find_iter(&n.folded).filter(|m| !m.is_empty()) {
                let (tokens, span) = n.in_folded(m.range());
                if hit(*rule, tokens, span) && !masking {
                    break;
                }
            }
        }
        self.decide(first, masks, text)
    }

    fn decide(&self, first: [Option<u32>; 3], mut masks: Vec<Range<usize>>, text: &str) -> Outcome {
        let flagged = first[2].is_some();
        let Some((rank, rule)) = first
            .iter()
            .enumerate()
            .find_map(|(k, f)| f.map(|r| (k, r)))
        else {
            return Outcome::default();
        };
        let r = &self.rules[rule as usize];
        Outcome {
            action: Some(r.action),
            category: Some(r.category),
            text: (rank == 1).then(|| mask(text, &mut masks)),
            flagged,
        }
    }
}

/// Every span becomes one `*` per char that shows; marks and invisibles go.
fn mask(text: &str, spans: &mut [Range<usize>]) -> String {
    spans.sort_unstable_by_key(|r| r.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for r in spans.iter() {
        let start = r.start.max(at);
        if start >= r.end {
            continue;
        }
        out.push_str(&text[at..start]);
        out.extend(
            text[start..r.end]
                .chars()
                .filter(|&c| !is_combining_mark(c) && !is_invisible(c))
                .map(|_| '*'),
        );
        at = r.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Escapes outside a class that read the same in Rust `regex` and JS `RegExp`
/// without flags: metacharacters and `\n \t \r`. `\d \w \s \b` are Unicode in
/// Rust and ASCII in JS, so a class is written instead.
const ESCAPABLE: &[u8] = b".^$|?*+()[]{}\\/-";

/// The regex syntax both engines read alike, with no literal `folded` never holds.
fn portable(p: &str) -> Result<(), &'static str> {
    let b = p.as_bytes();
    let mut i = 0;
    let mut class = false;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            match b.get(i + 1) {
                Some(b'$') if !class => return Err(NEVER_FOLDED),
                Some(e) if ESCAPABLE.contains(e) => {}
                Some(b'n' | b't' | b'r') => {}
                _ => {
                    return Err(
                        "escape the two engines read differently; write a class such as [0-9]",
                    );
                }
            }
            i += 2;
            continue;
        }
        if class {
            match c {
                b']' => class = false,
                b'[' => return Err("nested or POSIX class"),
                b'&' | b'-' | b'~' if b.get(i + 1) == Some(&c) => {
                    return Err("class set operation");
                }
                b'A'..=b'Z' => return Err(NEVER_FOLDED),
                _ => {}
            }
            i += 1;
            continue;
        }
        match c {
            b'[' => {
                class = true;
                i += 1;
                if b.get(i) == Some(&b'^') {
                    i += 1;
                }
                if b.get(i) == Some(&b']') {
                    return Err("class opening with ]");
                }
                continue;
            }
            b'(' if b.get(i + 1) == Some(&b'?') => match (b.get(i + 2), b.get(i + 3)) {
                (Some(b':'), _) => i += 3,
                (Some(b'<'), Some(n)) if *n != b'=' && *n != b'!' => {
                    let close = b[i..]
                        .iter()
                        .position(|&x| x == b'>')
                        .ok_or("unclosed group name")?;
                    i += close + 1;
                }
                _ => return Err("inline flag or lookaround"),
            },
            b'{' => {
                let close = b[i..]
                    .iter()
                    .position(|&x| x == b'}')
                    .ok_or("unclosed repetition")?;
                if !b[i + 1..i + close]
                    .iter()
                    .all(|x| x.is_ascii_digit() || *x == b',')
                {
                    return Err("repetition that is not {n}, {n,} or {n,m}");
                }
                i += close + 1;
            }
            b'A'..=b'Z' | b'@' | b'0' | b'1' | b'3' | b'4' | b'5' | b'7' | b'8' => {
                return Err(NEVER_FOLDED);
            }
            _ => i += 1,
        }
    }
    if class { Err("unclosed class") } else { Ok(()) }
}
