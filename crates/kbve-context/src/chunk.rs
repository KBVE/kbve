//! Splits output into chunks of at most [`MAX_CHUNK`] bytes along Markdown sections.

use std::borrow::Cow;

pub const MAX_CHUNK: usize = 4096;

/// Least room for a split code block's lines once refenced; below it the block is split bare.
const MIN_CODE_BUDGET: usize = 32;

/// Bound on the heading each chunk copies, so a huge heading is not multiplied per chunk.
pub const MAX_TITLE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The heading of the section the chunk came from; empty before the first one.
    pub title: String,
    pub body: String,
}

enum Block<'a> {
    Heading(&'a str),
    Code {
        open: &'a str,
        close: String,
        lines: Vec<&'a str>,
    },
    Text(Vec<&'a str>),
}

impl Block<'_> {
    fn len(&self) -> usize {
        match self {
            Block::Heading(l) => l.len(),
            Block::Code { open, close, lines } => {
                open.len()
                    + lines.iter().map(|l| l.len()).sum::<usize>()
                    + self.gap().len()
                    + close.len()
            }
            Block::Text(lines) => lines.iter().map(|l| l.len()).sum(),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Block::Heading(l) => out.push_str(l),
            Block::Code { open, close, lines } => {
                out.push_str(open);
                lines.iter().for_each(|l| out.push_str(l));
                out.push_str(self.gap());
                out.push_str(close);
            }
            Block::Text(lines) => lines.iter().for_each(|l| out.push_str(l)),
        }
    }

    /// A newline before the closing fence when the code ends without one at eof.
    fn gap(&self) -> &'static str {
        match self {
            Block::Code { open, lines, .. } if !lines.last().unwrap_or(open).ends_with('\n') => {
                "\n"
            }
            _ => "",
        }
    }
}

/// The line past at most three spaces of indent, the most a fence or heading may have.
fn unindent(line: &str) -> Option<&str> {
    let n = line.bytes().take(4).take_while(|b| *b == b' ').count();
    (n <= 3).then(|| &line[n..])
}

fn fence(line: &str) -> Option<&str> {
    let t = unindent(line)?;
    let c = t.bytes().next().filter(|c| *c == b'`' || *c == b'~')?;
    let n = t.bytes().take_while(|x| *x == c).count();
    let info_ok = c == b'~' || !t[n..].contains('`');
    (n >= 3 && info_ok).then(|| &t[..n])
}

fn closes(line: &str, open: &str) -> bool {
    let Some(t) = unindent(line) else {
        return false;
    };
    let t = t.trim_end();
    t.len() >= open.len() && t.bytes().all(|x| x == open.as_bytes()[0])
}

fn heading(line: &str) -> Option<String> {
    let t = unindent(line)?;
    let n = t.chars().take_while(|c| *c == '#').count();
    let rest = &t[n..];
    ((1..=6).contains(&n) && (rest.is_empty() || rest.starts_with([' ', '\t', '\n', '\r']))).then(
        || {
            let r = rest.trim();
            let s = r.trim_end_matches('#');
            if s.is_empty() || s.ends_with([' ', '\t']) {
                s.trim_end().to_string()
            } else {
                r.to_string()
            }
        },
    )
}

fn with_newline(line: &str) -> String {
    if line.ends_with('\n') {
        line.to_string()
    } else {
        format!("{line}\n")
    }
}

fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut out = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        if let Some(open) = fence(line) {
            if !para.is_empty() {
                out.push(Block::Text(std::mem::take(&mut para)));
            }
            let mut body = Vec::new();
            let mut close = format!("{open}\n");
            for l in lines.by_ref() {
                if closes(l, open) {
                    close = l.to_string();
                    break;
                }
                body.push(l);
            }
            out.push(Block::Code {
                open: line,
                close,
                lines: body,
            });
        } else if heading(line).is_some() {
            if !para.is_empty() {
                out.push(Block::Text(std::mem::take(&mut para)));
            }
            out.push(Block::Heading(line));
        } else {
            para.push(line);
            if line.trim().is_empty() {
                out.push(Block::Text(std::mem::take(&mut para)));
            }
        }
    }
    if !para.is_empty() {
        out.push(Block::Text(para));
    }
    out
}

