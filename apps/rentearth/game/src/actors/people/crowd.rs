//! The crowd in tiers: the nearest few are figures, drawn and posed; those
//! past them and in sight are drawn from baked bones (`baked`), a body with
//! no skeleton that walks or stands; the rest are a place and a goal.

use bevy::prelude::*;

use super::acts::{self, About, Act, Asks, Doing, Kit};
use super::baked::Baked;
use super::garb::{self, Dyed};
use super::gather::Settled;
use super::{Benches, RUN, STROLL, WALK, Wander, onward, onward_afoot};
use crate::actors::camera::Eye;
use crate::actors::figure::{Figure, yaw_of};
use crate::actors::model::{Carriage, Joints, Undrawn, Worn};
use crate::items::gear::Clothed;
use crate::places::solid::{Body, embody};
use crate::world::terrain::height;

/// How many of the crowd are figures at once, and metres from the eye
/// within which one may be.
///
/// A figure is a whole character, some 70,000 triangles on 168 bones, posed
/// on the CPU and drawn again into each of the sun's cascades it stands in:
/// forty of them took the Concourse from 32 ms a frame to 87. So few are.
///
/// And only who is near: a whole figure a hundred metres off is some two
/// milliseconds of the frame in the city, for nothing a baked body does not
/// show at that distance.
const FIGURES: usize = 8;
const NEAR: f32 = 16.0;
/// How far past either a figure is kept one, and how many are made at a
/// sorting: making one is a model spawned, and in a throng the nearest
/// change every moment.
const SPARE: usize = 4;
/// How far past [`NEAR`] a figure is kept one, so one at its edge is not
/// made and unmade by turns.
const NEAR_MARGIN: f32 = 6.0;
/// Metres from the eye over which a body fades out; within which it is
/// made, past all sight of it; and how much further off it is unmade.
pub(super) const FADES: std::ops::Range<f32> = 160.0..190.0;
const WITHIN: f32 = 240.0;
const MARGIN: f32 = 15.0;
/// How many bodies are made from the bake a frame, at most: a ship coming in
/// brings them on faster than they are sorted.
const DRAWN_AT_ONCE: usize = 4;
/// Metres within which two stood are made to talk, and from which one stood
/// for a while calls another over.
const TALKS_WITHIN: f32 = 3.0;
const CALLS_FROM: f32 = 14.0;
/// Seconds one has yet to stand to be talked with, and over the time a
/// guest's walk takes that one who called them waits: they slow, stop and
/// turn at the end of it.
const STAYS: f32 = 5.0;
const PATIENCE: f32 = 12.0;
/// Metres apart two talking stand.
const TALKS_APART: f32 = 1.2;
/// Metres ahead of one walking within which one stood in its way steps
/// aside, and off its line within which one is in its way.
const GIVES_WAY_WITHIN: f32 = 2.5;
const IN_THE_WAY: f32 = 0.45;
/// Metres from the eye within which a baked body casts a shadow: halfway
/// through its fade, as a shadow cannot fade with it.
const SHADES: f32 = (FADES.start + FADES.end) / 2.0;
const MADE_AT_ONCE: usize = 3;
/// Seconds between sortings, and metres past which one is moved on only
/// every [`SELDOM`]th frame.
const SORTED: f32 = 0.3;
const UNSEEN: f32 = 220.0;
const SELDOM: u32 = 30;

