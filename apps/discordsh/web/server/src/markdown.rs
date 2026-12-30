//! The markdown subset listing and review text is written in, as HTML.
//!
//! A port of the site's `src/lib/markdown.tsx`, rule for rule: the page this
//! server writes is the page, and the browser only writes the same markup when
//! this server could not. A rule changed there is a rule changed here.
//!
//! Everything is text its owner typed, so everything is escaped, and only https
//! links become anchors.

const DEPTH: usize = 4;

/// JavaScript's `\s`, which is what the original's patterns test.
fn space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn trim(s: &str) -> &str {
    s.trim_matches(space)
}

/// Escaped for an element's text. Unlike `listing::escape` it keeps line
/// breaks, which a code block is made of.
fn esc(out: &mut String, text: impl IntoIterator<Item = char>) {
    for c in text {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
}

/// `new URL(url).href` for an https URL, and nothing for any other -- nor for
/// one `new URL` would throw on, which the island then prints as text.
///
/// The WHATWG parser, cut to what an https URL needs. A host it would accept
/// only after IDNA or percent-decoding (non-ASCII, `%`) is refused here: no
/// link where the island makes one is a smaller difference than a link where
/// it makes none.
pub fn https_url(url: &str) -> Option<String> {
    let url = url.trim_matches(|c: char| c <= ' ');
    if url.contains(['\t', '\n', '\r']) {
        return None;
    }
    let rest = url
        .get(..6)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https:"))
        .map(|_| url[6..].trim_start_matches(['/', '\\']))?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (user, hostport) = match authority.rfind('@') {
        Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
        None => (None, authority),
    };
    let user = match user {
        Some(user)
            if !user.is_empty()
                && user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&b)) =>
        {
            format!("{user}@")
        }
        Some(_) => return None,
        None => String::new(),
    };
    let (host, port) = if hostport.starts_with('[') {
        let close = hostport.find(']')?;
        let inner = &hostport[1..close];
        if !inner.contains(':')
            || !inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return None;
        }
        (
            hostport[..=close].to_ascii_lowercase(),
            match &hostport[close + 1..] {
                "" => "",
                p => p.strip_prefix(':')?,
            },
        )
    } else {
        let (host, port) = hostport.split_once(':').unwrap_or((hostport, ""));
        (domain(host)?, port)
    };
    let port = match port {
        "" => String::new(),
        p if p.bytes().all(|b| b.is_ascii_digit()) => match p.parse::<u32>().ok()? {
            443 => String::new(),
            n if n <= 65_535 => format!(":{n}"),
            _ => return None,
        },
        _ => return None,
    };

    let (tail, fragment) = tail
        .split_once('#')
        .map_or((tail, None), |(t, f)| (t, Some(f)));
    let (path, query) = tail
        .split_once('?')
        .map_or((tail, None), |(p, q)| (p, Some(q)));
    let mut href = format!("https://{user}{host}{port}{}", path_of(path));
    if let Some(query) = query {
        href.push('?');
        encode_into(&mut href, query, b"\"#<>'");
    }
    if let Some(fragment) = fragment {
        href.push('#');
        encode_into(&mut href, fragment, b"\"<>`");
    }
    Some(href)
}

