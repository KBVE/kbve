use std::sync::LazyLock;

use kbve_i18n::{Catalog, I18n};

include!(concat!(env!("OUT_DIR"), "/i18n_keys.rs"));
include!(concat!(env!("OUT_DIR"), "/i18n_locales.rs"));

fn catalog(code: &str) -> Option<Catalog> {
    let (_, source) = LOCALES.iter().find(|(known, _)| *known == code)?;
    Some(Catalog::from_json(source).expect("build.rs embedded this file as a catalog"))
}

static ENGLISH: LazyLock<I18n> = LazyLock::new(|| {
    I18n::new(catalog("en").expect("schemas/i18n/locales/en has game.rareicon.json"))
});

pub fn english() -> I18n {
    ENGLISH.clone()
}

/// English beneath `code`, or English alone when this game has no catalog for
/// it: a page may name any locale it knows of, and a missing one is not an
/// error worth a blank screen.
pub fn speaking(code: Option<&str>) -> I18n {
    let mut i18n = english();
    if let Some(code) = code.map(str::trim).filter(|code| *code != "en")
        && let Some(chosen) = catalog(code)
    {
        i18n.switch(code, chosen);
    }
    i18n
}

/// The locale the page chose (`rareicon:lang`), or `RAREICON_LANG` natively.
pub fn chosen() -> I18n {
    speaking(crate::dev::asked("lang").as_deref())
}

/// `copper` as `rareicon_world::money::said` tells it, in the catalog's words.
pub fn money(i18n: &I18n, copper: u64) -> String {
    use rareicon_world::money::Coin;
    rareicon_world::money::told(copper, i18n.get(keys::money::BETWEEN), |coin, count| {
        let key = match coin {
            Coin::Gold => keys::money::GOLD,
            Coin::Silver => keys::money::SILVER,
            Coin::Copper => keys::money::COPPER,
        };
        i18n.count(key, count, &[])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_locale_agrees_with_english() {
        let en = catalog("en").unwrap();
        for (code, _) in LOCALES {
            let faults = catalog(code).unwrap().check_against(&en);
            assert!(faults.is_empty(), "{code}: {faults:?}");
        }
    }

    #[test]
    fn a_locale_without_a_catalog_is_english() {
        assert_eq!(speaking(Some("xx")).locale(), "en");
        assert_eq!(speaking(None).locale(), "en");
        assert_eq!(speaking(Some("en")).locale(), "en");
    }

    #[test]
    fn money_reads_as_the_world_tells_it() {
        let i18n = english();
        for copper in [0, 1, 45, 100, 300, 11_250, 10_007, 1_234_567] {
            assert_eq!(money(&i18n, copper), rareicon_world::money::said(copper));
        }
    }
}
