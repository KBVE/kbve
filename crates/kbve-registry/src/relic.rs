//! An item's `relic` block: the icon catalog variant its picture is painted
//! from, and whom that picture owes.
//!
//! [`check`] holds each relic to the item it is on, the catalog variant, its
//! licence and the line of the i18n catalog that says how one is found.
//!
//! The audit that judges a variant eligible writes a file nobody commits, so
//! its verdict is copied into the row and the check refuses anything it
//! would not ship. A test reads the audit where it is present and holds each
//! row's copy to it.

use std::path::Path;

use kbve_proto::kbve::icon::v1::IconLicense;
use kbve_proto::kbve::item::v1::{Item, ItemRegistry, Relic, RelicCredit};

use crate::Fault;
use crate::front::Front;
use crate::professiondb::list;
use crate::spelldb::coded;

/// The audit verdicts a relic may carry. `site-only` is a trademark the
/// catalog may show and the game may not, so it is refused by name rather
/// than by omission.
const SHIPPABLE: [&str; 2] = ["eligible", "eligible-with-credit"];

/// Packs whose every glyph is somebody's mark. Their data licence does not
/// cover the mark it draws.
const BRAND_PACKS: [&str; 3] = ["simple-icons", "devicon", "logos"];

/// Whether a relic's verdict is one the game may ship, and its credit says
/// what its licence asks.
fn shippable(name: &str, relic: &Relic) -> Result<(), Fault> {
    if !SHIPPABLE.contains(&relic.verdict.as_str()) {
        return Err(Fault::Malformed(
            name.to_string(),
            "relic.verdict".to_string(),
            format!("is '{}', which the game may not ship", relic.verdict),
        ));
    }
    let Some(credit) = relic.credit.as_ref() else {
        return Err(Fault::Missing(name.to_string(), "relic.credit".to_string()));
    };
    for (field, said) in [
        ("relic.ramp_ref", &relic.ramp_ref),
        ("relic.found_key", &relic.found_key),
        ("relic.credit.author", &credit.author),
        ("relic.credit.source_url", &credit.source_url),
        ("relic.credit.license_url", &credit.license_url),
    ] {
        if said.is_empty() {
            return Err(Fault::Missing(name.to_string(), field.to_string()));
        }
    }
    owed(name, &relic.verdict, credit)
}

/// Whether the credit says what its licence asks. A licence that asks for
/// credit is the one a missing line costs, so it is the one refused here.
fn owed(name: &str, verdict: &str, credit: &RelicCredit) -> Result<(), Fault> {
    let wrong = |field: &str, why: &str| {
        Err(Fault::Malformed(
            name.to_string(),
            field.to_string(),
            why.to_string(),
        ))
    };
    let credited = matches!(
        IconLicense::try_from(credit.license),
        Ok(IconLicense::CcBy | IconLicense::CcBySa)
    );
    match IconLicense::try_from(credit.license) {
        Ok(
            IconLicense::Unspecified
            | IconLicense::CcByNc
            | IconLicense::CcByNd
            | IconLicense::Proprietary
            | IconLicense::Custom,
        )
        | Err(_) => {
            return wrong(
                "relic.credit.license",
                "is not a licence a game can ship under",
            );
        }
        _ => {}
    }
    if credited != (verdict == "eligible-with-credit") {
        return wrong(
            "relic.verdict",
            "disagrees with credit.license on whether credit is owed",
        );
    }
    if credited && credit.attribution_line.is_empty() {
        return wrong("relic.credit.attribution_line", "is owed and empty");
    }
    if credited && !credit.modified {
        return wrong(
            "relic.credit.modified",
            "must say the art was changed, which a 16px repaint always is",
        );
    }
    Ok(())
}

/// Every relic held to what it names: the item it is on, which must be tagged
/// relic and drawn as its variant; its catalog variant, which must exist and
/// be no mark; its licence; and its found line. An item tagged relic with no
/// `relic` block is refused too, for it would ship a picture nobody credited.
pub fn check(
    items: &ItemRegistry,
    catalog: &Path,
    english: &serde_json::Value,
) -> Result<(), Fault> {
    let wrong = |row: &str, field: &str, why: String| {
        Err(Fault::Malformed(row.to_string(), field.to_string(), why))
    };
    for item in &items.items {
        let name = item.r#ref.as_str();
        let tagged = item.tags.iter().any(|tag| tag == "relic");
        let Some(relic) = item.relic.as_ref() else {
            if tagged {
                return wrong(
                    name,
                    "tags",
                    "say relic, and it has no relic block".to_string(),
                );
            }
            continue;
        };
        if !tagged {
            return wrong(
                name,
                "tags",
                "do not say relic, and it has a relic block".to_string(),
            );
        }
        shippable(name, relic)?;
        if drawn(item).is_none() {
            return wrong(
                name,
                "icon",
                "is not the <term>/<variant> of the catalog a relic is painted from".to_string(),
            );
        }
        variant(item, catalog)?;
        let found = relic
            .found_key
            .split('.')
            .try_fold(english, |at, segment| at.get(segment));
        if !found.is_some_and(serde_json::Value::is_string) {
            return wrong(
                name,
                "relic.found_key",
                format!(
                    "is {}, which the English catalog has no line for",
                    relic.found_key
                ),
            );
        }
    }
    Ok(())
}