/// A host as the URL parser leaves it: lowercased, or an IPv4 address when it
/// ends in a number. `None` where the parser fails.
fn domain(host: &str) -> Option<String> {
    const FORBIDDEN: &[u8] = b" #%/:<>?@[\\]^|";
    if host.is_empty()
        || !host.is_ascii()
        || host
            .bytes()
            .any(|b| b < b' ' || b == 0x7f || FORBIDDEN.contains(&b))
    {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let mut labels: Vec<&str> = host.split('.').collect();
    if labels.len() > 1 && labels.last() == Some(&"") {
        labels.pop();
    }
    let last = labels.last()?;
    let numeric = last.bytes().all(|b| b.is_ascii_digit())
        || last
            .strip_prefix("0x")
            .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    if !numeric {
        return Some(host);
    }
    ipv4(&labels)
}

fn ipv4(parts: &[&str]) -> Option<String> {
    if parts.len() > 4 {
        return None;
    }
    let mut numbers = Vec::with_capacity(parts.len());
    for part in parts {
        let (digits, radix) = match part.strip_prefix("0x") {
            Some(hex) => (hex, 16),
            None if part.len() > 1 && part.starts_with('0') => (&part[1..], 8),
            None => (*part, 10),
        };
        if part.is_empty() {
            return None;
        }
        let n = if digits.is_empty() {
            0
        } else {
            u64::from_str_radix(digits, radix).ok()?
        };
        numbers.push(n);
    }
    let (last, rest) = numbers.split_last()?;
    if rest.iter().any(|n| *n > 255) || *last >= 256u64.pow(5 - numbers.len() as u32) {
        return None;
    }
    let address = rest
        .iter()
        .enumerate()
        .fold(*last, |a, (i, n)| a + n * 256u64.pow(3 - i as u32));
    Some(format!(
        "{}.{}.{}.{}",
        address >> 24,
        (address >> 16) & 255,
        (address >> 8) & 255,
        address & 255
    ))
}

/// A path with its dot segments resolved and `\` read as `/`, as `href` has it.
fn path_of(path: &str) -> String {
    let path = path.replace('\\', "/");
    let dot = |s: &str| s == "." || s.eq_ignore_ascii_case("%2e");
    let dots = |s: &str| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            ".." | ".%2e" | "%2e." | "%2e%2e"
        )
    };
    let segments: Vec<&str> = path.strip_prefix('/').unwrap_or(&path).split('/').collect();
    let mut out: Vec<&str> = Vec::new();
    for (i, s) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        if dots(s) {
            out.pop();
        } else if !dot(s) {
            out.push(s);
            continue;
        }
        if last {
            out.push("");
        }
    }
    let mut href = String::new();
    for s in out {
        href.push('/');
        encode_into(&mut href, s, b"\"#<>?`{}^");
    }
    if href.is_empty() {
        href.push('/');
    }
    href
}

