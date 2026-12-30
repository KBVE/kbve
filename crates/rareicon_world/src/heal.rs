//! Who heals others, and by what: one set of means, as `Can` is one set of
//! goals, so a priest, a paladin and a scout with a drink to spare are the
//! same kind of thing to every rule that asks. Whatever the means, the
//! health comes back by `Health::restore` or by being tended, never by a
//! rule of its own.

/// How a body heals others, from its row's `heals-by-` tags.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Heals(u8);

impl Heals {
    /// By hand, as a priest: the wounded mend faster in a building it keeps.
    pub const BY_HAND: Heals = Heals(1);
    /// By mana, as a paladin: a heal cast on a hurt band-mate.
    pub const BY_MANA: Heals = Heals(1 << 1);
    /// By what it carries: a drink handed to a hurt band-mate that has none.
    pub const BY_ITEM: Heals = Heals(1 << 2);

    /// Healing nobody.
    pub const fn empty() -> Heals {
        Heals(0)
    }

    /// Whether it heals by no means at all.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// By either's means.
    pub const fn union(self, other: Heals) -> Heals {
        Heals(self.0 | other.0)
    }

    /// Whether it heals by every one of `other`'s means.
    pub const fn contains(self, other: Heals) -> bool {
        self.0 & other.0 == other.0
    }

    /// The means `tags` name.
    pub fn of_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Heals {
        tags.into_iter()
            .fold(Heals::empty(), |heals, tag| match tag {
                "heals-by-hand" => heals.union(Heals::BY_HAND),
                "heals-by-mana" => heals.union(Heals::BY_MANA),
                "heals-by-item" => heals.union(Heals::BY_ITEM),
                _ => heals,
            })
    }
}

/// How many times faster the wounded mend in a building somebody who heals
/// by hand is in.
pub const STAFFED: f32 = 2.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_heals_by_what_its_tags_name() {
        let heals = Heals::of_tags(["villager", "heals-by-hand", "heals-by-item"]);
        assert!(heals.contains(Heals::BY_HAND) && heals.contains(Heals::BY_ITEM));
        assert!(!heals.contains(Heals::BY_MANA));
        assert!(Heals::of_tags(["villager"]).is_empty());
    }

    /// A priest keeps every chapel and heals by hand.
    #[test]
    fn a_priest_heals_by_hand() {
        let priest = crate::sheet::NpcId::of("priest");
        assert!(priest.heals().contains(Heals::BY_HAND));
    }

    /// Long Field's chapel keeps a physician at its infirmary's physick
    /// table, who heals by hand.
    #[test]
    fn a_physician_keeps_the_chapels_infirmary() {
        let physician = crate::sheet::NpcId::of("physician");
        assert!(physician.heals().contains(Heals::BY_HAND));
        let kept = crate::villagers::villagers().iter().any(|villager| {
            villager.npc == physician
                && villager.settlement == crate::settlement::RowId::of("long-field-village")
                && villager.station.is_some()
        });
        assert!(kept, "Long Field's chapel has no physician");
    }
}
