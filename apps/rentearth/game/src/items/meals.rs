//! Meals eaten: what an itemdb food row gives at once, and what it lends the
//! player's pools while it lasts. One meal is lent at a time, the last eaten.

use std::collections::BTreeSet;

use bevy::prelude::*;
use kbve_i18n::I18n;
use kbve_proto::kbve::item::v1::{HeldItem, Item as ItemRow, UseEffectType};

use crate::actors::people::Player;
use crate::actors::vitals::{Pool, Vitals};
use crate::items::cooking::{Galley, take};
use crate::items::inventory::Bag;
use crate::items::kinds::ItemDefs;
use crate::ui::language::keys::galley as words;

pub struct MealsPlugin;

impl Plugin for MealsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Eat>().add_systems(
            Update,
            (recall, eat, digest)
                .chain()
                .in_set(crate::base::Phase::React),
        );
        app.add_systems(Last, keep);
    }
}

/// Asked: the player eats one of this item.
#[derive(Message, Clone, Debug)]
pub struct Eat(pub String);

/// What a meal lends a pool, by its row's `effect_kind_custom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lent {
    MaxStamina,
    MaxHealth,
    /// Percent faster.
    StaminaRegen,
}

impl Lent {
    fn named(kind: &str) -> Option<Self> {
        match kind {
            "max-stamina" => Some(Self::MaxStamina),
            "max-health" => Some(Self::MaxHealth),
            "stamina-regen" => Some(Self::StaminaRegen),
            _ => None,
        }
    }

    fn lend(self, n: f32, vitals: &mut Vitals) {
        let more = |pool: &mut Pool| {
            pool.most += n;
            pool.now += n;
        };
        match self {
            Self::MaxStamina => more(&mut vitals.stamina),
            Self::MaxHealth => more(&mut vitals.health),
            Self::StaminaRegen => vitals.stamina.regen *= 1.0 + n / 100.0,
        }
    }

    fn take_back(self, n: f32, vitals: &mut Vitals) {
        let less = |pool: &mut Pool| {
            pool.most = (pool.most - n).max(0.0);
            pool.now = pool.now.min(pool.most);
        };
        match self {
            Self::MaxStamina => less(&mut vitals.stamina),
            Self::MaxHealth => less(&mut vitals.health),
            Self::StaminaRegen => vitals.stamina.regen /= 1.0 + n / 100.0,
        }
    }
}

/// A food as its row has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meal {
    pub heals: f32,
    pub energy: f32,
    pub mana: f32,
    /// Health a second, and for how many.
    pub mends: (f32, f32),
    pub secs: f32,
    pub lent: Vec<(Lent, f32)>,
}