const INDENT: &str = "    ";

/// Cuts `s` into pieces of at most `max` bytes on char boundaries, or one char where
/// `max` is smaller. A piece may start a line of its chunk, so none may read as a fence:
/// a cut avoids leaving a fence char first, a fence-like head is cut in its run, and a
/// piece that still starts like a fence is indented four spaces.
fn cut(s: &str, max: usize) -> Vec<Cow<'_, str>> {
    let mut out = Vec::new();
    let mut rest = s;
    let mut first = true;
    while !rest.is_empty() {
        let indent = !first && max > INDENT.len() && fenceish(rest);
        let room = if indent { max - INDENT.len() } else { max };
        let mut at = rest.len();
        if at > room {
            at = prev_boundary(rest, room);
            let mut safe = at;
            while safe > 0 && fenceish(&rest[safe..]) {
                safe = prev_boundary(rest, safe - 1);
            }
            if safe > 0 {
                at = safe;
            }
            if !indent && fence(&rest[..at]).is_some() {
                at = rest.len() - rest.trim_start_matches(' ').len() + 2;
            }
            if at == 0 {
                at = rest.chars().next().map_or(rest.len(), char::len_utf8);
            }
        }
        let (head, tail) = rest.split_at(at);
        out.push(if indent {
            Cow::Owned(format!("{INDENT}{head}"))
        } else {
            Cow::Borrowed(head)
        });
        rest = tail;
        first = false;
    }
    out
}

