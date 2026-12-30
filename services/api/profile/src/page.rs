use crate::appearance::{hex_ok, ink_for, link_href, site};
use crate::card::CardSpec;
use crate::forum::ForumService;
use crate::profile::UserProfile;
use crate::templates::{
    MemberLinkDisplay, ProfileForumCommentRowPartial, ProfileForumThreadRowPartial,
    ProfileTemplate, RentEarthCharacterDisplay, render_partial,
};

const FORUM_PROFILE_RECENT_LIMIT: i32 = 5;
const DEFAULT_BANNER: &str = "1594671581654-cc7ed83167bb";
const FORUM_PROFILE_COMMENT_EXCERPT: usize = 160;
/// Empty until avatars or Supabase storage are wired, so a comment's images
/// are stripped rather than hotlinked.
const FORUM_IMG_HOSTS: &[&str] = &[];

pub struct ForumProfileBlock {
    karma: i64,
    post_count: i64,
    comment_count: i64,
    upvotes_received: i64,
    trust_level: i16,
    signature: Option<String>,
    joined_at: String,
    banned: bool,
    joined_human: String,
    last_active_human: Option<String>,
    recent_threads_html: String,
    recent_comments_html: String,
}

/// Fetched on every view rather than cached with the profile, so post counts
/// and recent activity stay current.
pub async fn fetch_forum_profile_block(
    svc: &ForumService,
    user_id: &str,
) -> Option<ForumProfileBlock> {
    // Independent reads, so side by side; a member with no forum profile
    // wastes the two lists, which are cheap next to a fourth serial hop.
    let (public, threads, comments, banned) = tokio::join!(
        svc.get_public_profile(user_id),
        svc.list_threads_by_author(user_id, FORUM_PROFILE_RECENT_LIMIT),
        svc.list_comments_by_author(user_id, FORUM_PROFILE_RECENT_LIMIT),
        svc.is_banned_now(user_id),
    );
    let banned = banned.unwrap_or_else(|e| {
        tracing::warn!("forum ban lookup failed for {}: {}", user_id, e);
        false
    });
    let public = match public {
        Ok(Some(p)) => p,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!("forum profile lookup failed for {}: {}", user_id, e);
            return None;
        }
    };
    let threads = threads.unwrap_or_else(|e| {
        tracing::warn!("forum recent threads lookup failed: {}", e);
        Vec::new()
    });
    let comments = comments.unwrap_or_else(|e| {
        tracing::warn!("forum recent comments lookup failed: {}", e);
        Vec::new()
    });

    let space_ids: Vec<String> = threads.iter().map(|t| t.space_id.clone()).collect();
    let spaces_by_id = svc.get_spaces_by_ids(&space_ids).await.unwrap_or_default();

    let mut recent_threads_html = String::with_capacity(threads.len() * 256);
    for t in &threads {
        let space_slug = spaces_by_id
            .get(&t.space_id)
            .map(|s| s.slug.clone())
            .unwrap_or_else(|| t.space_id.clone());
        let partial = ProfileForumThreadRowPartial {
            thread_path: match &t.slug {
                Some(slug) => format!("{}/{slug}", t.id),
                None => t.id.clone(),
            },
            title: t.title.clone(),
            space_slug,
            created_at: t.created_at.clone(),
            created_at_human: humanize_ts(&t.created_at),
            comment_count: t.comment_count,
            pinned: t.pinned,
        };
        recent_threads_html.push_str(&render_partial(&partial, "profile/_forum_thread_row"));
    }

    let mut recent_comments_html = String::with_capacity(comments.len() * 256);
    let ctx = kbve::markdown::RenderCtx {
        allowed_image_hosts: FORUM_IMG_HOSTS,
        extract_mentions: true,
        extract_hashtags: true,
        ..Default::default()
    };
    for c in &comments {
        let rendered = kbve::markdown::render(&c.body, &ctx);
        let partial = ProfileForumCommentRowPartial {
            id: c.id.clone(),
            thread_id: c.thread_id.clone(),
            excerpt: plain_excerpt(&rendered.html, FORUM_PROFILE_COMMENT_EXCERPT),
            created_at: c.created_at.clone(),
            created_at_human: humanize_ts(&c.created_at),
            score: c.score,
        };
        recent_comments_html.push_str(&render_partial(&partial, "profile/_forum_comment_row"));
    }

    Some(ForumProfileBlock {
        karma: public.karma,
        post_count: public.post_count,
        comment_count: public.comment_count,
        upvotes_received: public.upvotes_received,
        trust_level: public.trust_level,
        signature: public.signature,
        joined_at: public.joined_forum_at.clone(),
        banned,
        joined_human: humanize_ts(&public.joined_forum_at),
        last_active_human: public.last_active_at.as_deref().map(humanize_ts),
        recent_threads_html,
        recent_comments_html,
    })
}

