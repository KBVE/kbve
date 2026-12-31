//! A goal carried out. A [`Goal::Fight`] is closed on and struck, or struck
//! from where the body stands, by its [`Style`]; the blow is a [`Landed`] like
//! any other, so armour, rage and the creature turning on it all answer it. A
//! [`Goal::Tend`] is walked to until the band-mate is within a lift, where
//! `downed` and `tend` get it up.

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::LocalTimeline;
use mmorpg_net::dim2::{
    Beast, Gnashed, Planted, Position, RUN_SPEED, SLASH_SLOT, SWING_COST, Storey, Velocity,
    WALK_SPEED, Wearing, blow_worth, breathing, pay, swing_damage_with, tick_of,
};
use mmorpg_net::{Mana, NpcId, Strike};
use rareicon_world::downed::LIFT_REACH;
use rareicon_world::sheet::{GUARD_EVERY, GUARD_REACH};
use rareicon_world::spells::Spell;
use rareicon_world::stance::Alert;
use rareicon_world::structures::Level;

use super::{Conduct, Goal, Side, Style};
use crate::combat::{Landed, Sharpened, swing};
use crate::labour::{Spurned, Wind, catch_breath};
use crate::lungs::Lungs;
use crate::route::Headway;

/// How long since a body last swung, and the blow it is winding up, if any.
///
/// Its own timer rather than `dim2::Cadence`, which is what a player's input
/// is rate-limited by: a body nobody steers has no input to limit.
#[derive(Component)]
pub struct Swung {
    since: Timer,
    winding: Option<Winding>,
}

/// A blow begun and not yet landed: on whom, how hard, and in how long.
#[derive(Clone, Copy)]
struct Winding {
    on: Entity,
    left: f32,
    hurt: u16,
    bleed: Option<u8>,
}

impl Default for Swung {
    fn default() -> Self {
        // Born ready, as offline: the first blow is not made to wait.
        let mut ready = Timer::from_seconds(GUARD_EVERY, TimerMode::Once);
        ready.tick(ready.duration());
        Self {
            since: ready,
            winding: None,
        }
    }
}

/// How many reaches off a quarry may be when a blow lands and still be struck;
/// further and it stepped out of it, as a creature's [`Fighter::misses_past`]
/// has it.
///
/// [`Fighter::misses_past`]: rareicon_world::fight::Fighter::misses_past
const MISSES_PAST: f32 = 1.5;

/// How far inside its reach a walk to a goal stops, so rounding cannot leave
/// it a hair short and swinging, or lifting, at nothing.
const CLOSES_IN: f32 = 0.8;

/// How near its place round a quarry a body in reach counts as on it, in
/// world units, so it does not shuffle after every step the quarry takes.
const ON_PLACE: f32 = 3.0;

/// How far off its place round a quarry a body in reach still strikes from.
const STRIDE_OFF: f32 = crate::crowd::APART / 2.0;

/// How far from a quarry a ring of fighters stands: clear of its body with
/// room for a blow's step in, and never so far it is out of reach while it
/// is still walking onto its place.
fn stands_off(clear: f32) -> f32 {
    (clear + rareicon_world::fight::LUNGE + rareicon_world::fight::ROCK)
        .clamp(GUARD_REACH * CLOSES_IN, GUARD_REACH * HOLDS_OFF)
}

/// The furthest share of its reach a fighter's place round a quarry is.
const HOLDS_OFF: f32 = 0.88;

/// How near a body that casts comes to its quarry, in world units: eight
/// tiles, well inside a shard's fourteen, so one step of the quarry's does
/// not take it out of reach.
pub const CASTS_FROM: f32 = 128.0;

/// How near a quarry may come before a body that casts steps back from it,
/// in world units: three and a half tiles, past anything's bite.
pub const KEEPS_OFF: f32 = 56.0;

/// The spell a body that casts looses: its wand's.
const CAST: Spell = Spell::IceShard;

