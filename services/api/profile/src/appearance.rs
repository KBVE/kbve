//! A member's page settings, `kbve.profile.v1.ProfileAppearance`, and the
//! checks the service makes before it stores one or puts one on the page. They
//! repeat `profile.appearance`'s CHECKs and the proto-zod schema; the database
//! stays the authority on text.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_photo_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Colors>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub kind: String,
    pub handle: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: &'static str,
    pub message: &'static str,
}

const BIO_MAX: usize = 160;
const STATUS_MAX: usize = 80;
const LINKS_MAX: usize = 5;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("appearance regex"))
}

/// A link button's site: the label, the URL built from a handle, and the only
/// shape that URL may have once built.
pub struct Site {
    pub kind: &'static str,
    pub label: &'static str,
    handle_ok: fn(&str) -> bool,
    url: fn(&str) -> String,
    href: fn() -> &'static Regex,
}

macro_rules! pattern {
    ($p:literal) => {{
        static CELL: OnceLock<Regex> = OnceLock::new();
        re(&CELL, $p)
    }};
}

fn dns_label_handle(h: &str) -> bool {
    pattern!(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").is_match(h)
}

pub const SITES: &[Site] = &[
    Site {
        kind: "github",
        label: "GitHub",
        handle_ok: |h| pattern!(r"^[a-z0-9]([a-z0-9-]{0,37}[a-z0-9])?$").is_match(h),
        url: |h| format!("https://github.com/{h}"),
        href: || pattern!(r"^https://github\.com/[a-z0-9-]{1,39}$"),
    },
    Site {
        kind: "x",
        label: "X",
        handle_ok: |h| pattern!(r"^[a-z0-9_]{1,15}$").is_match(h),
        url: |h| format!("https://x.com/{h}"),
        href: || pattern!(r"^https://x\.com/[a-z0-9_]{1,15}$"),
    },
    Site {
        kind: "bluesky",
        label: "Bluesky",
        handle_ok: |h| {
            h.len() <= 253
                && pattern!(r"^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$").is_match(h)
                && !h.split('.').any(|l| l.starts_with("xn--"))
        },
        url: |h| format!("https://bsky.app/profile/{h}"),
        href: || pattern!(r"^https://bsky\.app/profile/[a-z0-9.-]{1,253}$"),
    },
    Site {
        kind: "youtube",
        label: "YouTube",
        handle_ok: |h| pattern!(r"^[a-z0-9._-]{3,30}$").is_match(h),
        url: |h| format!("https://www.youtube.com/@{h}"),
        href: || pattern!(r"^https://www\.youtube\.com/@[a-z0-9._-]{3,30}$"),
    },
    Site {
        kind: "twitch",
        label: "Twitch",
        handle_ok: |h| pattern!(r"^[a-z0-9_]{4,25}$").is_match(h),
        url: |h| format!("https://www.twitch.tv/{h}"),
        href: || pattern!(r"^https://www\.twitch\.tv/[a-z0-9_]{4,25}$"),
    },
    Site {
        kind: "steam",
        label: "Steam",
        handle_ok: |h| pattern!(r"^[a-z0-9_-]{2,32}$").is_match(h),
        url: |h| format!("https://steamcommunity.com/id/{h}"),
        href: || pattern!(r"^https://steamcommunity\.com/id/[a-z0-9_-]{2,32}$"),
    },
    Site {
        kind: "itch",
        label: "itch.io",
        handle_ok: |h| dns_label_handle(h) && h != "www" && h != "api" && !h.starts_with("xn--"),
        url: |h| format!("https://{h}.itch.io"),
        href: || pattern!(r"^https://[a-z0-9-]{1,63}\.itch\.io$"),
    },
];

pub fn site(kind: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| s.kind == kind)
}

/// The URL a link opens: built from the handle, then held to its site's shape.
pub fn link_href(kind: &str, handle: &str) -> Option<String> {
    let site = site(kind)?;
    if !(site.handle_ok)(handle) {
        return None;
    }
    let url = (site.url)(handle);
    (site.href)().is_match(&url).then_some(url)
}

pub fn hex_ok(s: &str) -> bool {
    pattern!(r"^#[0-9a-f]{6}$").is_match(s)
}

pub fn banner_ok(s: &str) -> bool {
    pattern!(r"^[0-9]{10,16}-[0-9a-f]{10,16}$").is_match(s)
}

