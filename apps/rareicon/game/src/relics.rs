//! The items that are relics, by their row's `relic` block, and whose art
//! each one's picture is. Decoded once here, so the credits, the bag and the
//! museum cannot disagree about which items owe a credit.
//!
//! An author, a licence and an address are data, not words to translate.

use std::sync::LazyLock;

use kbve_proto::kbve::icon::v1::IconLicense;
use kbve_proto::kbve::item::v1::Relic;
use rareicon_world::items::{self, ItemKey};

/// One relic, with the item it is and its credit said once.
#[derive(Debug, Clone)]
pub struct Shipped {
    pub key: ItemKey,
    pub relic: Relic,
    pub author: String,
    /// Named the way its author named it, with its version where the licence
    /// address carries one.
    pub licence: String,
    /// The line the licence asks for, and what was done to the art.
    pub note: String,
}

static RELICS: LazyLock<Vec<Shipped>> = LazyLock::new(|| {
    items::keys()
        .filter_map(|key| Some(shipped(key, items::get(key).relic.clone()?)))
        .collect()
});

/// Every relic, in item key order.
pub fn all() -> &'static [Shipped] {
    &RELICS
}

/// The relic `key` is, if it is one.
pub fn of(key: ItemKey) -> Option<&'static Shipped> {
    all().iter().find(|shipped| shipped.key == key)
}

pub fn shipped(key: ItemKey, relic: Relic) -> Shipped {
    let credit = relic.credit.clone().unwrap_or_default();
    let licence = licence(credit.license, &credit.license_url);
    let changed = "rasterised and recoloured";
    let note = match (credit.attribution_line.is_empty(), credit.modified) {
        (true, true) => changed.to_string(),
        (true, false) => String::new(),
        (false, true) => format!("{}; {changed}", credit.attribution_line),
        (false, false) => credit.attribution_line.clone(),
    };
    Shipped {
        key,
        author: credit.author,
        relic,
        licence,
        note,
    }
}

fn licence(license: i32, url: &str) -> String {
    let (named, whole) = match IconLicense::try_from(license) {
        Ok(IconLicense::Cc0) => ("CC0", false),
        Ok(IconLicense::CcBy) => ("CC BY", false),
        Ok(IconLicense::CcBySa) => ("CC BY-SA", false),
        Ok(IconLicense::CcByNc) => ("CC BY-NC", false),
        Ok(IconLicense::CcByNd) => ("CC BY-ND", false),
        Ok(IconLicense::Ofl) => ("SIL Open Font License", false),
        Ok(IconLicense::Mit) => ("MIT", true),
        Ok(IconLicense::Apache2) => ("Apache 2.0", true),
        Ok(IconLicense::Isc) => ("ISC", true),
        Ok(IconLicense::Bsd2) => ("BSD 2-Clause", true),
        Ok(IconLicense::Bsd3) => ("BSD 3-Clause", true),
        Ok(IconLicense::Unlicense) => ("The Unlicense", true),
        Ok(IconLicense::Wtfpl) => ("WTFPL", true),
        Ok(IconLicense::Unspecified | IconLicense::Proprietary | IconLicense::Custom) | Err(_) => {
            ("custom terms", true)
        }
    };
    // The CC and OFL addresses carry the version as a path segment
    // (`.../by/3.0/`); the name alone would credit a licence nobody chose.
    let version = url
        .split('/')
        .find(|segment| {
            segment.contains('.') && segment.split('.').all(|part| part.parse::<u8>().is_ok())
        })
        .filter(|_| !whole);
    match version {
        Some(version) => format!("{named} {version}"),
        None => named.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_baked_relic_is_an_item_with_a_credit() {
        assert!(!all().is_empty());
        for shipped in all() {
            assert!(
                items::get(shipped.key)
                    .tags
                    .iter()
                    .any(|tag| tag == "relic")
            );
            assert_eq!(of(shipped.key).map(|at| &at.relic), Some(&shipped.relic));
            assert!(!shipped.author.is_empty() && !shipped.licence.is_empty());
        }
    }

    #[test]
    fn a_licence_carries_its_version() {
        let cc = "https://creativecommons.org/licenses/by/3.0/";
        assert_eq!(licence(IconLicense::CcBy as i32, cc), "CC BY 3.0");
        let apache = "https://www.apache.org/licenses/LICENSE-2.0";
        assert_eq!(licence(IconLicense::Apache2 as i32, apache), "Apache 2.0");
    }
}
