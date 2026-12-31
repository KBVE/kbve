//! What the forum shows and what it accepts as a name, decided here as well as
//! in Postgres. The RPCs and policies filter already; these hold if one of
//! them regresses, so a draft, a scheduled post or an archived space's thread
//! cannot surface because a query changed.

use crate::forum::{FeedRow, SpaceRow, ThreadRow, looks_like_thread_id};

/// Readable by link: still on the record, if no longer open.
pub const READABLE_THREAD_STATUSES: &[&str] = &["active", "locked", "archived", "sold", "expired"];

pub fn space_is_open(space: &SpaceRow) -> bool {
    space.status == "active"
}

/// A thread page or its JSON: never a draft, a scheduled, pending or removed
/// thread, nor one whose space has closed.
pub fn thread_is_readable(thread: &ThreadRow, space: &SpaceRow) -> bool {
    READABLE_THREAD_STATUSES.contains(&thread.status.as_str()) && space_is_open(space)
}

/// A feed lists live threads only, and no NSFW unless asked for. `space` is
/// `None` when the spaces lookup failed; the row is kept then, since the RPC
/// filtered it and dropping every row would blank the feed.
pub fn feed_row_is_listable(row: &FeedRow, space: Option<&SpaceRow>, include_nsfw: bool) -> bool {
    row.status == "active" && (include_nsfw || !row.nsfw) && space.is_none_or(space_is_open)
}

