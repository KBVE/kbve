use askama::Template;
use axum::{
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};

pub struct TemplateResponse<T: Template>(pub T);

impl<T: Template> IntoResponse for TemplateResponse<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(err) => {
                tracing::error!("Template rendering error: {}", err);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Template rendering error",
                )
                    .into_response()
            }
        }
    }
}

/// A failed partial leaves a gap in its list rather than failing the page.
pub fn render_partial<T: Template>(tpl: &T, name: &str) -> String {
    tpl.render().unwrap_or_else(|err| {
        tracing::error!("forum partial '{}' render failed: {}", name, err);
        String::new()
    })
}

// The page structs are named and typed for the kbve.com site's templates, which
// replace these stubs in the image. The `_html` fields are already sanitized
// markup: rendered markdown has been through ammonia, and the hand-built
// fragments escape what they interpolate.

#[derive(Template)]
#[template(path = "askama/forum/thread/index.html")]
pub struct ForumThreadTemplate {
    pub thread_title: String,
    /// What the comment API addresses the thread by: its id.
    pub thread_slug_or_id: String,
    /// `{id}/{slug}`, or the id alone for a thread without a slug.
    pub thread_path: String,
    pub thread_meta_description: String,
    pub space_slug: String,
    pub space_name: String,
    pub author_username: String,
    pub author_avatar_url: String,
    pub created_at_human: String,
    pub created_at_iso: String,
    pub last_activity_human: String,
    pub last_activity_iso: String,
    pub comment_count: i32,
    pub thread_body_html: String,
    pub tags_html: String,
    /// Links to the spaces it is listed in beyond `space_slug`.
    pub listed_in_html: String,
    pub comments_html: String,
}

#[derive(Template)]
#[template(path = "askama/forum/feed/index.html")]
pub struct ForumFeedTemplate {
    pub feed_heading: String,
    pub feed_og_title: String,
    pub feed_meta_description: String,
    pub feed_canonical_suffix: String,
    /// Carries the space the page is in, so the form opens on it.
    pub compose_href: String,
    pub active_sort_label: String,
    pub feed_items_html: String,
    /// The spaces something last happened in.
    pub recent_html: String,
    pub pagination_html: String,
}

#[allow(dead_code)]
#[derive(Template)]
#[template(path = "askama/forum/feed/_item.html")]
pub struct ForumFeedItemPartial {
    pub id: String,
    pub thread_path: String,
    pub title: String,
    pub space_slug: String,
    pub space_name: String,
    pub author_username: String,
    pub author_avatar_url: String,
    /// Drawn where there is no avatar.
    pub author_letter: String,
    pub created_at_human: String,
    pub created_at_iso: String,
    pub last_activity_human: String,
    pub last_activity_iso: String,
    pub comment_count: i32,
    pub pinned: bool,
    pub body_excerpt_html: String,
}

#[derive(Template)]
#[template(path = "askama/forum/space_not_found/index.html")]
pub struct ForumSpaceNotFoundTemplate {
    pub space_slug: String,
}

#[derive(Template)]
#[template(path = "askama/forum/tags/index.html")]
pub struct ForumTagsIndexTemplate {
    pub tags_html: String,
    pub tag_count: usize,
}

#[derive(Template)]
#[template(path = "askama/forum/compose/index.html")]
pub struct ForumComposeTemplate {
    pub compose_title: String,
    pub compose_meta_description: String,
    /// From `?space=`; empty leaves the choice to the form.
    pub default_space_slug: String,
}

#[derive(Template)]
#[template(path = "askama/forum/thread/_comment.html")]
pub struct ForumCommentPartial {
    pub id: String,
    pub depth: i32,
    /// Lets the page's script show edit controls on the reader's own comments.
    pub author_id: String,
    pub author_username: String,
    pub author_avatar_url: String,
    pub created_at_human: String,
    pub created_at_iso: String,
    /// Pre-fills the inline edit form without a round trip.
    pub body_raw: String,
    pub body_html: String,
}
