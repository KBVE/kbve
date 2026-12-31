//! A band-mate on the ground with a foe close by is shouldered by whoever of
//! its band stands beside it, carried off at half a walk away from the foe,
//! and set down once it is clear -- where `tend` and `downed` get it up. Any
//! body nobody steers does it, whatever it is; the rule is
//! `rareicon_world::downed`'s.

use bevy::prelude::*;
use mmorpg_net::dim2::{Beast, Downed, Position, Soldier, Storey, Velocity};
use rareicon_world::downed::{
    CARRIED_AT, CARRIED_FOR, LIFT_REACH, SAFE_PAST, UNSAFE_WITHIN, safe_at, unsafe_at,
};
use rareicon_world::sheet::WALK_SPEED;
use rareicon_world::villagers::Spot;

use crate::band::{Band, InBand};
use crate::labour::Labouring;
use crate::near::{self, Seek, Sought};
use crate::session::Fallen;

/// A body on the ground, by whoever is carrying it.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Bearing)]
pub struct BorneBy(pub Entity);

/// Whoever a body is carrying. One at a time.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship_target(relationship = BorneBy)]
pub struct Bearing(Vec<Entity>);

/// Seconds a carrier has been carrying.
#[derive(Component, Debug, Default)]
#[require(crate::navigate::Navigating)]
pub struct Shouldered(f32);

pub struct BearPlugin;

impl Plugin for BearPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (shoulder, bear_off)
                .chain()
                .after(crate::near::NearSet)
                .after(crate::combat::land)
                .before(crate::tend::TendSet)
                .in_set(crate::navigate::NavSet::Decide),
        )
        .add_systems(
            FixedUpdate,
            hold_up
                .after(crate::navigate::NavSet::Walk)
                .before(crate::tend::TendSet),
        )
        .add_observer(drop_the_burden::<Downed>)
        .add_observer(drop_the_burden::<Fallen>);
    }
}

/// A carrier that goes down can no longer hold what it bears, which would
/// otherwise stay out of every lift.
fn drop_the_burden<T: Component>(
    added: On<Add<T>>,
    bearing: Query<&Bearing>,
    mut commands: Commands,
) {
    if let Ok(bearing) = bearing.get(added.entity) {
        for fallen in bearing.iter() {
            commands.entity(fallen).remove::<BorneBy>();
        }
    }
    if let Ok(mut carrier) = commands.get_entity(added.entity) {
        carrier.remove::<Shouldered>();
    }
}

/// On its feet and steered by nobody.
type Afoot = (
    Without<mmorpg_net::dim2::Driven>,
    Without<mmorpg_net::PlayerId>,
    Without<Downed>,
    Without<Fallen>,
);

/// A body on the ground nobody is carrying yet, and what it last asked
/// after.
type Lying = (
    Entity,
    &'static Position,
    &'static InBand,
    Option<&'static Sought>,
    Option<&'static mut Seek>,
);

/// Each body on the ground asks after a foe close by; one that has one is
/// shouldered by the nearest of its band beside it.
fn shoulder(
    mut commands: Commands,
    bands: Query<&Band>,
    mut down: Query<Lying, (With<Downed>, Without<BorneBy>)>,
    carriers: Query<&Position, (Afoot, Without<Bearing>)>,
) {
    if down.is_empty() {
        return;
    }
    let mut taken = Vec::new();
    for (fallen, at, band, sought, seek) in &mut down {
        near::ask(&mut commands, fallen, seek, |seek| seek.foe(UNSAFE_WITHIN));
        if !unsafe_at(sought.and_then(|sought| sought.foe).map(|(_, apart)| apart)) {
            continue;
        }
        let Ok(band) = bands.get(band.0) else {
            continue;
        };
        let Some((carrier, _)) = band
            .iter()
            .filter(|mate| !taken.contains(mate))
            .filter_map(|mate| {
                let apart = carriers.get(mate).ok()?.0.distance(at.0);
                (apart <= LIFT_REACH).then_some((mate, apart))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.to_bits().cmp(&b.0.to_bits())))
        else {
            continue;
        };
        taken.push(carrier);
        commands.entity(fallen).insert(BorneBy(carrier));
        // What it last heard was before it was carrying: none is unasked yet,
        // never safe.
        commands
            .entity(carrier)
            .insert(Shouldered::default())
            .remove::<(Labouring, Sought)>();
    }
}