/// profile.appearance_text_ok: no control, format, bidi, zero-width, tag or
/// filler characters, something that is not a space or a mark, and no run of
/// five marks.
pub fn text_ok(s: &str, max: usize) -> bool {
    let n = s.chars().count();
    (1..=max).contains(&n)
        && !pattern!(
            r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\x{115F}\x{1160}\x{2060}-\x{206F}\x{2800}\x{3164}\x{FFA0}\x{FFF0}-\x{FFFC}\x{16FE4}\x{1D159}\x{E0000}-\x{E00FF}\x{E01F0}-\x{E0FFF}]"
        )
        .is_match(s)
        && pattern!(r"[^\p{Zs}\p{M}]").is_match(s)
        && !pattern!(r"\p{M}{5}").is_match(s)
}

impl Appearance {
    /// What a member may send: identity and timestamps come from the server.
    pub fn validate(&self) -> Result<(), FieldError> {
        let bad = |field, message| Err(FieldError { field, message });
        if let Some(b) = &self.banner_photo_id
            && !banner_ok(b)
        {
            return bad("banner_photo_id", "not an Unsplash photo id");
        }
        if let Some(t) = &self.bio
            && !text_ok(t, BIO_MAX)
        {
            return bad("bio", "1 to 160 characters of plain, visible text");
        }
        if let Some(t) = &self.status
            && !text_ok(t, STATUS_MAX)
        {
            return bad("status", "1 to 80 characters of plain, visible text");
        }
        if let Some(c) = &self.colors {
            if c.accent.as_deref().is_some_and(|h| !hex_ok(h)) {
                return bad("colors.accent", "a lowercase #rrggbb colour");
            }
            if c.backdrop.as_deref().is_some_and(|h| !hex_ok(h)) {
                return bad("colors.backdrop", "a lowercase #rrggbb colour");
            }
        }
        if self.links.len() > LINKS_MAX {
            return bad("links", "five links at most");
        }
        let mut seen: Vec<&str> = Vec::with_capacity(self.links.len());
        for l in &self.links {
            if link_href(&l.kind, &l.handle).is_none() {
                return bad("links", "not a handle this site accepts");
            }
            if seen.contains(&l.kind.as_str()) {
                return bad("links", "one link per site");
            }
            seen.push(&l.kind);
        }
        Ok(())
    }

    /// Only what passes is kept, so a row from an older or looser writer can
    /// never put a bad value on the page.
    pub fn sanitized(mut self) -> Self {
        self.banner_photo_id = self.banner_photo_id.filter(|b| banner_ok(b));
        self.bio = self.bio.filter(|t| text_ok(t, BIO_MAX));
        self.status = self.status.filter(|t| text_ok(t, STATUS_MAX));
        self.colors = self.colors.map(|c| Colors {
            accent: c.accent.filter(|h| hex_ok(h)),
            backdrop: c.backdrop.filter(|h| hex_ok(h)),
        });
        let mut seen: Vec<String> = Vec::new();
        self.links.retain(|l| {
            let keep = link_href(&l.kind, &l.handle).is_some() && !seen.contains(&l.kind);
            if keep {
                seen.push(l.kind.clone());
            }
            keep
        });
        self.links.truncate(LINKS_MAX);
        self
    }
}

/// Black or white, whichever contrasts more with `hex` (WCAG relative luminance).
pub fn ink_for(hex: &str) -> &'static str {
    let channel = |i: usize| {
        let v = u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    if !hex_ok(hex) {
        return "#ffffff";
    }
    let l = 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
    // Contrast with white (1.05 / (l + 0.05)) beats black ((l + 0.05) / 0.05)
    // below this luminance.
    if l < 0.179 { "#ffffff" } else { "#000000" }
}

