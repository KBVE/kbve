//! What a client raises out of the ground, and who else gets to see it.
//!
//! Checked: where, and no more than [`MINIONS_AT_ONCE`] standing. The rune, the mana
//! and the cooldown were asked by `spells`, whose
//! [`crate::spells::OwedSummon`] a request is held to.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::Health;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{
    Beast, Companion, Deed, Driven, Gnashed, HEEL, Minion, Position, Spell, Storey, SummonRequest,
    Surfaced, Velocity, open_to_blows,
};
use rareicon_world::spells::{
    MINION_CHOPPING_RANGE, MINION_CREEP, MINION_EAGERNESS, MINION_FORGET, MINION_LEASH,
    MINION_NEAR_ENOUGH, MINION_NOTICE, MINION_REACH, MINION_SEES_WOOD, MINION_SHOVES_EVERY,
    MINION_SWINGS_EVERY, MINION_WALK, MINIONS_AT_ONCE, MinionFate, minion_fate, minion_hits,
};

use crate::combat::Landed;
use mmorpg_net::dim2::SWING_COST;
use rareicon_world::chunk::world_to_tile;
use rareicon_world::stance::Alert;
use rareicon_world::terrain::footing_at;

use crate::companions::kin;
use crate::sight::{Parish, Standing, cell_of};
use crate::spells::{Gathering, OwedSummon};

/// How far past [`HEEL`] it has to fall before it sets off again: without the
/// gap it vibrates rather than stands.
const SETS_OFF: f32 = 12.0;

/// The body that raised it, which is the one it follows: [`Minion`]'s owner
/// is the party's, and a player may be driving any of three. Server-only.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[require(crate::navigate::Navigating)]
pub struct Summoner(pub Entity);

/// How long it has left, and the seconds of it spent near its owner: what
/// decides when it rises, or that it crumbles.
#[derive(Component)]
struct Stands {
    left: Timer,
    company: f32,
}

/// The tree a risen minion is felling, and how long until its next swing. Each
/// swing bumps its [`Gnashed`], which is what a client plays the chop off.
#[derive(Component, Debug)]
pub struct Felling {
    tile: IVec2,
    roots: Vec2,
    swing: f32,
}

/// What a minion is fighting, how long until it can shove again, and how long
/// since it last fought: a tree waits on that, as a companion's work does.
#[derive(Component, Debug, Default)]
pub struct Shoving {
    quarry: Option<Entity>,
    cooling: f32,
    alert: Alert,
}

impl Shoving {
    /// What it is fighting, if anything.
    pub fn quarry(&self) -> Option<Entity> {
        self.quarry
    }

    #[cfg(test)]
    pub fn at(quarry: Entity) -> Self {
        Shoving {
            quarry: Some(quarry),
            ..default()
        }
    }
}

/// A body with a summoning under way: gathering it, or owed what it raised.
type Summoning = (
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    Option<&'static Gathering>,
    Has<OwedSummon>,
);

/// What a [`Summoning`] may be on.
type UnderWay = Or<(With<Gathering>, With<OwedSummon>)>;

/// Every minion there is and every one on its way, to hold a party to
/// [`MINIONS_AT_ONCE`] before a summoning is paid for.
#[derive(SystemParam)]
pub(crate) struct Raised<'w, 's> {
    standing: Query<'w, 's, &'static Minion>,
    coming: Query<'w, 's, Summoning, UnderWay>,
    names: Query<'w, 's, (Option<&'static Companion>, Option<&'static PlayerId>)>,
}

impl Raised<'_, '_> {
    /// Whether the party `who` is in may raise no more.
    pub(crate) fn full(&self, who: Entity) -> bool {
        let Some((owner, _)) = self
            .names
            .get(who)
            .ok()
            .and_then(|(companion, id)| kin(companion, id))
        else {
            return false;
        };
        let standing = self
            .standing
            .iter()
            .filter(|minion| minion.owner.0 == owner)
            .count();
        let coming = self
            .coming
            .iter()
            .filter(|(_, _, gathering, owed)| *owed || gathering.is_some_and(Gathering::summons))
            .filter(|(companion, id, ..)| {
                kin(*companion, *id).is_some_and(|(theirs, _)| theirs == owner)
            })
            .count();
        standing + coming >= MINIONS_AT_ONCE
    }
}