/// What carrying needs of the one carrying.
type Carrier = (
    Entity,
    &'static Bearing,
    &'static mut Shouldered,
    (
        &'static Position,
        &'static mut Velocity,
        &'static Storey,
        &'static mut crate::navigate::Navigating,
    ),
    Option<&'static Sought>,
    Option<&'static mut Seek>,
);

/// Where a carried body is, which goes where its carrier goes.
type Borne = (
    &'static mut Position,
    &'static mut Velocity,
    &'static mut Storey,
);

/// Carried, and so no foe.
type BeingBorne = (With<BorneBy>, With<Downed>, Without<Beast>);

/// What `near` can have answered a carrier with.
type Foe = Or<(With<Beast>, With<Soldier>)>;

/// Away from the nearest foe, until the carrier hears there is none within
/// [`SAFE_PAST`] or has carried as long as it will; the body it carries goes
/// where it goes.
#[allow(clippy::too_many_arguments)]
fn bear_off(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    asking: crate::navigate::Asking,
    foes: Query<&Position, Foe>,
    mut carriers: Query<Carrier, (Without<Downed>, Without<Beast>)>,
) {
    if carriers.is_empty() {
        return;
    }
    let step = time.delta_secs();
    let tick = asking.tick();
    for (carrier, bearing, mut shouldered, walker, sought, seek) in &mut carriers {
        let (at, mut velocity, storey, mut navigating) = walker;
        near::ask(&mut commands, carrier, seek, |seek| seek.foe(SAFE_PAST));
        shouldered.0 += step;
        // Unanswered yet, it neither knows it is safe nor where to go.
        let heard = sought.map(|sought| sought.foe);
        let set_down = heard.is_some_and(|foe| safe_at(foe.map(|(_, apart)| apart)))
            || shouldered.0 >= CARRIED_FOR;
        let foe_at = heard
            .flatten()
            .and_then(|(foe, _)| foes.get(foe).ok())
            .map(|foe| foe.0);
        if !set_down && let Some(foe) = foe_at {
            let away = (at.0 - foe).try_normalize().unwrap_or(Vec2::X);
            navigating.ask(
                Spot {
                    at: at.0 + away * SAFE_PAST,
                    storey: *storey,
                },
                WALK_SPEED * CARRIED_AT,
                tick,
            );
        }
        if set_down {
            for fallen in bearing.iter() {
                commands.entity(fallen).remove::<BorneBy>();
            }
            velocity.set_if_neq(Velocity(Vec2::ZERO));
            commands.entity(carrier).remove::<Shouldered>();
        }
    }
}

/// A carrier, as what it carries is held to it.
type Holding = (
    &'static Bearing,
    &'static Position,
    &'static Velocity,
    &'static Storey,
);

