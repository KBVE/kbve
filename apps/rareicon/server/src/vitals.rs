//! What a body has to spend, and who gives it out.
//!
//! [`Energy`] is replicated and [`Breath`] is not -- see `mmorpg_net::dim2`,
//! which explains why each end can count its own. Both are
//! handed out here rather than at the spawn in `session`, because what spends
//! them is `dim2::walk` and `combat`: a pool is movement's and fighting's
//! business, and the body that carries it is only where it lives.
//!
//! # Every body that walks, once
//!
//! A body is outfitted when it first appears without a pool, which covers the
//! character a join spawns and anything else that ends up walking. Asked as a
//! query rather than remembered, so a body that arrives by some other route
//! cannot arrive half-equipped.
//!
//! Mana is here, which `spells` spends, and [`mend`] gives health and mana back
//! by the sheet's rates as offline. Rage is here, and [`cool`] drains it;
//! `combat::land` fills it. Dying and getting back up are `session`'s.

use bevy::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Breath, Cadence, Companion, Wearing};
use mmorpg_net::{Energy, Health, Mana, Rage};
use rareicon_world::sheet::{self, NpcId, RAGE_CALM, RAGE_COOLS};

/// What a body starts with, in whole points.
///
/// The adventurer's. It buys about eight and a half seconds of running -- see
/// `mmorpg_net::dim2::SPRINT_COST` -- and five swings.
static STARTING_ENERGY: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| {
    (rareicon_world::sheet::PLAYER.max_ep as u32 * rareicon_world::sheet::SCALE) as u16
});

/// The whole health of a body of row `npc`, off its sheet as a beast's is.
/// Every body the simulation puts up has a row, and every row it puts up has a
/// sheet -- `rareicon_world::sheet` holds that to the tables.
pub fn whole(npc: NpcId) -> u16 {
    (npc.sheet().max_hp.max(1) as u32 * sheet::SCALE) as u16
}

pub struct VitalsPlugin;

impl Plugin for VitalsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (outfit, attune, harden).chain())
            .add_systems(FixedUpdate, (cool, mend));
    }
}

/// The adventurer's mana, in tenths.
static STARTING_MANA: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| {
    (rareicon_world::sheet::PLAYER.max_mp.max(0) as u32 * rareicon_world::sheet::SCALE) as u16
});

/// The share of a point of health and of mana come back but not yet given.
#[derive(Component, Debug, Default)]
pub struct Mending {
    health: f32,
    mana: f32,
}

/// A body being looked after -- abed in an infirmary, at a chapel's door --
/// and the share of its health it gets back a second for it, on top of what
/// it mends by itself. Put on and taken off by what tends it; mended by
/// [`mend`], the one rule health comes back over time by, but for a
/// creature's mending once its fight is over (`beasts::mend`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Mending)]
pub struct Tended(pub f32);

/// A meal still working: whole points of health a second, for `left` seconds.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Mending)]
pub struct Fed {
    per_second: f32,
    left: f32,
}

impl Fed {
    pub fn new(per_second: f32, left: f32) -> Fed {
        Fed { per_second, left }
    }
}

/// What coming back asks of a body.
type Healing = (
    Entity,
    &'static mut Health,
    Option<&'static mut Mana>,
    &'static mut Mending,
    Option<&'static Tended>,
    Option<&'static mut Fed>,
);

/// Health and mana come back at the adventurer's sheet's rates, carried a
/// fraction at a time, as offline, and faster for a body [`Tended`] or
/// [`Fed`]. Not for the dead: rising is `session`'s.
pub(crate) fn mend(mut commands: Commands, time: Res<Time<Fixed>>, mut bodies: Query<Healing>) {
    let sheet = *rareicon_world::sheet::PLAYER;
    let scale = rareicon_world::sheet::SCALE as f32;
    let delta = time.delta_secs();
    for (who, mut health, mana, mut mending, tended, fed) in bodies.iter_mut() {
        if health.is_dead() {
            continue;
        }
        let tended = tended.map_or(0.0, |tended| tended.0 * f32::from(health.max));
        let fed = fed.map_or(0.0, |mut fed| {
            fed.left -= delta;
            if fed.left <= 0.0 {
                commands.entity(who).remove::<Fed>();
            }
            fed.per_second * scale
        });
        mending.health += (sheet.hp_regen.max(0.0) * scale + tended + fed) * delta;
        let whole = mending.health.floor();
        if whole >= 1.0 {
            mending.health -= whole;
            if health.current < health.max {
                health.restore(whole as u32);
            }
        }
        let Some(mut mana) = mana else {
            continue;
        };
        mending.mana += sheet.mp_regen.max(0.0) * scale * delta;
        let whole = mending.mana.floor();
        if whole >= 1.0 {
            mending.mana -= whole;
            if mana.current < mana.max {
                mana.restore(whole as u16);
            }
        }
    }
}

