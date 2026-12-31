//! Gates that move the player between two distant points in the world.
//!
//! The strip (Resurrected RPG, 17 frames of 192x112) is shut 0-3, opening 4-5,
//! and a looping swirl 6-16; each part is held at its own speed.

use std::collections::HashMap;
use std::time::Duration;

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::duty::station;
use crate::actor::minion::{HEEL, Minion};
use crate::actor::party::Party;
use crate::actor::player::{Player, Velocity};
use crate::scenery::flora::sort_z_at;
use crate::scenery::harvest::{Asked, Deed, Focus, Requested};
use crate::world::chunk::TILE_SIZE;
use crate::world::terrain::{ground_tone, hash};

pub(crate) const SHEET: &str = "resurrected/portal.png";
pub(crate) const FRAME: UVec2 = UVec2::new(192, 112);
pub(crate) const FRAMES: u32 = 17;

/// The swirl loops on itself and never replays the opening.
pub(crate) const OPENING_FIRST: usize = 4;
pub(crate) const SWIRL_FIRST: usize = 6;

/// Seconds per frame. At 0.1s the swirl read as a spinning fan.
const SHUT_HOLD: f32 = 0.35;
const OPENING_HOLD: f32 = 0.07;
const SWIRL_HOLD: f32 = 0.22;

/// Far-side opacity out of 255, keyed on frame so opening and closing share it.
fn peek_in(frame: usize) -> u8 {
    if frame < OPENING_FIRST {
        return 0;
    }
    let through = (frame - OPENING_FIRST + 1) as f32 / (SWIRL_FIRST - OPENING_FIRST) as f32;
    (PEEK_IN as f32 * through.min(1.0)) as u8
}

/// Keyed on frame, not phase, so the gate shuts at the speed it opened.
pub(crate) fn hold(frame: usize) -> f32 {
    match frame {
        _ if frame >= SWIRL_FIRST => SWIRL_HOLD,
        _ if frame >= OPENING_FIRST => OPENING_HOLD,
        _ => SHUT_HOLD,
    }
}

/// North of the origin so the player spawns facing it; the tests walk into this one.
#[cfg(test)]
const STANDS: Vec2 = POSTS[0].stands;

/// The canvas pixel the sprite is anchored at: the middle of the ground the
/// mound covers rather than of the frame, because the rock is drawn in perspective.
const GROUND: Vec2 = Vec2::new(96.0, 96.0);

/// The hole inside the ring, measured off the strip: canvas x 70-121, y 21-73,
/// radius 25.5 about (95.5, 47), as an offset from [`GROUND`].
const DISC: Vec2 = Vec2::new(-0.5, 49.0);
const DISC_RADIUS: f32 = 25.5;

/// Its own entity so travel can query ways through without knowing about gates.
#[derive(Component, Clone, Copy)]
pub struct Mouth {
    #[allow(dead_code, reason = "the way through is measured before it is used")]
    pub radius: f32,
}

/// Contact shade that seats the gate in the grass. Only the fringe past the rock
/// shows; kept faint, or the gate reads as floating over a puddle.
struct Shade {
    at: Vec2,
    half: Vec2,
    /// Out of 255, before the falloff.
    ink: u8,
}

const SHADES: [Shade; 2] = [
    // The mound in the earth; wider than the rock (canvas x 16-176, rows 50-110)
    // so the fringe shows.
    Shade {
        at: Vec2::new(2.0, 14.0),
        half: Vec2::new(94.0, 38.0),
        ink: 28,
    },
    // The ring's shade on the top stair in front of it.
    Shade {
        at: Vec2::new(4.0, 19.0),
        half: Vec2::new(32.0, 10.0),
        ink: 34,
    },
];

/// One falloff image stretched per pool; [`Shade::ink`] alone sets darkness.
#[derive(Resource)]
struct ShadeArt(Handle<Image>);

const SHADE_ART: u32 = 64;

/// World-unit offset and alpha of a flat black copy of the gate, thrown away
/// from the light to put a dark lip on shadowed edges. A full cast shadow would
/// need the gpu shear `actor::shadow` uses, and reads as a hole at this size.
const CAST: Vec2 = Vec2::new(2.0, -2.0);
const CAST_INK: u8 = 44;

#[derive(Component)]
struct Cast;

/// Must stay within one flora row (0.001) below the gate, or the shade sorts in
/// front of plants the gate sorts behind.
const SHADE_Z: f32 = -0.0003;

/// Above the pools, under the gate.
const CAST_Z: f32 = -0.0002;

/// The destination is a position because the world is one continuous chunk field.
#[derive(Component, Clone, Copy)]
pub struct Gate {
    /// World units.
    pub goes_to: Vec2,
    pub named: &'static str,
    /// Height of the ring's top above the foot, where the selection marker hangs.
    pub top: f32,
}