/// `forum.spaces.slug` and `forum.tags.slug`: `^[a-z0-9][a-z0-9-]*$`, 1 to 50.
pub fn is_name_slug(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=50).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A thread id, or a slug in `forum.threads.slug`'s grammar (up to 300).
pub fn is_thread_ref(s: &str) -> bool {
    if looks_like_thread_id(s) {
        return true;
    }
    let b = s.as_bytes();
    (1..=300).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// What `next_cursor` writes: a timestamp or score, `|`, a thread id. A `+`
/// in the offset may arrive as a space once a query string has decoded it.
pub fn is_feed_cursor(s: &str) -> bool {
    let Some((key, id)) = s.split_once('|') else {
        return false;
    };
    (1..=64).contains(&key.len())
        && key.bytes().all(|c| {
            c.is_ascii_digit() || matches!(c, b'-' | b'+' | b' ' | b':' | b'.' | b'T' | b'Z')
        })
        && (1..=64).contains(&id.len())
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// The author-facing part of a refused write. A `raise exception` in a forum
/// RPC (`P0001`) is written for the author and goes back as it is; anything
/// else -- a constraint name, a type error, a network failure -- stays in the
/// log, and the author gets a plain refusal.
pub fn refusal_reason(error: &str) -> String {
    const GENERIC: &str = "the forum could not save that";
    let body = error
        .rsplit_once("\u{2192} ")
        .map_or(error, |(_, tail)| tail);
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return GENERIC.to_string();
    };
    match (
        v.get("code").and_then(|c| c.as_str()),
        v.get("message").and_then(|m| m.as_str()),
    ) {
        (Some("P0001"), Some(message)) if !message.is_empty() => {
            message.chars().take(300).collect()
        }
        // A unique key: in practice a slug someone already has.
        (Some("23505"), _) => "that already exists".to_string(),
        _ => GENERIC.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(status: &str) -> SpaceRow {
        SpaceRow {
            id: "s".into(),
            slug: "news".into(),
            name: "News".into(),
            description: None,
            status: status.into(),
            allowed_types: Vec::new(),
            post_policy: "open".into(),
            thread_count: 0,
        }
    }

    fn thread(status: &str) -> ThreadRow {
        ThreadRow {
            id: "t".into(),
            slug: None,
            title: "t".into(),
            body: "b".into(),
            author_id: "a".into(),
            space_id: "s".into(),
            thread_type: "discussion".into(),
            status: status.into(),
            locked: false,
            nsfw: false,
            pinned: false,
            comment_count: 0,
            score: 0,
            created_at: String::new(),
            last_activity_at: None,
        }
    }

    fn row(status: &str, nsfw: bool) -> FeedRow {
        FeedRow {
            id: "t".into(),
            title: "t".into(),
            body: "b".into(),
            author_id: "a".into(),
            space_id: "s".into(),
            thread_type: "discussion".into(),
            status: status.into(),
            comment_count: 0,
            view_count: 0,
            score: 0,
            upvote_count: 0,
            downvote_count: 0,
            last_activity_at: None,
            created_at: String::new(),
            nsfw,
            pinned: false,
            slug: None,
            hot_rank: None,
            listed: false,
        }
    }

    #[test]
    fn unpublished_threads_and_closed_spaces_are_not_readable() {
        for status in READABLE_THREAD_STATUSES {
            assert!(
                thread_is_readable(&thread(status), &space("active")),
                "{status}"
            );
        }
        for status in ["draft", "scheduled", "pending", "removed", "anything"] {
            assert!(
                !thread_is_readable(&thread(status), &space("active")),
                "{status}"
            );
        }
        assert!(!thread_is_readable(&thread("active"), &space("archived")));
    }

    #[test]
    fn a_feed_lists_live_safe_threads_in_open_spaces() {
        let open = space("active");
        let closed = space("archived");
        assert!(feed_row_is_listable(
            &row("active", false),
            Some(&open),
            false
        ));
        assert!(feed_row_is_listable(&row("active", false), None, false));
        assert!(!feed_row_is_listable(
            &row("locked", false),
            Some(&open),
            false
        ));
        assert!(!feed_row_is_listable(
            &row("scheduled", false),
            Some(&open),
            false
        ));
        assert!(!feed_row_is_listable(
            &row("active", true),
            Some(&open),
            false
        ));
        assert!(feed_row_is_listable(
            &row("active", true),
            Some(&open),
            true
        ));
        assert!(!feed_row_is_listable(
            &row("active", false),
            Some(&closed),
            false
        ));
    }

    #[test]
    fn names_follow_the_column_checks() {
        for ok in ["news", "patch-notes", "0day", "a"] {
            assert!(is_name_slug(ok), "{ok}");
        }
        for bad in [
            "",
            "-x",
            "News",
            "a_b",
            "a b",
            "a.b",
            "a,b",
            &"a".repeat(51),
        ] {
            assert!(!is_name_slug(bad), "{bad}");
        }
        assert!(is_thread_ref("patch-0-4"));
        assert!(is_thread_ref("01J9ZQ3W4X5Y6Z7A8B9C0D1E2F"));
        for bad in ["", "Has Caps-", "a/b", "a%2Fb", "x?y", &"a".repeat(301)] {
            assert!(!is_thread_ref(bad), "{bad}");
        }
    }

    #[test]
    fn cursors_are_what_next_cursor_writes() {
        for ok in [
            "2026-10-01T12:00:00+00:00|01J9ZQ3W4X5Y6Z7A8B9C0D1E2F",
            "2026-10-01T12:00:00 00:00|abc",
            "42|abc",
            "-3|abc",
        ] {
            assert!(is_feed_cursor(ok), "{ok}");
        }
        for bad in ["", "42", "|abc", "42|", "42|a,b", "now()|x", "42|x|y"] {
            assert!(!is_feed_cursor(bad), "{bad}");
        }
    }

    #[test]
    fn only_a_raised_reason_reaches_the_author() {
        let raised = r#"forum.service_create_thread 400 Bad Request → {"code":"P0001","details":null,"hint":null,"message":"invalid thread title length"}"#;
        assert_eq!(refusal_reason(raised), "invalid thread title length");
        let constraint = r#"forum.service_create_thread 409 Conflict → {"code":"23505","message":"duplicate key value violates unique constraint \"threads_slug_key\""}"#;
        assert_eq!(refusal_reason(constraint), "that already exists");
        let typed = r#"x 400 Bad Request → {"code":"22P02","message":"invalid input syntax for type uuid"}"#;
        assert_eq!(refusal_reason(typed), "the forum could not save that");
        assert_eq!(
            refusal_reason("forum.service_create_thread network: connection refused 10.0.0.5"),
            "the forum could not save that"
        );
    }
}