/// What `tier` wants one of the crowd to be: how it goes about and how it is
/// seen. Each is made so by the system that owns it ([`figures`],
/// [`bodies`]), so neither waits on the other's order.
#[derive(Component, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tier {
    pub sim: Sim,
    pub look: Look,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Sim {
    /// A place and a goal, moved on cheaply (`drift`).
    #[default]
    Drift,
    /// A figure: posed, held by the ground and by props.
    Figure,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Look {
    #[default]
    Unseen,
    /// A body drawn from the bake.
    Baked,
    /// Its figure's own model.
    Figure,
}

/// On one of the crowd drawn from the bake: its body, its parts, what it is
/// doing and the tag its parts were last given.
#[derive(Component)]
pub struct Drawn {
    body: Entity,
    parts: Vec<Entity>,
    doing: Doing,
    shown: u32,
    /// Its shades, which are its own however its seed goes on.
    tint: u8,
    shadowed: bool,
}

/// The nearest of the crowd to the player are wanted as figures, the rest as
/// far as the eye sees them as baked bodies; a few more each sorting, and each
/// frame while there are bodies yet to be made.
pub(super) fn tier(
    time: Res<Time>,
    mut since: Local<f32>,
    mut behind: Local<bool>,
    eye: Query<&GlobalTransform, With<Eye>>,
    player: Query<&Transform, With<super::Player>>,
    baked: Option<Res<Baked>>,
    mut crowd: Query<(&Transform, &mut Tier), With<Wander>>,
) {
    *since += time.delta_secs();
    let sorting = *since >= SORTED;
    if !sorting && !*behind {
        return;
    }
    let eye = eye.single().map(|eye| eye.translation()).ok();
    // Figures are about the player, whom the eye is on, rather than the eye
    // itself: drawn back and high, the nearest to it are under it.
    let Some(middle) = player.single().map(|at| at.translation).ok().or(eye) else {
        return;
    };
    let eye = eye.unwrap_or(middle);
    if sorting {
        *since = 0.0;
    }
    let mut ranked: Vec<_> = crowd
        .iter_mut()
        .map(|(at, tier)| {
            let off = at.translation.distance(eye);
            (at.translation.distance(middle), off, tier)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut made, mut drawn) = (if sorting { 0 } else { MADE_AT_ONCE }, 0);
    *behind = false;
    for (rank, (away, off, mut tier)) in ranked.into_iter().enumerate() {
        let was = *tier;
        let figure = match was.sim {
            Sim::Figure => rank < FIGURES + SPARE && away <= NEAR + NEAR_MARGIN,
            Sim::Drift => rank < FIGURES && away < NEAR && made < MADE_AT_ONCE,
        };
        made += usize::from(figure && was.sim == Sim::Drift);
        // One unmade is drawn at once, whatever the frame's share.
        let baked = !figure
            && match was.look {
                Look::Unseen => {
                    let due = baked.is_some() && off < WITHIN;
                    *behind |= due && drawn >= DRAWN_AT_ONCE;
                    due && drawn < DRAWN_AT_ONCE
                }
                Look::Baked | Look::Figure => off <= WITHIN + MARGIN,
            };
        drawn += usize::from(baked && was.look == Look::Unseen);
        tier.set_if_neq(Tier {
            sim: if figure { Sim::Figure } else { Sim::Drift },
            look: match (figure, baked) {
                (true, _) => Look::Figure,
                (false, true) => Look::Baked,
                (false, false) => Look::Unseen,
            },
        });
    }
}

type Made<'a> = (Entity, &'a Tier, &'a Wander, Has<Figure>, Option<&'a Body>);

/// One of the crowd made a figure, posed and held by the ground but not yet
/// drawn, or unmade, as `tier` wants. How it is seen is `bodies`'.
pub(super) fn figures(mut commands: Commands, crowd: Query<Made>) {
    for (entity, tier, wander, figure, body) in &crowd {
        match (tier.sim, figure) {
            (Sim::Figure, false) => {
                commands.entity(entity).insert((
                    Figure {
                        relaxed: true,
                        yaw: wander.yaw,
                        ..default()
                    },
                    Undrawn,
                ));
                if let Some(cast) = garb::LOOKS[garb::which(own(entity) >> 8)].cast() {
                    commands.entity(entity).insert(cast);
                }
                if let Some(carriage) = Carriage::of_crowd(own(entity) >> 20) {
                    commands.entity(entity).insert(carriage);
                }
                embody(&mut commands, entity);
            }
            (Sim::Drift, true) => {
                if let Some(body) = body {
                    commands.entity(body.0).despawn();
                }
                commands.entity(entity).remove::<(
                    Figure,
                    Undrawn,
                    Body,
                    avian3d::prelude::RigidBody,
                    crate::actors::foot::Legs,
                )>();
            }
            _ => {}
        }
    }
}

type Seen<'a> = (
    Entity,
    &'a Tier,
    &'a Wander,
    Option<&'a Drawn>,
    Option<&'a Worn>,
    (Has<Clothed>, Option<&'a Dyed>),
    Has<crate::items::gear::Wears>,
    Has<Undrawn>,
);

/// One of the crowd seen as `tier` wants: its figure drawn, in the outfit of
/// its baked look, or its baked body. One being made a figure keeps its
/// baked body, its model hidden, until the model and all it wears are in;
/// one being unmade has its body drawn as its figure's model goes.
pub(super) fn bodies(
    mut commands: Commands,
    time: Res<Time>,
    baked: Option<Res<Baked>>,
    kit: Option<Res<Kit>>,
    crowd: Query<Seen>,
    loaded: Query<(), With<Joints>>,
    mut models: Query<&mut Visibility, Without<Wander>>,
) {
    for (entity, tier, wander, drawn, worn, (clothed, dyed), wears, undrawn) in &crowd {
        match (tier.look, worn) {
            (Look::Figure, _) => {
                if undrawn {
                    commands.entity(entity).remove::<Undrawn>();
                }
                if !wears {
                    let look = &garb::LOOKS[garb::which(own(entity) >> 8)];
                    commands.entity(entity).insert(look.wears());
                }
            }
            (_, Some(worn)) => {
                commands.entity(worn.model).despawn();
                commands.entity(entity).remove::<(
                    Worn,
                    crate::items::gear::Wears,
                    crate::items::gear::Dressed,
                    Clothed,
                    Dyed,
                )>();
            }
            _ => {}
        }
        let worn = worn.filter(|_| tier.look == Look::Figure);
        let ready = worn.is_some_and(|worn| {
            clothed && dyed.is_some_and(|dyed| dyed.0 == worn.model) && loaded.contains(worn.model)
        });
        if let Some(worn) = worn
            && let Ok(mut model) = models.get_mut(worn.model)
        {
            model.set_if_neq(match ready {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            });
        }
        let wanted = match tier.look {
            Look::Baked => true,
            Look::Figure => !ready,
            Look::Unseen => false,
        };
        match (drawn, wanted) {
            (Some(drawn), false) => {
                commands.entity(drawn.body).despawn();
                commands.entity(entity).remove::<Drawn>();
            }
            (None, true) => {
                let (Some(baked), Some(kit)) = (&baked, &kit) else {
                    continue;
                };
                // Its look and its shades are its own: by what it is, not
                // by its seed, which moves on with each goal.
                let own = own(entity);
                let tint = own.to_le_bytes()[3];
                let walking = wander.resting <= 0.0;
                let mut doing = Doing::new(walking, own & 0x10 != 0);
                let now = acts::clock(&time) - (own % 97) as f32 * 0.37;
                let Some(playing) = acts::base(&mut doing, baked, kit, walking, now) else {
                    continue;
                };
                let playing = baked.playing(playing.clip, playing.speed, playing.began, tint);
                let (body, parts) = baked.body(
                    &mut commands,
                    entity,
                    (own >> 8, garb::build(own)),
                    &playing,
                    false,
                );
                commands.entity(entity).insert((
                    Visibility::Inherited,
                    Drawn {
                        body,
                        parts,
                        doing,
                        shown: playing.value,
                        tint,
                        shadowed: false,
                    },
                ));
            }
            _ => {}
        }
    }
}

/// A model attached to one of the crowd comes in hidden, for `bodies` to
/// show once posed and dressed: shown, the frame it spawned drew it bare in
/// its bind pose over the baked body.
pub(super) fn hidden_until_ready(
    added: On<Add<Worn>>,
    crowd: Query<&Worn, With<Wander>>,
    mut models: Query<&mut Visibility, Without<Wander>>,
) {
    if let Ok(worn) = crowd.get(added.entity)
        && let Ok(mut model) = models.get_mut(worn.model)
    {
        *model = Visibility::Hidden;
    }
}

/// What one of the crowd is, by its entity: its look, tint and when its
/// sequence began, near and far alike.
pub(super) fn own(entity: Entity) -> u32 {
    entity.index_u32().wrapping_mul(0x9e37_79b1)
}

/// A body drawn from the bake faces the way its owner goes, plays what it
/// is doing, and casts a shadow while it is near the eye. One that is a
/// figure, its model not yet in, walks or stands as the figure does.
#[allow(clippy::too_many_arguments)]
pub(super) fn pace(
    mut commands: Commands,
    time: Res<Time>,
    baked: Option<Res<Baked>>,
    kit: Option<Res<Kit>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut crowd: Query<(&Wander, &mut Drawn, &Transform, &Tier)>,
    mut bodies: Query<&mut Transform, Without<Drawn>>,
    mut playing: Query<&mut bevy::mesh::MeshTag>,
) {
    let (Some(baked), Some(kit)) = (baked, kit) else {
        return;
    };
    let now = acts::clock(&time);
    let near = eye.single().map(|eye| eye.translation()).ok();
    for (wander, mut drawn, at, tier) in &mut crowd {
        if let Ok(mut body) = bodies.get_mut(drawn.body) {
            let turned = Quat::from_rotation_y(wander.yaw + crate::actors::model::FACING);
            if body.rotation != turned {
                body.rotation = turned;
            }
        }
        let shadowed = near.is_some_and(|near| near.distance(at.translation) < SHADES);
        if shadowed != drawn.shadowed {
            drawn.shadowed = shadowed;
            if let Some(shade) = drawn.parts.last() {
                match shadowed {
                    true => commands
                        .entity(*shade)
                        .try_remove::<bevy::light::NotShadowCaster>(),
                    false => commands
                        .entity(*shade)
                        .try_insert(bevy::light::NotShadowCaster),
                };
            }
        }
        if tier.sim == Sim::Figure {
            let walking = wander.resting <= 0.0;
            acts::base(&mut drawn.doing, &baked, &kit, walking, now);
        }
        let Some(now_playing) = drawn.doing.playing else {
            continue;
        };
        let tag = baked.playing(
            now_playing.clip,
            now_playing.speed,
            now_playing.began,
            drawn.tint,
        );
        if tag.value == drawn.shown {
            continue;
        }
        drawn.shown = tag.value;
        for part in &drawn.parts {
            if let Ok(mut playing) = playing.get_mut(*part) {
                playing.value = tag.value;
            }
        }
    }
}

type Talker<'a> = (
    Entity,
    &'a Transform,
    &'a mut Wander,
    &'a mut Drawn,
    &'a Tier,
    &'a super::Seat,
);