/// Every body being carried, where its carrier was walked to this tick and
/// going as it goes.
fn hold_up(
    carriers: Query<Holding, (Without<Downed>, Without<Beast>)>,
    mut borne: Query<Borne, BeingBorne>,
) {
    for (bearing, at, velocity, storey) in &carriers {
        for fallen in bearing.iter() {
            if let Ok((mut there, mut moving, mut on)) = borne.get_mut(fallen) {
                if there.0 != at.0 {
                    there.0 = at.0;
                }
                moving.set_if_neq(*velocity);
                on.set_if_neq(*storey);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::BandPlugin;
    use crate::hours::Hours;
    use crate::route::{Headway, Routes};
    use mmorpg_net::Health;
    use rareicon_world::sheet::NpcId;

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BandPlugin, crate::near::NearPlugin))
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Hours>()
            .init_resource::<Routes>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (shoulder, bear_off)
                    .chain()
                    .after(crate::near::NearSet)
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_systems(FixedUpdate, hold_up.after(crate::navigate::NavSet::Walk))
            .add_observer(drop_the_burden::<Downed>)
            .add_observer(drop_the_burden::<Fallen>);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    fn tick(app: &mut App, seconds: f32) {
        let step = 1.0 / 30.0;
        for _ in 0..(seconds / step).ceil() as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
            app.world_mut().flush();
        }
    }

    fn body(app: &mut App, band: Entity, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                InBand(band),
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
                Health::full(100),
            ))
            .id()
    }

    fn foe(app: &mut App, at: Vec2) {
        app.world_mut().spawn((
            Beast {
                npc: NpcId::of("demonic-slime"),
                born: IVec2::ZERO,
                brood: 0,
            },
            Position(at),
            Health::full(100),
        ));
    }

    #[test]
    fn a_fallen_band_mate_with_a_foe_on_it_is_carried_clear() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let start = Vec2::new(8.0, 8.0);
        let fallen = body(&mut app, band, start);
        app.world_mut()
            .entity_mut(fallen)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        let carrier = body(&mut app, band, start + Vec2::new(LIFT_REACH * 0.5, 0.0));
        foe(
            &mut app,
            start - Vec2::new(rareicon_world::downed::UNSAFE_WITHIN * 0.5, 0.0),
        );
        tick(&mut app, 0.1);
        assert!(app.world().get::<BorneBy>(fallen).is_some(), "left lying");
        tick(&mut app, 2.0);
        let moved = app.world().get::<Position>(fallen).unwrap().0;
        assert!(moved.x > start.x + 4.0, "carried nowhere: {moved}");
        assert_eq!(moved, app.world().get::<Position>(carrier).unwrap().0);
    }

    #[test]
    fn a_soldier_down_with_the_enemy_on_it_is_carried_clear() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let start = Vec2::new(8.0, 8.0);
        let ours = Soldier { side: 0, squad: 0 };
        let fallen = body(&mut app, band, start);
        app.world_mut()
            .entity_mut(fallen)
            .insert((ours, Downed::at(rareicon_world::WorldTime::default())));
        let carrier = body(&mut app, band, start + Vec2::new(LIFT_REACH * 0.5, 0.0));
        app.world_mut().entity_mut(carrier).insert(ours);
        app.world_mut().spawn((
            Soldier { side: 1, squad: 0 },
            Position(start - Vec2::new(rareicon_world::downed::UNSAFE_WITHIN * 0.5, 0.0)),
            Health::full(100),
        ));
        tick(&mut app, 0.1);
        assert!(app.world().get::<BorneBy>(fallen).is_some(), "left lying");
        tick(&mut app, 2.0);
        let moved = app.world().get::<Position>(fallen).unwrap().0;
        assert!(moved.x > start.x + 4.0, "carried nowhere: {moved}");
    }

    #[test]
    fn with_no_foe_near_nobody_is_carried() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let start = Vec2::new(8.0, 8.0);
        let fallen = body(&mut app, band, start);
        app.world_mut()
            .entity_mut(fallen)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        body(&mut app, band, start + Vec2::new(LIFT_REACH * 0.5, 0.0));
        foe(
            &mut app,
            start + Vec2::new(rareicon_world::downed::SAFE_PAST * 2.0, 0.0),
        );
        tick(&mut app, 0.5);
        assert!(app.world().get::<BorneBy>(fallen).is_none());
    }

    fn carrying(app: &mut App) -> (Entity, Entity) {
        let band = app.world_mut().spawn_empty().id();
        let start = Vec2::new(8.0, 8.0);
        let fallen = body(app, band, start);
        app.world_mut()
            .entity_mut(fallen)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        let carrier = body(app, band, start + Vec2::new(LIFT_REACH * 0.5, 0.0));
        foe(
            app,
            start - Vec2::new(rareicon_world::downed::UNSAFE_WITHIN * 0.5, 0.0),
        );
        tick(app, 0.1);
        assert!(app.world().get::<BorneBy>(fallen).is_some(), "left lying");
        (fallen, carrier)
    }

    #[test]
    fn a_carrier_struck_down_sets_its_burden_down() {
        let mut app = field();
        let (fallen, carrier) = carrying(&mut app);
        app.world_mut()
            .entity_mut(carrier)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        app.world_mut().flush();
        assert!(app.world().get::<BorneBy>(fallen).is_none());
        assert!(app.world().get::<Shouldered>(carrier).is_none());
    }

    #[test]
    fn a_carrier_killed_sets_its_burden_down() {
        let mut app = field();
        let (fallen, carrier) = carrying(&mut app);
        app.world_mut().entity_mut(carrier).insert(Fallen::now());
        app.world_mut().flush();
        assert!(app.world().get::<BorneBy>(fallen).is_none());
        assert!(app.world().get::<Shouldered>(carrier).is_none());
    }

    #[test]
    fn a_carrier_sets_down_in_the_end_whatever_follows() {
        let mut app = field();
        let band = app.world_mut().spawn_empty().id();
        let start = Vec2::new(8.0, 8.0);
        let fallen = body(&mut app, band, start);
        app.world_mut()
            .entity_mut(fallen)
            .insert(Downed::at(rareicon_world::WorldTime::default()));
        body(&mut app, band, start);
        // Fled east, it ran into the cart laid by the spawn.
        foe(&mut app, start + Vec2::X);
        tick(&mut app, CARRIED_FOR + 0.5);
        assert!(
            app.world().get::<BorneBy>(fallen).is_none(),
            "carried for ever"
        );
    }
}
