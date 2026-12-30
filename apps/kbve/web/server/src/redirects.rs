//! Permanent redirects, answered before the file server looks for a page.

use std::collections::HashMap;
use std::sync::LazyLock;

use axum::{
    extract::Request,
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};

mod osrs {
    include!(concat!(env!("OUT_DIR"), "/osrs.rs"));
}

mod mc {
    include!(concat!(env!("OUT_DIR"), "/mc.rs"));
}

/// Locales the old site published under; the slim site has one language.
const LOCALES: &[&str] = &["es", "fr", "ja", "ko"];

/// Paths a reader reaches by trimming a URL, which have no page of their own.
const TRIMMED: &[(&str, &str)] = &[("/git/kbve", "/git/"), ("/git/kbve/", "/git/")];

/// Dashboard pages folded into another, or for a server no longer run.
const FOLDED: &[(&str, &str)] = &[
    ("/dashboard/cloud/aws/s3", "/dashboard/storage/"),
    ("/dashboard/cloud/aws/s3/", "/dashboard/storage/"),
    ("/dashboard/gameops/factorio", "/dashboard/gameops/"),
    ("/dashboard/gameops/factorio/", "/dashboard/gameops/"),
    ("/dashboard/gameops/wow", "/dashboard/gameops/"),
    ("/dashboard/gameops/wow/", "/dashboard/gameops/"),
];

/// Minecraft items under a name the game has since dropped.
const MC_FORMER: &[(&str, &str)] = &[
    (
        "/mc/items/glistering-melon",
        "/mc/items/glistering-melon-slice/",
    ),
    (
        "/mc/items/glistering-melon/",
        "/mc/items/glistering-melon-slice/",
    ),
    (
        "/mc/items/brown-stained-terracotta",
        "/mc/items/brown-terracotta/",
    ),
    (
        "/mc/items/brown-stained-terracotta/",
        "/mc/items/brown-terracotta/",
    ),
];

/// Sections that moved whole: the rest of the path and the query go along.
const MOVED: &[(&str, &str)] = &[("/music", "/media/music")];

static EXACT: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    crate::legacy::SITE
        .iter()
        .chain(TRIMMED)
        .chain(FOLDED)
        .chain(osrs::FAMILY)
        .chain(osrs::IDS)
        .chain(mc::BLOCKS)
        .chain(mc::ROOTED)
        .chain(mc::NAMES)
        .chain(mc::MOBS)
        .chain(MC_FORMER)
        .copied()
        .collect()
});

pub async fn redirect(request: Request, next: Next) -> Response {
    match target(request.uri().path(), request.uri().query()) {
        Some(to) => Redirect::permanent(&to).into_response(),
        None => next.run(request).await,
    }
}

fn target(path: &str, query: Option<&str>) -> Option<String> {
    if let Some(to) = EXACT.get(path) {
        return Some((*to).to_owned());
    }
    if let Some(to) = moved(path) {
        return Some(match query {
            Some(q) => format!("{to}?{q}"),
            None => to,
        });
    }
    if let Some(to) = strip_locale(path) {
        return Some(match query {
            Some(q) => format!("{to}?{q}"),
            None => to,
        });
    }
    let item = path.strip_prefix("/osrs/")?.trim_end_matches('/');
    if item.is_empty() || item.contains('/') {
        return None;
    }
    let slug = slug(&item.replace("%20", " ").replace('+', " "));
    (slug != item && !slug.is_empty()).then(|| format!("/osrs/{slug}/"))
}

fn moved(path: &str) -> Option<String> {
    MOVED.iter().find_map(|(from, to)| {
        let rest = path.strip_prefix(from)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| match rest {
            "" => format!("{to}/"),
            _ => format!("{to}{rest}"),
        })
    })
}

fn strip_locale(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let (head, tail) = rest.split_once('/').unwrap_or((rest, ""));
    // `//host` and `/\host` are read by browsers as another site.
    let tail = tail.trim_start_matches(['/', '\\']);
    LOCALES.contains(&head).then(|| format!("/{tail}"))
}

