//! The forum's rareicon announcements, listed beside the menu; a press opens
//! the thread in the desktop's browser. A browser never shows the menu, so this
//! asks only from a desktop, and lists nothing until the forum has answered.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::{Leaving, Lit, MenuRoot, text, title};
use crate::i18n::keys::front;
use crate::ui::pointed::{Pointed, Pressable};
use crate::ui::theme;

#[cfg_attr(
    any(test, not(all(feature = "net", not(target_arch = "wasm32")))),
    allow(dead_code)
)]
const FEED: &str =
    "https://kbve.com/api/v1/forum/feed?space=announcements&tag=rareicon&sort=new&limit=3";

const FORUM: &str = "https://kbve.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    pub title: String,
    pub excerpt: String,
    pub date: String,
    pub href: String,
}

/// The posts a feed answer holds, or none for anything else: a tag nobody has
/// used yet is a 404, and a menu with no news is the right answer to it.
pub fn read(body: &str) -> Vec<Post> {
    let Ok(feed) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(threads) = feed.get("threads").and_then(|threads| threads.as_array()) else {
        return Vec::new();
    };
    threads
        .iter()
        .filter_map(|thread| {
            let field = |name: &str| thread.get(name).and_then(|value| value.as_str());
            let id = field("id")?;
            let title = field("title")?.trim();
            if title.is_empty() {
                return None;
            }
            let href = match field("slug").filter(|slug| !slug.is_empty()) {
                Some(slug) => format!("{FORUM}/forum/t/{id}/{slug}"),
                None => format!("{FORUM}/forum/t/{id}"),
            };
            Some(Post {
                title: title.to_string(),
                excerpt: clipped(field("excerpt").unwrap_or_default(), EXCERPT),
                date: field("created_at")
                    .and_then(|at| at.get(..10))
                    .unwrap_or_default()
                    .to_string(),
                href,
            })
        })
        .collect()
}

const EXCERPT: usize = 110;

fn clipped(words: &str, most: usize) -> String {
    let words = words.trim();
    if words.chars().count() <= most {
        return words.to_string();
    }
    let cut: String = words.chars().take(most).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(kept, _)| kept);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

/// Filled once by the thread that asked; `None` until it has.
#[derive(Resource, Debug, Default, Clone)]
pub struct News(Arc<Mutex<Option<Vec<Post>>>>);

impl News {
    fn take(&self) -> Option<Vec<Post>> {
        self.0.lock().ok()?.take()
    }
}

/// Off the frame thread: a slow forum is a menu without news, never a hitch.
pub fn ask(news: &News) {
    #[cfg(all(feature = "net", not(target_arch = "wasm32"), not(test)))]
    {
        let news = news.0.clone();
        // `RAREICON_NEWS_FEED` for a picture of the board before the tag has posts.
        let feed = crate::dev::asked("news_feed").unwrap_or_else(|| FEED.to_string());
        std::thread::spawn(move || {
            let posts = match ureq::get(&feed)
                .timeout(std::time::Duration::from_secs(10))
                .call()
            {
                Ok(response) => read(&response.into_string().unwrap_or_default()),
                Err(error) => {
                    debug!("the forum's news did not come: {error}");
                    Vec::new()
                }
            };
            if let Ok(mut news) = news.lock() {
                *news = Some(posts);
            }
        });
    }
    #[cfg(not(all(feature = "net", not(target_arch = "wasm32"), not(test))))]
    let _ = news;
}

#[derive(Component)]
pub(super) struct Board;

#[derive(Component)]
pub(super) struct Link(String);