/// Shards in a frost nova, loosed evenly round a body that casts when a foe
/// has come within [`KEEPS_OFF`] of it: a ring of frost about its feet that
/// hits whatever stands in it, before it steps back to cast again.
pub const NOVA_SHARDS: u8 = 8;

/// How far a nova's shards fly, in world units: just past where it is loosed
/// for, so it catches what came too near and nothing across the street.
pub const NOVA_REACH: f32 = KEEPS_OFF + 8.0;

/// A nova costs three shards' mana.
const NOVA_DRAWS: u32 = 3;

/// What a blow worth `worth` lands as from a body with `rage`: in a rage once
/// the bar is full, spending all of it and opening the bleed its row's
/// ability names.
fn thrown(
    worth: u16,
    npc: Option<&NpcId>,
    rage: Option<Mut<crate::vitals::Fury>>,
) -> (u16, Option<u8>) {
    let (Some(npc), Some(mut rage)) = (npc, rage) else {
        return (worth, None);
    };
    if !rareicon_world::sheet::furious(u32::from(rage.current), u32::from(rage.max)) {
        return (worth, None);
    }
    let all = rage.current;
    rage.spend(all);
    let fury = rareicon_world::sheet::fury(u32::from(worth));
    (
        fury.min(u32::from(u16::MAX)) as u16,
        rareicon_world::sheet::NpcId(npc.0).bleed(),
    )
}

/// A body's blow, by the rule a player's swing is: the adventurer's, armed
/// with a sword in hand and bare without one, and what the blade and any edge
/// on it add.
pub(crate) fn blow_of(held: Option<&Wearing>, edge: Option<&Sharpened>) -> u16 {
    let strike = Strike {
        slot: SLASH_SLOT,
        target: None,
        armed: crate::pack::hands(held).sword,
        toward: [0, 0],
    };
    swing_damage_with(strike, blow_worth(held, Sharpened::points(edge)))
}

/// A body at a fight, and what closing and striking spend.
type Fighter = (
    Entity,
    &'static Conduct,
    &'static mut Swung,
    &'static Position,
    &'static mut Velocity,
    &'static mut Headway,
    &'static mut Spurned,
    Wind,
    (
        Option<&'static Wearing>,
        Option<&'static mut Gnashed>,
        Option<&'static NpcId>,
        Option<&'static mut crate::vitals::Fury>,
        Option<&'static mut Alert>,
        Option<&'static crate::upkeep::Bound>,
        Has<Planted>,
        &'static mut crate::navigate::Navigating,
        Option<&'static Storey>,
    ),
    Option<&'static mut Mana>,
    Option<&'static Sharpened>,
    Option<&'static mut Lungs>,
);

/// Where each body's goal stood at the head of the tick, read before any body
/// moves, so a quarry may itself be a fighter; and the place round its quarry
/// each body closing on one with others stands at. Kept between ticks so it
/// allocates nothing once grown.
#[derive(Default)]
pub struct Quarries {
    at: EntityHashMap<Vec2>,
    on: EntityHashMap<Storey>,
    /// How much room each quarry's body and a fighter's feet take up between
    /// them, which a fighter keeps out of.
    clear: EntityHashMap<f32>,
    closing: EntityHashMap<Vec<(Entity, Vec2)>>,
    places: EntityHashMap<Vec2>,
    /// Bodies that could not get round to a place at the quarry they are
    /// still fighting, which close on it straight for the rest of the fight.
    balked: EntityHashMap<Entity>,
    from: Vec<Vec2>,
    /// Quarries being ringed, by [`NEIGHBOURS`] square, and those round the
    /// one being ringed now.
    cells: HashMap<IVec2, Vec<Entity>>,
    near: Vec<Entity>,
}

/// Square cells quarries are told apart by, past the furthest a ring round
/// one reaches into another's.
const NEIGHBOURS: f32 = 64.0;