/// Two of the drawn stood near one another are made to talk; one stood a
/// while calls one going by over to talk with.
pub(super) fn talks(
    time: Res<Time>,
    mut since: Local<f32>,
    baked: Option<Res<Baked>>,
    kit: Option<Res<Kit>>,
    spots: Res<super::citizens::Spots>,
    mut crowd: Query<Talker>,
) {
    *since += time.delta_secs();
    let (Some(baked), Some(kit)) = (baked, kit) else {
        return;
    };
    if *since < SORTED || !kit.talks() {
        return;
    }
    *since = 0.0;
    let now = acts::clock(&time);
    let stroll = WALK * STROLL;
    let mut stood = Vec::new();
    let mut going = Vec::new();
    for (entity, at, wander, drawn, tier, seat) in &crowd {
        if tier.sim != Sim::Drift || seat.bench.is_some() {
            continue;
        }
        let here = at.translation.xz();
        match drawn.doing.act {
            Act::Stand { .. } if open_to_talk(wander.resting, drawn.doing.calling) => {
                stood.push((entity, here, wander.resting, drawn.doing.calling))
            }
            Act::Walk if !drawn.doing.called => going.push((entity, here)),
            _ => {}
        }
    }
    // One whose other has gone, or been made a figure, says its last.
    let talking: Vec<(Entity, Entity)> = crowd
        .iter()
        .filter(|(.., tier, _)| tier.sim == Sim::Drift)
        .filter_map(|(one, _, _, drawn, ..)| Some((one, drawn.doing.talks_with()?)))
        .collect();
    for (one, with) in talking {
        let heard = crowd.get(with).is_ok_and(|(.., drawn, tier, _)| {
            tier.sim == Sim::Drift && drawn.doing.talks_with() == Some(one)
        });
        if !heard && let Ok((_, _, mut wander, ..)) = crowd.get_mut(one) {
            wander.resting = wander.resting.min(1.0);
        }
    }
    let mut taken = std::collections::HashSet::new();
    for (one, here, ..) in &stood {
        if taken.contains(one) || !own(*one).is_multiple_of(3) {
            continue;
        }
        let near = stood
            .iter()
            .filter(|(other, ..)| other != one)
            .filter(|(other, there, ..)| {
                let apart = here.distance(*there);
                !taken.contains(other) && apart > TALKS_APART * 0.6 && apart < TALKS_WITHIN
            })
            .min_by(|a, b| here.distance(a.1).total_cmp(&here.distance(b.1)));
        if let Some((other, there, ..)) = near {
            taken.extend([*one, *other]);
            if let Ok([a, b]) = crowd.get_many_mut([*one, *other]) {
                let (mut a, mut b) = (a, b);
                acts::pair(
                    &baked,
                    &kit,
                    now,
                    [
                        (*one, *here, &mut a.3.doing, &mut a.2),
                        (*other, *there, &mut b.3.doing, &mut b.2),
                    ],
                );
            }
        }
    }
    for (host, here, resting, calling) in stood {
        if calling || taken.contains(&host) || resting < 8.0 || !own(host).is_multiple_of(3) {
            continue;
        }
        let guest = going
            .iter()
            .filter(|(one, there)| !taken.contains(one) && here.distance(*there) < CALLS_FROM)
            .min_by(|a, b| here.distance(a.1).total_cmp(&here.distance(b.1)));
        let Some((guest, there)) = guest.copied() else {
            continue;
        };
        let meet = here + (there - here).normalize_or_zero() * TALKS_APART;
        let Ok([mut host_of, mut guest_of]) = crowd.get_many_mut([host, guest]) else {
            continue;
        };
        if guest_of.2.city && spots.floor(meet).is_none() {
            continue;
        }
        taken.extend([host, guest]);
        guest_of.2.goal = meet;
        guest_of.2.way.clear();
        guest_of.3.doing.called = true;
        host_of.3.doing.calling = true;
        host_of.2.resting = host_of.2.resting.max(waits(here.distance(there), stroll));
    }
}