/// Hung on the menu once the forum answers, so it slides away with it.
pub(super) fn list(
    news: Res<News>,
    i18n: Res<I18n>,
    roots: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    mut commands: Commands,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let Some(posts) = news.take() else {
        return;
    };
    if posts.is_empty() {
        return;
    }
    let board = commands
        .spawn((
            Board,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Percent(4.0),
                top: Val::Px(26.0),
                width: Val::Px(320.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            // The world under the right of the menu is unshaded and often bright.
            BackgroundColor(theme::INK_DEEP.with_alpha(0.88)),
            BorderColor::all(theme::BRASS_DIM),
            children![(
                title(i18n.get(front::NEWS), 15.0, theme::BRASS),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    color: theme::SHADOW,
                },
            )],
        ))
        .id();
    for post in posts {
        let mut entry = commands.spawn((
            Link(post.href),
            Pressable,
            Lit,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(theme::PLATE_REST),
            BorderColor::all(theme::PLATE_EDGE),
        ));
        entry.with_child(title(post.title, 15.0, theme::PARCHMENT));
        if !post.date.is_empty() {
            entry.with_child(text(post.date, 10.0, theme::BRASS_DIM));
        }
        if !post.excerpt.is_empty() {
            entry.with_child(text(post.excerpt, 11.0, theme::STEEL));
        }
        let entry = entry.id();
        commands.entity(board).add_child(entry);
    }
    commands.entity(root).add_child(board);
}

/// Out of the way of the room's card while a room page is up.
pub(super) fn hide(menu: Res<super::Menu>, mut boards: Query<&mut Node, With<Board>>) {
    let want = match super::room::on_a_room_page(&menu) {
        true => Display::None,
        false => Display::Flex,
    };
    for mut board in &mut boards {
        if board.display != want {
            board.display = want;
        }
    }
}

/// Gone as the menu starts to leave, not when it finishes.
pub(super) fn fold(
    boards: Query<Entity, With<Board>>,
    leaving: Query<(), (With<MenuRoot>, With<Leaving>)>,
    mut commands: Commands,
) {
    if leaving.is_empty() {
        return;
    }
    for board in &boards {
        commands.entity(board).despawn();
    }
}

pub(super) fn follow(links: Query<(&Pointed, &Link), Changed<Pointed>>) {
    for (pointed, link) in &links {
        if *pointed != Pointed::Pressed {
            continue;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = crate::link::open(&link.0) {
            warn!("the forum could not be opened: {error}");
        }
        #[cfg(target_arch = "wasm32")]
        let _ = link;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feed_lists_its_threads_as_links_to_the_forum() {
        let body = r#"{"next":null,"threads":[{
            "id":"019dd0b5","slug":"rareicon-on-steam","title":" RareIcon is on Steam ",
            "excerpt":"Wishlist now.","created_at":"2026-11-02T10:00:00+00:00"},
            {"id":"019dd0b6","slug":"","title":"Second","excerpt":"","created_at":""},
            {"id":"019dd0b7","title":"   "}]}"#;
        let posts = read(body);
        assert_eq!(posts.len(), 2, "a thread with no title is not listed");
        assert_eq!(posts[0].title, "RareIcon is on Steam");
        assert_eq!(posts[0].date, "2026-11-02");
        assert_eq!(
            posts[0].href,
            "https://kbve.com/forum/t/019dd0b5/rareicon-on-steam"
        );
        assert_eq!(posts[1].href, "https://kbve.com/forum/t/019dd0b6");
    }

    #[test]
    fn an_unused_tag_is_no_news() {
        assert!(read(r#"{"error":"tag not found"}"#).is_empty());
        assert!(read("<html>").is_empty());
    }

    #[test]
    fn a_long_excerpt_is_cut_at_a_word() {
        let cut = clipped(&"word ".repeat(60), EXCERPT);
        assert!(cut.ends_with("word…"), "{cut}");
        assert!(cut.chars().count() <= EXCERPT + 1);
        assert_eq!(clipped("short", EXCERPT), "short");
    }

    #[test]
    fn the_news_hangs_on_the_menu_and_folds_as_it_leaves() {
        let mut app = super::super::tests::menu();
        let news = app.world().resource::<News>().clone();
        *news.0.lock().unwrap() = Some(read(
            r#"{"threads":[{"id":"a","slug":"b","title":"RareIcon is on Steam"}]}"#,
        ));
        app.update();
        let mut links = app.world_mut().query::<&Link>();
        let listed: Vec<_> = links.iter(app.world()).map(|link| link.0.clone()).collect();
        assert_eq!(listed, vec!["https://kbve.com/forum/t/a/b".to_string()]);

        super::super::tests::press(&mut app, super::super::Choice::Alone);
        app.update();
        let mut boards = app.world_mut().query_filtered::<(), With<Board>>();
        assert_eq!(boards.iter(app.world()).count(), 0);
    }
}