impl Gate {
    pub fn name(self) -> &'static str {
        self.named
    }

    /// Distance from the cursor to the edge of the hole ([`DISC`]). The rock is
    /// deliberately excluded: pointing at the stones beside a gate picks the stones.
    pub fn pointer_off(self, foot: Vec2, pointer: Vec2) -> f32 {
        (pointer - (foot + DISC)).length() - DISC_RADIUS
    }

    /// Small: the hole is already sixty pixels across.
    pub fn slack(self) -> f32 {
        4.0
    }

    pub fn reach(self) -> f32 {
        GATE_REACH
    }
}

/// The gates themselves are `rareicon_world`'s: stepping through one is a
/// claim the server rules on, so where they stand and where they lead cannot
/// be a table this end keeps to itself.
use rareicon_world::gates::{POSTS, Post, goes_to, leads_to};

/// Wider than [`GATE_REACH`] so the gate is already open by the time it can be used.
const WAKE: f32 = 150.0;

/// From the gate's foot; the top stair is about 25 away.
pub const GATE_REACH: f32 = 48.0;

/// The destination's ground drawn in the hole from the pure `ground_tone`, so no
/// far chunk needs streaming. Entities there are not loaded and do not show.
#[derive(Component)]
struct Peek;

/// Texels across, and world units per texel: about five tiles in the hole. Much
/// finer is not recognisable as a place; much coarser averages to a flat colour.
const PEEK: u32 = 52;
const PEEK_SCALE: f32 = 1.5;

/// Out of 255; below full so the art's swirl still reads over the ground.
const PEEK_IN: u8 = 165;

const PEEK_Z: f32 = 0.0001;

#[derive(Component)]
pub struct Portal;

/// Closing plays the opening backwards rather than cutting to shut.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Shut,
    Opening,
    Turning,
    Closing,
}

#[derive(Component)]
struct Swirl {
    timer: Timer,
    frame: usize,
    phase: Phase,
}

/// Hysteresis: an open gate stays open out to 1.15x [`WAKE`], so a player on the
/// threshold does not make it flutter.
fn wanted(phase: Phase, away: f32) -> Phase {
    let woken = match phase {
        Phase::Opening | Phase::Turning => away <= WAKE * 1.15,
        Phase::Shut | Phase::Closing => away <= WAKE,
    };
    match (woken, phase) {
        (true, Phase::Shut | Phase::Closing) => Phase::Opening,
        (false, Phase::Opening | Phase::Turning) => Phase::Closing,
        (_, held) => held,
    }
}

fn step(phase: Phase, frame: usize) -> (Phase, usize) {
    match phase {
        Phase::Shut => (Phase::Shut, 0),
        Phase::Opening if frame + 1 >= SWIRL_FIRST => (Phase::Turning, SWIRL_FIRST),
        Phase::Opening => (Phase::Opening, frame + 1),
        Phase::Turning if frame + 1 >= FRAMES as usize => (Phase::Turning, SWIRL_FIRST),
        Phase::Turning => (Phase::Turning, frame + 1),
        // Closing skips the swirl and runs the opening backwards.
        Phase::Closing if frame >= SWIRL_FIRST => (Phase::Closing, SWIRL_FIRST - 1),
        Phase::Closing if frame == 0 => (Phase::Shut, 0),
        Phase::Closing => (Phase::Closing, frame - 1),
    }
}

pub struct PortalPlugin;

impl Plugin for PortalPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Travelled>()
            .init_resource::<Peeking>()
            .add_systems(Startup, (build_shade, spawn_portals).chain())
            .add_systems(Update, land_peeks)
            .add_systems(
                Update,
                (stir_gates, swirl, note_travel)
                    .chain()
                    .after(Asked)
                    .in_set(GameSet::Simulate),
            )
            // Online the gate is the server's to open: it owns where a body
            // is, so a step taken here would be overwritten by the next
            // position that arrives. The client asks, `rareicon-server`'s
            // `deeds` answers, and the landing comes back as a position like
            // any other.
            .add_systems(
                Update,
                step_through
                    .after(Asked)
                    .after(swirl)
                    .before(note_travel)
                    .in_set(GameSet::Simulate)
                    .run_if(not(resource_exists::<crate::net::Online>)),
            );
    }
}