/// Summons arriving from clients, and what they leave standing.
pub struct MinionPlugin;

impl Plugin for MinionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hear_summons)
            // On lightyear's tick: an interpolated position has to change on the
            // clock it interpolates against. `fight` and `fell` walk a minion
            // that is busy, and `heel` leaves it alone.
            .add_systems(
                FixedUpdate,
                (ripen, fight, fell, heel)
                    .chain()
                    .after(crate::near::NearSet)
                    // `menaces` reads the `Shoving` `fight` writes, so a
                    // minion's press is felt the tick it is made.
                    .before(crate::conduct::menaces)
                    .in_set(crate::navigate::NavSet::Decide),
            );
    }
}

/// The body a summon is cast from, and enough to tell whose party it is in.
type Caster = (
    Entity,
    &'static ControlledBy,
    &'static Position,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
);

/// Reads what each client asks for, and raises what it is allowed to.
/// Messages from a client with no body are drained and dropped.
#[allow(clippy::too_many_arguments)]
fn hear_summons(
    mut commands: Commands,
    hours: Option<Res<crate::hours::Hours>>,
    mut links: Query<(Entity, &mut MessageReceiver<SummonRequest>)>,
    bodies: Query<Caster, With<Driven>>,
    owed: Query<(), With<crate::spells::OwedSummon>>,
    raised: Query<&Minion>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    // From the body being driven, where the cast is aimed from, and on its
    // party's owner, the only one a minion knows to follow.
    let now = hours.map_or_else(Default::default, |hours| hours.0);
    let casters: HashMap<Entity, (Entity, Vec2, PlayerId)> = bodies
        .iter()
        .filter_map(|(body, control, at, companion, id)| {
            let (owner, _) = kin(companion, id)?;
            Some((control.owner, (body, at.0, PlayerId(owner))))
        })
        .collect();

    // And how many each already has, counted once. Counted rather than read
    // off a component on the player, because the minions are the truth: one
    // that expired between ticks should free its slot without anything having
    // to remember to say so.
    let mut already: HashMap<u64, usize> = HashMap::default();
    for minion in raised.iter() {
        *already.entry(minion.owner.0).or_default() += 1;
    }

    for (link, mut receiver) in links.iter_mut() {
        let caster = casters.get(&link).copied();

        for asked in receiver.receive() {
            let Some((body, at, who)) = caster else {
                debug!("a summon arrived from a client with no body: {asked:?}");
                continue;
            };
            // Only out of a summoning this end let go off, which is what the
            // mana and the cooldown were paid for.
            if owed.get(body).is_err() {
                debug!("refused a summon from {who:?}: no summoning went off");
                continue;
            }
            commands.entity(body).remove::<crate::spells::OwedSummon>();
            if !asked.in_reach_from(at, now) {
                // Not an accusation: a client whose prediction ran ahead of a
                // correction can send one of these honestly. Past the slack it
                // is worth seeing.
                debug!(
                    "refused a summon at {} from {}: {} away",
                    asked.at,
                    at,
                    at.distance(asked.at)
                );
                continue;
            }
            // Counted up as they are granted, not only as they were found. Two
            // summons in one batch are two summons, and a limit that only
            // looked at last tick's minions would let both through.
            let mine = already.entry(who.0).or_default();
            if *mine >= MINIONS_AT_ONCE {
                debug!("refused a summon from {who:?}: {mine} already standing");
                continue;
            }
            *mine += 1;

            let cell = cell_of(asked.at);
            let room = parish.room(cell, &mut allocator);
            let mut minion = commands.spawn((
                Minion {
                    ground: footing_at(world_to_tile(asked.at)),
                    owner: who,
                    risen: false,
                },
                Summoner(body),
                Position(asked.at),
                Velocity(Vec2::ZERO),
                Stands {
                    left: Timer::from_seconds(Spell::SummonMinion.seconds(), TimerMode::Once),
                    company: 0.0,
                },
                Gnashed::default(),
                // A body with something to lose, as offline: creatures fight
                // it, and it crumbles at nothing.
                Health::full(
                    (rareicon_world::sheet::MINION.max_hp.max(1) as u32
                        * rareicon_world::sheet::SCALE) as u16,
                ),
                Shoving::default(),
                // Everybody, and then the rooms take most of them back out
                // again -- see `sight`. Given a room here rather than left for
                // `stand` to notice, so the tick it is spawned on is a tick
                // somebody can already be told about it.
                Replicate::to_clients(NetworkTarget::All),
                Standing(cell),
                Rooms::single(room),
                // Interpolated by everybody, its owner included. Nobody's keys
                // drive a minion, so there is nothing to predict and nothing
                // to roll back: it is somebody else's body as far as every
                // client is concerned.
                InterpolationTarget::to_clients(NetworkTarget::All),
            ));
            if let Some(lungs) = crate::lungs::Lungs::of(*rareicon_world::sheet::MINION) {
                minion.insert(lungs);
            }
            trace!("{who:?} raised a minion at {}", asked.at);
        }
    }
}