/// The adventurer's bar, in tenths. Starts empty.
static RAGE_BAR: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| {
    (rareicon_world::sheet::PLAYER.max_rage.max(0) as u32 * rareicon_world::sheet::SCALE) as u16
});

/// Seconds since a body last struck or was struck, and the share of a point of
/// rage drained but not yet taken off.
#[derive(Component, Debug, Default)]
pub struct Temper {
    pub since: f32,
    cooled: f32,
}

/// Rage drains once a fight has gone quiet for [`RAGE_CALM`], by the same rule
/// the offline game drains it.
/// The rage of a body nobody plays: the bar a player's [`Rage`] is, filled
/// and drained by the same rule, and kept on the server. Nothing draws it, and
/// as a [`Rage`] it was sent to every client in sight every tick it drained.
#[derive(Component, Debug, Clone, Copy, Deref, DerefMut)]
pub struct Fury(pub Rage);

/// A body's rage, whichever bar it keeps it in, and its temper.
pub type Tempered = (
    Option<&'static mut Rage>,
    Option<&'static mut Fury>,
    &'static mut Temper,
);

/// The bar a body keeps, read without touching it, and spent or filled only
/// when that moves it: a [`Rage`] written is a [`Rage`] sent.
fn bar(rage: &Option<Mut<Rage>>, fury: &Option<Mut<Fury>>) -> Option<(u16, u16)> {
    match (rage, fury) {
        (Some(rage), _) => Some((rage.current, rage.max)),
        (None, Some(fury)) => Some((fury.0.current, fury.0.max)),
        (None, None) => None,
    }
}

/// Fills a body's rage by `by`, whichever bar it keeps it in.
pub fn fill(rage: Option<Mut<Rage>>, fury: Option<Mut<Fury>>, by: u16) {
    if bar(&rage, &fury).is_none_or(|(now, most)| now >= most) {
        return;
    }
    match (rage, fury) {
        (Some(mut rage), _) => rage.restore(by),
        (None, Some(mut fury)) => fury.0.restore(by),
        (None, None) => {}
    }
}

fn cool(time: Res<Time<Fixed>>, mut bodies: Query<Tempered>) {
    let delta = time.delta_secs();
    for (rage, fury, mut temper) in bodies.iter_mut() {
        temper.since += delta;
        let Some((now, most)) = bar(&rage, &fury) else {
            continue;
        };
        if temper.since < RAGE_CALM || now == 0 {
            continue;
        }
        temper.cooled += RAGE_COOLS * f32::from(most) * delta;
        let whole = temper.cooled.floor();
        temper.cooled -= whole;
        if whole < 1.0 {
            continue;
        }
        match (rage, fury) {
            (Some(mut rage), _) => rage.spend(whole as u16),
            (None, Some(mut fury)) => fury.0.spend(whole as u16),
            (None, None) => {}
        }
    }
}

/// The bar a row fills in a fight, for a body the simulation raises rather
/// than one a player brings; none for a row with no rage to fill.
pub fn rage_of(npc: rareicon_world::sheet::NpcId) -> Option<(Fury, Temper)> {
    let most = npc.sheet().max_rage.max(0) as u32 * rareicon_world::sheet::SCALE;
    (most > 0).then(|| {
        (
            Fury(Rage::empty(most.min(u32::from(u16::MAX)) as u16)),
            Temper::default(),
        )
    })
}

/// A body that walks by `walk` and has nothing to run on yet.
type Bare = (Or<(With<PlayerId>, With<Companion>)>, Without<Energy>);

/// Gives a body its wind the first time it is seen without any.
///
/// A companion as well as a character: without a pool `walk` reads a body as
/// never short of breath, so one taken over could run for ever, and one
/// following ran after its owner for nothing.
pub(crate) fn outfit(mut commands: Commands, bare: Query<Entity, Bare>) {
    for who in bare.iter() {
        commands.entity(who).insert((
            Energy::full(*STARTING_ENERGY),
            Rage::empty(*RAGE_BAR),
            Temper::default(),
            Mana::full(*STARTING_MANA),
            Mending::default(),
            Breath::default(),
            Cadence::default(),
        ));
    }
}