type Passer<'a> = (
    Entity,
    &'a Transform,
    &'a Wander,
    &'a mut Drawn,
    &'a Tier,
    &'a super::Seat,
);

/// One of the drawn stood in the way of another walking at it steps aside,
/// away from the other's line.
pub(super) fn gives_way(
    time: Res<Time>,
    mut since: Local<f32>,
    baked: Option<Res<Baked>>,
    kit: Option<Res<Kit>>,
    nav: Res<super::nav::Nav>,
    spots: Res<super::citizens::Spots>,
    mut crowd: Query<Passer>,
) {
    *since += time.delta_secs();
    let (Some(baked), Some(kit)) = (baked, kit) else {
        return;
    };
    if *since < SORTED {
        return;
    }
    *since = 0.0;
    let now = acts::clock(&time);
    let mut going: std::collections::HashMap<IVec2, Vec<(Vec2, Vec2)>> = Default::default();
    let mut stood = Vec::new();
    for (entity, at, wander, drawn, tier, seat) in &crowd {
        if tier.sim != Sim::Drift || seat.bench.is_some() {
            continue;
        }
        let here = at.translation.xz();
        match drawn.doing.act {
            Act::Walk | Act::Start { .. } => going
                .entry(cell(here))
                .or_default()
                .push((here, wander.goal)),
            Act::Stand { .. } if !drawn.doing.calling => {
                stood.push((entity, here, wander.yaw, wander.city))
            }
            _ => {}
        }
    }
    for (entity, here, yaw, city) in stood {
        let home = cell(here);
        let near = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| home + IVec2::new(x, y)))
            .filter_map(|at| going.get(&at))
            .flatten();
        let asides = sidesteps(here, yaw, near.copied());
        let Ok((.., mut drawn, _, _)) = crowd.get_mut(entity) else {
            continue;
        };
        let room = |over: Vec2| super::stands(city, here + over, &nav, &spots);
        for left_of in asides {
            if acts::give_way(&mut drawn.doing, yaw, &baked, &kit, left_of, now, room) {
                break;
            }
        }
    }
}