/// A minion that is not at a tree.
type Idle = (With<Minion>, Without<Felling>);

/// Walks each minion after whoever raised it, setting off [`SETS_OFF`] past
/// its heel and stopping inside it; between the two its velocity says which.
fn heel(
    asking: crate::navigate::Asking,
    owners: Query<(&Position, Option<&Storey>), Without<Minion>>,
    mut minions: Query<Heeling, Idle>,
) {
    let tick = asking.tick();
    for (summoner, at, mut velocity, shoving, mut navigating) in minions.iter_mut() {
        if shoving.is_some_and(|shoving| shoving.quarry.is_some()) {
            continue;
        }
        // Left standing when its owner has gone: a dropped socket should not
        // take a creature off everybody else's screen.
        let Ok((owner, on)) = owners.get(summoner.0) else {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        };
        // It cannot board: run after a ship over the ground, it only ends up
        // a province from its owner. It waits where it was left.
        if on == Some(&Storey::ABOARD) {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        }

        let toward = owner.0 - at.0;
        let away = toward.length();
        let going = velocity.0 != Vec2::ZERO;
        let should = match going {
            true => away > HEEL,
            false => away > HEEL + SETS_OFF,
        };
        if !should {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        }

        // Eased by the gap, as offline, to keep with the minion every client draws.
        let pace = ((away - HEEL) * MINION_EAGERNESS).min(MINION_WALK);
        if pace < MINION_CREEP {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        }
        // Stopping on the heel rather than stepping through its owner and
        // turning round, round whatever is between them by the router.
        navigating.close(owner.0, pace, HEEL, tick);
    }
}

/// What heeling reads of a minion, and where it asks to go.
type Heeling = (
    &'static Summoner,
    &'static Position,
    &'static mut Velocity,
    Option<&'static Shoving>,
    &'static mut crate::navigate::Navigating,
);

/// What a minion may fight: the realm's enemy, alive and open to blows.
type Foe = (
    Entity,
    &'static Beast,
    &'static Position,
    &'static Health,
    Has<Surfaced>,
);

/// What shoving needs of a minion.
type Shover = (
    Entity,
    &'static Position,
    &'static mut Velocity,
    &'static mut Shoving,
    Option<&'static crate::near::Sought>,
    Option<&'static mut crate::near::Seek>,
    &'static mut crate::navigate::Navigating,
    Option<&'static mut crate::lungs::Lungs>,
);