/// The database constraint a refused write names, as the field it guards.
pub fn field_for_constraint(message: &str) -> &'static str {
    [
        ("appearance_banner_chk", "banner_photo_id"),
        ("appearance_bio_chk", "bio"),
        ("appearance_status_chk", "status"),
        ("appearance_accent_chk", "colors.accent"),
        ("appearance_backdrop_chk", "colors.backdrop"),
        ("appearance_links_chk", "links"),
    ]
    .into_iter()
    .find_map(|(c, f)| message.contains(c).then_some(f))
    .unwrap_or("appearance")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Case {
        kind: String,
        handle: String,
        href: Option<String>,
    }

    #[test]
    fn links_match_the_shared_corpus() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../packages/proto-zod/codegen/__tests__/fixtures/profile-links.json"
        ))
        .unwrap();
        assert!(cases.len() > 900);
        for c in cases {
            assert_eq!(
                link_href(&c.kind, &c.handle),
                c.href,
                "{} {:?}",
                c.kind,
                c.handle
            );
        }
    }

    #[test]
    fn every_site_builds_a_url_its_own_shape_accepts() {
        for s in SITES {
            let h = if s.kind == "bluesky" {
                "kbve.bsky.social"
            } else {
                "kbve"
            };
            let url = link_href(s.kind, h).unwrap();
            assert!(url.starts_with("https://"), "{url}");
            for other in SITES.iter().filter(|o| o.kind != s.kind) {
                assert!(!(other.href)().is_match(&url), "{url} fits {}", other.kind);
            }
        }
    }

    #[test]
    fn text_wants_something_visible_and_no_mark_stack() {
        for ok in [
            "Hi there",
            "cafe\u{301}",
            "\u{2764}\u{FE0F}",
            "\u{5D1}\u{5BC}\u{5B8}\u{5BD}\u{591}",
        ] {
            assert!(text_ok(ok, 160), "{ok:?}");
        }
        for bad in [
            "",
            " ",
            "\u{3000}",
            "a\nb",
            "a\u{202E}b",
            "a\u{200D}b",
            "\u{3164}",
            "\u{2800}",
            "\u{301}",
            "\u{FE0F}",
            "\u{1D159}",
            "a\u{300}\u{301}\u{302}\u{303}\u{304}",
            "hi\u{E0041}",
            "\u{600}x",
        ] {
            assert!(!text_ok(bad, 160), "{bad:?}");
        }
        assert!(!text_ok(&"a".repeat(161), 160));
        assert!(text_ok(&"é".repeat(160), 160));
    }

    #[test]
    fn a_write_is_held_to_every_field_rule() {
        let good = Appearance {
            banner_photo_id: Some("1594671581654-cc7ed83167bb".into()),
            bio: Some("Building".into()),
            colors: Some(Colors {
                accent: Some("#3a7bd5".into()),
                backdrop: None,
            }),
            links: vec![
                Link {
                    kind: "github".into(),
                    handle: "kbve".into(),
                },
                Link {
                    kind: "itch".into(),
                    handle: "kbve".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(good.validate(), Ok(()));

        let field = |a: Appearance| a.validate().unwrap_err().field;
        let with = |f: fn(&mut Appearance)| {
            let mut a = good.clone();
            f(&mut a);
            a
        };
        assert_eq!(
            field(with(|a| a.banner_photo_id = Some("https://x".into()))),
            "banner_photo_id"
        );
        assert_eq!(
            field(with(
                |a| a.colors.as_mut().unwrap().accent = Some("red".into())
            )),
            "colors.accent"
        );
        assert_eq!(
            field(with(
                |a| a.colors.as_mut().unwrap().backdrop = Some("#FFFFFF".into())
            )),
            "colors.backdrop"
        );
        assert_eq!(field(with(|a| a.status = Some(" ".into()))), "status");
        assert_eq!(field(with(|a| a.links[1].kind = "github".into())), "links");
        assert_eq!(
            field(with(|a| a.links[0].handle = "javascript:alert(1)".into())),
            "links"
        );
        assert_eq!(field(with(|a| a.links[0].kind = "website".into())), "links");
    }

    #[test]
    fn a_link_object_takes_kind_and_handle_and_nothing_else() {
        assert!(
            serde_json::from_str::<Appearance>(
                r#"{"links":[{"kind":"github","handle":"kbve","url":"https://evil.example"}]}"#
            )
            .is_err()
        );
        assert!(serde_json::from_str::<Appearance>(r##"{"accent_color":"#000000"}"##).is_err());
    }

    #[test]
    fn a_stored_row_loses_whatever_would_not_pass() {
        let a = Appearance {
            bio: Some("a\u{202E}b".into()),
            links: vec![
                Link {
                    kind: "github".into(),
                    handle: "kbve".into(),
                },
                Link {
                    kind: "github".into(),
                    handle: "other".into(),
                },
                Link {
                    kind: "x".into(),
                    handle: "https://evil".into(),
                },
            ],
            ..Default::default()
        }
        .sanitized();
        assert_eq!(a.bio, None);
        assert_eq!(
            a.links,
            vec![Link {
                kind: "github".into(),
                handle: "kbve".into()
            }]
        );
    }

    #[test]
    fn ink_contrasts_with_its_colour() {
        assert_eq!(ink_for("#000000"), "#ffffff");
        assert_eq!(ink_for("#ffffff"), "#000000");
        assert_eq!(ink_for("#3a7bd5"), "#000000");
        assert_eq!(ink_for("#1d3b8f"), "#ffffff");
        assert_eq!(ink_for("#f5d76e"), "#000000");
    }

    #[test]
    fn a_refused_constraint_names_its_field() {
        assert_eq!(
            field_for_constraint(
                r#"new row for relation "appearance" violates check constraint "appearance_links_chk""#
            ),
            "links"
        );
        assert_eq!(field_for_constraint("something else"), "appearance");
    }
}
