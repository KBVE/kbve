//! Who made what the game shows, as the game ships it. `README.md`'s Credits
//! section stays the human-readable record; this is the copy a player reads,
//! from `ui::start`'s Credits page.
//!
//! Names, licences and addresses are data, not words to translate: a licence
//! is named the way its author named it, in every locale.

use std::sync::LazyLock;

use crate::i18n::keys::front;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credit {
    pub work: &'static str,
    /// `None` where the record names no author, rather than a guess at one.
    pub author: Option<&'static str>,
    pub licence: &'static str,
    pub url: Option<&'static str>,
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Art,
    Fonts,
    Relics,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Art, Kind::Fonts, Kind::Relics];

    pub fn heading(self) -> &'static str {
        match self {
            Kind::Art => front::CREDITS_ART,
            Kind::Fonts => front::CREDITS_FONTS,
            Kind::Relics => front::CREDITS_RELICS,
        }
    }

    pub fn credits(self) -> &'static [Credit] {
        match self {
            Kind::Art => ART,
            Kind::Fonts => FONTS,
            Kind::Relics => relics(),
        }
    }
}

const MANA_SEED: &str = "Seliel the Shaper";
const MANA_SEED_TERMS: &str = "free demo; upstream permits commercial use";
const MANA_SEED_AT: &str = "https://seliel-the-shaper.itch.io/";

const ART: &[Credit] = &[
    Credit {
        work: "Universal LPC Spritesheet Character Generator",
        author: Some("many contributing artists"),
        licence: "CC-BY-SA and GPL",
        url: Some(
            "https://github.com/liberatedpixelcup/Universal-LPC-Spritesheet-Character-Generator",
        ),
        note: Some("each asset's own credit travels with the pack, in its CREDITS.md"),
    },
    Credit {
        work: "Mana Seed Character Base",
        author: Some(MANA_SEED),
        licence: MANA_SEED_TERMS,
        url: Some(MANA_SEED_AT),
        note: None,
    },
    Credit {
        work: "Mana Seed Farmer Sprite System",
        author: Some(MANA_SEED),
        licence: MANA_SEED_TERMS,
        url: Some(MANA_SEED_AT),
        note: None,
    },
    Credit {
        work: "Resurrected RPG",
        author: None,
        licence: "free itch.io pack",
        url: None,
        note: Some("the grass colours, and the portal's strip"),
    },
];

const FONTS: &[Credit] = &[
    Credit {
        work: "Lora",
        author: Some("The Lora Project Authors"),
        licence: "SIL Open Font License 1.1",
        url: Some("https://github.com/cyrealtype/Lora-Cyrillic"),
        note: None,
    },
    Credit {
        work: "Playfair Display",
        author: Some("The Playfair Display Project Authors"),
        licence: "SIL Open Font License 1.1",
        url: Some("https://github.com/clauseggers/Playfair-Display"),
        note: None,
    },
];

/// Catalog icons the game ships as relics, from their itemdb rows rather than
/// kept by hand here, so a relic cannot ship without the credit its licence
/// asks for.
fn relics() -> &'static [Credit] {
    static RELICS: LazyLock<Vec<Credit>> =
        LazyLock::new(|| crate::relics::all().iter().map(relic).collect());
    &RELICS
}

fn relic(shipped: &'static crate::relics::Shipped) -> Credit {
    Credit {
        work: &rareicon_world::items::get(shipped.key).name,
        author: Some(&shipped.author)
            .filter(|author| !author.is_empty())
            .map(String::as_str),
        licence: &shipped.licence,
        url: shipped
            .relic
            .credit
            .as_ref()
            .map(|credit| credit.source_url.as_str())
            .filter(|url| !url.is_empty()),
        note: Some(shipped.note.as_str()).filter(|note| !note.is_empty()),
    }
}

/// Every kind that has something to say, in order. A kind with nothing in it
/// is left out entirely: a heading over nothing reads as credits gone missing.
pub fn shown() -> impl Iterator<Item = (Kind, &'static [Credit])> {
    Kind::ALL
        .into_iter()
        .map(|kind| (kind, kind.credits()))
        .filter(|(_, credits)| !credits.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const README: &str = include_str!("../README.md");

    /// The bold names in the README's Credits section: every set it credits.
    fn credited_in_readme() -> Vec<&'static str> {
        let (_, after) = README
            .split_once("\n## Credits\n")
            .expect("README.md has a Credits section");
        let section = after.split("\n## ").next().unwrap_or(after);
        section
            .split("**")
            .skip(1)
            .step_by(2)
            .filter(|name| !name.contains('\n'))
            .collect()
    }

    #[test]
    fn every_set_the_readme_credits_is_credited_in_game() {
        let credited = credited_in_readme();
        assert!(credited.len() >= 3, "read {credited:?} from the README");
        for name in credited {
            assert!(
                shown().any(|(_, credits)| credits.iter().any(|credit| credit.work.contains(name))),
                "{name} is credited in README.md but not in game"
            );
        }
    }

    #[test]
    fn every_credit_names_its_work_and_its_terms() {
        for (kind, credits) in shown() {
            for credit in credits {
                assert!(!credit.work.is_empty(), "a {kind:?} credit has no work");
                assert!(!credit.licence.is_empty(), "{} has no licence", credit.work);
                assert!(credit.author.is_none_or(|author| !author.is_empty()));
                assert!(
                    credit.url.is_none_or(|url| url.starts_with("https://")),
                    "{} has no address a player could type",
                    credit.work
                );
            }
        }
    }

    #[test]
    fn an_empty_kind_is_not_shown() {
        assert!(shown().all(|(_, credits)| !credits.is_empty()));
        assert_eq!(
            shown().any(|(kind, _)| kind == Kind::Relics),
            !Kind::Relics.credits().is_empty()
        );
    }

    #[test]
    fn every_relic_is_credited_and_a_cc_by_one_by_its_author() {
        let credited = Kind::Relics.credits();
        assert!(!crate::relics::all().is_empty());
        for shipped in crate::relics::all() {
            let name = &rareicon_world::items::get(shipped.key).name;
            assert!(
                credited.iter().any(|credit| credit.work == name.as_str()),
                "{} is shipped and not credited",
                rareicon_world::items::get(shipped.key).r#ref
            );
        }
        assert!(shown().any(|(kind, _)| kind == Kind::Relics));

        use kbve_proto::kbve::icon::v1::IconLicense;
        use kbve_proto::kbve::item::v1::{Relic, RelicCredit};
        let lorc = Relic {
            credit: Some(RelicCredit {
                license: IconLicense::CcBy as i32,
                author: "Lorc".into(),
                source_url: "https://game-icons.net/1x1/lorc/crossed-swords.html".into(),
                license_url: "https://creativecommons.org/licenses/by/3.0/".into(),
                attribution_line: "Lorc, game-icons.net, CC BY 3.0".into(),
                modified: true,
            }),
            ..crate::relics::all()[0].relic.clone()
        };
        let shipped = Box::leak(Box::new(crate::relics::shipped(
            crate::relics::all()[0].key,
            lorc,
        )));
        let credit = relic(shipped);
        assert_eq!(credit.author, Some("Lorc"));
        assert_eq!(credit.licence, "CC BY 3.0");
        assert!(credit.note.is_some_and(|note| note.contains("rasterised")));
    }

    #[test]
    fn every_heading_is_worded() {
        let i18n = crate::i18n::english();
        for kind in Kind::ALL {
            assert_ne!(i18n.get(kind.heading()), kind.heading());
        }
    }
}
