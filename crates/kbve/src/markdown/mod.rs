//! Server-side markdown renderer for forum / user-generated content.
//!
//! Pipeline:
//! 1. Parse CommonMark + GFM via pulldown-cmark.
//! 2. Strip every `Event::Html` / `Event::InlineHtml` — raw HTML passthrough
//!    is the biggest XSS source in markdown; we disallow it entirely.
//! 3. Extract mentions (`@username`) and hashtags (`#slug`) during the parse,
//!    skipping content inside code blocks and code spans.
//! 4. Render the filtered event stream to HTML.
//! 5. Sanitize the rendered HTML through ammonia with a tight allowlist:
//!    only commonmark-relevant tags, http/https/mailto URL schemes,
//!    `rel="ugc nofollow noopener noreferrer"` on every link: what a member
//!    writes passes no link equity.
//! 6. Image hosts are validated against the supplied allowlist — any `<img>`
//!    whose host is not approved gets dropped.
//!
//! Storage pattern: persist raw markdown, render + sanitize on read. Cache
//! output in app layer keyed by `(content_id, revision_count, SANITIZER_VERSION)`
//! so re-renders pick up sanitizer policy tightening.

use ammonia::{Builder, UrlRelative};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, TextMergeStream, html};
use std::collections::HashSet;
use url::Url;

/// Bump whenever the allowlist, option set, or any rendering behavior
/// changes. Used as part of the cache key so callers invalidate on upgrade.
pub const SANITIZER_VERSION: u32 = 3;

/// Context passed into `render`. Holds policy knobs (image host allowlist,
/// mention/hashtag extraction on/off) that the caller picks per-surface.
pub struct RenderCtx<'a> {
    /// Host suffixes allowed on `<img>` elements. Empty allowlist blocks
    /// ALL external images; supply `&["kbve.com", "supabase.co", …]` to
    /// permit specific CDNs. Relative paths (no host) always pass.
    pub allowed_image_hosts: &'a [&'a str],
    /// Extract `@username` / `#hashtag` tokens during parse.
    pub extract_mentions: bool,
    pub extract_hashtags: bool,
}

#[derive(Clone, Copy)]
pub struct HashtagLinks<'a> {
    /// The slug is appended to this, e.g. `/forum/tag/`.
    pub base: &'a str,
    /// Only these slugs are linked; `None` links every hashtag.
    pub known: Option<&'a HashSet<String>>,
}

impl HashtagLinks<'_> {
    fn links(&self, slug: &str) -> bool {
        self.known.is_none_or(|known| known.contains(slug))
    }
}

impl<'a> Default for RenderCtx<'a> {
    fn default() -> Self {
        Self {
            allowed_image_hosts: &[],
            extract_mentions: true,
            extract_hashtags: true,
        }
    }
}

/// Output of a render pass.
#[derive(Debug, Clone, Default)]
pub struct Rendered {
    pub html: String,
    pub mentions: Vec<String>,
    pub hashtags: Vec<String>,
}

/// Render user-supplied markdown to sanitized HTML.
///
/// Safe to hand directly to a browser via `innerHTML` / `set:html` — the
/// ammonia allowlist blocks every tag/attribute/URL scheme that can execute
/// script.
pub fn render(raw: &str, ctx: &RenderCtx<'_>) -> Rendered {
    render_with_hashtag_links(raw, ctx, None)
}