/// The catalog term and variant an item's picture is painted from, by its
/// `icon`: `<term>/<variant>`.
pub fn drawn(item: &Item) -> Option<(&str, &str)> {
    item.icon
        .as_deref()?
        .split_once('/')
        .filter(|(term, variant)| !term.is_empty() && !variant.is_empty() && !variant.contains('/'))
}

/// The catalog variant a relic is painted from: there, and no mark.
fn variant(item: &Item, catalog: &Path) -> Result<(), Fault> {
    let name = item.r#ref.as_str();
    let (Some(relic), Some((term_ref, variant_ref))) = (item.relic.as_ref(), drawn(item)) else {
        return Ok(());
    };
    let wrong =
        |field: &str, why: String| Err(Fault::Malformed(name.to_string(), field.to_string(), why));
    let file = catalog.join(format!("{}.mdx", term_ref));
    let Ok(text) = std::fs::read_to_string(&file) else {
        return wrong(
            "icon",
            format!("names {term_ref}, which the icon catalog has no term for"),
        );
    };
    let term = Front::nested(&text);
    let Some(at) = (0..)
        .map_while(|at| term.get(&format!("icons.{at}.ref")).map(|said| (at, said)))
        .find(|(_, said)| *said == variant_ref)
        .map(|(at, _)| at)
    else {
        return wrong(
            "icon",
            format!("names {variant_ref}, which {term_ref} has no variant for"),
        );
    };

    let tags = list(&term, &format!("icons.{at}.tags"));
    let categories = list(&term, "categories");
    let marked = categories.iter().any(|category| category == "brand")
        || tags
            .iter()
            .any(|tag| tag == "brand" || BRAND_PACKS.contains(&tag.as_str()))
        || ["brand-", "logo-", "mark-"]
            .iter()
            .any(|prefix| variant_ref.starts_with(prefix));
    if marked {
        return wrong(
            "icon",
            format!("is {term_ref}/{variant_ref}, which is a mark"),
        );
    }

    // Once the catalog stamps a licence on each variant, the row's credit has
    // to be that one: the variant's, never the term's default.
    if let Some(said) = term.get(&format!("icons.{at}.license.license")) {
        let theirs = coded!(
            IconLicense,
            "ICON_LICENSE",
            name,
            "relic.credit.license",
            said
        )?;
        if relic.credit.as_ref().map(|credit| credit.license) != Some(theirs) {
            return wrong(
                "relic.credit.license",
                format!("is not {said}, which the catalog says the variant is under"),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relic(verdict: &str, license: IconLicense, line: &str) -> Relic {
        Relic {
            ramp_ref: "diamond".into(),
            found_key: "relic.found.scribed".into(),
            verdict: verdict.into(),
            credit: Some(RelicCredit {
                license: license as i32,
                author: "Someone".into(),
                source_url: "https://example.org/x".into(),
                license_url: "https://example.org/l".into(),
                attribution_line: line.into(),
                modified: true,
            }),
            description: None,
        }
    }

    #[test]
    fn a_relics_block_reads_whole_off_its_item_row() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let items = crate::itemdb::read(&root.join("docs/itemdb")).expect("the item table reads");
        let sigil = items
            .items
            .iter()
            .find(|item| item.r#ref == "sigil-of-crossed-blades")
            .expect("the crossed blades are an item");
        let relic = sigil.relic.as_ref().expect("and a relic");
        assert_eq!(drawn(sigil), Some(("sword-cross", "mdi")));
        assert!(relic.credit.as_ref().is_some_and(|credit| credit.modified));
        assert!(relic.description.is_some());
    }

    #[test]
    fn a_variant_the_catalog_has_not_got_is_refused() {
        let catalog = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(crate::ICON_CATALOG);
        if !catalog.is_dir() {
            return;
        }
        let mut item = Item {
            r#ref: "sigil-of-crossed-blades".into(),
            icon: Some("sword-cross/mdi".into()),
            relic: Some(relic("eligible", IconLicense::Apache2, "MDI")),
            ..Default::default()
        };
        assert_eq!(variant(&item, &catalog), Ok(()));
        item.icon = Some("sword-cross/nope".into());
        assert!(matches!(
            variant(&item, &catalog),
            Err(Fault::Malformed(_, field, _)) if field == "icon"
        ));
    }

    #[test]
    fn a_site_only_mark_is_refused() {
        assert!(matches!(
            shippable("crossed", &relic("site-only", IconLicense::Mit, "x")),
            Err(Fault::Malformed(_, field, _)) if field == "relic.verdict"
        ));
    }

    #[test]
    fn credit_owed_and_not_given_is_refused() {
        let ships = |verdict, license, line| shippable("crossed", &relic(verdict, license, line));
        assert!(ships("eligible-with-credit", IconLicense::CcBy, "").is_err());
        assert!(
            ships("eligible", IconLicense::CcBy, "Lorc, CC BY 3.0").is_err(),
            "CC BY art under a verdict that owes nothing"
        );
        assert!(ships("eligible-with-credit", IconLicense::CcBy, "Lorc, CC BY 3.0").is_ok());
        assert!(ships("eligible", IconLicense::CcByNc, "x").is_err());
    }

    #[test]
    fn a_relic_on_an_item_not_tagged_one_is_refused() {
        let items = ItemRegistry {
            items: vec![Item {
                r#ref: "sigil-of-crossed-blades".into(),
                relic: Some(relic("eligible", IconLicense::Apache2, "MDI")),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(matches!(
            check(&items, Path::new("/nowhere"), &serde_json::Value::Null),
            Err(Fault::Malformed(_, field, _)) if field == "tags"
        ));
    }
}