/// A shove is a [`Landed`] like any other, credited to the minion so the foe
/// turns on it.
fn fight(
    asking: crate::navigate::Asking,
    mut commands: Commands,
    mut landed: MessageWriter<Landed>,
    mut minions: Query<Shover, With<Minion>>,
    foes: Query<Foe, Without<Minion>>,
    levels: crate::combat::Levels,
) {
    let (step, tick) = (asking.step(), asking.tick());
    for (who, at, mut velocity, mut shoving, sought, seek, mut navigating, mut lungs) in
        minions.iter_mut()
    {
        crate::near::ask(&mut commands, who, seek, |seek| seek.foe(MINION_NOTICE));
        shoving.cooling = (shoving.cooling - step).max(0.0);
        shoving.alert.calm(step);
        let standing = |them: Entity| {
            foes.get(them)
                .ok()
                .filter(|(_, beast, there, health, up)| {
                    !health.is_dead()
                        && beast.npc.is_realms_enemy()
                        && open_to_blows(beast.npc, *up)
                        && levels.fight(who, at.0, them, there.0)
                })
                .map(|(_, _, there, ..)| there.0)
        };
        let held = shoving
            .quarry
            .and_then(|them| Some((them, standing(them)?)))
            .filter(|(_, there)| there.distance(at.0) <= MINION_FORGET);
        let seen = held.or_else(|| {
            let (them, _) = sought?.foe?;
            Some((them, standing(them)?)).filter(|(_, there)| there.distance(at.0) <= MINION_NOTICE)
        });
        shoving.quarry = seen.map(|(them, _)| them);
        let Some((them, there)) = seen else {
            continue;
        };
        shoving.alert.fought();

        let away = there.distance(at.0);
        if away > MINION_REACH {
            // Round whatever is between by the walker, as everything else
            // goes: pushed straight at its foe it went through walls and up
            // cliffs. One it cannot get to is let go.
            if navigating.stalled() {
                shoving.quarry = None;
                continue;
            }
            navigating.close(there, MINION_WALK, MINION_REACH * 0.8, tick);
            navigating.after(them);
            continue;
        }
        crate::walk::head(&mut velocity, Vec2::ZERO);
        if shoving.cooling > 0.0 {
            continue;
        }
        // Paid for as anybody's blow, and not thrown at all on less.
        if !mmorpg_net::dim2::pay(lungs.as_deref_mut().map(|lungs| &mut lungs.0), SWING_COST) {
            continue;
        }
        shoving.cooling = MINION_SHOVES_EVERY;
        landed.write(Landed {
            from: who,
            on: them,
            hurt: minion_hits() as u16,
            venom: None,
            bleed: None,
        });
    }
}

/// A minion through its hours.
type Ripening = (
    Entity,
    &'static mut Minion,
    &'static Summoner,
    &'static Position,
    &'static Health,
    Option<&'static mut Stands>,
);

/// What felling needs of a minion.
type Woodsman = (
    Entity,
    &'static Minion,
    &'static Summoner,
    &'static Shoving,
    &'static Position,
    &'static mut Velocity,
    &'static mut Gnashed,
    Option<&'static mut Felling>,
    &'static mut crate::navigate::Navigating,
    Option<&'static mut crate::lungs::Lungs>,
);

/// Raises a minion once it has had company enough, and has one whose hours are
/// up first crumble: see [`minion_fate`].
fn ripen(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    owners: Query<&Position, Without<Minion>>,
    mut minions: Query<Ripening>,
) {
    for (who, mut minion, summoner, at, health, stands) in minions.iter_mut() {
        if health.is_dead() {
            commands.entity(who).despawn();
            continue;
        }
        let Ok(owner) = owners.get(summoner.0) else {
            commands.entity(who).despawn();
            continue;
        };
        let Some(mut stands) = stands else {
            continue;
        };
        if owner.0.distance(at.0) <= MINION_NEAR_ENOUGH {
            stands.company += time.delta_secs();
        }
        let up = stands.left.tick(time.delta()).is_finished();
        match minion_fate(stands.company, up) {
            MinionFate::Stays => {}
            MinionFate::Rises => {
                minion.risen = true;
                commands.entity(who).remove::<Stands>();
            }
            MinionFate::Crumbles => commands.entity(who).despawn(),
        }
    }
}