/// Render with optional hashtag links, keeping existing render contexts compatible.
pub fn render_with_hashtag_links(
    raw: &str,
    ctx: &RenderCtx<'_>,
    hashtag_links: Option<HashtagLinks<'_>>,
) -> Rendered {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_SMART_PUNCTUATION);
    // Do NOT enable raw-HTML passthrough — pulldown-cmark still emits
    // Event::Html for inline HTML in the source, which we filter out below.

    // Merged, so a token's start is judged by the character really before it.
    let parser = TextMergeStream::new(Parser::new_ext(raw, opts));

    let mut mentions: Vec<String> = Vec::new();
    let mut hashtags: Vec<String> = Vec::new();
    let mut in_code = 0u32;
    // A link cannot hold a link, and an image's text is its alt.
    let mut in_link = 0u32;

    let mut filtered: Vec<Event> = Vec::new();
    for event in parser {
        match event {
            Event::Html(_) | Event::InlineHtml(_) => continue,
            Event::Start(Tag::CodeBlock(_)) => in_code += 1,
            Event::End(TagEnd::CodeBlock) => in_code = in_code.saturating_sub(1),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => in_link += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => in_link = in_link.saturating_sub(1),
            Event::Text(ref text) if in_code == 0 => {
                if ctx.extract_mentions {
                    scan_mentions(text, &mut mentions);
                }
                if ctx.extract_hashtags {
                    scan_hashtags(text, &mut hashtags);
                }
                if let Some(links) = hashtag_links
                    && in_link == 0
                {
                    push_hashtag_links(text, links, &mut filtered);
                    continue;
                }
            }
            _ => {}
        }
        filtered.push(event);
    }

    let mut raw_html = String::with_capacity(raw.len() * 2);
    html::push_html(&mut raw_html, filtered.into_iter());

    let html = sanitize(&raw_html, ctx);

    dedup_in_place(&mut mentions);
    dedup_in_place(&mut hashtags);

    Rendered {
        html,
        mentions,
        hashtags,
    }
}

fn dedup_in_place(v: &mut Vec<String>) {
    let mut seen = HashSet::new();
    v.retain(|item| seen.insert(item.clone()));
}