/// Squared falloff as in `actor::shadow`; linear reads as a spotlight.
fn build_shade(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let middle = Vec2::splat(SHADE_ART as f32) / 2.0;
    let mut data = Vec::with_capacity((SHADE_ART * SHADE_ART * 4) as usize);
    for y in 0..SHADE_ART {
        for x in 0..SHADE_ART {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let away = ((at - middle) / middle).length();
            let depth = (1.0 - away * away).clamp(0.0, 1.0) * u8::MAX as f32;
            data.extend_from_slice(&[0, 0, 0, depth as u8]);
        }
    }

    let image = Image::new(
        Extent3d {
            width: SHADE_ART,
            height: SHADE_ART,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    commands.insert_resource(ShadeArt(images.add(image)));
}

fn shade(art: &ShadeArt, pool: &Shade) -> impl Bundle {
    (
        Sprite {
            image: art.0.clone(),
            color: Color::srgba_u8(255, 255, 255, pool.ink),
            custom_size: Some(pool.half * 2.0),
            ..default()
        },
        Transform::from_translation(pool.at.extend(SHADE_Z)),
    )
}

fn spawn_portals(
    mut commands: Commands,
    art: Res<ShadeArt>,
    assets: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut peeking: ResMut<Peeking>,
) {
    let layout = layouts.add(TextureAtlasLayout::from_grid(FRAME, FRAMES, 1, None, None));
    let strip: Handle<Image> = assets.load(SHEET);

    for (which, post) in POSTS.iter().enumerate() {
        let landing = goes_to(which);
        spawn_gate(
            &mut commands,
            &art,
            strip.clone(),
            layout.clone(),
            post,
            Gate {
                goes_to: landing,
                named: leads_to(which),
                top: DISC.y + DISC_RADIUS,
            },
            peek_at(landing, &images, &mut peeking),
        );
    }
}

/// The peeks a worker is painting, and the image each is to be put in: one
/// gate's took tens of milliseconds of ground asked after, at startup, on the
/// frame.
#[derive(Resource, Default)]
struct Peeking(Vec<(Handle<Image>, bevy_tasker::SpawnedTask<Vec<u8>>)>);

fn land_peeks(mut peeking: ResMut<Peeking>, mut images: ResMut<Assets<Image>>) {
    if peeking.0.is_empty() {
        return;
    }
    peeking.0.retain_mut(|(handle, task)| {
        let Some(data) = bevy::tasks::block_on(bevy::tasks::poll_once(task)) else {
            return true;
        };
        let _ = images.insert(
            handle.id(),
            Image::new(
                Extent3d {
                    width: PEEK,
                    height: PEEK,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                data,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            ),
        );
        false
    });
}

fn spawn_gate(
    commands: &mut Commands,
    art: &ShadeArt,
    strip: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    post: &Post,
    gate: Gate,
    peek: Handle<Image>,
) {
    let stands = post.stands;

    commands
        .spawn((
            Portal,
            gate,
            Swirl {
                timer: Timer::from_seconds(hold(0), TimerMode::Repeating),
                frame: 0,
                phase: Phase::Shut,
            },
            Sprite {
                image: strip.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: layout.clone(),
                    index: 0,
                }),
                ..default()
            },
            anchor_at_ground(),
            // Depth-sorted like flora, so the player passes in front of and behind it.
            Transform::from_translation(stands.extend(sort_z_at(stands.y))),
            Visibility::default(),
            InheritedVisibility::default(),
        ))
        .with_children(|gate| {
            for pool in &SHADES {
                gate.spawn(shade(art, pool));
            }
            gate.spawn((
                Cast,
                Sprite {
                    image: strip,
                    texture_atlas: Some(TextureAtlas { layout, index: 0 }),
                    color: Color::srgba_u8(0, 0, 0, CAST_INK),
                    ..default()
                },
                anchor_at_ground(),
                Transform::from_translation(CAST.extend(CAST_Z)),
            ));
            gate.spawn((
                Mouth {
                    radius: DISC_RADIUS,
                },
                Transform::from_translation(DISC.extend(0.0)),
            ));
            gate.spawn((
                Peek,
                Sprite {
                    image: peek,
                    color: Color::srgba_u8(255, 255, 255, 0),
                    custom_size: Some(Vec2::splat(DISC_RADIUS * 2.0)),
                    ..default()
                },
                Transform::from_translation(DISC.extend(PEEK_Z)),
            ));
        });
}

/// `ground_tone` is per tile (ten texels here), so tones are blended between tile
/// middles and dithered, or the hole shows a grid of squares. The rim fades out.
fn peek_at(destination: Vec2, images: &Assets<Image>, peeking: &mut Peeking) -> Handle<Image> {
    let handle = images.reserve_handle();
    let task = bevy_tasker::spawn(async move { paint_peek(destination) });
    peeking.0.push((handle.clone(), task));
    handle
}

fn paint_peek(destination: Vec2) -> Vec<u8> {
    let middle = PEEK as f32 / 2.0;
    let mut data = Vec::with_capacity((PEEK * PEEK * 4) as usize);
    for y in 0..PEEK {
        for x in 0..PEEK {
            // Canvas runs down and the world runs up.
            let off = Vec2::new(x as f32 + 0.5 - middle, middle - (y as f32 + 0.5));
            let at = destination + off * PEEK_SCALE;

            let tone = ground_blend(at);
            // Dither: two close tones still band across fifty texels.
            let grain = (hash(IVec2::new(x as i32, y as i32)) % (PEEK_GRAIN * 2 + 1)) as f32
                - PEEK_GRAIN as f32;

            // Vignette, so it reads as seen through a hole rather than a coin on the gate.
            let away = off.length() / middle;
            let lit = 1.0 - PEEK_VIGNETTE * away * away;

            let shade = |channel: f32| ((channel * lit + grain).clamp(0.0, 255.0)) as u8;
            let edge = ((1.0 - away) / PEEK_FEATHER).clamp(0.0, 1.0);
            data.extend_from_slice(&[
                shade(tone.x),
                shade(tone.y),
                shade(tone.z),
                (edge * 255.0) as u8,
            ]);
        }
    }
    data
}

/// Bilinear between tile middles, so a tile's middle gets its own tone exactly.
fn ground_blend(at: Vec2) -> Vec3 {
    // In tile-middle space: whole numbers land on the middles themselves.
    let across = at / TILE_SIZE as f32 - Vec2::splat(0.5);
    let corner = across.floor();
    let frac = across - corner;
    let corner = corner.as_ivec2();

    let tone = |offset: IVec2| {
        let [r, g, b] = ground_tone(corner + offset);
        Vec3::new(r as f32, g as f32, b as f32)
    };

    let low = tone(IVec2::ZERO).lerp(tone(IVec2::X), frac.x);
    let high = tone(IVec2::Y).lerp(tone(IVec2::new(1, 1)), frac.x);
    low.lerp(high, frac.y)
}

/// How far the grain moves a channel, either way.
const PEEK_GRAIN: u32 = 4;

/// How much of the brightness the rim of the glimpse loses.
const PEEK_VIGNETTE: f32 = 0.45;

/// How much of the glimpse's radius is spent fading out at the rim.
const PEEK_FEATHER: f32 = 0.12;

fn stir_gates(
    player: Query<&Transform, With<Player>>,
    mut gates: Query<(&GlobalTransform, &mut Swirl), With<Portal>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let standing = player.translation.truncate();

    for (at, mut swirl) in &mut gates {
        let away = at.translation().truncate().distance(standing);
        let next = wanted(swirl.phase, away);
        if next != swirl.phase {
            swirl.phase = next;
            // Reset now, or the gate waits out the current frame before reacting.
            swirl.timer.reset();
        }
    }
}

/// A message so other systems (sound, server) can react, or later veto travel.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Travelled {
    pub at: Vec2,
    pub named: &'static str,
}