/// Swings land in the shared notch count, and the wood pays the owner as their
/// own felling would.
#[allow(clippy::too_many_arguments)]
fn fell(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut ground: ResMut<crate::ground::Ground>,
    hours: Res<crate::hours::Hours>,
    mut notches: ResMut<crate::notches::Notches>,
    mut reaped: MessageWriter<crate::payout::Reaped>,
    owners: Query<(&Position, Option<&ControlledBy>), Without<Minion>>,
    mut minions: Query<Woodsman>,
    asking: crate::navigate::Asking,
) {
    let (step, tick) = (time.delta_secs(), asking.tick());
    for (
        who,
        minion,
        summoner,
        shoving,
        at,
        mut velocity,
        mut gnashed,
        felling,
        mut navigating,
        mut lungs,
    ) in minions.iter_mut()
    {
        let Ok((owner, control)) = owners.get(summoner.0) else {
            continue;
        };
        if !minion.risen || shoving.quarry.is_some() || !shoving.alert.at_peace() {
            if felling.is_some() {
                commands.entity(who).remove::<Felling>();
            }
            continue;
        }
        let standing = |tile: IVec2| rareicon_world::props::standing(&ground, tile, hours.0);
        let mut felling = match felling {
            Some(felling) if standing(felling.tile) => felling,
            _ => {
                if let Some((tile, roots)) = a_tree(at.0, owner.0, &ground, hours.0) {
                    commands.entity(who).insert(Felling {
                        tile,
                        roots,
                        swing: 0.0,
                    });
                } else {
                    commands.entity(who).remove::<Felling>();
                }
                continue;
            }
        };
        let away = felling.roots.distance(at.0);
        if away > MINION_CHOPPING_RANGE {
            // A tree it cannot get round to is left for one it can.
            if navigating.stalled() {
                commands.entity(who).remove::<Felling>();
                continue;
            }
            navigating.close(
                felling.roots,
                MINION_WALK,
                MINION_CHOPPING_RANGE * 0.8,
                tick,
            );
            continue;
        }
        crate::walk::head(&mut velocity, Vec2::ZERO);
        felling.swing -= step;
        if felling.swing > 0.0 {
            continue;
        }
        felling.swing = MINION_SWINGS_EVERY;
        let pool = lungs.as_deref_mut().map(|lungs| &mut lungs.0);
        if mmorpg_net::dim2::blow_cost(Deed::Chop)
            .is_some_and(|cost| !mmorpg_net::dim2::pay(pool, cost))
        {
            continue;
        }
        gnashed.swing(felling.roots - at.0);
        let needed = crate::labour::blows_for(Deed::Chop, felling.tile, 0, hours.0, &ground);
        if notches.strike(felling.tile) < needed {
            continue;
        }
        if let Some(control) = control
            && let Some(earned) = crate::payout::earned_by(
                Deed::Chop,
                felling.tile,
                felling.roots,
                &ground,
                hours.0,
                None,
            )
        {
            reaped.write(crate::payout::Reaped {
                link: control.owner,
                earned,
                tile: felling.tile,
                at: felling.roots,
            });
        }
        ground.remove(felling.tile, hours.0.day());
        commands.entity(who).remove::<Felling>();
    }
}