fn prev_boundary(s: &str, mut at: usize) -> usize {
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn fenceish(s: &str) -> bool {
    unindent(s).is_some_and(|t| t.starts_with(['`', '~']))
}

/// Packs whole lines into pieces of at most `budget` bytes, cutting only a line
/// that alone is longer; the parts of a cut line are never packed together again.
fn pack_lines<'a>(lines: impl IntoIterator<Item = &'a str>, budget: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in lines {
        for (i, part) in cut(line, budget).into_iter().enumerate() {
            if !cur.is_empty() && (i > 0 || cur.len() + part.len() > budget) {
                out.push(std::mem::take(&mut cur));
            }
            cur.push_str(&part);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split(block: &Block<'_>, max: usize) -> Vec<String> {
    match block {
        Block::Code { open, close, lines } => {
            let open = with_newline(open);
            let Some(budget) = max
                .checked_sub(open.len() + close.len() + 1)
                .filter(|b| *b >= MIN_CODE_BUDGET)
            else {
                let all = std::iter::once(open.as_str())
                    .chain(lines.iter().copied())
                    .chain([block.gap(), close.as_str()]);
                return pack_lines(all, max);
            };
            pack_lines(lines.iter().copied(), budget)
                .into_iter()
                .map(|p| {
                    let nl = if p.ends_with('\n') { "" } else { "\n" };
                    format!("{open}{p}{nl}{close}")
                })
                .collect()
        }
        Block::Text(lines) => pack_lines(lines.iter().copied(), max),
        Block::Heading(l) => pack_lines([*l], max),
    }
}

fn emit(title: &str, body: &mut String, out: &mut Vec<Chunk>) {
    let text = body.trim_end();
    if !text.trim().is_empty() {
        out.push(Chunk {
            title: title.to_string(),
            body: text.to_string(),
        });
    }
    body.clear();
}

pub fn chunk(text: &str) -> Vec<Chunk> {
    chunk_with(text, MAX_CHUNK)
}

/// Chunks of at most `max` bytes, or one char where `max` is smaller. A section, and
/// within it a code block, stays in one chunk when it fits; a code block that does
/// not is split on lines and each part fenced again, if the fences leave room.
pub fn chunk_with(text: &str, max: usize) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut title = String::new();
    let mut cur = String::new();
    for block in blocks(text) {
        if let Block::Heading(line) = block {
            emit(&title, &mut cur, &mut out);
            title = crate::journal::clip(&heading(line).unwrap_or_default(), MAX_TITLE);
        }
        if block.len() > max {
            emit(&title, &mut cur, &mut out);
            for mut piece in split(&block, max) {
                emit(&title, &mut piece, &mut out);
            }
            continue;
        }
        if cur.len() + block.len() > max {
            emit(&title, &mut cur, &mut out);
        }
        block.write(&mut cur);
    }
    emit(&title, &mut cur, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_sections_are_their_own_chunks() {
        let text = "intro line\n\n# One\nfirst\n\n## Two\nsecond\n";
        let got = chunk(text);
        assert_eq!(
            got,
            vec![
                Chunk {
                    title: "".into(),
                    body: "intro line".into()
                },
                Chunk {
                    title: "One".into(),
                    body: "# One\nfirst".into()
                },
                Chunk {
                    title: "Two".into(),
                    body: "## Two\nsecond".into()
                },
            ]
        );
    }

    #[test]
    fn no_chunk_exceeds_the_cap() {
        let mut text = String::new();
        for i in 0..400 {
            text.push_str(&format!("## Section {i}\n"));
            text.push_str(&"word ".repeat(i % 37 * 9));
            text.push_str("\n\n```rust\n");
            text.push_str(&"let x = 1;\n".repeat(i % 50 * 3));
            text.push_str("```\n\n");
        }
        text.push_str(&"x".repeat(MAX_CHUNK * 3));
        text.push_str(&"é".repeat(MAX_CHUNK));
        let got = chunk(&text);
        assert!(got.len() > 400);
        assert!(got.iter().all(|c| c.body.len() <= MAX_CHUNK));
    }

    #[test]
    fn a_code_block_that_fits_is_never_split() {
        let code = format!("```sh\n{}```\n", "echo hello world\n".repeat(20));
        let text = format!("# Run\n{}\n{code}\ntail\n", "prose line\n".repeat(30));
        let got = chunk_with(&text, 512);
        let holder: Vec<_> = got.iter().filter(|c| c.body.contains("echo")).collect();
        assert_eq!(holder.len(), 1, "{got:#?}");
        assert!(holder[0].body.contains(code.trim_end()));
        assert!(got.iter().all(|c| c.title == "Run"));
    }

    #[test]
    fn a_big_code_block_splits_on_lines_and_stays_fenced() {
        let text = format!("~~~~\n{}~~~~\n", "0123456789\n".repeat(100));
        let got = chunk_with(&text, 200);
        assert!(got.len() > 1);
        for c in &got {
            assert!(c.body.len() <= 200);
            assert!(c.body.starts_with("~~~~\n") && c.body.ends_with("\n~~~~"));
            assert!(c.body.lines().all(|l| l == "~~~~" || l == "0123456789"));
        }
    }

    #[test]
    fn a_heading_inside_a_fence_is_code_not_a_section() {
        let text = "# Real\n```\n# not a heading\n```\n";
        let got = chunk(text);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "Real");
        assert_eq!(heading("#hashtag"), None);
        assert_eq!(heading("### Deep ###\n").as_deref(), Some("Deep"));
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end() {
        let got = chunk("```\nlet a = 1;\n# x\n");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "");
    }

    #[test]
    fn blank_output_has_no_chunks() {
        assert!(chunk("").is_empty());
        assert!(chunk("\n\n   \n").is_empty());
    }

    #[test]
    fn a_cut_code_line_still_closes_its_fence_on_its_own_line() {
        let text = format!("```\n{}\n```\n", "x".repeat(5000));
        let got = chunk(&text);
        assert!(got.len() > 1);
        for c in &got {
            assert!(c.body.len() <= MAX_CHUNK);
            assert!(c.body.starts_with("```\n"), "{}", &c.body[..8]);
            assert!(c.body.ends_with("\n```"), "{}", &c.body[c.body.len() - 8..]);
        }
    }

    #[test]
    fn a_small_max_is_kept() {
        let got = chunk_with(&"x".repeat(50), 32);
        assert!(got.iter().all(|c| c.body.len() <= 32));
        assert_eq!(got.iter().map(|c| c.body.len()).sum::<usize>(), 50);
        assert!(chunk_with("éé", 1).iter().all(|c| c.body == "é"));
    }

    #[test]
    fn closing_hashes_need_a_space_before_them() {
        assert_eq!(chunk("# C#\nnotes\n")[0].title, "C#");
        assert_eq!(chunk("# Title ##\nnotes\n")[0].title, "Title");
        assert_eq!(chunk("## ###\nnotes\n")[0].title, "");
    }

    #[test]
    fn a_long_heading_is_clipped_in_every_chunk() {
        let text = format!("# {}\n{}", "x".repeat(100_000), "y\n".repeat(5000));
        let got = chunk(&text);
        assert!(got.len() > 2);
        assert!(got.iter().all(|c| c.title.len() <= MAX_TITLE));
    }

    #[test]
    fn an_unclosed_fence_at_eof_closes_on_its_own_line() {
        assert_eq!(
            chunk("```rust\nlet x = 1;")[0].body,
            "```rust\nlet x = 1;\n```"
        );
        assert_eq!(chunk("```")[0].body, "```\n```");
    }

    #[test]
    fn an_indented_hash_is_not_a_heading() {
        let got = chunk("# Example\n\n    first\n    # comment\n    last\n");
        assert_eq!(got.len(), 1, "{got:#?}");
        assert_eq!(got[0].title, "Example");
        assert_eq!(heading("   # three").as_deref(), Some("three"));
        assert_eq!(heading("\t# tab"), None);
        assert_eq!(fence("    ```"), None);
        assert_eq!(fence("```js`"), None);
        assert_eq!(fence("~~~ a`b"), Some("~~~"));
        assert!(!closes("    ```", "```"));
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn random_text(rng: &mut Rng) -> String {
        const TOKENS: &[&str] = &[
            "# Head",
            "## Sub ##",
            "   # three",
            "    # four",
            "\t# tab",
            "```",
            "```rust",
            "````",
            "~~~",
            "~~~~ info",
            "`inline`",
            "text",
            "word word",
            "é",
            "",
            " ",
            "#",
        ];
        let mut text = String::new();
        for _ in 0..rng.below(40) {
            for _ in 0..=rng.below(3) {
                match rng.below(8) {
                    0 => text.push_str(&"x".repeat(rng.below(600))),
                    1 => {
                        text.push_str(&"y".repeat(rng.below(300)));
                        text.push_str(TOKENS[rng.below(TOKENS.len())]);
                    }
                    _ => text.push_str(TOKENS[rng.below(TOKENS.len())]),
                }
            }
            text.push('\n');
        }
        if rng.below(2) == 0 {
            text.pop();
        }
        text
    }

    /// Every fence opened in `body` is closed on a line of its own.
    fn fences_close(body: &str) -> bool {
        let mut open: Option<&str> = None;
        for line in body.lines() {
            match open {
                Some(o) if closes(line, o) => open = None,
                Some(_) => {}
                None => open = fence(line),
            }
        }
        open.is_none()
    }

    /// `text` without its fence lines, which a split code block repeats.
    fn lines_but_fences(text: &str) -> String {
        text.lines().filter(|l| fence(l).is_none()).collect()
    }

    fn is_subsequence(needle: &str, hay: &str) -> bool {
        let mut hay = hay.chars();
        needle.chars().all(|c| hay.any(|h| h == c))
    }

    /// Checks one case and says whether its fences were held to closing.
    fn round_trips(case: usize, text: &str, max: usize, got: &[Chunk]) -> bool {
        let widest = text
            .lines()
            .filter(|l| fence(l).is_some())
            .map(str::len)
            .max();
        let fenced = widest.is_none_or(|w| 2 * w + MIN_CODE_BUDGET + 2 <= max);
        for c in got {
            assert!(c.body.len() <= max, "case {case}: over {max}");
            assert!(
                !fenced || fences_close(&c.body),
                "case {case}: {text:?}\n{c:#?}"
            );
        }
        let solid = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let joined = solid(&got.iter().map(|c| c.body.as_str()).collect::<String>());
        let input = solid(text);
        assert!(
            is_subsequence(&input, &joined),
            "case {case}: lost input {text:?}"
        );
        let plain = |s: &str| solid(&lines_but_fences(s)).len();
        let bodies = got
            .iter()
            .map(|c| format!("{}\n", c.body))
            .collect::<String>();
        assert!(
            !fenced || plain(text) == plain(&bodies),
            "case {case}: {text:?}"
        );
        fenced
    }

    #[test]
    fn any_input_round_trips() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut checked = 0;
        for case in 0..3000 {
            let text = random_text(&mut rng);
            let max = [MAX_CHUNK, 512, 128, 64][case % 4];
            checked += usize::from(round_trips(case, &text, max, &chunk_with(&text, max)));
        }
        assert!(
            checked > 1500,
            "only {checked} cases kept their fences whole"
        );
    }

    #[test]
    fn long_runs_round_trip_in_linear_time() {
        const RUNS: &[&str] = &[" ", "`", "~", "    `", " `", "x"];
        const FENCES: &[&str] = &["```\n", "~~~~\n", ""];
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        // Measure the chunker alone. Generating inputs and validating every
        // output character can dominate the runtime in debug builds.
        let mut took = std::time::Duration::ZERO;
        for case in 0..48 {
            let mut text = FENCES[rng.below(FENCES.len())].to_string();
            for _ in 0..=rng.below(3) {
                text.push_str(&RUNS[rng.below(RUNS.len())].repeat(1 + rng.below(200_000)));
                text.push_str(["x", "\n", "`x`\n", ""][rng.below(4)]);
            }
            text.push_str(FENCES[rng.below(FENCES.len())]);
            let max = [MAX_CHUNK, 128, 64, 16, 5][case % 5];
            let start = std::time::Instant::now();
            let got = chunk_with(&text, max);
            took += start.elapsed();
            round_trips(case, &text, max, &got);
        }
        assert!(took.as_secs() < 20, "long runs took {took:?}");
    }

    #[test]
    fn a_long_run_of_spaces_is_cut_in_linear_time() {
        let text = format!("{}x", " ".repeat(8 << 20));
        let start = std::time::Instant::now();
        let got = chunk(&text);
        let took = start.elapsed();
        assert_eq!(got.iter().map(|c| c.body.trim()).collect::<String>(), "x");
        assert!(took.as_secs() < 5, "8 MiB of spaces took {took:?}");
    }

    #[test]
    fn the_last_piece_of_a_cut_line_is_not_left_a_fence() {
        let text = format!("```\n    {}\n```\n", "`".repeat(54));
        let got = chunk_with(&text, 64);
        assert!(got.len() > 1, "{got:#?}");
        for c in &got {
            assert!(c.body.len() <= 64, "{c:#?}");
            assert!(fences_close(&c.body), "{c:#?}");
            assert_eq!(c.body.lines().filter(|l| fence(l).is_some()).count(), 2);
        }
        let ticks = |s: &str| s.matches('`').count();
        let inner: usize = got.iter().map(|c| ticks(&c.body) - 6).sum();
        assert_eq!(inner, 54);
    }

    #[test]
    fn a_code_block_that_fits_exactly_at_eof_stays_one_chunk() {
        let text = format!("```\n{}\n```", "x".repeat(4088));
        assert_eq!(text.len(), MAX_CHUNK);
        let got = chunk(&text);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].body, text);
    }
}