/// Also carries the camera, clears the selection and stops the player, since each
/// assumes nobody moves further in a frame than they can walk. Chunk streaming is
/// not handled: the jump rebuilds the field in one frame, a visible hitch.
fn step_through(
    mut asked: MessageReader<Requested>,
    mut focus: ResMut<Focus>,
    party: Res<Party>,
    gates: Query<(&Gate, &Swirl)>,
    player: Query<Entity, With<Player>>,
    minions: Query<(Entity, &Minion)>,
    mut bodies: Query<&mut Transform>,
    mut velocities: Query<&mut Velocity>,
    mut went: MessageWriter<Travelled>,
) {
    // Through `Requested`, never a raw key: a hard-coded `E` once collided with
    // [`Action::Rage`].
    let Some(found) = asked
        .read()
        .find_map(|asked| (asked.deed == Deed::Enter).then_some(asked.found))
    else {
        return;
    };
    if !found.in_reach {
        return;
    }
    let Ok((gate, swirl)) = gates.get(found.entity) else {
        return;
    };
    // Distance cannot reach a shut gate today, but open is the real condition.
    if matches!(swirl.phase, Phase::Shut | Phase::Closing) {
        return;
    }
    let Ok(driven) = player.single() else {
        return;
    };

    carry(
        driven,
        gate.goes_to,
        &party,
        &minions,
        &mut bodies,
        &mut velocities,
    );
    focus.0 = None;

    went.write(Travelled {
        at: gate.goes_to,
        named: gate.named,
    });
}