/// The mana what a body wears adds to its pool, in tenths, as last given.
#[derive(Component, Debug, Default)]
pub struct Attuned(u16);

/// A body's kit, its pool, and what its kit last added to it.
type Attuning = (
    Entity,
    &'static Wearing,
    &'static mut Mana,
    Option<&'static mut Attuned>,
);

/// A body that has changed what it wears, or just been given a pool.
type Redressed = Or<(Changed<Wearing>, Added<Mana>)>;

/// What a body wears raises its pool by what each garment's row says it
/// adds. Put on with the body, it comes full; changed after, only the top
/// moves, or taking a hat off and on again would fill it. A body in plain
/// clothes is marked too, or its first change would count as arriving.
pub(crate) fn attune(mut commands: Commands, mut bodies: Query<Attuning, Redressed>) {
    for (who, wearing, mut mana, attuned) in &mut bodies {
        let now = (rareicon_world::items::mana_worn(&wearing.0.kit) * sheet::SCALE)
            .min(u32::from(u16::MAX)) as u16;
        let was = attuned.as_ref().map_or(0, |attuned| attuned.0);
        if now == was && attuned.is_some() {
            continue;
        }
        let max = mana.max.saturating_sub(was).saturating_add(now);
        let current = match attuned.is_none() {
            true => mana.current.saturating_add(now),
            false => mana.current,
        };
        mana.set_if_neq(Mana {
            current: current.min(max),
            max,
        });
        match attuned {
            Some(mut attuned) => attuned.0 = now,
            None => {
                commands.entity(who).insert(Attuned(now));
            }
        }
    }
}

/// What a body's kit last added to its whole health.
#[derive(Component, Debug)]
pub struct Hardened(u16);

/// A body's kit, its health, and what its kit last added to it.
type Hardening = (
    Entity,
    &'static Wearing,
    &'static mut Health,
    Option<&'static mut Hardened>,
);

/// A body that has changed what it wears, or just been given its health.
type Rehardened = Or<(Changed<Wearing>, Added<Health>)>;