impl Meal {
    pub fn of(key: &str) -> Option<Self> {
        crate::base::rows::items()
            .items
            .iter()
            .find(|row| row.r#ref == key)
            .and_then(Self::read)
    }

    fn read(row: &ItemRow) -> Option<Self> {
        let n = |n: Option<i32>| n.unwrap_or(0).max(0) as f32;
        let mended: f32 = (row.use_effects.iter())
            .filter(|effect| effect.r#type() == UseEffectType::Heal)
            .map(|effect| n(effect.amount))
            .sum();
        if !row.consumable.unwrap_or(false) || (row.food.is_none() && mended <= 0.0) {
            return None;
        }
        let food = row.food.clone().unwrap_or_default();
        Some(Self {
            heals: n(food.heals) + mended,
            energy: n(food.restore_energy),
            mana: n(food.restore_mana),
            mends: (
                food.regen_per_second.unwrap_or(0.0),
                food.regen_duration.unwrap_or(0.0),
            ),
            secs: n(food.duration),
            lent: (food.buff_effects.iter())
                .filter_map(|effect| {
                    let lent = Lent::named(effect.effect_kind_custom.as_deref()?)?;
                    Some((lent, n(effect.amount)))
                })
                .collect(),
        })
    }

    pub fn lasts(&self) -> bool {
        self.secs > 0.0 && !self.lent.is_empty()
    }

    /// What it gives, as read before eating it.
    pub fn gives(&self, menu: &I18n) -> String {
        let said = |key: &str, n: f32| menu.fmt(key, &[("n", &(n.round() as i64))]);
        let mut all = Vec::new();
        if self.lasts() {
            for &(lent, n) in &self.lent {
                let key = match lent {
                    Lent::MaxStamina => words::gives::MAX_STAMINA,
                    Lent::MaxHealth => words::gives::MAX_HEALTH,
                    Lent::StaminaRegen => words::gives::STAMINA_REGEN,
                };
                all.push(said(key, n));
            }
            all.push(said(words::gives::MINUTES, self.secs / 60.0));
        } else {
            if self.energy > 0.0 {
                all.push(said(words::gives::ENERGY, self.energy));
            }
            if self.heals > 0.0 {
                all.push(said(words::gives::HEALS, self.heals));
            }
        }
        all.join(", ")
    }

    /// Whether eating it would do anything.
    fn wanted(&self, vitals: &Vitals) -> bool {
        let low = |pool: &Pool, n: f32| n > 0.0 && pool.now < pool.most;
        let mends = self.mends.0 * self.mends.1;
        self.lasts()
            || low(&vitals.health, self.heals + mends)
            || low(&vitals.stamina, self.energy)
            || low(&vitals.mana, self.mana)
    }

    fn eaten(&self, vitals: &mut Vitals) {
        let fill = |pool: &mut Pool, n: f32| pool.now = (pool.now + n).min(pool.most);
        if self.lasts() {
            for &(lent, n) in &self.lent {
                lent.lend(n, vitals);
            }
        }
        fill(&mut vitals.health, self.heals);
        fill(&mut vitals.stamina, self.energy);
        fill(&mut vitals.mana, self.mana);
    }
}

/// On the player while a meal lasts.
#[derive(Component, Clone, Debug)]
pub struct Fed {
    pub key: String,
    /// When it wears off, on the world's clock.
    until: f64,
    lent: Vec<(Lent, f32)>,
}

impl Fed {
    pub fn left(&self, now: f64) -> f32 {
        (self.until - now).max(0.0) as f32
    }

    fn take_back(&self, vitals: &mut Vitals) {
        for &(lent, n) in &self.lent {
            lent.take_back(n, vitals);
        }
    }
}

/// The save's file for the meal that lasts: its item, worn by how many
/// thousandths of it have gone by.
const KEPT_AS: &str = "meal";
/// Seconds between writes of it.
const KEPT_EVERY: f32 = 10.0;

fn kept(fed: &Fed, now: f64) -> Option<HeldItem> {
    let secs = Meal::of(&fed.key)?.secs;
    Some(HeldItem {
        item_ref: fed.key.clone(),
        count: 1,
        wear: ((1.0 - fed.left(now) / secs) * 1000.0).clamp(0.0, 1000.0) as u32,
        ..default()
    })
}

fn back(kept: &HeldItem, now: f64) -> Option<Fed> {
    let meal = Meal::of(&kept.item_ref).filter(|meal| meal.lasts() && kept.wear < 1000)?;
    Some(Fed {
        key: kept.item_ref.clone(),
        until: now + f64::from(meal.secs) * f64::from(1000 - kept.wear) / 1000.0,
        lent: meal.lent,
    })
}

/// The meal the player was on when last kept goes on lending.
fn recall(
    mut commands: Commands,
    time: Res<Time>,
    mut player: Query<(Entity, &mut Vitals), With<Player>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok((who, mut vitals)) = player.single_mut() else {
        return;
    };
    *done = true;
    let Some(fed) = crate::base::save::read(KEPT_AS, None)
        .and_then(|kept| back(&kept, time.elapsed_secs_f64()))
    else {
        return;
    };
    for &(lent, n) in &fed.lent {
        lent.lend(n, &mut vitals);
    }
    commands.entity(who).insert(fed);
}

fn keep(
    time: Res<Time>,
    real: Res<Time<Real>>,
    player: Query<Option<&Fed>, With<Player>>,
    mut exits: MessageReader<AppExit>,
    mut since: Local<f32>,
    mut was: Local<Option<HeldItem>>,
) {
    let closing = exits.read().next().is_some();
    *since += real.delta_secs();
    if (*since < KEPT_EVERY && !closing) || crate::base::save::folder().is_none() {
        return;
    }
    *since = 0.0;
    let Ok(fed) = player.single() else {
        return;
    };
    let now = fed.and_then(|fed| kept(fed, time.elapsed_secs_f64()));
    if *was == now {
        return;
    }
    was.clone_from(&now);
    let now = now.unwrap_or_default();
    match closing {
        true => crate::base::save::write(KEPT_AS, &now),
        false => bevy::tasks::IoTaskPool::get()
            .spawn(async move { crate::base::save::write(KEPT_AS, &now) })
            .detach(),
    }
}

/// On the player while a meal mends them: health a second, and till when.
#[derive(Component, Clone, Copy, Debug)]
struct Mending(f32, f64);

/// The foods in a bag, each once, what lasts first.
pub fn larder(bag: &Bag) -> Vec<(String, Meal)> {
    let kinds: BTreeSet<&str> = (bag.0.iter())
        .map(|(_, placed)| placed.item.key.as_str())
        .collect();
    let mut foods: Vec<(String, Meal)> = kinds
        .into_iter()
        .filter_map(|key| Some((key.to_owned(), Meal::of(key)?)))
        .collect();
    foods.sort_by_key(|(_, meal)| !meal.lasts());
    foods
}

fn eat(
    mut commands: Commands,
    time: Res<Time>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    mut galley: ResMut<Galley>,
    mut asks: MessageReader<Eat>,
    mut player: Query<(Entity, &mut Bag, &mut Vitals, Option<&Fed>), With<Player>>,
) {
    for Eat(key) in asks.read() {
        let Ok((who, mut bag, mut vitals, fed)) = player.single_mut() else {
            continue;
        };
        let Some(meal) = Meal::of(key) else {
            continue;
        };
        if !meal.wanted(&vitals) {
            galley.say(menu.get(words::UNWANTED), true);
            continue;
        }
        if !take(&mut bag, key, 1) {
            continue;
        }
        let now = time.elapsed_secs_f64();
        if meal.lasts() {
            if let Some(fed) = fed {
                fed.take_back(&mut vitals);
            }
            commands.entity(who).insert(Fed {
                key: key.clone(),
                until: now + f64::from(meal.secs),
                lent: meal.lent.clone(),
            });
        }
        meal.eaten(&mut vitals);
        let (rate, secs) = meal.mends;
        if rate > 0.0 && secs > 0.0 {
            commands
                .entity(who)
                .insert(Mending(rate, now + f64::from(secs)));
        }
        let dish = defs.get(key).map_or(key.as_str(), |def| def.name.as_str());
        let gives = meal.gives(&menu);
        galley.say(
            match gives.is_empty() {
                true => menu.fmt(words::ATE, &[("dish", &dish)]),
                false => menu.fmt(words::ATE_FED, &[("dish", &dish), ("gives", &gives)]),
            },
            false,
        );
    }
}

/// A meal mends while it does, and wears off.
#[allow(clippy::type_complexity)]
fn digest(
    mut commands: Commands,
    time: Res<Time>,
    mut galley: ResMut<Galley>,
    mut player: Query<(Entity, &mut Vitals, Option<&Fed>, Option<&Mending>), With<Player>>,
) {
    let now = time.elapsed_secs_f64();
    for (who, mut vitals, fed, mending) in &mut player {
        if let Some(&Mending(rate, until)) = mending {
            let mut mended = *vitals;
            let health = &mut mended.health;
            health.now = (health.now + rate * time.delta_secs()).min(health.most);
            vitals.set_if_neq(mended);
            if now >= until {
                commands.entity(who).remove::<Mending>();
            }
        }
        if let Some(fed) = fed
            && now >= fed.until
        {
            fed.take_back(&mut vitals);
            commands.entity(who).remove::<Fed>();
            galley.freshen();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::inventory::stow;
    use crate::items::kinds::Item;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn app(step: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                step,
            )))
            .insert_resource(ItemDefs::read())
            .insert_resource(crate::ui::language::words("en"))
            .init_resource::<Galley>()
            .add_message::<Eat>()
            .add_systems(Update, (eat, digest).chain());
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(Duration::from_secs(10_000));
        let mut bag = Bag::default();
        let defs = ItemDefs::read();
        for (key, n) in [("spacers-hash", 2), ("captains-plate", 2), ("egg", 2)] {
            stow(&mut bag, Item::many(key, n), &defs).unwrap();
        }
        let who = app
            .world_mut()
            .spawn((Player, bag, Vitals::adventurer()))
            .id();
        app.update();
        (app, who)
    }

    fn vitals(app: &App, who: Entity) -> Vitals {
        *app.world().get::<Vitals>(who).unwrap()
    }

    #[test]
    fn a_meal_lends_till_it_wears_off() {
        let (mut app, who) = app(1.0);
        let was = vitals(&app, who);
        app.world_mut().write_message(Eat("spacers-hash".into()));
        app.update();
        let fed = vitals(&app, who);
        assert_eq!(fed.stamina.most, was.stamina.most + 25.0);
        assert_eq!(fed.stamina.now, fed.stamina.most);
        for _ in 0..500 {
            app.update();
        }
        assert!(app.world().get::<Fed>(who).is_none());
        assert_eq!(vitals(&app, who), was);
    }

    #[test]
    fn a_meal_kept_goes_on_for_what_was_left_of_it() {
        let fed = Fed {
            key: "spacers-hash".into(),
            until: 130.0,
            lent: Vec::new(),
        };
        let secs = Meal::of("spacers-hash").unwrap().secs;
        let there = back(&kept(&fed, 100.0).unwrap(), 5.0).unwrap();
        assert!((there.left(5.0) - 30.0).abs() <= secs / 1000.0);
        assert!(!there.lent.is_empty());
        assert!(back(&kept(&fed, 130.0).unwrap(), 5.0).is_none(), "gone by");
        assert!(back(&HeldItem::default(), 5.0).is_none(), "none kept");
    }

    #[test]
    fn a_second_meal_takes_the_place_of_the_first() {
        let (mut app, who) = app(0.1);
        let was = vitals(&app, who);
        for key in ["spacers-hash", "captains-plate"] {
            app.world_mut().write_message(Eat(key.into()));
            app.update();
        }
        let fed = vitals(&app, who);
        assert_eq!(fed.stamina.most, was.stamina.most + 40.0);
        assert_eq!(fed.health.most, was.health.most + 30.0);
        assert!((fed.stamina.regen - was.stamina.regen * 1.5).abs() < 1e-4);
        assert_eq!(
            app.world().get::<Fed>(who).map(|f| f.key.as_str()),
            Some("captains-plate")
        );
    }

    #[test]
    fn what_mends_is_kept_until_it_is_needed() {
        let (mut app, who) = app(0.1);
        let defs = ItemDefs::read();
        let mut bag = app.world_mut().get_mut::<Bag>(who).unwrap();
        stow(&mut bag, Item::new("bandage"), &defs).unwrap();
        let eat = |app: &mut App| {
            app.world_mut().write_message(Eat("bandage".into()));
            app.update();
            crate::items::cooking::count(app.world().get::<Bag>(who).unwrap(), "bandage")
        };
        assert_eq!(eat(&mut app), 1, "unhurt, it is not spent");
        app.world_mut().get_mut::<Vitals>(who).unwrap().health.now = 20.0;
        assert_eq!(eat(&mut app), 0);
        assert!(vitals(&app, who).health.now >= 25.0);
    }

    #[test]
    fn what_is_not_in_the_bag_is_not_eaten() {
        let (mut app, who) = app(0.1);
        let was = vitals(&app, who);
        app.world_mut()
            .write_message(Eat("pilots-breakfast".into()));
        app.update();
        assert_eq!(vitals(&app, who), was);
        assert!(app.world().get::<Fed>(who).is_none());
    }

    #[test]
    fn every_galley_meal_lasts_and_the_larder_shows_those_first() {
        for key in [
            "spacers-hash",
            "shrimp-skillet",
            "pilots-breakfast",
            "captains-plate",
        ] {
            let meal = Meal::of(key).expect(key);
            assert!(meal.lasts(), "{key}");
            assert!(meal.secs >= 480.0, "{key} lasts a voyage");
        }
        assert!(!Meal::of("charred-dish").unwrap().lasts());
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        for key in ["cooked-egg", "spacers-hash", "scrap-metal"] {
            stow(&mut bag, Item::new(key), &defs).unwrap();
        }
        let keys: Vec<String> = larder(&bag).into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["spacers-hash", "cooked-egg"]);
    }
}
