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

// The fields below are named and typed for the kbve.com site's templates, which
// replace these stubs in the image and read more of them than the stubs do.

#[allow(dead_code)]
#[derive(Clone)]
pub struct RentEarthCharacterDisplay {
    pub display_name: String,
    pub first_name: String,
    pub level: i32,
}

/// A member's own link, its href built here from a handle that passed its site's rules.
#[allow(dead_code)]
#[derive(Clone)]
pub struct MemberLinkDisplay {
    pub kind: String,
    pub label: String,
    pub handle: String,
    pub href: String,
}

#[allow(dead_code)]
#[derive(Template)]
#[template(path = "askama/profile/index.html")]
pub struct ProfileTemplate {
    pub username: String,
    pub username_first_char: String,
    pub profile_description: String,
    /// A complete ProfilePage JSON-LD document, already escaped for a script element.
    pub profile_jsonld: String,
    pub share_card_url: String,
    pub unsplash_banner_id: String,
    pub bio: Option<String>,
    pub status: Option<String>,
    /// Lowercase `#rrggbb`, checked here; the ink is black or white to contrast with it.
    pub accent_color: Option<String>,
    pub accent_ink: Option<String>,
    pub backdrop_color: Option<String>,
    pub backdrop_ink: Option<String>,
    pub member_links: Vec<MemberLinkDisplay>,
    /// The member's accounts elsewhere, for the page's ProfilePage `sameAs`.
    pub same_as: Vec<String>,
    pub primary_avatar_url: Option<String>,
    pub discord_username: Option<String>,
    pub discord_avatar: Option<String>,
    pub discord_is_guild_member: Option<bool>,
    pub discord_role_count: usize,
    pub discord_role_names: Vec<String>,
    pub github_username: Option<String>,
    pub github_avatar: Option<String>,
    pub twitch_username: Option<String>,
    pub twitch_avatar: Option<String>,
    pub twitch_is_live: Option<bool>,
    pub rentearth_characters: Vec<RentEarthCharacterDisplay>,
    /// False for a member with no forum activity, so the page can drop the section.
    pub forum_present: bool,
    pub forum_banned: bool,
    pub forum_karma: i64,
    pub forum_post_count: i64,
    pub forum_comment_count: i64,
    pub forum_upvotes_received: i64,
    pub forum_trust_level: i16,
    pub forum_signature: Option<String>,
    pub forum_joined_human: String,
    pub forum_last_active_human: Option<String>,
    pub forum_recent_threads_html: String,
    pub forum_recent_comments_html: String,
}

#[derive(Template)]
#[template(path = "askama/profile_not_found/index.html")]
pub struct ProfileNotFoundTemplate {
    pub username: String,
}

#[derive(Template)]
#[template(path = "askama/profile/_forum_thread_row.html")]
pub struct ProfileForumThreadRowPartial {
    pub thread_path: String,
    pub title: String,
    pub space_slug: String,
    pub created_at: String,
    pub created_at_human: String,
    pub comment_count: i32,
    pub pinned: bool,
}

#[derive(Template)]
#[template(path = "askama/profile/_forum_comment_row.html")]
pub struct ProfileForumCommentRowPartial {
    pub id: String,
    pub thread_id: String,
    pub excerpt: String,
    pub created_at: String,
    pub created_at_human: String,
    pub score: i64,
}
