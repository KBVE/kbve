//! A body nobody steers looks after itself and its band out of its own bag:
//! it drinks when it is hurt, and pours a drink into a band-mate on the
//! ground beside it, which gets the band-mate up at once. Whoever carries a
//! drink does it -- a scout, a trooper, a companion -- by the rule a player's
//! own sip keeps; a player decides for themselves.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use mmorpg_net::dim2::{Downed, Driven, Position};
use mmorpg_net::{Energy, Health, PlayerId};
use rareicon_world::downed::LIFT_REACH;
use rareicon_world::heal::Heals;
use rareicon_world::items::{cooldown, first_drink, first_mend, restores, wants_a_drink};
use rareicon_world::sheet::SCALE;

use crate::band::{Band, InBand};
use crate::pack::{Carrying, Sipped, dose, sip, spend};
use crate::session::Fallen;

pub struct TendPlugin;

impl Plugin for TendPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (drink_when_hurt, tend_the_downed, tend_the_hurt)
                .chain()
                .in_set(TendSet)
                .after(crate::combat::land),
        );
    }
}

/// Looking after oneself and one's band, which a carried body is set down for.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TendSet;

/// On its feet, steered by nobody, and not still waiting out its last drink.
pub(crate) type Unsteered = (
    Without<Driven>,
    Without<PlayerId>,
    Without<Downed>,
    Without<Fallen>,
    Without<Sipped>,
);

/// What drinking needs of a body.
type Drinker = (
    &'static mut Carrying,
    &'static mut Health,
    Option<&'static mut Energy>,
);

/// A body whose health moved this tick.
type Moved<'w, 's> = Query<'w, 's, Entity, (Changed<Health>, Unsteered)>;

/// Any body that might drink.
type Drinkers<'w, 's> = Query<'w, 's, Drinker, Unsteered>;

/// Asked only of a body whose health moved this tick, or whose last drink has
/// just worn off: one hurt and still waiting is asked again the tick it can
/// drink, and the rest are not asked at all.
fn drink_when_hurt(
    mut commands: Commands,
    mut cooled: RemovedComponents<Sipped>,
    mut bodies: ParamSet<(Moved, Drinkers)>,
) {
    let mut asked: Vec<Entity> = bodies.p0().iter().collect();
    asked.extend(cooled.read());
    let mut drinkers = bodies.p1();
    for who in asked {
        let Ok((mut bag, mut health, energy)) = drinkers.get_mut(who) else {
            continue;
        };
        if health.is_dead() || !wants_a_drink(u32::from(health.current), u32::from(health.max)) {
            continue;
        }
        let Some(square) = first_mend(&bag.0) else {
            continue;
        };
        sip(
            &mut commands,
            who,
            &mut bag.0,
            square,
            &mut health,
            energy.map(Mut::into_inner),
        );
    }
}

/// A band-mate on the ground, where it lies and how it is.
type Lying = (
    Entity,
    &'static Position,
    &'static InBand,
    &'static mut Health,
    Option<&'static mut Energy>,
);

/// The drink `giver` pours out of its bag, if it has one: spent, and waited
/// out as if it had drunk. What it does is the patient's, by [`dose`].
fn poured(
    commands: &mut Commands,
    giver: Entity,
    bag: &mut Carrying,
) -> Option<rareicon_world::items::ItemKey> {
    let square = first_drink(&bag.0)?;
    let which = spend(&mut bag.0, square)?;
    commands.entity(giver).insert(Sipped(cooldown(which)));
    Some(which)
}