/// A body's goal, and the floor it fights on.
type Aiming = (
    Entity,
    &'static Conduct,
    Option<&'static Storey>,
    Option<&'static Wearing>,
    Option<&'static Mana>,
);

/// Where a quarry stands, and how wide it is.
type Standing = (
    &'static Position,
    Option<&'static Storey>,
    Option<&'static Beast>,
    Has<rareicon_world::marks::Splits>,
);

/// With a wand in hand and the mana for a shard, it fights from afar; with
/// neither, up close like anybody.
fn casts(conduct: &Conduct, held: Option<&Wearing>, mana: Option<&Mana>) -> bool {
    conduct.style == Style::Cast
        && crate::pack::hands(held).wand == Some(CAST)
        && mana.is_some_and(|mana| u32::from(mana.current) >= CAST.draws())
}

#[allow(clippy::too_many_arguments)]
pub fn act(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    clock: Option<Res<mmorpg_net::dim2::Now>>,
    mut landed: MessageWriter<Landed>,
    mut worn: MessageWriter<crate::tools::Struck>,
    mut quarries: Local<Quarries>,
    wide: Option<Res<crate::crowd::Wide>>,
    mut bodies: ParamSet<(Query<Aiming>, Query<Standing>, Query<Fighter>)>,
) {
    let step = time.delta_secs();
    let tick = tick_of(timeline.as_deref(), &time);
    let now = time.elapsed_secs();
    let world_now = clock.map_or_else(Default::default, |clock| clock.0);

    let quarries = &mut *quarries;
    quarries.at.clear();
    quarries.on.clear();
    quarries.clear.clear();
    quarries.places.clear();
    for closing in quarries.closing.values_mut() {
        closing.clear();
    }
    for (who, conduct, storey, held, mana) in &bodies.p0() {
        let them = match conduct.goal {
            Goal::Fight(them) | Goal::Tend(them) => them,
            _ => continue,
        };
        quarries.at.insert(them, Vec2::NAN);
        // Every one of the realm closing on one quarry has a side of it of
        // its own, or they all come at it along one line and stand in a heap.
        // A mage out of mana closes as anybody does, and is given a side as
        // anybody is: left out, it stood in whoever had the side it came at.
        let closes = conduct.side == Side::Realm
            && (conduct.style.closes() || conduct.helping)
            && !casts(conduct, held, mana)
            && storey.is_none_or(|storey| *storey == Storey::GROUND);
        let balked = quarries.balked.get(&who) == Some(&them);
        if let (Goal::Fight(them), true, false) = (conduct.goal, closes, balked) {
            quarries
                .closing
                .entry(them)
                .or_default()
                .push((who, Vec2::NAN));
        }
    }
    {
        let fighting = bodies.p0();
        quarries.balked.retain(|who, them| {
            fighting
                .get(*who)
                .is_ok_and(|(_, conduct, ..)| conduct.goal == Goal::Fight(*them))
        });
    }
    {
        let positions = bodies.p1();
        let Quarries {
            at: quarried,
            on,
            clear,
            closing: closers,
            places,
            from,
            cells,
            near,
            ..
        } = quarries;
        quarried.retain(|them, there| match positions.get(*them) {
            Ok((at, storey, beast, splits)) => {
                *there = at.0;
                if let Some(storey) = storey {
                    on.insert(*them, *storey);
                }
                clear.insert(
                    *them,
                    crate::crowd::girth((beast, splits)) + crate::crowd::girth((None, false)),
                );
                true
            }
            Err(_) => false,
        });
        closers.retain(|_, closing| !closing.is_empty());
        for closing in closers.values_mut() {
            closing.retain_mut(|(who, at)| match positions.get(*who) {
                Ok((there, ..)) => {
                    *at = there.0;
                    true
                }
                Err(_) => false,
            });
            // By who, so a ring two stand evenly round is shared the same way
            // whichever of them the query met first.
            closing.sort_by_key(|(who, _)| *who);
        }
        let cell = |at: Vec2| (at / NEIGHBOURS).floor().as_ivec2();
        cells.retain(|_, ringed| {
            let was = !ringed.is_empty();
            ringed.clear();
            was
        });
        for them in closers.keys() {
            if let Some(there) = quarried.get(them) {
                cells.entry(cell(*there)).or_default().push(*them);
            }
        }
        for (them, closing) in closers.iter() {
            let (Some(to), Some(clear_of)) =
                (quarried.get(them).copied(), clear.get(them).copied())
            else {
                continue;
            };
            from.clear();
            from.extend(closing.iter().map(|(_, at)| *at));
            near.clear();
            let here = cell(to);
            for y in -1..=1 {
                for x in -1..=1 {
                    if let Some(ringed) = cells.get(&(here + IVec2::new(x, y))) {
                        near.extend(ringed.iter().filter(|other| *other != them));
                    }
                }
            }
            let open = crate::navigate::open_round(to);
            // Never in another slime, nor on a place round another quarry: a
            // slime's pair come apart a stride either side of it, and a ring
            // round one stood in the other and in the ring round the other.
            let elsewhere = |place: Vec2| {
                let free = wide
                    .as_ref()
                    .is_none_or(|wide| !wide.stands_in(place, Storey::GROUND, *them));
                free && near.iter().all(|other| {
                    closers.get(other).is_none_or(|ring| {
                        ring.iter().all(|(who, _)| {
                            places.get(who).is_none_or(|given| {
                                given.distance(place) >= crate::navigate::STANDS_APART
                            })
                        })
                    })
                })
            };
            let given = rareicon_world::arrival::flank(
                to,
                stands_off(clear_of),
                from,
                crate::navigate::STANDS_APART,
                open,
                elsewhere,
            );
            for ((who, _), place) in closing.iter().zip(given) {
                if let Some(place) = place {
                    places.insert(*who, place);
                }
            }
        }
    }

    for (
        who,
        conduct,
        mut swung,
        at,
        mut velocity,
        mut headway,
        mut spurned,
        (mut energy, breath),
        (held, gnashed, npc, fury, alert, bound, planted, mut navigating, storey),
        mana,
        edge,
        mut lungs,
    ) in &mut bodies.p2()
    {
        // Cooling and landing whatever it is about, or nothing: a body turned
        // idle as its blow left it still lands it.
        swung.since.tick(time.delta());
        if let Some(mut blow) = swung.winding.take() {
            blow.left -= step;
            if blow.left > 0.0 {
                swung.winding = Some(blow);
            } else if quarries.at.get(&blow.on).is_some_and(|there| {
                let from = Level::of(at.0, storey.copied(), world_now);
                let on = Level::of(*there, quarries.on.get(&blow.on).copied(), world_now);
                there.distance(at.0) <= GUARD_REACH * MISSES_PAST && !from.steel_stopped(&on)
            }) {
                landed.write(Landed {
                    from: who,
                    on: blow.on,
                    hurt: blow.hurt,
                    venom: None,
                    bleed: blow.bleed,
                });
                if crate::pack::hands(held).sword {
                    worn.write(crate::tools::Struck {
                        body: who,
                        hand: rareicon_world::items::Slot::Sword,
                    });
                }
            }
        }
        let casts = casts(conduct, held, mana.as_deref());
        let (them, reach, fights) = match conduct.goal {
            Goal::Fight(them) if casts => (them, CASTS_FROM, true),
            Goal::Fight(them) => (them, GUARD_REACH, true),
            Goal::Tend(mate) => (mate, LIFT_REACH, false),
            Goal::FallBack(_) | Goal::Visit(_) => (Entity::PLACEHOLDER, GUARD_REACH, false),
            Goal::Idle | Goal::Carry(_) | Goal::March(_) => continue,
        };
        let there = match conduct.goal {
            Goal::FallBack(home) | Goal::Visit(home) => Position(home),
            _ => match quarries.at.get(&them) {
                Some(there) => Position(*there),
                None => continue,
            },
        };
        // A shard dies where the ground rises over the level it was loosed
        // from, so one that casts with no line to its quarry closes as anybody
        // does, by the stair, rather than spending mana into the face of a
        // height.
        let (casts, reach) = match casts && rareicon_world::spells::breaks(at.0, at.0, there.0) {
            true => (false, GUARD_REACH),
            false => (casts, reach),
        };
        if planted {
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }

        // A visit is walked as a resident walks to its spot: in at the door
        // and up the stair to a bed in the infirmary, which a line at it,
        // kept to the ground, never reached.
        if let (Goal::Visit(_), Some(bound)) = (conduct.goal, bound) {
            if headway.given_up(bound.spot.at, world_now) {
                commands.entity(who).remove::<crate::upkeep::Bound>();
                continue;
            }
            navigating.ask(bound.spot, WALK_SPEED, tick);
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }
        headway.after(Some(them));
        let mut place = match fights {
            true => quarries.places.get(&who).copied(),
            false => None,
        };
        let away = there.0.distance(at.0);
        // In reach across a rim is no nearer than out of it: stopped short
        // there, it stood at the lip swinging at nothing, so it is walked
        // round to the quarry itself.
        let across = fights && !casts && {
            let from = Level::of(at.0, storey.copied(), world_now);
            from.steel_stopped(&Level::of(
                there.0,
                quarries.on.get(&them).copied(),
                world_now,
            ))
        };
        if across {
            place = None;
        }
        // Once closing, it closes all the way in; once in, it stands until
        // the quarry is out of reach again, rather than starting and stopping
        // on every step a quarry takes about the edge of it. A closing body
        // stops short of where its stride lands it, or rounding would leave
        // it striding nowhere until it counted itself stuck.
        let leaves = match velocity.0 != Vec2::ZERO {
            true => reach * (1.0 + CLOSES_IN) / 2.0,
            false => reach,
        };
        if away > leaves || across {
            if fights && conduct.style == Style::Hold && !conduct.helping {
                continue;
            }
            // A place round it that a band-mate or a wall is in the way of is
            // not the quarry itself: it closes on that straight instead.
            let stalled = navigating.stalled();
            // One it cannot get to -- over a cliff with no way round -- is let
            // go rather than run at, and left alone for a while after: told
            // by the walker that the last step at it got nowhere.
            if stalled && place.is_some() {
                quarries.balked.insert(who, them);
                headway.rest();
                place = None;
            } else if stalled {
                spurned.spurn(them, now);
                // A door it cannot get to is given up; it is asked for again
                // with the rest of what it needs.
                if let Goal::Visit(_) = conduct.goal {
                    commands.entity(who).remove::<crate::upkeep::Bound>();
                }
                catch_breath((energy, breath), velocity.0, tick, step);
                continue;
            }
            let pool = energy.as_deref().or(lungs.as_deref().map(|lungs| &lungs.0));
            let pace = match breathing(pool) {
                true => RUN_SPEED,
                false => WALK_SPEED,
            };
            match place {
                Some(place) => {
                    let clear = quarries.clear.get(&them).copied().unwrap_or(0.0);
                    let toward = rareicon_world::arrival::round_to(there.0, at.0, place, clear);
                    navigating.close(toward, pace, 0.0, tick);
                }
                None => {
                    let short = match across {
                        true => 0.0,
                        false => reach * CLOSES_IN,
                    };
                    navigating.close(there.0, pace, short, tick)
                }
            }
            if fights {
                navigating.after(them);
            }
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }

        // In reach but off its place round the quarry, it steps round to it
        // between blows rather than standing in another's; one that casts
        // backs off from a quarry come too near, loosing as it goes.
        let off = (at.0 - there.0).normalize_or(Vec2::X);
        let backs_to = CASTS_FROM * CLOSES_IN;
        // Once stepping back it steps all the way, or it would stand at the
        // edge and step back on every step the quarry takes.
        let backing = away < KEEPS_OFF || (velocity.0 != Vec2::ZERO && away < backs_to - ON_PLACE);
        let stand = match (casts, place) {
            (true, _) if backing => Some(there.0 + off * backs_to),
            (true, _) => None,
            (false, place) => place.filter(|place| place.distance(at.0) > ON_PLACE),
        };
        // Off its place and standing in a band-mate, it holds its blow until
        // it is round there: struck on arrival, every one of a party come
        // from one side stood where it arrived, in one another, for the whole
        // fight. Clear of them it strikes on the way.
        let shuffling = !casts
            && stand.is_some_and(|stand| stand.distance(at.0) > STRIDE_OFF)
            && quarries.closing.get(&them).is_some_and(|ring| {
                ring.iter()
                    .any(|(mate, there)| *mate != who && there.distance(at.0) < crate::crowd::APART)
            });
        match stand {
            Some(stand) => {
                // One that cannot get round to its place fights from where it
                // is rather than holding its blow for good.
                if navigating.stalled() && !casts {
                    quarries.balked.insert(who, them);
                }
                let toward = match casts {
                    true => stand,
                    false => {
                        let clear = quarries.clear.get(&them).copied().unwrap_or(0.0);
                        rareicon_world::arrival::round_to(there.0, at.0, stand, clear)
                    }
                };
                navigating.close(toward, WALK_SPEED, 0.0, tick);
            }
            None => {
                headway.rest();
                if velocity.0 != Vec2::ZERO {
                    crate::walk::head(&mut velocity, Vec2::ZERO);
                }
            }
        }
        if !fights {
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }
        if shuffling {
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }
        // Loosed as a player's wand is, for its mana; the shard is what
        // lands, by `spells::fly`.
        if casts && swung.since.is_finished() {
            swung.since.reset();
            let nova = CAST.draws() * NOVA_DRAWS;
            let novas = away < KEEPS_OFF
                && mana
                    .as_ref()
                    .is_some_and(|mana| u32::from(mana.current) >= nova);
            let draws = if novas { nova } else { CAST.draws() };
            if let Some(mut mana) = mana {
                mana.spend(draws.min(u32::from(u16::MAX)) as u16);
            }
            let toward = there.0 - at.0;
            let mut loosed = commands.entity(who);
            loosed.insert(crate::spells::Gathering::wand(CAST, toward, them));
            if novas {
                loosed.insert(crate::spells::Burst {
                    count: NOVA_SHARDS,
                    reach: NOVA_REACH,
                });
            }
            swing(&mut commands, who, gnashed, toward, Planted::swing(tick));
            if let Some(mut alert) = alert {
                alert.fought();
            }
            catch_breath((energy, breath), velocity.0, tick, step);
            continue;
        }
        // Paid for like a player's, hit or miss, and not thrown at all on
        // less than it costs.
        // Asked only when due: an `Energy` borrowed mutably is an `Energy` sent.
        if !casts
            && swung.since.is_finished()
            && pay(
                energy
                    .as_deref_mut()
                    .or(lungs.as_deref_mut().map(|lungs| &mut lungs.0)),
                SWING_COST,
            )
        {
            swung.since.reset();
            swing(
                &mut commands,
                who,
                gnashed,
                there.0 - at.0,
                Planted::swing(tick),
            );
            // A body at work puts it down for as long as something is on it.
            if let Some(mut alert) = alert {
                alert.fought();
            }
            // Landing where the clip draws the blade through, as a player's
            // and a creature's do: thrown and landed on one tick, nobody
            // could see a companion's blow coming or step out of it.
            let (hurt, bleed) = thrown(blow_of(held, edge), npc, fury);
            swung.winding = Some(Winding {
                on: them,
                left: rareicon_world::fight::SWING_LANDS,
                hurt,
                bleed,
            });
        }
        catch_breath((energy, breath), velocity.0, tick, step);
    }
}