/// Percent-encodes what the URL parser would: controls, space, non-ASCII, and
/// the part's own set.
fn encode_into(out: &mut String, part: &str, set: &[u8]) {
    for c in part.chars() {
        if c <= ' ' || c > '~' || (c.is_ascii() && set.contains(&(c as u8))) {
            let mut buf = [0; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
}

fn link(out: &mut String, href: &str) {
    out.push_str("<a href=\"");
    esc(out, href.chars());
    out.push_str("\" target=\"_blank\" rel=\"noopener nofollow ugc\">");
}

/// One inline token at `i`, tried in the original's order: an escape, a code
/// span, a link, a bare URL, bold, then the two italics.
fn token(t: &[char], i: usize, depth: usize, links: bool, out: &mut String) -> Option<usize> {
    let at = |k: usize| t.get(k).copied();
    let n = t.len();
    match t[i] {
        '\\' => {
            let c = at(i + 1).filter(|c| "\\`*_[]()#>-".contains(*c))?;
            esc(out, [c]);
            Some(i + 2)
        }
        '`' => {
            let run = t[i..].iter().take_while(|c| **c == '`').count();
            let start = i + run;
            let close = start + t[start..].iter().position(|c| *c == '`')?;
            if close == start || t[close..].iter().take_while(|c| **c == '`').count() < run {
                return None;
            }
            let code = &t[start..close];
            let trimmed: String = trim(&code.iter().collect::<String>()).to_owned();
            out.push_str("<code>");
            if trimmed.is_empty() {
                esc(out, code.iter().copied());
            } else {
                esc(out, trimmed.chars());
            }
            out.push_str("</code>");
            Some(close + run)
        }
        '[' => {
            let close = i + 1 + t[i + 1..].iter().position(|c| *c == ']' || *c == '\n')?;
            if close == i + 1 || t[close] != ']' || at(close + 1) != Some('(') {
                return None;
            }
            let plain = |mut p: usize| {
                while p < n && !matches!(t[p], '(' | ')') && !space(t[p]) {
                    p += 1;
                }
                p
            };
            let start = close + 2;
            let mut p = plain(start);
            while at(p) == Some('(') {
                let q = plain(p + 1);
                if at(q) != Some(')') {
                    break;
                }
                p = plain(q + 1);
            }
            if at(p) != Some(')') {
                return None;
            }
            let target: String = t[start..p].iter().collect();
            match https_url(&target).filter(|_| links) {
                Some(href) => {
                    link(out, &href);
                    inline(&t[i + 1..close], depth + 1, false, out);
                    out.push_str("</a>");
                }
                None => esc(out, t[i..=p].iter().copied()),
            }
            Some(p + 1)
        }
        'h' => {
            let scheme: String = t[i..n.min(i + 8)].iter().collect();
            if scheme != "https://" {
                return None;
            }
            let mut end = i + 8;
            while end < n && !space(t[end]) && !matches!(t[end], '<' | '>' | '"') {
                end += 1;
            }
            while end > i + 8 && ".,:;!?'\")]".contains(t[end - 1]) {
                end -= 1;
            }
            if end == i + 8 {
                return None;
            }
            let bare: String = t[i..end].iter().collect();
            match https_url(&bare).filter(|_| links) {
                Some(href) => {
                    link(out, &href);
                    esc(out, bare.chars());
                    out.push_str("</a>");
                }
                None => esc(out, bare.chars()),
            }
            Some(end)
        }
        '*' if at(i + 1) == Some('*') && at(i + 2).is_some_and(|c| !space(c)) => (i + 3
            ..n.saturating_sub(1))
            .find(|&e| !space(t[e - 1]) && t[e] == '*' && t[e + 1] == '*')
            .map(|e| {
                out.push_str("<strong>");
                inline(&t[i + 2..e], depth + 1, links, out);
                out.push_str("</strong>");
                e + 2
            })
            .or_else(|| emphasis(t, i, '*', depth, links, out)),
        '*' => emphasis(t, i, '*', depth, links, out),
        '_' if i == 0 || !word(t[i - 1]) => emphasis(t, i, '_', depth, links, out),
        _ => None,
    }
}

fn emphasis(
    t: &[char],
    i: usize,
    mark: char,
    depth: usize,
    links: bool,
    out: &mut String,
) -> Option<usize> {
    let n = t.len();
    let inner = |c: char| !space(c) && (mark == '_' || c != '*');
    if !t.get(i + 1).is_some_and(|c| inner(*c)) {
        return None;
    }
    let e = (i + 2..n).find(|&e| {
        t[e] == mark && inner(t[e - 1]) && (mark == '*' || t.get(e + 1).is_none_or(|c| !word(*c)))
    })?;
    out.push_str("<em>");
    inline(&t[i + 1..e], depth + 1, links, out);
    out.push_str("</em>");
    Some(e + 1)
}

fn inline(t: &[char], depth: usize, links: bool, out: &mut String) {
    if depth >= DEPTH {
        esc(out, t.iter().copied());
        return;
    }
    let mut at = 0;
    let mut i = 0;
    while i < t.len() {
        let mut node = String::new();
        match token(t, i, depth, links, &mut node) {
            Some(end) => {
                esc(out, t[at..i].iter().copied());
                out.push_str(&node);
                at = end;
                i = end;
            }
            None => i += 1,
        }
    }
    esc(out, t[at..].iter().copied());
}

fn inline_str(s: &str, out: &mut String) {
    inline(&s.chars().collect::<Vec<_>>(), 0, true, out);
}

fn lines(rows: &[&str], out: &mut String) {
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push_str("<br>");
        }
        inline_str(row, out);
    }
}

fn indent(line: &str) -> &str {
    line.trim_start_matches(space)
}

fn fence(line: &str) -> bool {
    indent(line).starts_with("```")
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let rest = &line[level..];
    ((1..=3).contains(&level) && rest.starts_with(space) && rest.chars().count() >= 2)
        .then_some((level, trim(rest)))
}

fn bullet(line: &str) -> Option<&str> {
    let rest = indent(line)
        .strip_prefix('-')
        .or_else(|| indent(line).strip_prefix('*'))?;
    rest.starts_with(space).then(|| indent(rest))
}

fn numbered(line: &str) -> Option<(u32, &str)> {
    let line = indent(line);
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=4).contains(&digits) {
        return None;
    }
    let rest = line[digits..]
        .strip_prefix('.')
        .or_else(|| line[digits..].strip_prefix(')'))?;
    if !rest.starts_with(space) {
        return None;
    }
    Some((line[..digits].parse().ok()?, indent(rest)))
}