/// Extract `@username` tokens. Username shape: alphanumeric + underscore,
/// starts with a letter, 3–24 chars (matches `kbve.profile.UserProfile.username`).
fn scan_mentions(text: &str, out: &mut Vec<String>) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            // Must be at start or preceded by non-word char.
            let at_boundary =
                i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            if at_boundary {
                let start = i + 1;
                if start < bytes.len() && bytes[start].is_ascii_alphabetic() {
                    let mut end = start + 1;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                    {
                        end += 1;
                    }
                    let len = end - start;
                    if (3..=24).contains(&len) {
                        // SAFETY: we only advanced over ASCII bytes.
                        out.push(text[start..end].to_ascii_lowercase());
                        i = end;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
}

/// Extract `#tag-slug` tokens. Slug shape: lowercase alphanumeric + hyphen,
/// starts with alphanumeric, 1–50 chars (matches `forum.tags.slug`).
fn scan_hashtags(text: &str, out: &mut Vec<String>) {
    out.extend(
        hashtag_spans(text)
            .into_iter()
            .map(|(hash, end)| text[hash + 1..end].to_ascii_lowercase()),
    );
}

/// `text` with its linkable hashtags as anchors. The markup is built here from
/// a slug's ASCII letters, digits and hyphens, and is sanitized with the rest.
fn push_hashtag_links(text: &str, links: HashtagLinks<'_>, out: &mut Vec<Event<'_>>) {
    let mut from = 0;
    for (hash, end) in hashtag_spans(text) {
        let slug = text[hash + 1..end].to_ascii_lowercase();
        if !links.links(&slug) {
            continue;
        }
        if from < hash {
            out.push(Event::Text(CowStr::from(text[from..hash].to_string())));
        }
        out.push(Event::InlineHtml(CowStr::from(format!(
            r#"<a href="{}{slug}" data-hashtag="{slug}">{}</a>"#,
            links.base,
            &text[hash..end],
        ))));
        from = end;
    }
    if from < text.len() {
        out.push(Event::Text(CowStr::from(text[from..].to_string())));
    }
}

/// The byte range of each hashtag, from its `#` to its end.
fn hashtag_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let at_boundary =
                i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            if at_boundary {
                let start = i + 1;
                if start < bytes.len() && bytes[start].is_ascii_alphanumeric() {
                    let mut end = start + 1;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-')
                    {
                        end += 1;
                    }
                    let len = end - start;
                    if (1..=50).contains(&len) {
                        out.push((i, end));
                        i = end;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Apply ammonia allowlist to the rendered HTML.
fn sanitize(html_in: &str, ctx: &RenderCtx<'_>) -> String {
    let mut schemes: HashSet<&str> = HashSet::new();
    schemes.insert("http");
    schemes.insert("https");
    schemes.insert("mailto");

    let allowed_hosts: Vec<String> = ctx
        .allowed_image_hosts
        .iter()
        .map(|s| s.to_string())
        .collect();

    let mut builder = Builder::default();
    builder
        .url_schemes(schemes)
        .url_relative(UrlRelative::PassThrough)
        .link_rel(Some("ugc nofollow noopener noreferrer"))
        .add_generic_attributes([
            "data-mention",
            "data-hashtag",
            "data-user-id",
            "data-tag-id",
        ])
        .add_tag_attributes("a", ["target"])
        .add_tag_attributes("img", ["alt", "title", "width", "height", "loading"])
        .add_tag_attributes("code", ["class"])
        .add_tag_attributes("span", ["class"])
        .attribute_filter(
            move |element, attribute, value| match (element, attribute) {
                ("img", "src") => {
                    if is_image_host_allowed(value, &allowed_hosts) {
                        Some(value.into())
                    } else {
                        None
                    }
                }
                _ => Some(value.into()),
            },
        );

    builder.clean(html_in).to_string()
}

/// Host a relative `src` resolves to, so it is told apart the way a browser would.
const RELATIVE_HOST: &str = "relative.invalid";

fn is_image_host_allowed(url_str: &str, allowed: &[String]) -> bool {
    if url_str.trim().is_empty() {
        return false;
    }
    // Resolved the way a browser resolves it: `//host` and `/\host` name a
    // host though they have no `://`.
    let base = Url::parse(&format!("https://{RELATIVE_HOST}/")).expect("a valid base");
    let parsed = match base.join(url_str) {
        Ok(u) => u,
        Err(_) => return false,
    };
    if parsed.scheme() == "https" && parsed.host_str() == Some(RELATIVE_HOST) {
        return true;
    }
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let host = match parsed.host_str() {
        Some(h) => h.to_ascii_lowercase(),
        None => return false,
    };
    if allowed.is_empty() {
        return false; // Empty allowlist = block every external image.
    }
    for suffix in allowed {
        let s = suffix.trim_start_matches('.').to_ascii_lowercase();
        if host == s || host.ends_with(&format!(".{s}")) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_ctx() -> RenderCtx<'static> {
        RenderCtx::default()
    }

    #[test]
    fn basic_markdown_renders() {
        let out = render("# hello\n\nworld", &default_ctx());
        assert!(out.html.contains("<h1>hello</h1>"));
        assert!(out.html.contains("<p>world</p>"));
    }

    #[test]
    fn strips_raw_script_tag() {
        let out = render("<script>alert(1)</script>", &default_ctx());
        assert!(!out.html.contains("<script"));
        assert!(!out.html.contains("alert"));
    }

    #[test]
    fn strips_inline_html_event_handlers() {
        let out = render("<div onclick=\"pwn()\">x</div>", &default_ctx());
        assert!(!out.html.contains("onclick"));
        assert!(!out.html.contains("<div"));
    }

    #[test]
    fn blocks_javascript_href() {
        let out = render("[click](javascript:alert(1))", &default_ctx());
        assert!(!out.html.contains("javascript"));
    }

    #[test]
    fn blocks_data_uri_image() {
        let out = render(
            "![x](data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==)",
            &default_ctx(),
        );
        assert!(!out.html.contains("data:"));
    }

    #[test]
    fn a_member_link_is_ugc_and_nofollow() {
        let out = render("[link](https://kbve.com)", &default_ctx());
        assert!(out.html.contains("https://kbve.com"));
        assert!(
            out.html
                .contains("rel=\"ugc nofollow noopener noreferrer\"")
        );
    }

    #[test]
    fn restricts_image_to_allowed_hosts() {
        let ctx = RenderCtx {
            allowed_image_hosts: &["kbve.com"],
            ..RenderCtx::default()
        };
        let ok = render("![logo](https://cdn.kbve.com/logo.png)", &ctx);
        assert!(ok.html.contains("<img"));
        assert!(ok.html.contains("cdn.kbve.com"));
        let blocked = render("![evil](https://evil.example/x.gif)", &ctx);
        assert!(!blocked.html.contains("evil.example"));
    }

    #[test]
    fn relative_image_paths_always_allowed() {
        let ctx = RenderCtx::default();
        let out = render("![local](/images/hero.png)", &ctx);
        assert!(out.html.contains("/images/hero.png"));
    }

    #[test]
    fn a_protocol_relative_or_scripted_image_is_not_relative() {
        let ctx = RenderCtx::default();
        for src in [
            "//evil.example/x.gif",
            "/\\evil.example/x.gif",
            "\\\\evil.example/x.gif",
            "javascript:alert(1)",
        ] {
            let out = render(&format!("![x]({src})"), &ctx);
            let base = Url::parse(&format!("https://{RELATIVE_HOST}/")).unwrap();
            for kept in out.html.split("src=\"").skip(1) {
                let kept = kept.split('"').next().unwrap();
                let lands = base.join(kept).unwrap();
                assert_eq!(lands.host_str(), Some(RELATIVE_HOST), "{src} -> {kept}");
                assert_eq!(lands.scheme(), "https", "{src} -> {kept}");
            }
        }
        let out = render("![x](images/hero.png)", &ctx);
        assert!(out.html.contains("images/hero.png"));
    }

    #[test]
    fn extracts_mentions_once() {
        let out = render("hi @alice and @bob and @alice", &default_ctx());
        assert_eq!(out.mentions, vec!["alice".to_string(), "bob".to_string()]);
    }

    #[test]
    fn ignores_mentions_in_code_blocks() {
        let out = render("```\n@alice\n```\n\n@bob", &default_ctx());
        assert_eq!(out.mentions, vec!["bob".to_string()]);
    }

    #[test]
    fn extracts_hashtags() {
        let out = render("check out #gamedev and #rust-lang", &default_ctx());
        assert_eq!(
            out.hashtags,
            vec!["gamedev".to_string(), "rust-lang".to_string()]
        );
    }

    fn linked(raw: &str, known: Option<&HashSet<String>>) -> String {
        render_with_hashtag_links(
            raw,
            &RenderCtx::default(),
            Some(HashtagLinks {
                base: "/forum/tag/",
                known,
            }),
        )
        .html
    }

    #[test]
    fn hashtags_are_text_unless_links_are_asked_for() {
        let out = render("see #rust", &default_ctx());
        assert_eq!(out.html, "<p>see #rust</p>\n");
    }

    #[test]
    fn hashtags_link_to_their_tag() {
        let html = linked("see #Rust, then #two-words.", None);
        assert!(html.contains(r#"href="/forum/tag/rust""#), "{html}");
        assert!(html.contains(">#Rust</a>, then "), "{html}");
        assert!(html.contains(r#"href="/forum/tag/two-words""#), "{html}");
        assert!(html.contains(">#two-words</a>.</p>"), "{html}");
    }

    #[test]
    fn only_known_hashtags_link() {
        let known = HashSet::from(["rust".to_string()]);
        let html = linked("#rust and #nope", Some(&known));
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
        assert!(html.contains("and #nope</p>"), "{html}");
    }

    #[test]
    fn forum_context_extracts_the_same_tokens_with_or_without_tag_links() {
        // Keep the three-field literal used by Axum's forum_render_ctx.
        let ctx = RenderCtx {
            allowed_image_hosts: &[],
            extract_mentions: true,
            extract_hashtags: true,
        };
        let raw = "@Alice #Unknown then #Rust and #rust";
        let plain = render(raw, &ctx);
        assert_eq!(plain.mentions, ["alice"]);
        assert_eq!(plain.hashtags, ["unknown", "rust"]);
        assert!(!plain.html.contains("<a "));

        let known = HashSet::from(["rust".to_string()]);
        let linked = render_with_hashtag_links(
            raw,
            &ctx,
            Some(HashtagLinks {
                base: "/forum/tag/",
                known: Some(&known),
            }),
        );
        assert_eq!(linked.mentions, plain.mentions);
        assert_eq!(linked.hashtags, plain.hashtags);
        assert!(linked.html.contains("@Alice #Unknown then "));
        assert_eq!(linked.html.matches(r#"href="/forum/tag/rust""#).count(), 2);
        assert!(linked.html.contains(">#Rust</a> and "));
        assert!(linked.html.contains(">#rust</a>"));
    }

    #[test]
    fn hashtags_in_code_links_and_alt_text_stay_text() {
        for raw in [
            "`#rust`",
            "```\n#rust\n```",
            "![#rust](/a.png)",
            "a#rust and a_#rust",
        ] {
            assert!(!linked(raw, None).contains("/forum/tag/"), "{raw}");
        }
        let html = linked("[#rust](https://example.com)", None);
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
        assert!(html.contains("https://example.com"), "{html}");
    }

    #[test]
    fn a_hashtag_link_cannot_carry_markup() {
        let html = linked(
            "#a\"onmouseover=x <b>#b</b> #c<script>alert(1)</script>",
            None,
        );
        assert!(!html.contains("onmouseover=x\""), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(html.contains(r#"href="/forum/tag/a""#), "{html}");
    }

    #[test]
    fn mentions_require_alpha_start() {
        let out = render("email foo@bar.com is not a mention", &default_ctx());
        assert!(out.mentions.is_empty());
    }

    #[test]
    fn blocks_style_and_form_tags() {
        let out = render(
            "<style>body{display:none}</style><form><input></form>",
            &default_ctx(),
        );
        assert!(!out.html.contains("<style"));
        assert!(!out.html.contains("<form"));
        assert!(!out.html.contains("<input"));
    }

    #[test]
    fn preserves_code_block_fences_and_content() {
        let out = render(
            "```rust\nfn main() { println!(\"hi\"); }\n```",
            &default_ctx(),
        );
        assert!(out.html.contains("<pre>"));
        assert!(out.html.contains("<code"));
        assert!(out.html.contains("fn main()"));
    }

    #[test]
    fn task_list_checkboxes_stripped_but_text_preserved() {
        // ammonia's default allowlist drops `<input>` — the right call for
        // user-generated content (prevents form-injection). Task-list checkbox
        // markers are discarded; the list text around them survives.
        let out = render("- [x] done\n- [ ] todo", &default_ctx());
        assert!(!out.html.contains("<input"));
        assert!(out.html.contains("done"));
        assert!(out.html.contains("todo"));
    }

    #[test]
    fn tables_supported() {
        let out = render("| a | b |\n|---|---|\n| 1 | 2 |", &default_ctx());
        assert!(out.html.contains("<table>"));
        assert!(out.html.contains("<thead>"));
    }

    #[test]
    fn long_mention_rejected() {
        let out = render(
            "@a-very-long-username-that-exceeds-twenty-four-chars",
            &default_ctx(),
        );
        // `@a` starts alpha but full slug length is 3-24 chars of [A-Za-z0-9_].
        // The above uses hyphens which don't match the mention grammar, so
        // parser stops at "a" (1 char, below 3 min).
        assert!(out.mentions.is_empty());
    }

    #[test]
    fn image_allowed_host_matches_subdomain() {
        let ctx = RenderCtx {
            allowed_image_hosts: &["kbve.com"],
            ..RenderCtx::default()
        };
        let out = render("![x](https://deep.cdn.kbve.com/x.png)", &ctx);
        assert!(out.html.contains("deep.cdn.kbve.com"));
    }

    #[test]
    fn image_scheme_must_be_http_or_https() {
        let ctx = RenderCtx {
            allowed_image_hosts: &["kbve.com"],
            ..RenderCtx::default()
        };
        let out = render("![x](ftp://kbve.com/x.png)", &ctx);
        assert!(!out.html.contains("ftp:"));
    }
}
