//! The HTML fragments the forum pages are assembled from. Everything here is
//! pure, so the markup can be tested without a database.

use std::collections::{HashMap, HashSet};

use crate::forum::{CommentRow, FeedRow, RecentThread, SpaceRow, TagRow};
use crate::templates::{ForumCommentPartial, ForumFeedItemPartial, render_partial};

/// Empty until avatars or Supabase storage are wired, so a post's images are
/// stripped rather than hotlinked.
const FORUM_IMG_HOSTS: &[&str] = &[];

pub const FEED_BODY_EXCERPT_CHARS: usize = 280;
/// The page's fixed size, and the JSON feed's ceiling: each row costs the
/// JSON feed an avatar and a tags lookup.
pub const FEED_PAGE_SIZE: i32 = 25;
pub const META_DESCRIPTION_CHARS: usize = 200;

/// Shown for an author uuid with no username: a post from before usernames
/// were required, or a deleted account.
const FORUM_DELETED_USER: &str = "deleted-user";

pub fn forum_render_ctx() -> kbve::markdown::RenderCtx<'static> {
    kbve::markdown::RenderCtx {
        allowed_image_hosts: FORUM_IMG_HOSTS,
        extract_mentions: true,
        extract_hashtags: true,
        hashtag_links: None,
    }
}

/// A thread page's own rendering: hashtags that have a tag page link to it.
/// `None` links them all, for a draft whose tags do not exist yet.
pub fn forum_thread_ctx(known: Option<&HashSet<String>>) -> kbve::markdown::RenderCtx<'_> {
    kbve::markdown::RenderCtx {
        hashtag_links: Some(kbve::markdown::HashtagLinks {
            base: "/forum/tag/",
            known,
        }),
        ..forum_render_ctx()
    }
}

/// A cursor is `<timestamp+offset>|<id>`; left raw in an href, the `+` comes
/// back from the query string as a space.
pub fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn resolve_username(map: &HashMap<String, String>, uuid: &str) -> String {
    map.get(uuid)
        .cloned()
        .unwrap_or_else(|| FORUM_DELETED_USER.to_string())
}