/// A band-mate on the ground with somebody of its band beside it carrying a
/// drink is given it, and up at once. Only the fallen body's own band is
/// asked, by the relationship.
fn tend_the_downed(
    mut commands: Commands,
    bands: Query<&Band>,
    mut tenders: Query<(&Position, &mut Carrying), Unsteered>,
    mut down: Query<Lying, (With<Downed>, Without<crate::bear::BorneBy>)>,
) {
    if down.is_empty() {
        return;
    }
    let mut given = HashSet::new();
    for (fallen, at, band, mut health, energy) in &mut down {
        if health.is_dead() {
            continue;
        }
        let Ok(band) = bands.get(band.0) else {
            continue;
        };
        let nearest = band
            .iter()
            .filter(|mate| !given.contains(mate))
            .filter_map(|mate| {
                let (there, bag) = tenders.get(mate).ok()?;
                let apart = there.0.distance(at.0);
                (apart <= LIFT_REACH && first_drink(&bag.0).is_some()).then_some((mate, apart))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((tender, _)) = nearest else {
            continue;
        };
        let Ok((_, mut bag)) = tenders.get_mut(tender) else {
            continue;
        };
        let Some(which) = poured(&mut commands, tender, &mut bag) else {
            continue;
        };
        dose(
            &mut commands,
            fallen,
            which,
            &mut health,
            energy.map(Mut::into_inner),
        );
        let restored = restores(which).0 * SCALE;
        health.current =
            rareicon_world::downed::Downed::given_a_drink(u32::from(health.max), restored)
                .min(u32::from(u16::MAX)) as u16;
        commands.entity(fallen).remove::<Downed>();
        given.insert(tender);
    }
}

/// A band-mate hurt past wanting a drink and with none of its own.
type Dry = (
    Entity,
    &'static Position,
    &'static InBand,
    Option<&'static Carrying>,
);

/// Every band-mate on its feet, which might be hurt and dry.
type Standing<'w, 's> = Query<'w, 's, Dry, (Without<Downed>, Without<Fallen>)>;

/// Whoever might give a drink: one that heals others, and what it carries.
type Givers<'w, 's> =
    Query<'w, 's, (&'static Position, &'static mut Carrying, &'static Heals), Unsteered>;

/// Whoever a pour might go down.
type Patients<'w, 's> = Query<'w, 's, (&'static mut Health, Option<&'static mut Energy>)>;

/// A band-mate hurt and dry, with somebody of its band beside it who heals
/// by what it carries and has a drink, is given one. The same pour as for a
/// band-mate on the ground, standing.
fn tend_the_hurt(
    mut commands: Commands,
    bands: Query<&Band>,
    mut bodies: ParamSet<(Standing<'_, '_>, Givers<'_, '_>, Patients<'_, '_>)>,
) {
    let wanting: Vec<(Entity, Vec2, Entity)> = bodies
        .p0()
        .iter()
        .filter(|(_, _, _, bag)| bag.is_none_or(|bag| first_drink(&bag.0).is_none()))
        .map(|(who, at, band, _)| (who, at.0, band.0))
        .collect();
    let mut given = HashSet::new();
    for (hurt, at, band) in wanting {
        let wants = bodies.p2().get(hurt).is_ok_and(|(health, _)| {
            !health.is_dead() && wants_a_drink(u32::from(health.current), u32::from(health.max))
        });
        let Ok(band) = bands.get(band) else {
            continue;
        };
        if !wants {
            continue;
        }
        let mut tenders = bodies.p1();
        let nearest = band
            .iter()
            .filter(|mate| *mate != hurt && !given.contains(mate))
            .filter_map(|mate| {
                let (there, bag, heals) = tenders.get(mate).ok()?;
                let apart = there.0.distance(at);
                (heals.contains(Heals::BY_ITEM)
                    && apart <= LIFT_REACH
                    && first_drink(&bag.0).is_some())
                .then_some((mate, apart))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((tender, _)) = nearest else {
            continue;
        };
        let Ok((_, mut bag, _)) = tenders.get_mut(tender) else {
            continue;
        };
        let Some(which) = poured(&mut commands, tender, &mut bag) else {
            continue;
        };
        if let Ok((mut health, energy)) = bodies.p2().get_mut(hurt) {
            dose(
                &mut commands,
                hurt,
                which,
                &mut health,
                energy.map(Mut::into_inner),
            );
        }
        given.insert(tender);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::items::{DRINKS, Item, Stack, item};

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(
            FixedUpdate,
            (drink_when_hurt, tend_the_downed, tend_the_hurt).chain(),
        );
        app
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    fn with_a_drink() -> Carrying {
        let mut bag = Carrying::default();
        bag.0.slots[0] = Some(Stack::new(Item::Thing(DRINKS[0]), 1));
        bag
    }

    fn drinks(app: &App, who: Entity) -> bool {
        app.world().get::<Carrying>(who).unwrap().0.slots[0].is_some()
    }

    #[test]
    fn a_hurt_body_drinks_and_a_whole_one_does_not() {
        let mut app = field();
        let mut hurt = Health::full(1000);
        hurt.current = 100;
        let hurt = app.world_mut().spawn((with_a_drink(), hurt)).id();
        let whole = app
            .world_mut()
            .spawn((with_a_drink(), Health::full(1000)))
            .id();
        tick(&mut app);
        assert!(!drinks(&app, hurt), "it kept its drink while hurt");
        assert!(app.world().get::<Health>(hurt).unwrap().current > 100);
        assert!(drinks(&app, whole), "it drank while whole");
    }

    /// A hurt band-mate with nothing to drink is given one by a mate beside
    /// it who heals by what it carries, and not by one that does not.
    #[test]
    fn a_hurt_mate_with_no_drink_is_given_one() {
        for (heals, gives) in [(Heals::BY_ITEM, true), (Heals::BY_HAND, false)] {
            let mut app = field();
            let band = app.world_mut().spawn_empty().id();
            let mut hurt = Health::full(1000);
            hurt.current = 100;
            let dry = app
                .world_mut()
                .spawn((
                    Carrying::default(),
                    hurt,
                    Position(Vec2::ZERO),
                    InBand(band),
                ))
                .id();
            let giver = app
                .world_mut()
                .spawn((
                    with_a_drink(),
                    Health::full(1000),
                    Position(Vec2::new(LIFT_REACH / 2.0, 0.0)),
                    InBand(band),
                    heals,
                ))
                .id();
            tick(&mut app);
            let mended = app.world().get::<Health>(dry).unwrap().current > 100;
            assert_eq!(mended, gives, "healing by {heals:?}");
            assert_eq!(!drinks(&app, giver), gives, "the drink by {heals:?}");
        }
    }

    /// A companion with only roast meat in its bag eats it, and the meal
    /// mends it as it would a player.
    #[test]
    fn a_hurt_body_with_only_food_eats() {
        let mut app = field();
        let mut bag = Carrying::default();
        bag.0.slots[0] = Some(Stack::new(Item::Thing(item::MEAT), 1));
        let mut hurt = Health::full(1000);
        hurt.current = 300;
        let who = app.world_mut().spawn((bag, hurt)).id();
        tick(&mut app);
        assert!(!drinks(&app, who), "it kept its food while hurt");
        assert!(app.world().get::<crate::vitals::Fed>(who).is_some());
    }

    /// Whatever a pour does beyond the health lands on the one it was poured
    /// for, and only the wait lands on the one pouring.
    #[test]
    fn a_pour_doses_the_patient_and_not_the_giver() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let mut low = Health::full(1000);
        low.current = 100;
        let mut tired = Energy::full(1000);
        tired.current = 100;
        let hurt = app
            .world_mut()
            .spawn((
                Carrying::default(),
                low,
                tired,
                Position(Vec2::ZERO),
                InBand(band),
            ))
            .id();
        let mut bag = Carrying::default();
        bag.0.slots[0] = Some(Stack::new(Item::Thing(item::ELIXIR), 1));
        let giver = app
            .world_mut()
            .spawn((
                bag,
                Health::full(1000),
                Energy::full(1000),
                Position(Vec2::new(LIFT_REACH / 2.0, 0.0)),
                InBand(band),
                Heals::BY_ITEM,
            ))
            .id();
        tick(&mut app);
        assert!(!drinks(&app, giver), "the drink was not spent");
        assert!(app.world().get::<Energy>(hurt).unwrap().current > 100);
        assert!(app.world().get::<Sipped>(hurt).is_some());
        assert!(app.world().get::<Sipped>(giver).is_some(), "no wait");
    }

    #[test]
    fn a_player_drinks_when_they_say_so() {
        let mut app = field();
        let mut hurt = Health::full(1000);
        hurt.current = 100;
        let player = app
            .world_mut()
            .spawn((with_a_drink(), hurt, PlayerId(1)))
            .id();
        tick(&mut app);
        assert!(drinks(&app, player));
    }

    #[test]
    fn a_band_mate_on_the_ground_beside_it_is_given_the_drink() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let mut low = Health::full(1000);
        low.current = rareicon_world::downed::DOWN_AT as u16;
        let fallen = app
            .world_mut()
            .spawn((
                InBand(band),
                Position(Vec2::ZERO),
                Downed::at(rareicon_world::WorldTime::default()),
                low,
            ))
            .id();
        let tender = app
            .world_mut()
            .spawn((
                InBand(band),
                Position(Vec2::new(LIFT_REACH * 0.5, 0.0)),
                with_a_drink(),
                Health::full(1000),
            ))
            .id();
        tick(&mut app);
        assert!(app.world().get::<Downed>(fallen).is_none(), "left lying");
        assert!(!drinks(&app, tender), "the drink was not spent");
    }

    #[test]
    fn a_stranger_keeps_its_drink() {
        let mut app = field();
        let (ours, theirs) = (
            app.world_mut().spawn_empty().id(),
            app.world_mut().spawn_empty().id(),
        );
        let mut low = Health::full(1000);
        low.current = rareicon_world::downed::DOWN_AT as u16;
        let fallen = app
            .world_mut()
            .spawn((
                InBand(ours),
                Position(Vec2::ZERO),
                Downed::at(rareicon_world::WorldTime::default()),
                low,
            ))
            .id();
        let stranger = app
            .world_mut()
            .spawn((
                InBand(theirs),
                Position(Vec2::ZERO),
                with_a_drink(),
                Health::full(1000),
            ))
            .id();
        tick(&mut app);
        assert!(app.world().get::<Downed>(fallen).is_some());
        assert!(drinks(&app, stranger));
    }
}