/// Puts the traveller down at `landing` and its line around it.
///
/// Everything that was following walks to where the leader is, so a gate that
/// moved only the leader left the party and its minions to walk the distance
/// on foot -- across water and through everything between, for minutes, since
/// nothing about following knows a gate exists. They arrive in formation, the
/// same places `duty::march` would have held them in.
pub(crate) fn carry(
    driven: Entity,
    landing: Vec2,
    party: &Party,
    minions: &Query<(Entity, &Minion)>,
    bodies: &mut Query<&mut Transform>,
    velocities: &mut Query<&mut Velocity>,
) {
    let mut slot = 0;
    let mut travelled = HashMap::new();
    for member in std::iter::once(driven).chain(
        party
            .members()
            .iter()
            .map(|member| member.who)
            .filter(|who| *who != driven),
    ) {
        let place = station(landing, slot);
        if let Ok(mut at) = bodies.get_mut(member) {
            at.translation.x = place.x;
            at.translation.y = place.y;
            travelled.insert(member, place);
            slot += 1;
        }
        // Stopped as well as moved: a body still carrying the velocity it
        // arrived with walks out of the gate it just came through.
        if let Ok(mut velocity) = velocities.get_mut(member) {
            velocity.0 = Vec2::ZERO;
        }
    }

    // A minion is nobody's party member and would be left behind by the loop
    // above, which is the half of this that was missing offline as well.
    for (who, minion) in minions.iter() {
        let Some(owner) = travelled.get(&minion.owner) else {
            continue;
        };
        if let Ok(mut at) = bodies.get_mut(who) {
            at.translation.x = owner.x;
            at.translation.y = owner.y - HEEL;
        }
    }
}

/// Gives the message a reader, so a silent break gets noticed.
fn note_travel(mut went: MessageReader<Travelled>) {
    for travel in went.read() {
        info!("stepped through to {} at {}", travel.named, travel.at);
    }
}

/// Also keeps the cast copy's frame and the far side's opacity in step.
fn swirl(
    time: Res<Time>,
    mut portal: Query<(&mut Swirl, &mut Sprite, &Children), With<Portal>>,
    mut cast: Query<&mut Sprite, (With<Cast>, Without<Portal>)>,
    mut peeks: Query<&mut Sprite, (With<Peek>, Without<Portal>, Without<Cast>)>,
) {
    for (mut swirl, mut sprite, children) in &mut portal {
        if swirl.phase == Phase::Shut && swirl.frame == 0 {
            continue;
        }
        if !swirl.timer.tick(time.delta()).just_finished() {
            continue;
        }
        let (phase, frame) = step(swirl.phase, swirl.frame);
        swirl.phase = phase;
        swirl.frame = frame;
        // Parts of the strip run at different speeds.
        swirl
            .timer
            .set_duration(Duration::from_secs_f32(hold(frame)));
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = frame;
        }
        for child in children.iter() {
            if let Ok(mut shadow) = cast.get_mut(child)
                && let Some(atlas) = shadow.texture_atlas.as_mut()
            {
                atlas.index = frame;
            }
            if let Ok(mut peek) = peeks.get_mut(child) {
                peek.color = Color::srgba_u8(255, 255, 255, peek_in(frame));
            }
        }
    }
}