/// Strips tags and collapses whitespace. The markup is the sanitizer's output,
/// so every `<` opens a tag.
pub fn plain_excerpt(html: &str, limit: usize) -> String {
    let mut out = String::with_capacity(html.len().min(limit + 16));
    let mut in_tag = false;
    let mut last_was_space = true;
    let mut count = 0;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if in_tag => {}
            c if c.is_whitespace() => {
                if !last_was_space {
                    out.push(' ');
                    count += 1;
                    last_was_space = true;
                }
            }
            c => {
                out.push(c);
                count += 1;
                last_was_space = false;
            }
        }
        if count >= limit {
            break;
        }
    }
    out.trim().to_string()
}

/// `2025-01-02T03:04:05.678+00:00` -> `2025-01-02 03:04:05`.
pub fn humanize_ts(ts: &str) -> String {
    ts.split('.')
        .next()
        .unwrap_or(ts)
        .replace('T', " ")
        .replace('Z', "")
}

fn did_here(threads: i64, characters: usize) -> Vec<String> {
    let plural = |n: i64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut did = Vec::new();
    if threads > 0 {
        did.push(plural(threads, "forum thread", "forum threads"));
    }
    if characters > 0 {
        did.push(plural(
            characters as i64,
            "RentEarth character",
            "RentEarth characters",
        ));
    }
    did
}

fn primary_avatar(profile: &UserProfile) -> Option<String> {
    let d = profile.discord.as_ref().and_then(|d| d.avatar_url.clone());
    let g = profile.github.as_ref().and_then(|g| g.avatar_url.clone());
    let t = profile.twitch.as_ref().and_then(|t| t.avatar_url.clone());
    d.or(g).or(t)
}

/// The share card for a member, from the same parts the page shows.
pub fn card_spec(username: &str, profile: &UserProfile, threads: i64) -> CardSpec {
    let appearance = profile.appearance.as_ref();
    let characters = profile.rentearth.as_ref().map_or(0, |r| r.characters.len());
    let did = did_here(threads, characters);
    let line = match appearance.and_then(|a| a.bio.as_deref()).map(str::trim) {
        Some(b) if !b.is_empty() => b.to_string(),
        _ if !did.is_empty() => did.join(" and "),
        _ => "A member of KBVE".to_string(),
    };
    CardSpec {
        username: username.to_string(),
        line,
        banner_id: appearance
            .and_then(|a| a.banner_photo_id.clone())
            .unwrap_or_else(|| DEFAULT_BANNER.to_string()),
        avatar_url: primary_avatar(profile),
        accent: appearance
            .and_then(|a| a.colors.as_ref())
            .and_then(|c| c.accent.clone())
            .filter(|h| hex_ok(h)),
    }
}

/// What a member has done here and where else they are, for a member with no bio.
fn profile_description(
    username: &str,
    threads: i64,
    characters: usize,
    elsewhere: &[&str],
) -> String {
    let did = did_here(threads, characters);
    let mut out = format!("@{username} on KBVE");
    if !did.is_empty() {
        out.push_str(": ");
        out.push_str(&did.join(" and "));
    }
    out.push('.');
    if let Some((last, rest)) = elsewhere.split_last() {
        out.push_str(" On ");
        if !rest.is_empty() {
            out.push_str(&rest.join(", "));
            out.push_str(" and ");
        }
        out.push_str(last);
        out.push('.');
    }
    out
}