/// The slug the OSRS pages are built under: lowercase, anything not
/// alphanumeric collapsed to a single hyphen.
fn slug(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_unique_across_tables() {
        let total = crate::legacy::SITE.len()
            + TRIMMED.len()
            + FOLDED.len()
            + osrs::FAMILY.len()
            + osrs::IDS.len()
            + mc::BLOCKS.len()
            + mc::ROOTED.len()
            + mc::NAMES.len()
            + mc::MOBS.len()
            + MC_FORMER.len();
        assert_eq!(EXACT.len(), total, "two tables redirect the same path");
    }

    #[test]
    fn ids_cover_the_item_pages() {
        assert!(
            osrs::IDS.len() > 1000,
            "docs/osrs yielded {} id routes",
            osrs::IDS.len()
        );
    }

    #[test]
    fn a_block_without_an_item_page_is_found_from_items() {
        assert!(mc::BLOCKS.len() > 1000, "{} block routes", mc::BLOCKS.len());
        for path in ["/mc/items/green-bed", "/mc/items/green-bed/"] {
            assert_eq!(
                target(path, None).as_deref(),
                Some("/mc/blocks/green-bed/"),
                "{path}"
            );
        }
        assert_eq!(target("/mc/items/acacia-door/", None), None);
        assert_eq!(target("/mc/items/", None), None);
    }

    #[test]
    fn a_world_page_linked_without_its_mc_prefix_is_found() {
        for (from, to) in [
            ("/lots/plaza-north/", "/mc/lots/plaza-north/"),
            ("/lots/plaza-north", "/mc/lots/plaza-north/"),
            ("/poi/spawn/", "/mc/poi/spawn/"),
            (
                "/schematics/starter-cabin/",
                "/mc/schematics/starter-cabin/",
            ),
            ("/lots/", "/mc/lots/"),
        ] {
            assert_eq!(target(from, None).as_deref(), Some(to), "{from}");
        }
        assert_eq!(target("/poi/", None), None, "poi has no index page");
        assert_eq!(target("/lots/nowhere/", None), None);
    }

    #[test]
    fn a_mob_named_under_items_goes_to_the_mob() {
        for (from, to) in [
            ("/mc/items/fox/", "/mc/mobs/fox/"),
            ("/mc/items/iron-golem", "/mc/mobs/iron-golem/"),
            ("/mc/items/snow-golem/", "/mc/mobs/snow-golem/"),
            ("/mc/items/librarian/", "/mc/mobs/villager/#librarian"),
        ] {
            assert_eq!(target(from, None).as_deref(), Some(to), "{from}");
        }
        assert_eq!(
            target("/mc/items/salmon/", None),
            None,
            "salmon is an item too"
        );
    }

    #[test]
    fn a_minecraft_name_goes_to_the_page_of_its_id() {
        for (from, to) in [
            ("/mc/items/hay-bale/", "/mc/blocks/hay-block/"),
            ("/mc/items/redstone-comparator/", "/mc/items/comparator/"),
            ("/mc/items/redstone-dust", "/mc/items/redstone/"),
            ("/mc/blocks/block-of-gold/", "/mc/items/gold-block/"),
            (
                "/mc/items/glistering-melon/",
                "/mc/items/glistering-melon-slice/",
            ),
            (
                "/mc/items/brown-stained-terracotta/",
                "/mc/items/brown-terracotta/",
            ),
        ] {
            assert_eq!(target(from, None).as_deref(), Some(to), "{from}");
        }
        assert_eq!(
            target("/mc/items/map/", None),
            None,
            "map is the empty map's page, though the filled map is named Map"
        );
    }

    #[test]
    fn family_member_goes_to_its_family() {
        assert_eq!(
            target("/osrs/dragon-dagger-p", None).as_deref(),
            Some("/osrs/dragon-dagger/")
        );
    }

    #[test]
    fn id_goes_to_the_slug() {
        assert_eq!(
            target("/osrs/4151", None).as_deref(),
            Some("/osrs/abyssal-whip/")
        );
        assert_eq!(
            target("/osrs/4151/", None).as_deref(),
            Some("/osrs/abyssal-whip/")
        );
    }

    #[test]
    fn a_name_is_normalised_to_its_slug() {
        assert_eq!(
            target("/osrs/Abyssal%20whip", None).as_deref(),
            Some("/osrs/abyssal-whip/")
        );
        assert_eq!(target("/osrs/abyssal-whip/", None), None);
        assert_eq!(target("/osrs/", None), None);
    }

    #[test]
    fn a_locale_prefix_is_dropped_with_its_query() {
        assert_eq!(
            target("/ja/osrs/", Some("q=1")).as_deref(),
            Some("/osrs/?q=1")
        );
        assert_eq!(target("/es", None).as_deref(), Some("/"));
        assert_eq!(target("/essay/", None), None);
    }

    #[test]
    fn a_locale_prefix_never_redirects_to_another_site() {
        for path in [
            "/es//evil.example",
            "/es///evil.example",
            "/es/\\evil.example",
            "/es//\\evil.example",
        ] {
            let to = target(path, None).unwrap();
            assert_eq!(to, "/evil.example", "{path}");
        }
        assert_eq!(target("/es/", None).as_deref(), Some("/"));
    }

    #[test]
    fn the_jukebox_moved_into_media_with_its_track() {
        assert_eq!(target("/music", None).as_deref(), Some("/media/music/"));
        assert_eq!(
            target("/music/", Some("yt=rmsPeSEzcPc")).as_deref(),
            Some("/media/music/?yt=rmsPeSEzcPc")
        );
        assert_eq!(
            target("/music/lofihiphop/", None).as_deref(),
            Some("/media/music/lofihiphop/")
        );
        assert_eq!(target("/musical/", None), None);
        assert_eq!(target("/media/music/", None), None);
    }

    #[test]
    fn retired_site_paths_redirect() {
        assert_eq!(target("/donation", None).as_deref(), Some("/donate/"));
    }

    #[test]
    fn the_s3_page_is_the_storage_page() {
        assert_eq!(
            target("/dashboard/cloud/aws/s3/", None).as_deref(),
            Some("/dashboard/storage/")
        );
    }

    #[test]
    fn a_retired_game_server_goes_to_the_gameops_index() {
        for path in ["/dashboard/gameops/factorio/", "/dashboard/gameops/wow/"] {
            assert_eq!(target(path, None).as_deref(), Some("/dashboard/gameops/"));
        }
    }

    #[test]
    fn the_namespace_of_the_published_repos_is_their_index() {
        assert_eq!(target("/git/kbve/", None).as_deref(), Some("/git/"));
        assert_eq!(target("/git/kbve", None).as_deref(), Some("/git/"));
        assert_eq!(target("/git/kbve/proto/", None), None);
    }
}