pub(crate) fn anchor_at_ground() -> Anchor {
    let at = GROUND / FRAME.as_vec2();
    // Anchors run from -0.5 to 0.5 with y up, and the canvas runs down.
    Anchor(Vec2::new(at.x - 0.5, 0.5 - at.y))
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use rareicon_world::gates::ARRIVE;

    use super::*;
    use crate::actor::minion::heeling;
    use crate::actor::solid::{Blocking, FEET, depth, push_out};
    use rareicon_world::gates::MOUND;

    /// A gate that moved only the traveller left the party and its minions to
    /// walk between the posts on foot, through everything in between, because
    /// nothing about following knows a gate exists.
    #[test]
    fn the_party_and_its_minions_come_through_too() {
        let mut world = World::new();
        let landing = Vec2::new(900.0, -200.0);
        let driven = world
            .spawn((Player, Transform::default(), Velocity(Vec2::X)))
            .id();
        let follower = world.spawn(Transform::default()).id();
        let risen = world.spawn((heeling(driven), Transform::default())).id();
        // Somebody else's minion, which has no business being moved.
        let stranger = world.spawn(Transform::default()).id();
        let theirs = world.spawn((heeling(stranger), Transform::default())).id();

        world.init_resource::<Party>();
        world
            .run_system_once(move |mut commands: Commands, mut party: ResMut<Party>| {
                party.enlist(&mut commands, driven, "the traveller");
                party.enlist(&mut commands, follower, "the follower");
            })
            .expect("the party formed");

        world
            .run_system_once(
                move |party: Res<Party>,
                      minions: Query<(Entity, &Minion)>,
                      mut bodies: Query<&mut Transform>,
                      mut velocities: Query<&mut Velocity>| {
                    carry(
                        driven,
                        landing,
                        &party,
                        &minions,
                        &mut bodies,
                        &mut velocities,
                    );
                },
            )
            .expect("the carry ran");

        let at = |who| world.get::<Transform>(who).unwrap().translation.truncate();
        assert_eq!(at(driven), landing);
        assert_eq!(
            at(follower),
            station(landing, 1),
            "the companion was left behind"
        );
        assert_eq!(
            at(risen),
            landing - Vec2::new(0.0, HEEL),
            "the minion was left behind"
        );
        assert_eq!(
            at(theirs),
            Vec2::ZERO,
            "somebody else's minion was dragged through"
        );
        assert_eq!(
            world.get::<Velocity>(driven).unwrap().0,
            Vec2::ZERO,
            "it walked out of the gate it arrived in"
        );
    }

    use rareicon_world::gates::MOUTH;

    const MOUTH_AT: Vec2 = MOUND[MOUTH].at;

    /// Mirrors a frame of [`crate::actor::solid`] over the footprint.
    fn resolved(standing: Vec2) -> Vec2 {
        let mut at = standing;
        for _ in 0..8 {
            let mut worst: Option<(Vec2, f32)> = None;
            for piece in &MOUND {
                let here = STANDS + piece.at;
                let blocking = Blocking { half: piece.half };
                let Some(deep) = depth(blocking, at - here, FEET) else {
                    continue;
                };
                if worst.is_none_or(|(_, worse)| deep < worse) {
                    worst = Some((here + push_out(blocking, at - here, FEET), deep));
                }
            }
            match worst {
                Some((out, _)) => at = out,
                None => break,
            }
        }
        at
    }

    /// Walked rather than placed: overlapping pieces push a deep point two ways at once.
    fn walked_in_from(from: Vec2) -> Vec2 {
        walked_toward(from, STANDS)
    }

    /// Steered toward the target every frame, like a held key; stops on arrival.
    fn walked_toward(from: Vec2, target: Vec2) -> Vec2 {
        let mut at = from;
        for _ in 0..200 {
            let left = target - at;
            if left.length() <= 2.0 {
                break;
            }
            at = resolved(at + left.normalize() * 2.0);
        }
        at
    }

    /// Feet included.
    fn inside(at: Vec2, piece: &rareicon_world::gates::Footing) -> bool {
        let half = piece.half + Vec2::splat(FEET);
        ((at - (STANDS + piece.at)) / half).length() < 1.0 - 1e-3
    }

    fn run(mut phase: Phase, mut frame: usize, away: f32, ticks: usize) -> Vec<(Phase, usize)> {
        let mut shown = Vec::with_capacity(ticks);
        for _ in 0..ticks {
            phase = wanted(phase, away);
            let next = step(phase, frame);
            phase = next.0;
            frame = next.1;
            shown.push((phase, frame));
        }
        shown
    }

    #[test]
    fn a_gate_opens_when_somebody_comes_and_shuts_behind_them() {
        let approaching = run(Phase::Shut, 0, 40.0, 32);
        assert!(
            approaching.iter().any(|(_, frame)| *frame == SWIRL_FIRST),
            "the gate never finished opening"
        );
        assert_eq!(
            approaching.last().map(|(phase, _)| *phase),
            Some(Phase::Turning),
            "the gate did not settle into the swirl"
        );

        let leaving = run(Phase::Turning, 9, 400.0, 32);
        let frames: Vec<usize> = leaving.iter().map(|(_, frame)| *frame).collect();
        for frame in (0..SWIRL_FIRST).rev() {
            assert!(frames.contains(&frame), "closing skipped frame {frame}");
        }
        assert_eq!(
            leaving.last().map(|(phase, _)| *phase),
            Some(Phase::Shut),
            "the gate never finished closing"
        );

        let closing: Vec<usize> = frames
            .iter()
            .copied()
            .skip_while(|frame| *frame >= SWIRL_FIRST)
            .collect();
        for pair in closing.windows(2) {
            assert!(pair[1] <= pair[0], "closing went forwards: {closing:?}");
        }
    }

    #[test]
    fn a_gate_does_not_flutter_on_the_threshold() {
        let held = run(Phase::Turning, SWIRL_FIRST, WAKE * 1.05, 40);
        assert!(
            held.iter().all(|(phase, _)| *phase == Phase::Turning),
            "a gate on the threshold closed while the player stood still"
        );

        let shut = run(Phase::Shut, 0, WAKE * 1.05, 8);
        assert!(
            shut.iter().all(|(phase, _)| *phase == Phase::Shut),
            "a shut gate woke for a player past the waking distance"
        );
    }

    #[test]
    fn the_swirl_is_the_tail_of_the_strip() {
        assert_eq!(step(Phase::Turning, FRAMES as usize - 1).1, SWIRL_FIRST);
        assert!(SWIRL_FIRST < FRAMES as usize);
    }

    #[test]
    fn you_cannot_walk_back_through_it() {
        for step in 0..48 {
            let turn = step as f32 / 48.0 * std::f32::consts::TAU;
            let from = STANDS + Vec2::new(turn.cos(), turn.sin()) * 220.0;
            let ended = walked_in_from(from);
            for (which, piece) in MOUND.iter().enumerate() {
                assert!(
                    !inside(ended, piece),
                    "in from {turn:.2} rad ended at {ended}, inside piece {which}"
                );
            }
        }
    }

    #[test]
    fn the_stairs_are_walkable_up_to_the_gate() {
        // A footprint that seals the front would pass every other test here.
        let climbed = walked_toward(STANDS - Vec2::new(0.0, 220.0), STANDS + MOUTH_AT);
        assert!(
            climbed.x.abs() < 1.0,
            "the climb wandered off the stairs to {climbed}"
        );

        assert!(
            climbed.y > STANDS.y,
            "the player got no further than {climbed}, short of the landing"
        );

        let short = (STANDS.y + MOUTH_AT.y) - climbed.y;
        assert!(
            short < MOUND[MOUTH].half.y + FEET + 1.0,
            "the player stopped {short} from the mouth"
        );
    }

    #[test]
    fn the_gate_itself_is_shut() {
        for step in -6..=6 {
            let from = STANDS + Vec2::new(step as f32 * 6.0, -60.0);
            let ended = walked_toward(from, STANDS + MOUTH_AT + Vec2::new(0.0, 20.0));
            assert!(
                ended.y < STANDS.y + MOUTH_AT.y,
                "from {from} the player reached {ended}, past the mouth"
            );
        }
    }

    #[test]
    fn the_swirl_turns_slower_than_the_gate_opens() {
        assert!(hold(SWIRL_FIRST) > hold(OPENING_FIRST) * 2.0);
        assert!(hold(0) > hold(OPENING_FIRST));
        assert_eq!(hold(FRAMES as usize - 1), SWIRL_HOLD);
        assert_eq!(hold(OPENING_FIRST - 1), SHUT_HOLD);

        let turn = (FRAMES as usize - SWIRL_FIRST) as f32 * SWIRL_HOLD;
        assert!(
            (1.5..4.0).contains(&turn),
            "the swirl turns over in {turn} seconds"
        );
    }

    #[test]
    fn the_way_through_sits_on_the_step_below_it() {
        let disc_foot = DISC.y - DISC_RADIUS;
        let step_back = MOUND[MOUTH].at.y + MOUND[MOUTH].half.y;
        assert!(
            (disc_foot - step_back).abs() < 2.0,
            "the disc meets the ground at {disc_foot}, the step ends at {step_back}"
        );

        // Canvas x 64-127 is the ring.
        assert!(DISC_RADIUS < 32.0, "the disc is wider than the ring");
        assert!(DISC_RADIUS > 20.0, "the disc is a keyhole");
    }

    #[test]
    fn the_gate_is_thrown_away_from_the_light() {
        use crate::world::tileset::LIGHT;

        assert!(CAST.x * LIGHT.x < 0.0, "thrown into the light across");
        assert!(
            CAST.y * LIGHT.y < 0.0,
            "thrown into the light up the screen"
        );

        // Past a few pixels it reads as a second portal lying beside the first.
        assert!(CAST.length() < 4.0, "the throw is {} long", CAST.length());
        assert!(CAST_INK < 64, "the throw is darker than the art it copies");

        for pool in &SHADES {
            assert!(pool.at.x >= 0.0 && pool.at.y > 0.0);
            assert!(pool.ink < CAST_INK, "a pool darker than what falls on it");
        }
    }

    #[test]
    fn the_ground_shade_reaches_past_the_rock() {
        // Canvas x 16-176 is 80 either side of the middle.
        assert!(SHADES[0].half.x > 80.0, "the pool ends inside the rock");
    }

    #[test]
    fn the_shade_stays_in_the_gates_own_row() {
        use crate::scenery::flora::FLORA_SORT;

        assert!(
            SHADE_Z < CAST_Z,
            "the cast falls under the ground it darkens"
        );
        assert!(CAST_Z < 0.0, "the shade is drawn over the gate");
        assert!(
            SHADE_Z.abs() < FLORA_SORT,
            "the shade is {SHADE_Z} below the gate, which is a whole row"
        );
    }

    #[test]
    fn a_traveller_lands_clear_of_the_gate_they_come_out_of() {
        for post in &POSTS {
            let landing = post.stands + ARRIVE;
            for (which, piece) in MOUND.iter().enumerate() {
                let half = piece.half + Vec2::splat(FEET);
                let off = landing - (post.stands + piece.at);
                assert!(
                    (off / half).length() > 1.0,
                    "arriving at {} lands in piece {which}",
                    post.named
                );
            }
        }
    }

    #[test]
    fn a_traveller_lands_in_front_of_a_working_gate() {
        let landing = ARRIVE.length();
        assert!(landing < WAKE, "the gate they arrive at is asleep");
        assert!(
            landing < GATE_REACH,
            "the way back is out of reach from where they land"
        );
        assert!(landing > 30.0, "the traveller lands on the stairs");
    }

    #[test]
    fn the_gates_are_a_journey_apart() {
        use crate::world::chunk::CHUNK_SPAN;

        let apart = POSTS[0].stands.distance(POSTS[1].stands);
        assert!(
            apart > CHUNK_SPAN * 2.0,
            "the two gates are {apart} apart, which is the same field"
        );

        for (which, post) in POSTS.iter().enumerate() {
            let far = &POSTS[(which + 1) % POSTS.len()];
            assert_ne!(post.stands, far.stands);
        }
    }

    #[test]
    fn the_hole_shows_the_ground_it_goes_to() {
        use crate::world::chunk::TILE_SIZE;
        use crate::world::terrain::ground_tone;

        let destination = POSTS[1].stands + ARRIVE;
        let middle = PEEK as f32 / 2.0;

        let at = destination;
        let tile = IVec2::new(
            (at.x / TILE_SIZE as f32).floor() as i32,
            (at.y / TILE_SIZE as f32).floor() as i32,
        );
        let shown = ground_tone(tile);
        assert_eq!(shown, ground_tone(tile), "the ground is not a function");

        let across = PEEK as f32 * PEEK_SCALE / TILE_SIZE as f32;
        assert!(across > 3.0, "the glimpse is {across} tiles across");
        assert!(middle > 0.0);
    }

    #[test]
    fn the_glimpse_has_no_tiles_in_it() {
        use crate::world::chunk::TILE_SIZE;
        use crate::world::terrain::ground_tone;

        let destination = POSTS[1].stands + ARRIVE;
        let mut worst_blend = 0.0_f32;
        let mut worst_tile = 0.0_f32;

        let steps = (4.0 * TILE_SIZE as f32 / PEEK_SCALE) as i32;
        let mut last_blend = ground_blend(destination);
        let mut last_tile = tone_at(destination);
        for step in 1..=steps {
            let at = destination + Vec2::new(step as f32 * PEEK_SCALE, 0.0);

            let blend = ground_blend(at);
            worst_blend = worst_blend.max((blend - last_blend).abs().max_element());
            last_blend = blend;

            let tile = tone_at(at);
            worst_tile = worst_tile.max((tile - last_tile).abs().max_element());
            last_tile = tile;
        }

        assert!(
            worst_tile > 6.0,
            "the tiles do not step here, so this proves nothing"
        );
        assert!(
            worst_blend < worst_tile / 2.0,
            "the glimpse steps by {worst_blend} a texel, the tiles by {worst_tile}"
        );

        /// Per-tile sampling, for comparison.
        fn tone_at(at: Vec2) -> Vec3 {
            let tile = IVec2::new(
                (at.x / TILE_SIZE as f32).floor() as i32,
                (at.y / TILE_SIZE as f32).floor() as i32,
            );
            let [r, g, b] = ground_tone(tile);
            Vec3::new(r as f32, g as f32, b as f32)
        }
    }

    #[test]
    fn the_glimpse_is_still_the_ground_it_shows() {
        use crate::world::chunk::TILE_SIZE;
        use crate::world::terrain::ground_tone;

        for step in 0..8 {
            let tile = IVec2::new(31 + step, -17 - step);
            let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
            let [r, g, b] = ground_tone(tile);
            let blended = ground_blend(middle);
            let off = (blended - Vec3::new(r as f32, g as f32, b as f32))
                .abs()
                .max_element();
            assert!(
                off < 0.01,
                "the middle of {tile} came out {off} off its tone"
            );
        }
    }

    #[test]
    fn the_far_side_comes_up_with_the_gate() {
        assert_eq!(peek_in(0), 0, "a shut gate shows the far side");
        assert_eq!(peek_in(OPENING_FIRST - 1), 0);
        assert!(peek_in(OPENING_FIRST) > 0, "the opening shows nothing");
        assert!(peek_in(OPENING_FIRST) < PEEK_IN, "the far side snapped in");
        assert_eq!(peek_in(SWIRL_FIRST), PEEK_IN);
        assert_eq!(peek_in(FRAMES as usize - 1), PEEK_IN);

        assert!(PEEK_IN < 200, "the hole is a window rather than a gate");
    }

    #[test]
    fn the_stairs_are_wide_enough_to_climb() {
        let gap = (MOUND[1].at.x - MOUND[1].half.x) - (MOUND[0].at.x + MOUND[0].half.x);
        assert!(gap - 2.0 * FEET > 16.0, "the stairs are {gap} across");
    }

    #[test]
    fn the_player_does_not_spawn_inside_it() {
        for (which, piece) in MOUND.iter().enumerate() {
            assert!(
                !inside(Vec2::ZERO, piece),
                "the spawn is inside piece {which} of the gate"
            );
        }
    }
}