const DESCRIPTION_MAX: usize = 155;

/// Roles worth showing a visitor: once each, never a moderation state or an unnamed role.
fn shown_roles(names: &[String]) -> Vec<String> {
    const HIDDEN: [&str; 4] = ["@everyone", "muted", "new role", "timeout"];
    let mut seen = std::collections::HashSet::new();
    names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty() && !HIDDEN.contains(&n.to_lowercase().as_str()))
        .filter(|n| seen.insert(n.to_lowercase()))
        .map(str::to_string)
        .collect()
}

/// The member's bio as the page's meta description, cut at a word near the
/// length search results show.
fn bio_description(username: &str, bio: &str) -> String {
    let full = format!("@{username} on KBVE: {bio}");
    if full.chars().count() <= DESCRIPTION_MAX {
        return full;
    }
    let cut: String = full.chars().take(DESCRIPTION_MAX - 1).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > DESCRIPTION_MAX / 2 => &cut[..i],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end())
}

/// The page's schema.org ProfilePage, serialized here so member text is JSON
/// escaped rather than HTML escaped, with `<`, `>` and `&` written as `\u`
/// escapes so nothing in it can close the script element.
fn profile_jsonld(
    username: &str,
    bio: Option<&str>,
    image: Option<&str>,
    same_as: &[String],
    forum: Option<&ForumProfileBlock>,
    updated_at: Option<&str>,
) -> String {
    let url = format!("https://kbve.com/@{username}");
    let mut person = serde_json::json!({
        "@type": "Person",
        "name": username,
        "alternateName": format!("@{username}"),
        "identifier": username,
        "url": url,
    });
    if let Some(b) = bio {
        person["description"] = b.into();
    }
    if let Some(i) = image {
        person["image"] = i.into();
    }
    if !same_as.is_empty() {
        person["sameAs"] = same_as.into();
    }
    person["memberOf"] = serde_json::json!({
        "@type": "Organization",
        "@id": "https://kbve.com/#organization",
        "name": "KBVE",
        "url": "https://kbve.com/",
    });
    if let Some(f) = forum {
        person["agentInteractionStatistic"] = serde_json::json!([
            {
                "@type": "InteractionCounter",
                "interactionType": "https://schema.org/WriteAction",
                "userInteractionCount": f.post_count + f.comment_count,
            }
        ]);
        person["interactionStatistic"] = serde_json::json!([
            {
                "@type": "InteractionCounter",
                "interactionType": "https://schema.org/LikeAction",
                "userInteractionCount": f.upvotes_received,
            }
        ]);
    }
    let mut page = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "ProfilePage",
        "@id": format!("{url}#profile"),
        "url": url,
        "name": format!("@{username} - KBVE Profile"),
        "inLanguage": "en",
        "isPartOf": { "@type": "WebSite", "@id": "https://kbve.com/#website", "url": "https://kbve.com/" },
        "mainEntity": person,
    });
    if let Some(f) = forum.filter(|f| !f.joined_at.is_empty()) {
        page["dateCreated"] = f.joined_at.as_str().into();
    }
    if let Some(at) = updated_at {
        page["dateModified"] = at.into();
    }
    page.to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

/// Nothing a member wrote or did is on the page, so search engines get
/// `noindex, follow` rather than a page of boilerplate.
pub fn is_thin(page: &ProfileTemplate) -> bool {
    page.bio.is_none()
        && page.status.is_none()
        && page.member_links.is_empty()
        && !page.forum_present
        && page.rentearth_characters.is_empty()
}