/// The nearest grown tree a minion at `at` sees, within its leash of `owner`:
/// the trunk's tile, which the overlay keys it by, and where its roots are.
fn a_tree(
    at: Vec2,
    owner: Vec2,
    ground: &crate::ground::Ground,
    now: rareicon_world::WorldTime,
) -> Option<(IVec2, Vec2)> {
    use rareicon_world::props::{
        Felling, GROVE, grove_at, helpers_fell, helpers_gather, roots_at, stage_of, standing_at,
        trunk_tile,
    };
    let span =
        (MINION_SEES_WOOD / (GROVE * rareicon_world::chunk::TILE_SIZE as i32) as f32).ceil() as i32;
    let middle = grove_at(at);
    (-span..=span)
        .flat_map(|y| (-span..=span).map(move |x| middle + IVec2::new(x, y)))
        .filter_map(|cell| {
            let roots = roots_at(cell);
            if roots.distance(at) > MINION_SEES_WOOD || roots.distance(owner) > MINION_LEASH {
                return None;
            }
            rareicon_world::props::tree_at(cell)?;
            let tile = trunk_tile(cell);
            let drawing = standing_at(cell, now, ground.removed_on(tile), ground.grown(tile))?;
            // What the party would leave standing, a minion leaves: the young,
            // the planted, and a town's own.
            let fells = helpers_fell(Felling {
                stage: stage_of(drawing),
                planted: ground.standing(tile).is_some(),
            });
            (fells && helpers_gather(tile)).then_some((tile, roots))
        })
        .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::SUMMON_REACH;

    use super::*;

    fn asked(at: Vec2) -> SummonRequest {
        SummonRequest { at }
    }

    /// The ground is read here, not asked for.
    #[test]
    fn a_minion_is_made_of_the_ground_it_came_up_on() {
        use rareicon_world::terrain::Footing;

        let wet = (-400..400)
            .flat_map(|y| (-400..400).map(move |x| bevy::math::IVec2::new(x, y)))
            .find(|tile| rareicon_world::terrain::is_water(*tile))
            .expect("no water in six hundred and forty thousand tiles");
        let at = (wet.as_vec2() + Vec2::splat(0.5)) * rareicon_world::TILE_SIZE as f32;

        assert_eq!(footing_at(world_to_tile(at)), Footing::Water);
        // And the request carries nothing that could say otherwise.
        let _: SummonRequest = SummonRequest { at };
    }

    #[test]
    fn a_summon_across_the_clearing_is_refused() {
        // The one check the server can make honestly. A ritual puts the
        // minion in front of the caster, so the two points are never the
        // same -- but they are never a field apart either.
        let standing = Vec2::new(100.0, 100.0);
        let close = standing + Vec2::new(SUMMON_REACH - 1.0, 0.0);
        let far = standing + Vec2::new(SUMMON_REACH + 1.0, 0.0);

        assert!(asked(close).in_reach_from(standing, Default::default()));
        assert!(!asked(far).in_reach_from(standing, Default::default()));
    }

    #[test]
    fn a_minion_stops_on_the_heel_rather_than_inside_its_owner() {
        // The clamp. Without it a minion whose step is longer than the gap
        // walks through whoever raised it and turns round, which at sixty
        // ticks a second is a creature orbiting a player.
        let gap = HEEL + 1.0;
        let step = MINION_WALK * (1.0 / 60.0);
        assert!(
            step > 0.0,
            "a minion that cannot move cannot be stopped either"
        );
        let travelled = (Vec2::X * step).clamp_length_max(gap - HEEL);
        assert!(
            travelled.length() <= gap - HEEL,
            "it stepped {} into a {} gap",
            travelled.length(),
            gap - HEEL
        );
    }

    /// Left behind, a minion walks after whoever raised it and stops on its
    /// heel: neither short of it nor inside its owner.
    #[test]
    fn a_minion_left_behind_walks_to_its_heel() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                3.5,
            )))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, heel.in_set(crate::navigate::NavSet::Decide));
        let at = Vec2::new(4000.0, 4000.0);
        let owner = app.world_mut().spawn(Position(at)).id();
        let minion = app
            .world_mut()
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Summoner(owner),
                Position(at + Vec2::new(HEEL * 4.0, 0.0)),
                Velocity(Vec2::ZERO),
            ))
            .id();
        for _ in 0..(10 * 30) {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
        }
        let away = app.world().get::<Position>(minion).unwrap().0.distance(at);
        assert!(
            (HEEL - 1.0..=HEEL + SETS_OFF + 1.0).contains(&away),
            "stood {away} from its owner, heel {HEEL}"
        );
    }

    #[test]
    fn it_sets_off_further_out_than_it_stops() {
        // The hysteresis, and the whole of what stops a minion vibrating on
        // the spot: arrive, stop, be a hair too far, set off, arrive.
        const { assert!(SETS_OFF > 0.0, "a minion with no gap shuffles forever") };
    }

    /// It fights what is in reach and leaves alone what is not, by the
    /// numbers the offline minion keeps.
    #[test]
    fn a_minion_shoves_a_foe_in_reach() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_systems(
                Update,
                (crate::near::answer, crate::near::gather, fight).chain(),
            );
        seeing(&mut app);
        let minion = app
            .world_mut()
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Position(Vec2::new(4000.0, 4000.0)),
                Velocity(Vec2::ZERO),
                Shoving::default(),
                Gnashed::default(),
                crate::navigate::Navigating::default(),
            ))
            .id();
        let slime = app
            .world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("poison-slime"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(Vec2::new(4000.0 + MINION_REACH - 2.0, 4000.0)),
                Health::full(100),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }

        let messages = app.world().resource::<Messages<Landed>>();
        let blows: Vec<_> = messages.get_cursor().read(messages).copied().collect();
        assert_eq!(blows.len(), 1, "it did not shove");
        assert_eq!((blows[0].from, blows[0].on), (minion, slime));
        assert_eq!(u32::from(blows[0].hurt), minion_hits());
    }

    /// A shove is paid for as a blow is, and none is thrown on less.
    #[test]
    fn a_minion_short_of_wind_shoves_nothing() {
        use crate::lungs::Lungs;
        for (left, shoved) in [(SWING_COST, 1), (SWING_COST - 1, 0)] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<Landed>()
                .add_systems(
                    Update,
                    (crate::near::answer, crate::near::gather, fight).chain(),
                );
            seeing(&mut app);
            let at = Vec2::new(4000.0, 4000.0);
            let slime = app
                .world_mut()
                .spawn((
                    Beast {
                        npc: rareicon_world::sheet::NpcId::of("poison-slime"),
                        born: IVec2::ZERO,
                        brood: 0,
                    },
                    Position(at + Vec2::new(MINION_REACH - 2.0, 0.0)),
                    Health::full(100),
                ))
                .id();
            app.world_mut().spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Position(at),
                Velocity(Vec2::ZERO),
                Shoving::at(slime),
                Gnashed::default(),
                crate::navigate::Navigating::default(),
                Lungs(mmorpg_net::Energy {
                    current: left,
                    max: 1200,
                }),
            ));
            for _ in 0..4 {
                app.update();
            }
            let messages = app.world().resource::<Messages<Landed>>();
            assert_eq!(messages.get_cursor().read(messages).count(), shoved);
        }
    }

    /// A foe held since it was in reach is let go once it stands a storey
    /// off, and no shove passes the floor: `land` only asks of a ship's rail.
    #[test]
    fn a_minion_lands_nothing_on_a_foe_a_storey_off() {
        use rareicon_world::structures::Level;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Landed>()
            .add_systems(
                Update,
                (crate::near::answer, crate::near::gather, fight).chain(),
            );
        seeing(&mut app);
        let at = Vec2::new(4000.0, 4000.0);
        let slime = app
            .world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("poison-slime"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at + Vec2::new(MINION_REACH - 2.0, 0.0)),
                Health::full(100),
                Level {
                    at,
                    storey: mmorpg_net::dim2::Storey::GROUND,
                    height: 3.0,
                },
            ))
            .id();
        let minion = app
            .world_mut()
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Position(at),
                Velocity(Vec2::ZERO),
                Shoving::at(slime),
                Gnashed::default(),
                crate::navigate::Navigating::default(),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }
        let messages = app.world().resource::<Messages<Landed>>();
        assert_eq!(
            messages.get_cursor().read(messages).count(),
            0,
            "a shove passed a floor"
        );
        assert_eq!(app.world().get::<Shoving>(minion).unwrap().quarry(), None);
    }

    /// A foe out of reach is walked to by the walker, as everything else
    /// goes, and shoved once reached.
    #[test]
    fn a_minion_walks_to_a_foe_and_shoves_it() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                3.5,
            )))
            .add_message::<Landed>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (crate::near::answer, crate::near::gather, fight)
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            );
        seeing(&mut app);
        let at = Vec2::new(4000.0, 4000.0);
        let minion = app
            .world_mut()
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Position(at),
                Velocity(Vec2::ZERO),
                Shoving::default(),
                Gnashed::default(),
                crate::navigate::Navigating::default(),
            ))
            .id();
        app.world_mut().spawn((
            Beast {
                npc: rareicon_world::sheet::NpcId::of("poison-slime"),
                born: IVec2::ZERO,
                brood: 0,
            },
            Position(at + Vec2::new(MINION_REACH * 3.0, 0.0)),
            Health::full(10_000),
        ));
        let mut shoved = false;
        for _ in 0..120 {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
            let messages = app.world().resource::<Messages<Landed>>();
            shoved |= messages
                .get_cursor()
                .read(messages)
                .any(|blow| blow.from == minion);
        }
        assert!(shoved, "it never got to its foe");
    }

    /// Who is near whom answered within the frame, as a test has no frames
    /// to wait across.
    fn seeing(app: &mut App) {
        app.init_resource::<crate::near::Near>();
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
    }

    fn raised(app: &mut App, owner_at: Vec2, at: Vec2, hour: f32) -> (Entity, Entity) {
        let owner = app.world_mut().spawn(Position(owner_at)).id();
        let minion = app
            .world_mut()
            .spawn((
                Minion {
                    ground: rareicon_world::terrain::Footing::Grass,
                    owner: mmorpg_net::PlayerId(1),
                    risen: false,
                },
                Summoner(owner),
                Position(at),
                Velocity(Vec2::ZERO),
                Health::full(100),
                Shoving::default(),
                Gnashed::default(),
                Stands {
                    left: Timer::from_seconds(hour, TimerMode::Once),
                    company: 0.0,
                },
            ))
            .id();
        (owner, minion)
    }

    fn run(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 30.0) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.update();
        }
    }

    /// As [`run`], a second a tick. The real clock is held, or a fixed tick of
    /// its own would put its delta in place of the second.
    fn wait(app: &mut App, seconds: usize) {
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        for _ in 0..seconds {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs(1));
            app.update();
        }
    }

    #[test]
    fn a_minion_rises_after_45_seconds_of_company_and_crumbles_after_its_hours_without() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, ripen);
        let stays = Spell::SummonMinion.seconds();
        let (near, far) = (Vec2::new(20.0, 0.0), Vec2::new(900.0, 0.0));
        let (_, kept) = raised(&mut app, Vec2::ZERO, near, stays);
        let (_, left) = raised(&mut app, Vec2::ZERO, near, stays);
        let risen = |app: &App, who| app.world().get::<Minion>(who).map(|minion| minion.risen);

        wait(&mut app, 44);
        app.world_mut().get_mut::<Position>(left).unwrap().0 = far;
        assert_eq!(risen(&app, kept), Some(false), "it rose early");
        wait(&mut app, 1);
        assert_eq!(risen(&app, kept), Some(true), "it did not rise at 45 s");
        wait(&mut app, 15 * 60 - 46);
        assert_eq!(risen(&app, left), Some(false), "its hours were up early");
        wait(&mut app, 2);
        assert_eq!(risen(&app, left), None, "it outlived its hours");
        assert_eq!(risen(&app, kept), Some(true), "a kept one went with them");
    }

    #[test]
    fn a_risen_minion_goes_with_its_owners_body() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, ripen);
        let (owner, minion) = raised(&mut app, Vec2::ZERO, Vec2::new(20.0, 0.0), 60.0);
        let (_, kept) = raised(&mut app, Vec2::ZERO, Vec2::new(20.0, 0.0), 60.0);
        wait(&mut app, 46);
        assert!(app.world().get::<Stands>(minion).is_none());
        app.world_mut().despawn(owner);
        run(&mut app, 0.2);
        assert!(
            app.world().get_entity(minion).is_err(),
            "it outlived its owner's body"
        );
        assert!(app.world().get_entity(kept).is_ok());
    }

    #[test]
    fn a_risen_minion_fells_a_tree_near_its_owner() {
        use rareicon_world::props::{roots_at, tree_at, trunk_tile};

        let cell = (0..400)
            .map(|x| IVec2::new(x, 9))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let roots = roots_at(cell);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::ground::Ground>()
            .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                30.0,
            )))
            .init_resource::<crate::notches::Notches>()
            .add_message::<crate::payout::Reaped>()
            .add_systems(Update, fell);
        let (_, minion) = raised(&mut app, roots, roots + Vec2::new(10.0, 0.0), 60.0);
        app.world_mut().get_mut::<Minion>(minion).unwrap().risen = true;

        run(&mut app, 40.0);
        assert!(
            app.world()
                .resource::<crate::ground::Ground>()
                .removed(trunk_tile(cell)),
            "the tree stands"
        );
    }

    /// A fight just over is not a tree straight after: a foe that stepped out
    /// of sight and back had it walking between the two.
    #[test]
    fn a_minion_goes_back_to_its_tree_only_once_the_fight_has_been_over_a_while() {
        use rareicon_world::props::{roots_at, tree_at};
        use rareicon_world::stance::party;

        let cell = (0..400)
            .map(|x| IVec2::new(x, 9))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let roots = roots_at(cell);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::ground::Ground>()
            .insert_resource(crate::hours::Hours(rareicon_world::WorldTime::from_days(
                30.0,
            )))
            .init_resource::<crate::notches::Notches>()
            .add_message::<crate::payout::Reaped>()
            .add_message::<Landed>()
            .add_systems(
                Update,
                (crate::near::answer, crate::near::gather, fight, fell).chain(),
            );
        seeing(&mut app);
        let at = roots + Vec2::new(10.0, 0.0);
        let (_, minion) = raised(&mut app, roots, at, 60.0);
        app.world_mut().get_mut::<Minion>(minion).unwrap().risen = true;
        let slime = app
            .world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("poison-slime"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at + Vec2::new(MINION_REACH - 2.0, 0.0)),
                Health::full(10_000),
            ))
            .id();
        let felling = |app: &App| app.world().get::<Felling>(minion).is_some();

        run(&mut app, 1.0);
        assert!(!felling(&app), "it went for the tree mid-fight");
        app.world_mut().despawn(slime);
        run(&mut app, party().stands_down / 2.0);
        assert!(
            !felling(&app),
            "back at the tree the moment the fight ended"
        );
        run(&mut app, party().stands_down);
        assert!(felling(&app), "it never went back to work");
    }
}
