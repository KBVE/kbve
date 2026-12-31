//! The JSON the read API answers with. Pure, like `page`, and built from the
//! same rows and helpers the pages use, so a consumer sees what a reader sees.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::forum::{CommentRow, FeedRow, SpaceRow, TagRow, ThreadRow};
use crate::page::{
    FEED_BODY_EXCERPT_CHARS, excerpt_source, forum_render_ctx, plain_excerpt, resolve_username,
};

pub struct Authors<'a> {
    pub usernames: &'a HashMap<String, String>,
    pub avatars: &'a HashMap<String, String>,
}

impl Authors<'_> {
    fn of(&self, id: &str) -> Value {
        json!({
            "id": id,
            "username": resolve_username(self.usernames, id),
            "avatar": self.avatars.get(id),
        })
    }
}

/// Falls back on the id the way the feed page does when a space lookup fails.
fn space_of(space_id: &str, spaces_by_id: &HashMap<String, SpaceRow>) -> Value {
    match spaces_by_id.get(space_id) {
        Some(s) => json!({"id": s.id, "slug": s.slug, "name": s.name}),
        None => json!({"id": space_id, "slug": space_id, "name": space_id}),
    }
}

fn tags_of(rows: &[TagRow]) -> Value {
    rows.iter()
        .map(|t| json!({"id": t.id, "slug": t.slug, "name": t.name}))
        .collect()
}

pub fn feed_thread(
    row: &FeedRow,
    spaces_by_id: &HashMap<String, SpaceRow>,
    authors: &Authors<'_>,
    tags: &[TagRow],
) -> Value {
    let rendered = kbve::markdown::render(excerpt_source(&row.body), &forum_render_ctx());
    json!({
        "id": row.id,
        "slug": row.slug,
        "title": row.title,
        "excerpt": plain_excerpt(&rendered.html, FEED_BODY_EXCERPT_CHARS),
        "thread_type": row.thread_type,
        "space": space_of(&row.space_id, spaces_by_id),
        "author": authors.of(&row.author_id),
        "created_at": row.created_at,
        "last_activity_at": row.last_activity_at,
        "comment_count": row.comment_count,
        "score": row.score,
        "pinned": row.pinned,
        "listed": row.listed,
        "tags": tags_of(tags),
    })
}

/// `comments` is what the thread page lists -- active rows only -- so nothing
/// the page withholds can reach a consumer.
pub fn thread_detail(
    thread: &ThreadRow,
    space: &SpaceRow,
    authors: &Authors<'_>,
    tags: &[TagRow],
    listed_in: &[SpaceRow],
    comments: &[CommentRow],
) -> Value {
    let ctx = forum_render_ctx();
    let body_html = kbve::markdown::render(&thread.body, &ctx).html;
    let comments: Vec<Value> = comments
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "author": authors.of(&c.author_id),
                "body": c.body,
                "body_html": kbve::markdown::render(&c.body, &ctx).html,
                "created_at": c.created_at,
                "parent_id": c.parent_comment_id,
                "depth": c.depth,
                "score": c.score,
            })
        })
        .collect();
    json!({
        "id": thread.id,
        "slug": thread.slug,
        "title": thread.title,
        "excerpt": plain_excerpt(&body_html, FEED_BODY_EXCERPT_CHARS),
        "thread_type": thread.thread_type,
        "space": {"id": space.id, "slug": space.slug, "name": space.name},
        "listed_in": listed_in
            .iter()
            .map(|s| json!({"id": s.id, "slug": s.slug, "name": s.name}))
            .collect::<Vec<_>>(),
        "author": authors.of(&thread.author_id),
        "created_at": thread.created_at,
        "last_activity_at": thread.last_activity_at,
        "comment_count": thread.comment_count,
        "score": thread.score,
        "pinned": thread.pinned,
        "locked": thread.locked,
        "tags": tags_of(tags),
        "body": thread.body,
        "body_html": body_html,
        "comments": comments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_row() -> FeedRow {
        FeedRow {
            id: "t1".into(),
            title: "Hi".into(),
            body: "**bold**\n\n  text".into(),
            author_id: "u1".into(),
            space_id: "s1".into(),
            thread_type: "discussion".into(),
            status: "active".into(),
            comment_count: 2,
            view_count: 9,
            score: 7,
            upvote_count: 7,
            downvote_count: 0,
            last_activity_at: None,
            created_at: "2025-01-02T03:04:05Z".into(),
            nsfw: false,
            pinned: true,
            slug: None,
            hot_rank: None,
            listed: false,
        }
    }

    #[test]
    fn a_feed_thread_has_a_plain_excerpt_and_known_or_fallback_names() {
        let users = HashMap::from([("u1".to_string(), "holy".to_string())]);
        let avatars = HashMap::new();
        let authors = Authors {
            usernames: &users,
            avatars: &avatars,
        };
        let tag = TagRow {
            id: 1,
            slug: "rust".into(),
            name: "Rust".into(),
            description: Some("hidden".into()),
            thread_count: 4,
        };
        let v = feed_thread(&feed_row(), &HashMap::new(), &authors, &[tag]);
        assert_eq!(v["excerpt"], "bold text");
        assert_eq!(v["slug"], Value::Null);
        assert_eq!(v["space"], json!({"id": "s1", "slug": "s1", "name": "s1"}));
        assert_eq!(
            v["author"],
            json!({"id": "u1", "username": "holy", "avatar": null})
        );
        assert_eq!(
            v["tags"],
            json!([{"id": 1, "slug": "rust", "name": "Rust"}])
        );
        assert!(v.get("body").is_none());
        assert!(v.get("view_count").is_none());
    }
}