/// What a body wears raises its whole health as [`attune`] raises its mana,
/// but never fills it: a hauberk put on does not close a wound.
pub(crate) fn harden(mut commands: Commands, mut bodies: Query<Hardening, Rehardened>) {
    for (who, wearing, mut health, hardened) in &mut bodies {
        let now = (rareicon_world::items::health_worn(&wearing.0.kit) * sheet::SCALE)
            .min(u32::from(u16::MAX)) as u16;
        let was = hardened.as_ref().map_or(0, |hardened| hardened.0);
        if now == was {
            continue;
        }
        let max = health.max.saturating_sub(was).saturating_add(now);
        let current = health.current.min(max);
        health.set_if_neq(Health { current, max });
        match hardened {
            Some(mut hardened) => hardened.0 = now,
            None => {
                commands.entity(who).insert(Hardened(now));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::{SPRINT_COST, SWING_COST};

    use super::*;

    #[test]
    fn a_hauberk_raises_the_top_and_closes_no_wound() {
        use rareicon_world::items::{Wardrobe, garb_of, item};
        let mut app = App::new();
        app.add_systems(Update, harden);
        let mail = garb_of(item::CHAIN_MAIL).expect("worn");
        let body = app
            .world_mut()
            .spawn((
                Wearing(Wardrobe::of(vec![mail])),
                Health {
                    current: 40,
                    max: 100,
                },
            ))
            .id();
        app.update();
        let health = *app.world().get::<Health>(body).unwrap();
        assert_eq!((health.current, health.max), (40, 150));
        app.world_mut().get_mut::<Wearing>(body).unwrap().0 = Wardrobe::default();
        app.update();
        assert_eq!(app.world().get::<Health>(body).unwrap().max, 100);
    }

    #[test]
    fn a_meal_mends_while_it_lasts_and_then_is_gone() {
        let mut app = App::new();
        app.init_resource::<Time<Fixed>>().add_systems(Update, mend);
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs(1));
        let body = app
            .world_mut()
            .spawn((
                Health {
                    current: 10,
                    max: 500,
                },
                Fed::new(3.0, 1.5),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Health>(body).unwrap().current >= 40);
        assert!(app.world().get::<Fed>(body).is_some());
        app.update();
        assert!(app.world().get::<Fed>(body).is_none());
    }

    /// A mage comes full with what its kit adds; its kit changed after only
    /// moves the top, so a hat taken off and on again fills nothing.
    #[test]
    fn what_a_body_wears_adds_to_its_mana() {
        let mut app = App::new();
        app.add_systems(Update, attune);
        let kit = rareicon_world::items::worn_by(NpcId::of("goblin-mage"));
        let who = app
            .world_mut()
            .spawn((
                Wearing(rareicon_world::items::Wardrobe::of(kit.clone())),
                Mana::full(600),
            ))
            .id();
        app.update();
        app.update();
        let added = 80 * sheet::SCALE as u16;
        assert_eq!(app.world().get::<Mana>(who), Some(&Mana::full(600 + added)));
        app.world_mut().get_mut::<Mana>(who).unwrap().current = 100;
        let hat = rareicon_world::items::Slot::Hat;
        app.world_mut()
            .get_mut::<Wearing>(who)
            .unwrap()
            .0
            .take_off(hat);
        app.update();
        let bare = *app.world().get::<Mana>(who).unwrap();
        assert_eq!(bare.max, 600 + added - 40 * sheet::SCALE as u16);
        assert_eq!(bare.current, 100);
        let worn = kit.into_iter().find(|garb| garb.slot == hat).unwrap();
        app.world_mut()
            .get_mut::<Wearing>(who)
            .unwrap()
            .0
            .wear(worn);
        app.update();
        let again = *app.world().get::<Mana>(who).unwrap();
        assert_eq!(again.max, 600 + added);
        assert_eq!(again.current, 100, "the hat filled the pool");
    }

    /// A body that arrived in plain clothes is held to the same: its first
    /// mana garment raises the top and fills nothing.
    #[test]
    fn a_first_garment_on_plain_clothes_only_moves_the_top() {
        use rareicon_world::items::{Slot, Wardrobe, worn_by};
        let mut app = App::new();
        app.add_systems(Update, attune);
        let who = app
            .world_mut()
            .spawn((Wearing(Wardrobe::default()), Mana::full(600)))
            .id();
        app.update();
        app.world_mut().get_mut::<Mana>(who).unwrap().current = 100;
        app.update();
        let hat = worn_by(NpcId::of("goblin-mage"))
            .into_iter()
            .find(|garb| garb.slot == Slot::Hat)
            .unwrap();
        app.world_mut().get_mut::<Wearing>(who).unwrap().0.wear(hat);
        app.update();
        let pool = *app.world().get::<Mana>(who).unwrap();
        assert_eq!(pool.max, 600 + 40 * sheet::SCALE as u16);
        assert_eq!(pool.current, 100, "the garment filled the pool");
    }

    #[test]
    fn a_body_that_walks_is_given_something_to_walk_on() {
        let mut app = App::new();
        app.add_systems(Update, outfit);
        let who = app.world_mut().spawn(PlayerId(1)).id();
        app.update();
        assert_eq!(
            app.world().get::<Energy>(who).map(|pool| pool.current),
            Some(*STARTING_ENERGY)
        );
        assert!(
            app.world().get::<Breath>(who).is_some(),
            "a pool with no pause to wait out before it refills"
        );
        assert!(
            app.world().get::<Cadence>(who).is_some(),
            "a body that can never pay for a swing"
        );
    }

    /// A companion walks by the same rule and runs by the same rule, so it
    /// pays by the same pool.
    #[test]
    fn a_companion_is_given_something_to_run_on() {
        let mut app = App::new();
        app.add_systems(Update, outfit);
        let who = app
            .world_mut()
            .spawn(Companion {
                owner: PlayerId(1),
                slot: 1,
            })
            .id();
        app.update();
        assert!(app.world().get::<Energy>(who).is_some());
        assert!(app.world().get::<Breath>(who).is_some());
    }

    /// The pool has to be worth enough of both to be a choice rather than a
    /// countdown: a few seconds of running, or a handful of swings.
    #[test]
    fn a_full_pool_is_a_few_seconds_and_a_few_swings() {
        assert!(f32::from(*STARTING_ENERGY) / SPRINT_COST > 5.0);
        assert!(*STARTING_ENERGY / SWING_COST >= 5);
    }
}