fn quote(line: &str) -> Option<&str> {
    let rest = indent(line).strip_prefix('>')?;
    let mut chars = rest.chars();
    Some(match chars.next() {
        Some(c) if space(c) => chars.as_str(),
        _ => rest,
    })
}

fn starts_block(line: &str) -> bool {
    fence(line)
        || heading(line).is_some()
        || bullet(line).is_some()
        || numbered(line).is_some()
        || quote(line).is_some()
}

/// The text as the island's `renderMarkdown` would render it.
pub fn to_html(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let src: Vec<&str> = text.split('\n').collect();
    let mut out = String::new();
    let mut i = 0;
    while i < src.len() {
        let line = src[i];
        if trim(line).is_empty() {
            i += 1;
            continue;
        }
        if fence(line) {
            i += 1;
            let start = i;
            while i < src.len() && !fence(src[i]) {
                i += 1;
            }
            out.push_str("<pre><code>");
            esc(&mut out, src[start..i].join("\n").chars());
            out.push_str("</code></pre>");
            i += 1;
            continue;
        }
        if let Some((level, content)) = heading(line) {
            let tag = if level == 3 { "h4" } else { "h3" };
            out.push_str(&format!("<{tag}>"));
            inline_str(content, &mut out);
            out.push_str(&format!("</{tag}>"));
            i += 1;
            continue;
        }
        if bullet(line).is_some() || numbered(line).is_some() {
            let first = numbered(line).filter(|_| bullet(line).is_none());
            match first {
                Some((start, _)) if start != 1 => out.push_str(&format!("<ol start=\"{start}\">")),
                Some(_) => out.push_str("<ol>"),
                None => out.push_str("<ul>"),
            }
            while let Some(body) = src.get(i).and_then(|l| match first {
                Some(_) => numbered(l).map(|(_, t)| t),
                None => bullet(l),
            }) {
                out.push_str("<li>");
                inline_str(body, &mut out);
                out.push_str("</li>");
                i += 1;
            }
            out.push_str(if first.is_some() { "</ol>" } else { "</ul>" });
            continue;
        }
        if quote(line).is_some() {
            let mut rows = Vec::new();
            while let Some(row) = src.get(i).and_then(|l| quote(l)) {
                rows.push(row);
                i += 1;
            }
            out.push_str("<blockquote>");
            lines(&rows, &mut out);
            out.push_str("</blockquote>");
            continue;
        }
        let mut rows = Vec::new();
        while let Some(row) = src
            .get(i)
            .filter(|l| !trim(l).is_empty() && !starts_block(l))
        {
            rows.push(*row);
            i += 1;
        }
        out.push_str("<p>");
        lines(&rows, &mut out);
        out.push_str("</p>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lines_are_one_paragraph_and_html_is_text() {
        assert_eq!(
            to_html("Line one\n<b>not bold</b>\nLine three"),
            "<p>Line one<br>&lt;b&gt;not bold&lt;/b&gt;<br>Line three</p>"
        );
    }

    /// The description the e2e suite renders in the browser, rendered here.
    #[test]
    fn blocks_and_inline_marks_render_as_the_island_does() {
        let text = [
            "## What we do",
            "We watch **every** episode, *together*, and _talk_ about it.",
            "",
            "- Friday watch parties",
            "- A `!schedule` command",
            "",
            "3. Join",
            "4. Say hi",
            "",
            "> Best server ever",
            "",
            "Rules: [our rules](https://anime.example/rules) or https://anime.example/faq.",
            "Not links: [click](javascript:alert(1)) and [plain](http://insecure.example/).",
            "",
            "```",
            "**not bold** in code",
            "```",
        ]
        .join("\n");
        let html = to_html(&text);
        assert!(html.starts_with("<h3>What we do</h3>"));
        assert!(html.contains(
            "<p>We watch <strong>every</strong> episode, <em>together</em>, and <em>talk</em> about it.</p>"
        ));
        assert!(html.contains(
            "<ul><li>Friday watch parties</li><li>A <code>!schedule</code> command</li></ul>"
        ));
        assert!(html.contains("<ol start=\"3\"><li>Join</li><li>Say hi</li></ol>"));
        assert!(html.contains("<blockquote>Best server ever</blockquote>"));
        assert!(html.contains(
            "<a href=\"https://anime.example/rules\" target=\"_blank\" rel=\"noopener nofollow ugc\">our rules</a>"
        ));
        assert!(html.contains(">https://anime.example/faq</a>."));
        assert!(html.contains("[click](javascript:alert(1))"));
        assert!(html.contains("[plain](http://insecure.example/)"));
        assert!(html.ends_with("<pre><code>**not bold** in code</code></pre>"));
    }

    #[test]
    fn marks_need_a_word_on_each_side() {
        assert_eq!(to_html("a * b * c"), "<p>a * b * c</p>");
        assert_eq!(to_html("snake_case_name"), "<p>snake_case_name</p>");
        assert_eq!(to_html("\\*kept\\*"), "<p>*kept*</p>");
        assert_eq!(to_html("#### four"), "<p>#### four</p>");
        assert_eq!(to_html("***a***"), "<p><strong>*a</strong>*</p>");
    }

    #[test]
    fn a_link_cannot_hold_a_link_and_only_https_counts() {
        assert_eq!(
            to_html("[see https://a.example](https://b.example)"),
            "<p><a href=\"https://b.example/\" target=\"_blank\" rel=\"noopener nofollow ugc\">see https://a.example</a></p>"
        );
        assert_eq!(https_url("HTTPS://Ex.COM"), Some("https://ex.com/".into()));
        assert_eq!(
            https_url("https://ex.com?q=1"),
            Some("https://ex.com/?q=1".into())
        );
        assert_eq!(https_url("http://ex.com"), None);
        assert_eq!(https_url("https://"), None);
    }

    /// Where `new URL` throws, the island prints text, so there is no link.
    #[test]
    fn a_url_the_browser_refuses_is_not_a_link() {
        for url in [
            "https://a<b>",
            "https://a|b.example",
            "https://a^b.example",
            "https://a%zz.example",
            "https://ex.com:99999/",
            "https://ex.com:44x/",
            "https://1.2.3.999/",
            "https://1.2.3.4.5/",
            "https://09.1.1.1/",
            "https://[nothost]/",
        ] {
            assert_eq!(https_url(url), None, "{url}");
        }
        assert_eq!(
            to_html("[docs](https://a<b>)"),
            "<p>[docs](https://a&lt;b&gt;)</p>"
        );
    }

    #[test]
    fn a_url_reads_as_its_href() {
        for (url, href) in [
            (
                "https://Ex.COM:0443/a/./b/../c?x y#f g",
                "https://ex.com/a/c?x%20y#f%20g",
            ),
            ("https://ex.com:8080", "https://ex.com:8080/"),
            ("https://ex.com\\a\\b", "https://ex.com/a/b"),
            ("https://ex.com/ü", "https://ex.com/%C3%BC"),
            ("https://ex.com/a/..", "https://ex.com/"),
            ("https://1", "https://0.0.0.1/"),
            ("https://0x7f.1", "https://127.0.0.1/"),
            ("https://[::1]:8080/", "https://[::1]:8080/"),
            ("  https://helper.example  ", "https://helper.example/"),
        ] {
            assert_eq!(https_url(url).as_deref(), Some(href), "{url}");
        }
    }
}