/// Stands in for a face.
fn first_letter(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

/// Plain text, so a heading and the paragraph under it read as one line and
/// the cut can never land inside a tag. An entity the cut splits is dropped.
pub fn excerpt_html(rendered: &str, limit: usize) -> String {
    let text = plain_excerpt(rendered, limit + 1);
    if text.chars().count() <= limit {
        return text;
    }
    let cut: String = text.chars().take(limit).collect();
    let cut = match (cut.rfind('&'), cut.rfind(';')) {
        (Some(amp), semi) if semi.is_none_or(|semi| semi < amp) => &cut[..amp],
        _ => &cut[..],
    };
    format!("{}…", cut.trim_end())
}

/// Strips tags and collapses whitespace. The markup is the sanitizer's output,
/// so every `<` opens a tag.
/// Enough markdown to fill an excerpt with room for link and image syntax.
const EXCERPT_SOURCE_BYTES: usize = 2048;

/// A feed shows 280 characters of a body that may be 20,000; rendering and
/// sanitizing all of it to keep the first few lines was most of a feed
/// page's CPU. The cut may leave a construct open, which only affects the
/// tail an excerpt drops anyway.
pub fn excerpt_source(body: &str) -> &str {
    if body.len() <= EXCERPT_SOURCE_BYTES {
        return body;
    }
    let mut end = EXCERPT_SOURCE_BYTES;
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    &body[..end]
}

pub fn plain_excerpt(html: &str, limit: usize) -> String {
    let mut out = String::with_capacity(html.len().min(limit + 16));
    let mut tag_start = None;
    let mut last_was_space = true;
    let mut count = 0;
    for (i, ch) in html.char_indices() {
        let is_space = match ch {
            '<' => {
                tag_start = Some(i + 1);
                continue;
            }
            '>' => match tag_start.take() {
                Some(start) if breaks_text(&html[start..i]) => true,
                _ => continue,
            },
            _ if tag_start.is_some() => continue,
            c => c.is_whitespace(),
        };
        if is_space {
            if !last_was_space {
                out.push(' ');
                count += 1;
                last_was_space = true;
            }
        } else {
            out.push(ch);
            count += 1;
            last_was_space = false;
        }
        if count >= limit {
            break;
        }
    }
    out.trim().to_string()
}

/// A heading and the paragraph after it are two runs of text, though the
/// markup between them holds no whitespace.
fn breaks_text(tag: &str) -> bool {
    let name = tag
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()
        .unwrap_or("");
    matches!(
        name,
        "p" | "br"
            | "li"
            | "ul"
            | "ol"
            | "blockquote"
            | "pre"
            | "div"
            | "hr"
            | "tr"
            | "td"
            | "th"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

/// `2025-01-02T03:04:05.678+00:00` -> `Jan 2, 2025`. The page's script turns
/// it relative from the `datetime` beside it; this is what a reader without
/// script, or a crawler, sees.
pub fn humanize_ts(ts: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let year = ts
        .get(0..4)
        .filter(|y| y.bytes().all(|b| b.is_ascii_digit()));
    let month = ts.get(5..7).and_then(|m| m.parse::<usize>().ok());
    let day = ts.get(8..10).and_then(|d| d.parse::<u32>().ok());
    match (year, month, day) {
        (Some(year), Some(month @ 1..=12), Some(day)) => {
            format!("{} {day}, {year}", MONTHS[month - 1])
        }
        _ => ts.to_string(),
    }
}

pub fn humanize_opt(ts: Option<&str>) -> String {
    ts.map(humanize_ts).unwrap_or_default()
}

/// The id finds the thread; the slug is only for the reader.
pub fn thread_path(id: &str, slug: Option<&str>) -> String {
    match slug {
        Some(slug) => format!("{id}/{slug}"),
        None => id.to_string(),
    }
}

/// Anything unrecognised is `hot`, the default sort.
pub fn normalize_sort(sort: Option<&str>) -> &str {
    sort.filter(|s| matches!(*s, "hot" | "new" | "top" | "bump"))
        .unwrap_or("hot")
}

pub fn sort_label(sort: &str) -> &'static str {
    match sort {
        "new" => "New",
        "top" => "Top",
        "bump" => "Bump",
        _ => "Hot",
    }
}

pub fn build_feed_items_html(
    rows: &[FeedRow],
    spaces_by_id: &HashMap<String, SpaceRow>,
    usernames_by_id: &HashMap<String, String>,
    avatars_by_id: &HashMap<String, String>,
) -> String {
    if rows.is_empty() {
        return r#"<p class="forum-feed__empty">No threads here yet.</p>"#.to_string();
    }
    let mut out = String::with_capacity(rows.len() * 512);
    let ctx = forum_render_ctx();
    for row in rows {
        let rendered = kbve::markdown::render(excerpt_source(&row.body), &ctx);
        let (space_slug, space_name) = match spaces_by_id.get(&row.space_id) {
            Some(s) => (s.slug.clone(), s.name.clone()),
            None => (row.space_id.clone(), row.space_id.clone()),
        };
        let author_username = resolve_username(usernames_by_id, &row.author_id);
        let partial = ForumFeedItemPartial {
            id: row.id.clone(),
            thread_path: thread_path(&row.id, row.slug.as_deref()),
            title: row.title.clone(),
            space_slug,
            space_name,
            author_avatar_url: avatars_by_id
                .get(&row.author_id)
                .cloned()
                .unwrap_or_default(),
            author_letter: first_letter(&author_username),
            author_username,
            created_at_human: humanize_ts(&row.created_at),
            created_at_iso: row.created_at.clone(),
            last_activity_human: humanize_opt(row.last_activity_at.as_deref()),
            last_activity_iso: row.last_activity_at.clone().unwrap_or_default(),
            comment_count: row.comment_count,
            pinned: row.pinned,
            body_excerpt_html: excerpt_html(&rendered.html, FEED_BODY_EXCERPT_CHARS),
        };
        out.push_str(&render_partial(&partial, "forum/feed/_item"));
    }
    out
}

pub fn build_comments_html(
    rows: &[CommentRow],
    usernames_by_id: &HashMap<String, String>,
    avatars_by_id: &HashMap<String, String>,
    known_tags: &HashSet<String>,
) -> String {
    let mut out = String::with_capacity(rows.len() * 512);
    let ctx = forum_thread_ctx(Some(known_tags));
    for row in rows {
        let rendered = kbve::markdown::render(&row.body, &ctx);
        let partial = ForumCommentPartial {
            id: row.id.clone(),
            depth: row.depth,
            author_id: row.author_id.clone(),
            author_username: resolve_username(usernames_by_id, &row.author_id),
            author_avatar_url: avatars_by_id
                .get(&row.author_id)
                .cloned()
                .unwrap_or_default(),
            created_at_human: humanize_ts(&row.created_at),
            created_at_iso: row.created_at.clone(),
            body_raw: row.body.clone(),
            body_html: rendered.html,
        };
        out.push_str(&render_partial(&partial, "forum/thread/_comment"));
    }
    out
}

/// `None` under `hot` for a row from before the feed returned its hot rank.
pub fn next_cursor(rows: &[FeedRow], sort: &str) -> Option<String> {
    let last = rows.last()?;
    let key = match sort {
        "new" => last.created_at.clone(),
        "bump" => last.last_activity_at.clone().unwrap_or_default(),
        "top" => last.score.to_string(),
        _ => last.hot_rank?.to_string(),
    };
    Some(format!("{}|{}", key, last.id))
}

pub fn newer_replies_html(thread_path: &str, next: Option<&str>) -> String {
    let Some(next) = next else {
        return String::new();
    };
    format!(
        r#"<a class="forum-pagination__next" rel="next" href="/forum/t/{path}?after={next}">Newer replies</a>"#,
        path = html_escape(thread_path),
        next = url_encode_component(next),
    )
}

pub fn pagination_html(cursor: Option<&str>, sort: &str, space_path: &str) -> String {
    let Some(cursor) = cursor else {
        return String::new();
    };
    format!(
        r#"<a class="forum-pagination__next" href="{base}?sort={sort}&amp;cursor={cursor}">Older threads</a>"#,
        base = html_escape(space_path),
        sort = url_encode_component(sort),
        cursor = url_encode_component(cursor),
    )
}

const RECENT_SPACES: usize = 6;

/// The spaces something last happened in, each with the thread it happened
/// in. `threads` is newest first; one in a space that is not active is passed
/// over.
pub fn recent_spaces<'a>(
    threads: &'a [RecentThread],
    spaces: &'a [SpaceRow],
) -> Vec<(&'a SpaceRow, &'a RecentThread)> {
    let mut seen = HashSet::new();
    threads
        .iter()
        .filter(|t| seen.insert(t.space_id.as_str()))
        .filter_map(|t| Some((spaces.iter().find(|s| s.id == t.space_id)?, t)))
        .take(RECENT_SPACES)
        .collect()
}

pub fn build_recent_html(recent: &[(&SpaceRow, &RecentThread)]) -> String {
    if recent.is_empty() {
        return r#"<li class="fo-recent__none">Nothing posted yet.</li>"#.to_string();
    }
    recent
        .iter()
        .map(|(space, thread)| {
            let at = thread.last_activity_at.as_deref().unwrap_or(&thread.created_at);
            format!(
                r#"<li class="fo-recent__item"><a class="fo-recent__space" href="/forum/s/{}">{}</a><a class="fo-recent__thread" href="/forum/t/{}">{}</a><time class="fo-recent__when" datetime="{}">{}</time></li>"#,
                space.slug,
                html_escape(&space.name),
                thread_path(&thread.id, thread.slug.as_deref()),
                html_escape(&thread.title),
                html_escape(at),
                humanize_ts(at),
            )
        })
        .collect()
}

pub fn build_tag_cards_html(rows: &[TagRow]) -> String {
    if rows.is_empty() {
        return r#"<p class="forum-tag-card__empty">No tags yet — use <code>#hashtag</code> in a thread to create one.</p>"#.to_string();
    }
    let mut out = String::with_capacity(rows.len() * 96);
    for row in rows {
        out.push_str(&format!(
            r#"<a class="forum-tag-card" href="/forum/tag/{slug}"><span class="forum-tag-card__slug">#{name}</span><span class="forum-tag-card__count">{count}</span></a>"#,
            slug = row.slug,
            name = html_escape(&row.name),
            count = row.thread_count,
        ));
    }
    out
}

pub fn build_tag_chips_html(rows: &[TagRow]) -> String {
    let mut out = String::with_capacity(rows.len() * 64);
    for row in rows {
        out.push_str(&format!(
            r#"<a class="forum-tag-chip" href="/forum/tag/{slug}">#{name}</a>"#,
            slug = row.slug,
            name = html_escape(&row.name),
        ));
    }
    out
}

/// The spaces a thread is listed in beyond its home, as links.
pub fn build_listed_in_html(spaces: &[SpaceRow]) -> String {
    let mut out = String::with_capacity(spaces.len() * 64);
    for space in spaces {
        out.push_str(&format!(
            r#"<a class="forum-listed-in" href="/forum/s/{slug}">{name}</a>"#,
            slug = space.slug,
            name = html_escape(&space.name),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_row(id: &str, slug: Option<&str>) -> FeedRow {
        FeedRow {
            id: id.into(),
            title: "Hello <world>".into(),
            body: "**bold** text #rust".into(),
            author_id: "u1".into(),
            space_id: "s1".into(),
            thread_type: "discussion".into(),
            status: "active".into(),
            comment_count: 2,
            view_count: 0,
            score: 7,
            upvote_count: 7,
            downvote_count: 0,
            last_activity_at: Some("2025-01-03T00:00:00+00:00".into()),
            created_at: "2025-01-02T03:04:05.678+00:00".into(),
            nsfw: false,
            pinned: false,
            slug: slug.map(str::to_string),
            hot_rank: None,
            listed: false,
        }
    }

    fn tag(slug: &str, name: &str, count: i64) -> TagRow {
        TagRow {
            id: 1,
            slug: slug.into(),
            name: name.into(),
            description: None,
            thread_count: count,
        }
    }

    fn space(slug: &str, name: &str) -> SpaceRow {
        SpaceRow {
            id: format!("id-{slug}"),
            slug: slug.into(),
            name: name.into(),
            description: None,
            status: "active".into(),
            allowed_types: Vec::new(),
            post_policy: "open".into(),
            thread_count: 2,
        }
    }

    #[test]
    fn a_hot_feed_pages_once_its_rank_comes_back() {
        let mut row = feed_row("T1", None);
        assert_eq!(next_cursor(std::slice::from_ref(&row), "hot"), None);
        row.hot_rank = Some(1.25);
        assert_eq!(next_cursor(&[row], "hot").as_deref(), Some("1.25|T1"));
    }

    #[test]
    fn a_cursor_survives_a_query_string() {
        assert_eq!(
            url_encode_component("2025-01-02T03:04:05+00:00|abc"),
            "2025-01-02T03%3A04%3A05%2B00%3A00%7Cabc"
        );
        assert_eq!(url_encode_component("a-b_c.d~"), "a-b_c.d~");
        assert_eq!(url_encode_component("é"), "%C3%A9");
    }

    #[test]
    fn html_escape_covers_attribute_quotes() {
        assert_eq!(
            html_escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn an_unknown_author_is_a_deleted_user() {
        let map = HashMap::from([("u1".to_string(), "holy".to_string())]);
        assert_eq!(resolve_username(&map, "u1"), "holy");
        assert_eq!(resolve_username(&map, "u2"), "deleted-user");
    }

    #[test]
    fn excerpts_cut_at_the_limit() {
        assert_eq!(excerpt_html("short", 10), "short");
        assert_eq!(excerpt_html("ééééé", 3), "ééé…");
        assert_eq!(
            excerpt_html(
                "<h1>Live!</h1><p>The <a href=\"/x\">forum</a> is open</p>",
                100
            ),
            "Live! The forum is open"
        );
        assert_eq!(excerpt_html("<p>a b &amp; c</p>", 6), "a b…");
        assert_eq!(
            plain_excerpt("<p>Hello   <b>big</b>\n world</p>", 100),
            "Hello big world"
        );
        assert_eq!(plain_excerpt("<p>abcdef</p>", 3), "abc");
    }

    #[test]
    fn an_excerpt_renders_only_the_head_of_a_long_body() {
        let body = format!("{}{}", "é".repeat(1500), "tail");
        let cut = excerpt_source(&body);
        assert!(cut.len() <= EXCERPT_SOURCE_BYTES && cut.len() > EXCERPT_SOURCE_BYTES - 4);
        assert!(!cut.contains("tail"));
        assert_eq!(excerpt_source("short"), "short");
    }

    #[test]
    fn timestamps_read_as_a_date() {
        assert_eq!(humanize_ts("2025-01-02T03:04:05.678+00:00"), "Jan 2, 2025");
        assert_eq!(humanize_ts("2026-12-31T23:59:59Z"), "Dec 31, 2026");
        assert_eq!(humanize_ts("not a date"), "not a date");
        assert_eq!(humanize_opt(None), "");
    }

    #[test]
    fn a_thread_path_leads_with_its_id() {
        assert_eq!(thread_path("01JB", Some("hello")), "01JB/hello");
        assert_eq!(thread_path("01JB", None), "01JB");
    }

    #[test]
    fn an_unknown_sort_is_hot() {
        assert_eq!(normalize_sort(Some("new")), "new");
        assert_eq!(normalize_sort(Some("random")), "hot");
        assert_eq!(normalize_sort(None), "hot");
        assert_eq!(sort_label("bump"), "Bump");
        assert_eq!(sort_label("whatever"), "Hot");
    }

    #[test]
    fn pagination_keys_on_the_sort() {
        let rows = vec![feed_row("t1", None)];
        assert_eq!(
            pagination_html(next_cursor(&[], "new").as_deref(), "new", "/forum/"),
            ""
        );
        assert_eq!(
            pagination_html(next_cursor(&rows, "hot").as_deref(), "hot", "/forum/"),
            ""
        );
        assert_eq!(
            pagination_html(next_cursor(&rows, "top").as_deref(), "top", "/forum/s/x"),
            r#"<a class="forum-pagination__next" href="/forum/s/x?sort=top&amp;cursor=7%7Ct1">Older threads</a>"#
        );
        assert!(
            pagination_html(next_cursor(&rows, "new").as_deref(), "new", "/forum/")
                .contains("cursor=2025-01-02T03%3A04%3A05.678%2B00%3A00%7Ct1")
        );
        assert!(
            pagination_html(next_cursor(&rows, "bump").as_deref(), "bump", "/forum/")
                .contains("cursor=2025-01-03T00%3A00%3A00%2B00%3A00%7Ct1")
        );
    }

    #[test]
    fn each_recent_space_is_shown_once_by_its_newest_thread() {
        let thread = |id: &str, space: &str| RecentThread {
            id: id.into(),
            slug: None,
            title: format!("<{id}>"),
            space_id: space.into(),
            created_at: "2025-01-01T00:00:00+00:00".into(),
            last_activity_at: None,
        };
        let spaces: Vec<SpaceRow> = (0..9)
            .map(|i| space(&format!("s{i}"), &format!("Space & {i}")))
            .collect();
        let threads: Vec<RecentThread> = ["closed", "id-s3", "id-s3", "id-s1"]
            .iter()
            .enumerate()
            .map(|(i, s)| thread(&format!("T{i}"), s))
            .collect();
        let recent = recent_spaces(&threads, &spaces);
        assert_eq!(
            recent
                .iter()
                .map(|(s, t)| (s.slug.as_str(), t.id.as_str()))
                .collect::<Vec<_>>(),
            [("s3", "T1"), ("s1", "T3")]
        );
        let html = build_recent_html(&recent);
        assert!(html.contains("&lt;T1&gt;") && html.contains("Space &amp; 3"));
        assert!(html.contains(r#"datetime="2025-01-01T00:00:00+00:00">Jan 1, 2025"#));

        let busy: Vec<RecentThread> = (0..9)
            .map(|i| thread(&format!("B{i}"), &format!("id-s{i}")))
            .collect();
        assert_eq!(recent_spaces(&busy, &spaces).len(), RECENT_SPACES);
        assert!(build_recent_html(&[]).contains("Nothing posted yet"));
    }

    #[test]
    fn a_row_shows_its_authors_face_or_letter() {
        let spaces = HashMap::from([("s1".to_string(), space("games", "Games"))]);
        let names = HashMap::from([("u1".to_string(), "alice".to_string())]);
        let row = feed_row("T1", None);
        let html =
            build_feed_items_html(std::slice::from_ref(&row), &spaces, &names, &HashMap::new());
        assert!(html.contains(r#"<span class="fo-face" aria-hidden="true">A</span>@alice"#));
        let faces = HashMap::from([("u1".to_string(), "https://x.test/a\"b.png".to_string())]);
        let html = build_feed_items_html(&[row], &spaces, &names, &faces);
        assert!(html.contains(r#"<img class="fo-face" src="https://x.test/a"#));
        assert!(!html.contains(r#"a"b.png"#), "escaped");
    }

    #[test]
    fn a_row_says_when_it_was_last_answered_only_once_it_was() {
        let spaces = HashMap::from([("s1".to_string(), space("games", "Games"))]);
        let mut row = feed_row("T1", None);
        row.comment_count = 1;
        row.last_activity_at = Some("2025-01-03T00:00:00+00:00".into());
        let html = build_feed_items_html(
            std::slice::from_ref(&row),
            &spaces,
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(html.contains(">reply</span>"));
        assert!(html.contains(r#"latest <time datetime="2025-01-03T00:00:00+00:00">"#));
        assert!(html.contains(r#"href="/forum/s/games">Games</a>"#));
        row.comment_count = 0;
        let html = build_feed_items_html(&[row], &spaces, &HashMap::new(), &HashMap::new());
        assert!(html.contains(">replies</span>"));
        assert!(!html.contains("latest <time"));
        assert!(
            build_feed_items_html(&[], &spaces, &HashMap::new(), &HashMap::new())
                .contains("No threads here yet")
        );
    }

    #[test]
    fn tag_markup_escapes_names() {
        assert!(build_tag_cards_html(&[]).contains("No tags yet"));
        assert_eq!(
            build_tag_cards_html(&[tag("rust", "R<u>st", 3)]),
            r#"<a class="forum-tag-card" href="/forum/tag/rust"><span class="forum-tag-card__slug">#R&lt;u&gt;st</span><span class="forum-tag-card__count">3</span></a>"#
        );
        assert_eq!(build_tag_chips_html(&[]), "");
        assert_eq!(
            build_tag_chips_html(&[tag("rust", "Rust", 0)]),
            r##"<a class="forum-tag-chip" href="/forum/tag/rust">#Rust</a>"##
        );
    }

    #[test]
    fn feed_items_render_markdown_and_fall_back_on_ids() {
        let rows = vec![feed_row("t1", None), feed_row("t2", Some("hello"))];
        let html = build_feed_items_html(&rows, &HashMap::new(), &HashMap::new(), &HashMap::new());
        assert!(html.contains(r#"href="/forum/t/t1""#));
        assert!(html.contains(r#"href="/forum/t/t2/hello""#));
        assert!(html.contains("s/s1"));
        assert!(html.contains("@deleted-user"));
        assert!(html.contains("Hello &lt;world&gt;") || html.contains("Hello &#60;world&#62;"));
        assert!(html.contains("bold") && !html.contains("<strong>"));
    }

    #[test]
    fn comments_carry_raw_and_rendered_bodies() {
        let row = CommentRow {
            id: "c1".into(),
            thread_id: "t1".into(),
            parent_comment_id: None,
            author_id: "u1".into(),
            body: "*hi*".into(),
            depth: 1,
            score: 2,
            status: "active".into(),
            created_at: "2025-01-02T03:04:05Z".into(),
        };
        let users = HashMap::from([("u1".to_string(), "holy".to_string())]);
        let avatars = HashMap::from([("u1".to_string(), "https://a/x.png".to_string())]);
        let html = build_comments_html(&[row], &users, &avatars, &HashSet::new());
        assert!(html.contains(r#"data-comment-id="c1""#));
        assert!(html.contains("@holy"));
        assert!(html.contains("https://a/x.png"));
        assert!(html.contains("<em>hi</em>"));
        assert!(html.contains("*hi*"));
    }

    #[test]
    fn the_deepest_reply_offers_no_reply_button() {
        let row = |id: &str, depth: i32| CommentRow {
            id: id.into(),
            thread_id: "t1".into(),
            parent_comment_id: None,
            author_id: "u1".into(),
            body: "a & b < c".into(),
            depth,
            score: 0,
            status: "active".into(),
            created_at: "2025-01-02T03:04:05Z".into(),
        };
        let users = HashMap::from([("u1".to_string(), "holy".to_string())]);
        let none = HashMap::new();
        let known = HashSet::new();
        let shallow = build_comments_html(&[row("c1", 4)], &users, &none, &known);
        let deepest = build_comments_html(&[row("c2", 5)], &users, &none, &known);
        assert!(shallow.contains(r#"data-action="reply""#), "{shallow}");
        assert!(!deepest.contains(r#"data-action="reply""#), "{deepest}");
        assert!(shallow.contains(r#"data-author="holy""#), "{shallow}");
        assert!(
            shallow.contains("a &#38; b &#60; c") || shallow.contains("a &amp; b &lt; c"),
            "{shallow}"
        );
    }

    #[test]
    fn a_reply_links_only_hashtags_that_have_a_tag_page() {
        let row = CommentRow {
            id: "c1".into(),
            thread_id: "t1".into(),
            parent_comment_id: None,
            author_id: "u1".into(),
            body: "#rust and #madeup".into(),
            depth: 0,
            score: 0,
            status: "active".into(),
            created_at: "2025-01-02T03:04:05Z".into(),
        };
        let known = HashSet::from(["rust".to_string()]);
        let html = build_comments_html(&[row], &HashMap::new(), &HashMap::new(), &known);
        assert!(html.contains(r#"href="/forum/tag/rust""#), "{html}");
        assert!(!html.contains("/forum/tag/madeup"), "{html}");
    }
}
