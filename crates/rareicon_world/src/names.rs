//! The realm's names: a townsperson is a given name and a family name off
//! the land, and is called by their trade, "Hal Thornbury, the Baker".
//!
//! Family names are places and ground, never a trade, so nobody is "Hal
//! Baker, the Smith". The named characters' own names are kept out of both
//! lists, so only they carry them.

use std::cell::RefCell;
use std::collections::HashSet;

/// Given names, men's and women's alike: a body is not drawn as either.
pub const GIVEN: [&str; 64] = [
    "Ada", "Agnes", "Alder", "Aldous", "Alys", "Ansel", "Bede", "Bram", "Bryony", "Cass", "Cedric",
    "Clem", "Corin", "Dacey", "Edda", "Edric", "Ellis", "Elowen", "Emmet", "Fenna", "Garrick",
    "Gil", "Greer", "Hal", "Hazel", "Hester", "Hew", "Hob", "Idony", "Isolde", "Ivo", "Joan",
    "Jory", "Kit", "Linnet", "Lorne", "Mabel", "Maud", "Merrin", "Milo", "Nell", "Odo", "Osric",
    "Perrin", "Pip", "Ralph", "Rook", "Rowan", "Sabine", "Sim", "Tamsin", "Teague", "Tilda",
    "Toby", "Ulric", "Wat", "Wilmot", "Winn", "Yarrow", "Bess", "Godric", "Orla", "Piers",
    "Rosamund",
];

/// Family names, each a place or a piece of ground.
pub const FAMILY: [&str; 64] = [
    "Alderney",
    "Ashby",
    "Barrowmere",
    "Blackthorn",
    "Brackenridge",
    "Bramley",
    "Brookfield",
    "Burrow",
    "Coombe",
    "Crowther",
    "Dale",
    "Dunmore",
    "Eastwold",
    "Elderby",
    "Fairweather",
    "Farrow",
    "Fennick",
    "Gorse",
    "Greaves",
    "Heathcote",
    "Hollins",
    "Hurst",
    "Ivesby",
    "Kestrel",
    "Kettlewell",
    "Langley",
    "Larkhill",
    "Lowther",
    "Marsh",
    "Meadows",
    "Millbrook",
    "Moorcroft",
    "Netherby",
    "Northcott",
    "Oakes",
    "Orchard",
    "Pennock",
    "Pikeley",
    "Ravensworth",
    "Ridgeway",
    "Rowntree",
    "Sallow",
    "Selby",
    "Shawcross",
    "Stonebridge",
    "Tanglewood",
    "Thornbury",
    "Underhill",
    "Upcott",
    "Vale",
    "Westbrook",
    "Wetherby",
    "Whinmoor",
    "Whitlock",
    "Wickham",
    "Willowby",
    "Winterbourne",
    "Woolley",
    "Yewdale",
    "Ashdown",
    "Bellhaven",
    "Cobbold",
    "Harrowgate",
    "Quarrie",
];

/// A given name and a family name, by `seed`.
pub fn drawn(seed: u32) -> (&'static str, &'static str) {
    let seed = seed as usize;
    (
        GIVEN[seed % GIVEN.len()],
        FAMILY[(seed / GIVEN.len()) % FAMILY.len()],
    )
}

/// A family name alone, for a household drawn by where it lives.
pub fn family(seed: u32) -> &'static str {
    FAMILY[seed as usize % FAMILY.len()]
}

/// `full`, followed by ", the `title`" if there is one.
pub fn called(full: &str, title: Option<&str>) -> &'static str {
    match title {
        Some(title) => intern(&format!("{full}, the {title}")),
        None => intern(full),
    }
}

/// `name` as a string that lives as long as the world: made once a thread,
/// however many times it is asked.
pub fn intern(name: &str) -> &'static str {
    thread_local! {
        static KEPT: RefCell<HashSet<&'static str>> = RefCell::default();
    }
    KEPT.with_borrow_mut(|kept| {
        if let Some(had) = kept.get(name) {
            return *had;
        }
        let made: &'static str = Box::leak(name.to_owned().into_boxed_str());
        kept.insert(made);
        made
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_name_is_listed_twice_nor_is_a_trade_nor_a_characters() {
        for list in [&GIVEN[..], &FAMILY[..]] {
            let unique: HashSet<_> = list.iter().collect();
            assert_eq!(unique.len(), list.len());
        }
        for taken in [
            "Marlow",
            "Wren",
            "Tam",
            "Maren",
            "Ambrose",
            "Fordham",
            "Reedley",
            "Holloway",
            "Ashwell",
            "Coldridge",
        ] {
            assert!(
                !GIVEN.contains(&taken) && !FAMILY.contains(&taken),
                "{taken}"
            );
        }
        for trade in [
            "Baker", "Smith", "Miller", "Weaver", "Tanner", "Fisher", "Farmer",
        ] {
            assert!(!FAMILY.contains(&trade), "{trade}");
        }
    }

    #[test]
    fn a_name_is_made_once() {
        let one = called("Hal Thornbury", Some("Baker"));
        assert_eq!(one, "Hal Thornbury, the Baker");
        assert!(std::ptr::eq(one, called("Hal Thornbury", Some("Baker"))));
    }
}
