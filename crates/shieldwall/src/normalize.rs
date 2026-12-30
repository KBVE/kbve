//! Normalisation v1: the form text and WORD/SUBSTRING patterns are compared in,
//! as `FirewallMatchKind` describes it. Every output char keeps the byte range
//! of the original it came from, so a match can be masked in the original.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, is_combining_mark};

/// `FirewallSnapshot.normalization` this crate applies.
pub const NORMALIZATION: u32 = 1;

const NO_TOKEN: u32 = u32::MAX;

/// One word of `words`: where it sits there and in the original text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub words: Range<usize>,
    pub source: Range<usize>,
}

#[derive(Clone, Copy, Debug)]
struct Origin {
    at: u32,
    source_start: u32,
    source_end: u32,
    token: u32,
}

/// A folded char before its word is known: `alt` is what it becomes in a
/// Latin word, digits swapped and lookalikes folded.
struct Pending {
    c: char,
    alt: char,
    source_start: u32,
    source_end: u32,
}

#[derive(Debug, Default)]
pub struct Normalized {
    /// Punctuation kept; what REGEX rules run on.
    pub folded: String,
    /// Each run of non-alphanumerics one space, trimmed; WORD rules.
    pub words: String,
    /// `words` with no space inside a run of one-letter words (`f u c k`);
    /// SUBSTRING rules, which so never span two ordinary words.
    pub joined: String,
    pub tokens: Vec<Token>,
    folded_at: Vec<Origin>,
    joined_at: Vec<(u32, u32)>,
}

impl Normalized {
    pub fn token_text(&self, i: usize) -> &str {
        &self.words[self.tokens[i].words.clone()]
    }

    /// Tokens touched by a byte range of `words`.
    pub fn tokens_in_words(&self, r: Range<usize>) -> Range<usize> {
        let first = self.tokens.partition_point(|t| t.words.end <= r.start);
        let end = self.tokens.partition_point(|t| t.words.start < r.end);
        first..end.max(first)
    }

    /// Tokens touched by a byte range of `joined`.
    pub fn tokens_in_joined(&self, r: Range<usize>) -> Range<usize> {
        let first = self
            .joined_at
            .partition_point(|&(at, _)| (at as usize) < r.start);
        let end = self
            .joined_at
            .partition_point(|&(at, _)| (at as usize) < r.end);
        match (
            self.joined_at[first..end].first(),
            self.joined_at[first..end].last(),
        ) {
            (Some(&(_, a)), Some(&(_, b))) => a as usize..b as usize + 1,
            _ => 0..0,
        }
    }

    /// Tokens touched by a byte range of `folded`, and the original bytes it covers.
    pub fn in_folded(&self, r: Range<usize>) -> (Range<usize>, Range<usize>) {
        let first = self
            .folded_at
            .partition_point(|o| (o.at as usize) < r.start);
        let end = self.folded_at.partition_point(|o| (o.at as usize) < r.end);
        let hit = &self.folded_at[first..end];
        let (Some(a), Some(b)) = (hit.first(), hit.last()) else {
            return (0..0, 0..0);
        };
        let token = |o: &Origin| (o.token != NO_TOKEN).then_some(o.token as usize);
        let tokens = match (hit.iter().find_map(token), hit.iter().rev().find_map(token)) {
            (Some(first), Some(last)) => first..last + 1,
            _ => 0..0,
        };
        (tokens, a.source_start as usize..b.source_end as usize)
    }
}

/// Text past `u32::MAX` bytes is cut there.
pub fn normalize(text: &str) -> Normalized {
    let text = &text[..floor_char_boundary(text, u32::MAX as usize)];
    let mut pending = Vec::with_capacity(text.len());
    let mut start = 0;
    for (i, c) in text.char_indices().skip(1) {
        if canonical_combining_class(c) == 0 {
            fold_segment(&mut pending, text, start..i);
            start = i;
        }
    }
    if start < text.len() {
        fold_segment(&mut pending, text, start..text.len());
    }
    assemble(&pending, text.len())
}

fn floor_char_boundary(s: &str, at: usize) -> usize {
    if at >= s.len() {
        return s.len();
    }
    (0..=at).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0)
}

fn fold_segment(out: &mut Vec<Pending>, text: &str, source: Range<usize>) {
    for c in text[source.clone()].nfkc() {
        if is_invisible(c) {
            continue;
        }
        let upper = upper_lookalike(c);
        let capital = (upper != c).then(|| upper.to_ascii_lowercase());
        for lower in c.to_lowercase() {
            for d in std::iter::once(lower).nfd() {
                if is_combining_mark(d) || is_invisible(d) {
                    continue;
                }
                let f = swap_symbol(latin_variant(d));
                let alt = capital.unwrap_or_else(|| other_script(swap_digit(f)));
                out.push(Pending {
                    c: f,
                    alt,
                    source_start: source.start as u32,
                    source_end: source.end as u32,
                });
            }
        }
    }
}
fn assemble(pending: &[Pending], len: usize) -> Normalized {
    let mut n = Normalized {
        folded: String::with_capacity(len),
        words: String::with_capacity(len),
        joined: String::with_capacity(len),
        folded_at: Vec::with_capacity(pending.len()),
        joined_at: Vec::with_capacity(pending.len()),
        tokens: Vec::new(),
    };
    let mut i = 0;
    while i < pending.len() {
        if !pending[i].c.is_alphanumeric() {
            push_folded(&mut n, &pending[i], pending[i].c, NO_TOKEN);
            i += 1;
            continue;
        }
        let end = i + pending[i..]
            .iter()
            .position(|p| !p.c.is_alphanumeric())
            .unwrap_or(pending.len() - i);
        let run = &pending[i..end];
        let latin = run.iter().any(|p| p.c.is_ascii_lowercase())
            || (run.iter().any(|p| swap_digit(p.c) != p.c)
                && run.iter().any(|p| p.c.is_alphabetic()));
        if !n.words.is_empty() {
            n.words.push(' ');
        }
        let t = n.tokens.len() as u32;
        n.tokens.push(Token {
            words: n.words.len()..n.words.len(),
            source: run[0].source_start as usize..run[run.len() - 1].source_end as usize,
        });
        for p in run {
            let c = if latin { p.alt } else { p.c };
            push_folded(&mut n, p, c, t);
            n.words.push(c);
        }
        n.tokens[t as usize].words.end = n.words.len();
        i = end;
    }
    join(&mut n);
    n
}