/// The cell `at` is in, big enough that all `in_the_way` accepts lies within
/// the cells about it whatever way the walker goes.
fn cell(at: Vec2) -> IVec2 {
    (at / Vec2::new(GIVES_WAY_WITHIN, IN_THE_WAY).length())
        .floor()
        .as_ivec2()
}

/// Each way, by its left or not, one stood at `here` facing `yaw` could
/// sidestep out of the line of one of `near` walking from a place to a goal.
fn sidesteps(
    here: Vec2,
    yaw: f32,
    near: impl Iterator<Item = (Vec2, Vec2)>,
) -> impl Iterator<Item = bool> {
    near.filter_map(move |(there, goal)| in_the_way(here, there, goal))
        .filter_map(move |aside| sidestep_left(yaw, aside))
}

/// Whether one facing `yaw` steps `aside` by its left, if it is a sidestep
/// and not a step forward or back.
fn sidestep_left(yaw: f32, aside: Vec2) -> Option<bool> {
    let mine = Vec2::new(-yaw.cos(), yaw.sin()).dot(aside);
    (mine.abs() >= 0.5).then_some(mine > 0.0)
}

/// The way one stood at `here` is to step to be out of the line of one
/// walking from `there` to `goal`, if it is in its way and is not where
/// that one is going.
fn in_the_way(here: Vec2, there: Vec2, goal: Vec2) -> Option<Vec2> {
    let reach = goal.distance(there);
    let ahead = (goal - there).try_normalize()?;
    let left = -ahead.perp();
    let to = here - there;
    let (along, across) = (to.dot(ahead), to.dot(left));
    let bound_for = goal.distance(here) < TALKS_APART + 0.3;
    match along > 0.4
        && along < reach.min(GIVES_WAY_WITHIN)
        && across.abs() < IN_THE_WAY
        && !bound_for
    {
        true if across >= 0.0 => Some(left),
        true => Some(-left),
        false => None,
    }
}