pub fn profile_template(
    username: &str,
    profile: &UserProfile,
    forum: Option<&ForumProfileBlock>,
) -> ProfileTemplate {
    let discord = profile.discord.as_ref();
    let github = profile.github.as_ref();
    let twitch = profile.twitch.as_ref();

    let appearance = profile.appearance.as_ref();
    let colors = appearance.and_then(|a| a.colors.as_ref());
    let accent = colors.and_then(|c| c.accent.clone()).filter(|h| hex_ok(h));
    let backdrop = colors
        .and_then(|c| c.backdrop.clone())
        .filter(|h| hex_ok(h));
    let member_links: Vec<MemberLinkDisplay> = appearance
        .map(|a| {
            a.links
                .iter()
                .filter_map(|l| {
                    Some(MemberLinkDisplay {
                        href: link_href(&l.kind, &l.handle)?,
                        label: site(&l.kind)?.label.to_string(),
                        kind: l.kind.clone(),
                        handle: l.handle.clone(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut same_as: Vec<String> = Vec::new();
    let mut add = |u: String| {
        if !same_as.contains(&u) {
            same_as.push(u);
        }
    };
    if let Some(gh) = github.and_then(|g| g.username.as_deref()) {
        add(format!("https://github.com/{gh}"));
    }
    if let Some(tw) = twitch.and_then(|t| t.username.as_deref()) {
        add(format!("https://www.twitch.tv/{tw}"));
    }
    for l in &member_links {
        add(l.href.clone());
    }

    let discord_username = discord.and_then(|d| d.username.clone());
    let discord_avatar = discord.and_then(|d| d.avatar_url.clone());
    let github_username = github.and_then(|g| g.username.clone());
    let github_avatar = github.and_then(|g| g.avatar_url.clone());
    let twitch_username = twitch.and_then(|t| t.username.clone());
    let twitch_avatar = twitch.and_then(|t| t.avatar_url.clone());
    let twitch_is_live = twitch.and_then(|t| t.is_live);
    let discord_is_guild_member = discord.and_then(|d| d.is_guild_member);
    let discord_role_names = discord
        .map(|d| shown_roles(&d.role_names))
        .unwrap_or_default();

    let rentearth_characters: Vec<RentEarthCharacterDisplay> = profile
        .rentearth
        .as_ref()
        .map(|r| {
            r.characters
                .iter()
                .map(|c| RentEarthCharacterDisplay {
                    display_name: c.display_name.clone(),
                    first_name: c.first_name.clone(),
                    level: c.level,
                })
                .collect()
        })
        .unwrap_or_default();

    tracing::debug!(
        "Profile {} - discord_username: {:?}, discord_is_guild_member: {:?}, twitch_username: {:?}, twitch_is_live: {:?}, github_username: {:?}",
        username,
        discord_username,
        discord_is_guild_member,
        twitch_username,
        twitch_is_live,
        github_username
    );

    let primary_avatar_url = primary_avatar(profile);
    let bio = appearance.and_then(|a| a.bio.clone());
    let profile_jsonld = profile_jsonld(
        username,
        bio.as_deref(),
        primary_avatar_url.as_deref(),
        &same_as,
        forum,
        appearance.and_then(|a| a.updated_at.as_deref()),
    );

    ProfileTemplate {
        username: username.to_string(),
        username_first_char: username
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string()),
        profile_description: match &bio {
            Some(b) => bio_description(username, b),
            None => {
                let elsewhere: Vec<&str> = [
                    ("Discord", discord_username.is_some()),
                    ("GitHub", github_username.is_some()),
                    ("Twitch", twitch_username.is_some()),
                ]
                .into_iter()
                .filter_map(|(name, on)| on.then_some(name))
                .collect();
                profile_description(
                    username,
                    forum.map(|f| f.post_count).unwrap_or(0),
                    rentearth_characters.len(),
                    &elsewhere,
                )
            }
        },
        profile_jsonld,
        share_card_url: card_spec(username, profile, forum.map(|f| f.post_count).unwrap_or(0))
            .url(),
        unsplash_banner_id: appearance
            .and_then(|a| a.banner_photo_id.clone())
            .unwrap_or_else(|| DEFAULT_BANNER.to_string()),
        bio,
        status: appearance.and_then(|a| a.status.clone()),
        accent_ink: accent.as_deref().map(|h| ink_for(h).to_string()),
        accent_color: accent,
        backdrop_ink: backdrop.as_deref().map(|h| ink_for(h).to_string()),
        backdrop_color: backdrop,
        member_links,
        same_as,
        primary_avatar_url,
        discord_username,
        discord_avatar,
        discord_is_guild_member,
        discord_role_count: discord_role_names.len(),
        discord_role_names,
        github_username,
        github_avatar,
        twitch_username,
        twitch_avatar,
        twitch_is_live,
        rentearth_characters,
        forum_present: forum.is_some(),
        forum_banned: forum.is_some_and(|f| f.banned),
        forum_karma: forum.map(|f| f.karma).unwrap_or(0),
        forum_post_count: forum.map(|f| f.post_count).unwrap_or(0),
        forum_comment_count: forum.map(|f| f.comment_count).unwrap_or(0),
        forum_upvotes_received: forum.map(|f| f.upvotes_received).unwrap_or(0),
        forum_trust_level: forum.map(|f| f.trust_level).unwrap_or(0),
        forum_signature: forum.and_then(|f| f.signature.clone()),
        forum_joined_human: forum.map(|f| f.joined_human.clone()).unwrap_or_default(),
        forum_last_active_human: forum.and_then(|f| f.last_active_human.clone()),
        forum_recent_threads_html: forum
            .map(|f| f.recent_threads_html.clone())
            .unwrap_or_default(),
        forum_recent_comments_html: forum
            .map(|f| f.recent_comments_html.clone())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{DiscordInfo, GithubInfo};

    #[test]
    fn an_excerpt_drops_tags_and_collapses_whitespace() {
        assert_eq!(
            plain_excerpt("<p>hello\n\n  <b>world</b></p>", 100),
            "hello world"
        );
        assert_eq!(plain_excerpt("<p>abcdef</p>", 3), "abc");
        assert_eq!(plain_excerpt("<p>  </p>", 10), "");
    }

    #[test]
    fn an_excerpt_counts_characters_not_bytes() {
        assert_eq!(plain_excerpt("ééééé", 3), "ééé");
    }

    #[test]
    fn a_timestamp_loses_its_fraction_and_zone_letter() {
        assert_eq!(
            humanize_ts("2025-01-02T03:04:05.678+00:00"),
            "2025-01-02 03:04:05"
        );
        assert_eq!(humanize_ts("2025-01-02T03:04:05Z"), "2025-01-02 03:04:05");
    }

    #[test]
    fn the_page_prefers_discord_then_github() {
        let profile = UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: Some(DiscordInfo {
                id: "d1".into(),
                username: Some("Holy".into()),
                avatar_url: Some("https://d/a.png".into()),
                is_guild_member: Some(true),
                guild_nickname: None,
                joined_at: None,
                role_ids: vec!["r1".into(), "r2".into()],
                role_names: vec!["Mod".into()],
                is_boosting: None,
            }),
            github: Some(GithubInfo {
                id: "g1".into(),
                username: Some("hb".into()),
                avatar_url: Some("https://g/a.png".into()),
            }),
            twitch: None,
            google: false,
            rentearth: None,
            appearance: None,
            degraded: false,
        };
        let page = profile_template("holy", &profile, None);
        assert_eq!(page.username_first_char, "H");
        assert_eq!(
            page.profile_description,
            "@holy on KBVE. On Discord and GitHub."
        );
        assert_eq!(page.primary_avatar_url.as_deref(), Some("https://d/a.png"));
        assert_eq!(page.discord_role_count, 1);
        assert!(!page.forum_present);
        assert!(page.member_links.is_empty());
        assert_eq!(page.unsplash_banner_id, DEFAULT_BANNER);
        assert!(is_thin(&page));
        assert_eq!(page.same_as, vec!["https://github.com/hb".to_string()]);
    }

    #[test]
    fn the_public_page_carries_no_account_ids_or_game_state() {
        use crate::rentearth::{RentEarthCharacterSummary, RentEarthProfile};
        let profile = UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: Some(DiscordInfo {
                id: "123456789012345678".into(),
                username: Some("Holy".into()),
                avatar_url: None,
                is_guild_member: Some(true),
                guild_nickname: Some("Holy Nick".into()),
                joined_at: Some("2024-01-02T03:04:05+00:00".into()),
                role_ids: vec!["r1".into(), "r2".into(), "r3".into()],
                role_names: vec!["Gamer".into(), "Muted".into(), "Admin".into()],
                is_boosting: Some(true),
            }),
            github: None,
            twitch: None,
            google: false,
            rentearth: Some(RentEarthProfile {
                characters: vec![RentEarthCharacterSummary {
                    first_name: "Ada".into(),
                    display_name: "Ada Stone".into(),
                    level: 7,
                    last_login_at: Some("2026-11-26T20:00:00+00:00".into()),
                }],
            }),
            appearance: None,
            degraded: false,
        };
        let page = profile_template("holy", &profile, None);
        let html = askama::Template::render(&page).unwrap();

        assert_eq!(page.discord_username.as_deref(), Some("Holy"));
        assert_eq!(page.discord_is_guild_member, Some(true));
        assert_eq!(page.discord_role_names, vec!["Gamer", "Admin"]);
        assert_eq!(page.discord_role_count, 2);

        let c = &page.rentearth_characters[0];
        assert_eq!((c.display_name.as_str(), c.level), ("Ada Stone", 7));

        for hidden in [
            "123456789012345678",
            "Holy Nick",
            "2024-01-02",
            "2026-11-26",
            "u1",
        ] {
            assert!(!html.contains(hidden), "{hidden}");
            assert!(!page.profile_jsonld.contains(hidden), "{hidden}");
            assert!(!page.profile_description.contains(hidden), "{hidden}");
        }
    }

    #[test]
    fn the_jsonld_is_json_escaped_and_cannot_close_its_script() {
        let ld = profile_jsonld(
            "holy",
            Some("I </script><b>x</b> & \"quote\" it's"),
            Some("https://cdn.discordapp.com/a.png?size=256&x=1"),
            &["https://github.com/kbve".into()],
            None,
            Some("2026-11-26T20:00:00+00:00"),
        );
        assert!(!ld.contains('<') && !ld.contains('>') && !ld.contains('&'));
        let v: serde_json::Value = serde_json::from_str(&ld).unwrap();
        assert_eq!(v["@type"], "ProfilePage");
        assert_eq!(
            v["mainEntity"]["description"],
            "I </script><b>x</b> & \"quote\" it's"
        );
        assert_eq!(
            v["mainEntity"]["image"],
            "https://cdn.discordapp.com/a.png?size=256&x=1"
        );
        assert_eq!(v["mainEntity"]["sameAs"][0], "https://github.com/kbve");
        assert_eq!(v["dateModified"], "2026-11-26T20:00:00+00:00");

        let bare: serde_json::Value =
            serde_json::from_str(&profile_jsonld("holy", None, None, &[], None, None)).unwrap();
        assert!(bare["mainEntity"].get("image").is_none());
        assert!(bare["mainEntity"].get("sameAs").is_none());
        assert!(bare.get("dateModified").is_none());
    }

    #[test]
    fn a_bio_becomes_the_description_cut_at_a_word() {
        assert_eq!(
            bio_description("holy", "Builds games"),
            "@holy on KBVE: Builds games"
        );
        let long = bio_description("holy", &"word ".repeat(40));
        assert!(long.chars().count() <= DESCRIPTION_MAX);
        assert!(long.ends_with("word…"));
    }

    #[test]
    fn the_page_shows_only_the_appearance_that_passes() {
        use crate::appearance::{Appearance, Colors, Link};
        let profile = UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: None,
            github: None,
            twitch: None,
            google: false,
            rentearth: None,
            appearance: Some(Appearance {
                banner_photo_id: Some("1500000000000-abcdef0123".into()),
                bio: Some("Hi".into()),
                colors: Some(Colors {
                    accent: Some("#f5d76e".into()),
                    backdrop: Some("red;}".into()),
                }),
                links: vec![
                    Link {
                        kind: "github".into(),
                        handle: "kbve".into(),
                    },
                    Link {
                        kind: "x".into(),
                        handle: "https://evil".into(),
                    },
                    Link {
                        kind: "website".into(),
                        handle: "evil.example".into(),
                    },
                ],
                ..Default::default()
            }),
            degraded: false,
        };
        let page = profile_template("holy", &profile, None);
        assert_eq!(page.unsplash_banner_id, "1500000000000-abcdef0123");
        assert_eq!(page.bio.as_deref(), Some("Hi"));
        assert_eq!(page.profile_description, "@holy on KBVE: Hi");
        assert_eq!(page.accent_color.as_deref(), Some("#f5d76e"));
        assert_eq!(page.accent_ink.as_deref(), Some("#000000"));
        assert_eq!(page.backdrop_color, None);
        assert_eq!(page.member_links.len(), 1);
        assert_eq!(page.member_links[0].href, "https://github.com/kbve");
        assert_eq!(page.member_links[0].label, "GitHub");
        assert!(!is_thin(&page));
        assert_eq!(page.same_as, vec!["https://github.com/kbve".to_string()]);
    }

    #[test]
    fn roles_shown_once_without_moderation_states() {
        let names: Vec<String> = [
            "Gamer",
            "Muted",
            "new role",
            "Admin",
            "Muted",
            "gamer",
            " ",
            "@everyone",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(shown_roles(&names), vec!["Gamer", "Admin"]);
    }

    #[test]
    fn a_member_without_a_bio_is_described_by_what_they_did() {
        assert_eq!(
            profile_description("holy", 3, 1, &["Discord", "GitHub", "Twitch"]),
            "@holy on KBVE: 3 forum threads and 1 RentEarth character. On Discord, GitHub and Twitch."
        );
        assert_eq!(profile_description("holy", 0, 0, &[]), "@holy on KBVE.");
        assert_eq!(
            profile_description("holy", 1, 0, &["Twitch"]),
            "@holy on KBVE: 1 forum thread. On Twitch."
        );
    }

    #[test]
    fn the_jsonld_names_the_page_the_site_and_what_the_member_did() {
        let forum = ForumProfileBlock {
            karma: 4,
            post_count: 2,
            comment_count: 3,
            upvotes_received: 7,
            trust_level: 1,
            signature: None,
            joined_at: "2026-04-27T20:50:48+00:00".into(),
            banned: false,
            joined_human: String::new(),
            last_active_human: None,
            recent_threads_html: String::new(),
            recent_comments_html: String::new(),
        };
        let profile = UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: None,
            github: None,
            twitch: None,
            google: false,
            rentearth: None,
            appearance: None,
            degraded: false,
        };
        assert!(!profile_template("holy", &profile, Some(&forum)).forum_banned);
        let banned = ForumProfileBlock {
            banned: true,
            joined_at: forum.joined_at.clone(),
            joined_human: String::new(),
            last_active_human: None,
            recent_threads_html: String::new(),
            recent_comments_html: String::new(),
            signature: None,
            ..forum
        };
        let page = profile_template("holy", &profile, Some(&banned));
        assert!(page.forum_banned && !is_thin(&page));
        let forum = banned;
        let v: serde_json::Value =
            serde_json::from_str(&profile_jsonld("holy", None, None, &[], Some(&forum), None))
                .unwrap();
        assert_eq!(v["@id"], "https://kbve.com/@holy#profile");
        assert_eq!(v["isPartOf"]["@id"], "https://kbve.com/#website");
        assert_eq!(v["dateCreated"], "2026-04-27T20:50:48+00:00");
        assert_eq!(
            v["mainEntity"]["memberOf"]["@id"],
            "https://kbve.com/#organization"
        );
        assert_eq!(
            v["mainEntity"]["agentInteractionStatistic"][0]["userInteractionCount"],
            5
        );
        assert_eq!(
            v["mainEntity"]["interactionStatistic"][0]["userInteractionCount"],
            7
        );
    }
}