fn join(n: &mut Normalized) {
    let mut single_before = false;
    for (t, tok) in n.tokens.iter().enumerate() {
        let text = &n.words[tok.words.clone()];
        let single = text.chars().nth(1).is_none();
        if !n.joined.is_empty() && !(single && single_before) {
            n.joined.push(' ');
        }
        for c in text.chars() {
            n.joined_at.push((n.joined.len() as u32, t as u32));
            n.joined.push(c);
        }
        single_before = single;
    }
}

fn push_folded(n: &mut Normalized, p: &Pending, c: char, token: u32) {
    n.folded_at.push(Origin {
        at: n.folded.len() as u32,
        source_start: p.source_start,
        source_end: p.source_end,
        token,
    });
    n.folded.push(c);
}

/// Zero-width and format characters that render as nothing.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}' | '\u{FFA0}' | '\u{E0000}'..='\u{E007F}')
}

/// Capitals of other scripts drawn like a Latin capital, so `ВАD` reads `bad`;
/// folded like [`other_script`].
fn upper_lookalike(c: char) -> char {
    match c {
        'А' | 'Α' => 'A',
        'В' | 'Β' => 'B',
        'С' | 'Ϲ' => 'C',
        'Е' | 'Ε' => 'E',
        'Н' | 'Η' => 'H',
        'І' | 'Ι' | 'Ӏ' => 'I',
        'Ј' => 'J',
        'К' | 'Κ' => 'K',
        'М' | 'Μ' => 'M',
        'Ν' => 'N',
        'О' | 'Ο' => 'O',
        'Р' | 'Ρ' => 'P',
        'Ѕ' => 'S',
        'Т' | 'Τ' => 'T',
        'Х' | 'Χ' => 'X',
        'У' | 'Υ' | 'Ү' => 'Y',
        'Ζ' => 'Z',
        _ => c,
    }
}

/// Latin letters written another way, folded wherever they stand.
fn latin_variant(c: char) -> char {
    match c {
        'ɑ' | 'ᴀ' => 'a',
        'ʙ' => 'b',
        'ᴄ' => 'c',
        'ᴅ' | 'đ' => 'd',
        'ᴇ' => 'e',
        'ɡ' | 'ɢ' => 'g',
        'ʜ' | 'ħ' => 'h',
        'ı' | 'ɩ' | 'ɪ' => 'i',
        'ȷ' | 'ᴊ' => 'j',
        'ᴋ' => 'k',
        'ʟ' | 'ł' => 'l',
        'ᴍ' => 'm',
        'ɴ' => 'n',
        'ᴏ' | 'ø' => 'o',
        'ᴘ' => 'p',
        'ʀ' => 'r',
        'ꜱ' => 's',
        'ᴛ' => 't',
        'ᴜ' => 'u',
        'ᴠ' => 'v',
        'ᴡ' => 'w',
        'ʏ' => 'y',
        'ᴢ' => 'z',
        // Per-char lowercase gives σ; a whole-string one gives ς at a word's end.
        'ς' => 'σ',
        _ => c,
    }
}

/// Lowercase letters of other scripts drawn like a Latin one; folded only in
/// a word that already holds a Latin letter, so Russian or Greek stays itself.
fn other_script(c: char) -> char {
    match c {
        'а' | 'α' => 'a',
        'в' | 'β' | 'ь' => 'b',
        'с' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'ε' => 'e',
        'һ' | 'н' => 'h',
        'і' | 'ι' => 'i',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'ӏ' => 'l',
        'м' => 'm',
        'η' => 'n',
        'о' | 'ο' => 'o',
        'р' | 'ρ' => 'p',
        'ԛ' => 'q',
        'ѕ' => 's',
        'т' | 'τ' => 't',
        'υ' => 'u',
        'ν' => 'v',
        'ԝ' | 'ω' => 'w',
        'х' | 'χ' => 'x',
        'у' | 'γ' | 'ү' => 'y',
        _ => c,
    }
}

/// Symbols written for a letter (`$hit`), folded wherever they stand.
fn swap_symbol(c: char) -> char {
    match c {
        '@' => 'a',
        '$' => 's',
        _ => c,
    }
}

/// Digits written for a letter (`sh1t`), folded only in a Latin word, so a
/// number stays a number.
fn swap_digit(c: char) -> char {
    match c {
        '0' => 'o',
        '1' => 'i',
        '3' => 'e',
        '4' => 'a',
        '5' => 's',
        '7' => 't',
        '8' => 'b',
        _ => c,
    }
}
