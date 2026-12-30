//! What a body is raised to do -- scout, soldier, mage -- apart from the kin it
//! is born as, read from the baked `docs/callingdb` registry. A creature row
//! names its calling; see `sheet::NpcId::calling`.
#![allow(
    clippy::disallowed_types,
    reason = "read by systems on the frame, never from a worker, so nothing races the frame for one"
)]

use std::collections::HashMap;
use std::sync::LazyLock;

use kbve_proto::kbve::calling::v1::CallingRegistry;
pub use kbve_proto::kbve::calling::v1::{Calling, CallingKit, CallingResource, CallingStyle};
use prost::Message;

static ROWS: LazyLock<HashMap<String, Calling>> = LazyLock::new(|| {
    CallingRegistry::decode(kbve_registry::CALLINGDB)
        .expect("the baked calling registry decodes")
        .callings
        .into_iter()
        .map(|row| (row.r#ref.clone(), row))
        .collect()
});

/// The calling whose ref is `slug`; `None` for one nobody wrote, which the
/// registry refuses to bake for any row that names it.
pub fn of(slug: &str) -> Option<&'static Calling> {
    ROWS.get(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scout_fights_up_close_in_a_rage_and_is_trained_at_the_barracks() {
        let scout = of("scout").expect("no scout calling");
        assert_eq!(scout.style(), CallingStyle::Melee);
        assert_eq!(scout.resource(), CallingResource::Rage);
        assert!(scout.trains_at.iter().any(|hall| hall == "barracks"));
    }

    #[test]
    fn a_mage_holds_off_and_is_taught_to_burn() {
        let mage = of("mage").expect("no mage calling");
        assert_eq!(mage.style(), CallingStyle::Ranged);
        assert_eq!(mage.resource(), CallingResource::Mana);
        assert!(mage.spells.iter().any(|spell| spell == "fireball"));
    }

    #[test]
    fn a_soldier_would_rather_bronze_than_leather() {
        let soldier = of("soldier").expect("no soldier calling");
        let chest = soldier
            .kit
            .iter()
            .find(|kit| kit.slot() == kbve_proto::kbve::common::v1::EquipSlot::Chest)
            .expect("a soldier wants nothing on its chest");
        assert_eq!(chest.wants.first().map(String::as_str), Some("bronze"));
        assert_eq!(chest.wants.last().map(String::as_str), Some("leather"));
    }
}
