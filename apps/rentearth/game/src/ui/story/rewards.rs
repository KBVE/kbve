//! What quests have paid: copper, xp, and the items still waiting for room in
//! the bag. Kept beside the journal, and written after it.

use bevy::prelude::*;
use bevy_quests::{QuestItemReward, QuestRewards};

use crate::actors::people::Player;
use crate::items::inventory::{Bag, stow};
use crate::items::kinds::{Item, ItemDefs};
use crate::ui::language::keys::quest as words;
use kbve_i18n::I18n;

/// Copper to the silver, and silver to the gold.
const HUNDRED: u32 = 100;

/// `currency` is the copper paid and `xp` the experience, all told; `items`
/// are those yet to fit the bag.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Earned(pub QuestRewards);

impl Earned {
    pub(super) fn pay(&mut self, pay: &QuestRewards) {
        let add = |to: &mut Option<i32>, more: Option<i32>| {
            if let Some(more) = more.filter(|more| *more > 0) {
                *to = Some(to.unwrap_or(0).saturating_add(more));
            }
        };
        add(&mut self.0.currency, pay.currency);
        add(&mut self.0.xp, pay.xp);
        let items = pay.items.iter().filter(|item| item.amount > 0);
        self.0.items.extend(items.cloned());
    }
}

impl Earned {
    /// All the xp and coin paid so far, in words; none before the first.
    pub fn so_far(&self, spoken: &I18n) -> Option<String> {
        let xp = self.0.xp.filter(|xp| *xp > 0);
        let copper = self.0.currency.unwrap_or(0).max(0) as u32;
        let xp = xp.map(|xp| spoken.fmt(words::XP_HAD, &[("xp", &xp)]));
        let money = coins(copper).map(|(coin, n)| {
            let key = match coin {
                Coin::Gold => words::GOLD,
                Coin::Silver => words::SILVER,
                Coin::Copper => words::COPPER,
            };
            spoken.fmt(key, &[("n", &n)])
        });
        let all: Vec<String> = xp.into_iter().chain(money).collect();
        (!all.is_empty()).then(|| spoken.fmt(words::EARNED, &[("what", &all.join(", "))]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coin {
    Gold,
    Silver,
    Copper,
}

/// So much copper as the fewest coins, the dearest first.
pub fn coins(copper: u32) -> impl Iterator<Item = (Coin, u32)> {
    let silver = copper / HUNDRED;
    [
        (Coin::Gold, silver / HUNDRED),
        (Coin::Silver, silver % HUNDRED),
        (Coin::Copper, copper % HUNDRED),
    ]
    .into_iter()
    .filter(|(_, many)| *many > 0)
}

/// Puts what is waiting into the bag, as far as it has room.
pub(super) fn hand_over(
    mut earned: ResMut<Earned>,
    defs: Option<Res<ItemDefs>>,
    mut bags: Query<&mut Bag, With<Player>>,
) {
    let (Some(defs), Ok(mut bag)) = (defs, bags.single_mut()) else {
        return;
    };
    if earned.0.items.is_empty() || !(earned.is_changed() || bag.is_changed()) {
        return;
    }
    let mut left = Vec::new();
    for item in &earned.0.items {
        let Some(def) = defs.get(&item.item_ref) else {
            warn!("quests: no item {} to pay", item.item_ref);
            continue;
        };
        let mut owed = item.amount.max(0) as u32;
        while owed > 0 {
            let some = owed.min(def.max_stack);
            let put = stow(
                bag.bypass_change_detection(),
                Item::many(&item.item_ref, some),
                &defs,
            );
            owed -= some - put.as_ref().map_or_else(|over| over.count, |()| 0);
            if put.is_err() {
                break;
            }
        }
        if owed > 0 {
            left.push(QuestItemReward {
                amount: owed as i32,
                ..item.clone()
            });
        }
    }
    if left != earned.0.items {
        bag.set_changed();
        earned.0.items = left;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_inventory::grid::Grid;

    fn reward(item: &str, amount: i32) -> QuestItemReward {
        QuestItemReward {
            item_ref: item.into(),
            amount,
            ..default()
        }
    }

    #[test]
    fn what_was_earned_is_said_all_told() {
        let spoken = crate::ui::language::words("en");
        let mut earned = Earned::default();
        assert_eq!(earned.so_far(&spoken), None);
        earned.pay(&QuestRewards {
            xp: Some(250),
            currency: Some(2500),
            ..default()
        });
        let said = earned.so_far(&spoken).unwrap();
        assert_eq!(said, "Earned: 250 xp, 25 silver");
    }

    #[test]
    fn copper_is_counted_in_hundreds() {
        let of = |copper| coins(copper).collect::<Vec<_>>();
        assert_eq!(of(0), []);
        assert_eq!(of(99), [(Coin::Copper, 99)]);
        assert_eq!(of(2500), [(Coin::Silver, 25)]);
        assert_eq!(
            of(10_203),
            [(Coin::Gold, 1), (Coin::Silver, 2), (Coin::Copper, 3)]
        );
    }

    #[test]
    fn items_go_in_the_bag_once_and_what_has_no_room_waits_for_it() {
        let count = |app: &mut App, key: &str| {
            let mut bags = app.world_mut().query::<&Bag>();
            crate::items::cooking::count(bags.single(app.world()).unwrap(), key)
        };
        let mut app = App::new();
        app.insert_resource(ItemDefs::read())
            .init_resource::<Earned>()
            .add_systems(Update, hand_over);
        let player = app.world_mut().spawn((Player, Bag(Grid::new(1, 1)))).id();
        app.world_mut().resource_mut::<Earned>().pay(&QuestRewards {
            items: vec![reward("medkit", 13), reward("gone-from-the-itemdb", 1)],
            ..default()
        });
        app.update();
        app.update();
        assert_eq!(count(&mut app, "medkit"), 10, "a cell's worth");
        let waiting = |app: &App| app.world().resource::<Earned>().0.items.clone();
        assert_eq!(waiting(&app), [reward("medkit", 3)]);

        app.world_mut().entity_mut(player).insert(Bag::default());
        app.update();
        app.update();
        assert_eq!(count(&mut app, "medkit"), 3, "into the new bag");
        assert!(waiting(&app).is_empty());
    }
}