/// Whether one stood, with that long yet to, is to be talked with. One that
/// has called another over is for as long as it stands.
fn open_to_talk(resting: f32, calling: bool) -> bool {
    calling || resting > STAYS
}

/// How long one waits for another it called from that far off.
fn waits(apart: f32, stroll: f32) -> f32 {
    apart / stroll + PATIENCE
}

/// One of the crowd that `tier` wants drifting goes to its goal over the
/// ground, through nothing and held by nothing.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn drift(
    time: Res<Time>,
    mut frame: Local<u32>,
    mut stamps: Local<Vec<f32>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut benches: ResMut<Benches>,
    spots: Res<super::citizens::Spots>,
    nav: Res<super::nav::Nav>,
    spot: Res<crate::craft::landing::LandingSpot>,
    baked: Option<Res<Baked>>,
    kit: Option<Res<Kit>>,
    mut crowd: Query<(
        &mut Transform,
        &mut Wander,
        &mut super::Seat,
        &Tier,
        Option<&mut Drawn>,
        Has<Settled>,
    )>,
) {
    *frame = frame.wrapping_add(1);
    let now = acts::clock(&time);
    if stamps.is_empty() {
        *stamps = vec![now; SELDOM as usize];
    }
    // The unseen go on by the time since their share of them last went, not
    // by this frame's times the frames between: frames are not all alike.
    let due = (SELDOM - *frame % SELDOM) % SELDOM;
    let gap = now - std::mem::replace(&mut stamps[due as usize], now);
    let eye = eye.single().map(|eye| eye.translation()).ok();
    for (mut at, mut wander, mut seat, tier, drawn, settled) in &mut crowd {
        if tier.sim != Sim::Drift {
            continue;
        }
        let unseen = eye.is_some_and(|eye| eye.distance(at.translation) > UNSEEN);
        if unseen && wander.seed % SELDOM != due {
            continue;
        }
        let dt = match unseen {
            true => gap,
            false => time.delta_secs(),
        };
        let mut drawn = drawn.filter(|_| baked.is_some() && kit.is_some());
        // A bench is a figure's to sit on, or a drawn body's the bake can sit.
        let sits = drawn.is_some() && kit.as_deref().is_some_and(Kit::sits);
        if seat.bench.is_some() && !sits {
            if settled && seat.sat > 0.0 {
                continue;
            }
            seat.sat = 0.0;
            seat.rising = 0.0;
            onward(&mut wander, &mut seat, &mut benches, &spots);
        }
        let away = spot.clearing.as_ref().and_then(|clearing| {
            let city = wander.city;
            super::scatter(at.translation.xz(), wander.seed, clearing, |to| {
                super::stands(city, to, &nav, &spots)
            })
        });
        if let Some(to) = away {
            super::flee(&mut wander, &mut seat, &mut benches, to);
        }
        let (city, y, spots) = (wander.city, at.translation.y, &*spots);
        // One of the city's is on its street's floor, not the island's ground.
        let floor = move |xz: Vec2| match city {
            true => spots.floor(xz).unwrap_or(y),
            false => height(xz.x, xz.y),
        };
        if let (Some(drawn), Some(baked), Some(kit)) =
            (drawn.as_deref_mut(), baked.as_deref(), kit.as_deref())
        {
            let about = About {
                baked,
                kit,
                now,
                dt,
                stroll: WALK * STROLL,
                run: RUN,
                away,
                bench: seat.bench.map(|n| benches.0[n]),
            };
            let asks = acts::go(
                &mut drawn.doing,
                &mut at,
                &mut wander,
                &mut seat,
                &about,
                floor,
            );
            match asks {
                Asks::Arrived { called: true } if seat.bench.is_none() => {
                    onward_afoot(&mut wander, &mut seat, &mut benches, spots)
                }
                Asks::Arrived { .. } if seat.bench.is_none() => {
                    onward(&mut wander, &mut seat, &mut benches, spots)
                }
                Asks::Risen => onward(&mut wander, &mut seat, &mut benches, spots),
                _ => {}
            }
            continue;
        }
        if wander.resting > 0.0 {
            wander.resting -= dt;
            continue;
        }
        let to = wander.goal - at.translation.xz();
        let off = to.length();
        if off < 0.5 {
            wander.resting = 1.0 + (wander.seed % 5) as f32;
            onward(&mut wander, &mut seat, &mut benches, spots);
            continue;
        }
        let way = to / off;
        let xz = at.translation.xz()
            + way
                * (match away {
                    Some(_) => RUN,
                    None => WALK * STROLL,
                } * dt)
                    .min(off);
        wander.yaw = yaw_of(way);
        at.translation = Vec3::new(xz.x, floor(xz), xz.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    #[test]
    fn one_stood_in_a_walkers_way_steps_off_its_line() {
        let far = Vec2::new(0.0, -100.0);
        let coming = Vec2::new(0.0, 2.0);
        assert_eq!(
            in_the_way(Vec2::new(-0.1, 0.5), coming, far),
            Some(Vec2::NEG_X)
        );
        assert_eq!(in_the_way(Vec2::new(0.2, 0.5), coming, far), Some(Vec2::X));
        assert_eq!(in_the_way(Vec2::new(0.0, 3.0), coming, far), None, "behind");
        assert_eq!(in_the_way(Vec2::new(1.0, 0.5), coming, far), None, "clear");
        assert_eq!(
            in_the_way(Vec2::new(0.0, -2.0), coming, far),
            None,
            "too far"
        );
        let meet = Vec2::new(0.0, 0.0);
        assert_eq!(
            in_the_way(Vec2::new(0.0, 0.5), coming, meet),
            None,
            "its goal"
        );
    }

    #[test]
    fn a_walker_turned_toward_its_goal_is_judged_by_where_it_goes() {
        let walker = Vec2::ZERO;
        assert_eq!(
            in_the_way(Vec2::new(1.5, 0.0), walker, Vec2::new(10.0, 0.0)),
            Some(Vec2::new(0.0, -1.0)),
            "on its way, whatever way it faces yet"
        );
        assert_eq!(in_the_way(Vec2::new(1.5, 0.0), walker, walker), None);
    }

    #[test]
    fn one_past_where_a_walker_stops_is_not_in_its_way() {
        assert_eq!(
            in_the_way(Vec2::new(0.0, -2.4), Vec2::ZERO, Vec2::new(0.0, -0.7)),
            None
        );
    }

    #[test]
    fn a_walker_going_slantwise_is_in_a_cell_beside_one_in_its_way() {
        let (walker, goal, stood) = (
            Vec2::new(2.49, 0.0),
            Vec2::new(12.34, 1.73),
            Vec2::new(5.01, 0.0),
        );
        assert!(in_the_way(stood, walker, goal).is_some());
        let apart = (cell(stood) - cell(walker)).abs();
        assert!(apart.max_element() <= 1, "{apart}");
    }

    #[test]
    fn one_stood_steps_aside_only_across_its_own_facing() {
        assert_eq!(sidestep_left(0.0, Vec2::NEG_X), Some(true));
        assert_eq!(sidestep_left(0.0, Vec2::X), Some(false));
        assert_eq!(sidestep_left(0.0, Vec2::Y), None, "a step back");
        let near = [
            (Vec2::new(-2.0, 0.0), Vec2::new(10.0, 0.0)),
            (Vec2::new(0.0, 2.0), Vec2::new(0.0, -10.0)),
        ];
        assert_eq!(
            sidesteps(Vec2::ZERO, 0.0, near.into_iter()).collect::<Vec<_>>(),
            [true],
            "past a walker it cannot sidestep, to one it can"
        );
    }

    fn one(world: &mut World, x: f32) -> Entity {
        world
            .spawn((
                Transform::from_xyz(x, 0.0, 0.0),
                Wander {
                    seed: 0,
                    goal: Vec2::ZERO,
                    yaw: 0.0,
                    way: Vec::new(),
                    resting: 0.0,
                    stuck: 0.0,
                    city: false,
                },
            ))
            .id()
    }

    fn sorted(world: &mut World) {
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(SORTED));
        world.run_system_once(tier).unwrap();
    }

    fn tier_of(world: &World, one: Entity) -> Tier {
        *world.get::<Tier>(one).unwrap()
    }

    #[test]
    fn the_nearest_are_made_figures_a_few_a_sorting() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.spawn((super::super::Player, Transform::default()));
        let near: Vec<Entity> = (0..5).map(|n| one(&mut world, 2.0 + n as f32)).collect();
        sorted(&mut world);
        let figures = |world: &World| {
            near.iter()
                .filter(|one| tier_of(world, **one).sim == Sim::Figure)
                .count()
        };
        assert_eq!(figures(&world), MADE_AT_ONCE);
        sorted(&mut world);
        assert_eq!(figures(&world), near.len());
    }

    #[test]
    fn one_who_called_another_over_is_still_there_to_talk_as_they_come() {
        let stroll = WALK * STROLL;
        for apart in [TALKS_WITHIN, CALLS_FROM] {
            let walk = apart / stroll;
            let left = waits(apart, stroll) - walk;
            assert!(open_to_talk(left - 4.0, false), "slowed, stopped, turned");
        }
        assert!(open_to_talk(0.5, true), "it waits for the one it called");
        assert!(!open_to_talk(0.5, false));
    }

    /// Coming in as fast as a ship does, over a street full of them.
    #[test]
    fn no_one_is_still_to_be_drawn_within_sight() {
        const FRAME: f32 = 1.0 / 60.0;
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(Baked::bare())
            .add_systems(Update, tier);
        let player = app
            .world_mut()
            .spawn((super::super::Player, Transform::from_xyz(-600.0, 0.0, 0.0)))
            .id();
        for n in 0..200 {
            one(app.world_mut(), n as f32);
        }
        for _ in 0..600 {
            let here = {
                let mut at = app.world_mut().get_mut::<Transform>(player).unwrap();
                at.translation.x += 100.0 * FRAME;
                at.translation
            };
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(FRAME));
            app.update();
            let mut crowd = app.world_mut().query::<(&Transform, &Tier)>();
            for (at, tier) in crowd.iter(app.world()) {
                let off = at.translation.distance(here);
                assert!(
                    tier.look != Look::Unseen || off > FADES.end,
                    "one {off} m off is not drawn"
                );
            }
        }
    }

    #[test]
    fn one_unmade_is_wanted_baked_at_once() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.spawn((super::super::Player, Transform::default()));
        let going = one(&mut world, 3.0);
        sorted(&mut world);
        assert_eq!(tier_of(&world, going).look, Look::Figure);
        world.get_mut::<Transform>(going).unwrap().translation.x = NEAR + NEAR_MARGIN + 5.0;
        sorted(&mut world);
        assert_eq!(
            tier_of(&world, going),
            Tier {
                sim: Sim::Drift,
                look: Look::Baked,
            }
        );
    }
}
