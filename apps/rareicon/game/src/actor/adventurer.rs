//! The eight-way player body `docs/npcdb/adventurer` describes, drawn in the
//! museum and in Adventure; every other way draws the Memao rig.

use bevy::prelude::*;
use rareicon_world::art::{Compass, Motion};
use rareicon_world::live::Made;

use crate::GameSet;
use crate::actor::blood::Anchored;
use crate::actor::fauna::art::{Rig, turned};
use crate::actor::fauna::{Clip, Playing};
use crate::actor::memao::{Doing, Facing, Working};
use crate::actor::player::{Gait, Player, Velocity};
use crate::actor::shadow::{self, Caster, Lit, ShadowArt, ShadowMaterial, ShadowQuads, Silhouette};
use crate::front::Adventure;
use crate::iso::Sprite;
use crate::scenery::flora::sort_z_at;
use crate::scenery::harvest::{Deed, Requested};
use crate::ui::drag::ToGround;

pub(crate) static ART: Made<Rig> = Made::new(|| Rig::of("adventurer"));

#[derive(Resource, Clone)]
pub struct Body {
    image: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
}

impl Body {
    pub fn load(assets: &AssetServer, layouts: &mut Assets<TextureAtlasLayout>) -> Self {
        Body {
            image: assets.load(ART.sheet()),
            layout: layouts.add(ART.grid()),
        }
    }
}

/// `motion` drawn nearest `point`, and whether that is a mirror.
pub fn cut(motion: Motion, point: Compass) -> (Clip, bool) {
    let cell = ART
        .art()
        .placed(motion, ART.drawn(motion, point))
        .expect("nearest names a point it draws");
    let clip = Clip {
        row: cell.row,
        ..ART.timed(motion)
    };
    (clip, cell.flip)
}

pub(crate) fn body(drawn: &Body, at: Vec2) -> impl Bundle {
    let (clip, flip) = cut(Motion::Idle, Compass::South);
    let playing = Playing::new(clip, ART.cells());
    (
        Sprite {
            image: drawn.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: drawn.layout.clone(),
                index: playing.index(),
            }),
            flip_x: flip,
            ..default()
        },
        playing,
        ART.foot(),
        Transform::from_translation(at.extend(sort_z_at(at.y))),
        (Caster, Lit::default(), Unshaded, Anchored::default()),
    )
}

/// Waits for [`shade`]: a bundle cannot reach the shadows' resources.
#[derive(Component)]
pub(crate) struct Unshaded;

#[derive(Component)]
struct Shaded;

/// The `actor::shadow` pool is 11 px wide; the adventurer's boots span 16.
const POOL_FITS: f32 = 16.0 / 11.0;

fn shade(
    art: Option<Res<ShadowArt>>,
    quads: Option<ResMut<ShadowQuads>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    bodies: Query<(Entity, &Sprite, &Playing), With<Unshaded>>,
    mut commands: Commands,
) {
    let (Some(art), Some(mut quads)) = (art, quads) else {
        return;
    };
    for (body, sprite, playing) in &bodies {
        let quad = quads.of(&mut meshes, ART.frame().y, ART.ground_row() as u32);
        commands
            .entity(body)
            .remove::<Unshaded>()
            .insert(Shaded)
            .with_child((
                shadow::Pool,
                Sprite::from_image(art.0.clone()),
                Transform::from_xyz(shadow::SLIDE, 0.0, shadow::POOL_Z)
                    .with_scale(Vec3::new(POOL_FITS, POOL_FITS, 1.0)),
            ))
            .with_child((
                Silhouette,
                shadow::Shape(quad),
                shadow::Ink(inks.add(ShadowMaterial {
                    ink: shadow::ink(),
                    cell: cell_uv(playing.index()),
                    throw: Lit::default().throw.extend(0.0).extend(0.0),
                    sheet: sprite.image.clone(),
                })),
                Transform::from_xyz(0.0, 0.0, shadow::SILHOUETTE_Z),
                Visibility::Inherited,
            ));
    }
}

fn cell_uv(index: usize) -> Vec4 {
    let columns = ART.columns() as f32;
    let rows = ART.rows() as f32;
    Vec4::new(
        (index % ART.columns() as usize) as f32 / columns,
        (index / ART.columns() as usize) as f32 / rows,
        1.0 / columns,
        1.0 / rows,
    )
}

fn lay_shadows(
    bodies: Query<(&Lit, &Playing, &Children), With<Shaded>>,
    mut pools: Query<&mut Sprite, With<shadow::Pool>>,
    mut casts: Query<(&shadow::Ink, &mut Visibility), With<Silhouette>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
) {
    for (lit, playing, children) in &bodies {
        for child in children.iter() {
            if let Ok(mut sprite) = pools.get_mut(child) {
                let color = shadow::occlusion(lit.strength);
                if sprite.color != color {
                    sprite.color = color;
                }
                continue;
            }
            let Ok((handle, mut showing)) = casts.get_mut(child) else {
                continue;
            };
            if lit.strength <= 0.0 {
                showing.set_if_neq(Visibility::Hidden);
                continue;
            }
            showing.set_if_neq(Visibility::Inherited);
            let Some(mut ink) = inks.get_mut(&handle.0) else {
                continue;
            };
            let cell = cell_uv(playing.index());
            let throw = lit.throw.extend(0.0).extend(0.0);
            let colour = shadow::ink() * Vec4::new(1.0, 1.0, 1.0, lit.strength);
            if ink.cell != cell || ink.throw != throw || ink.ink != colour {
                ink.cell = cell;
                ink.throw = throw;
                ink.ink = colour;
            }
        }
    }
}

/// Each cell's chest, where `iso/face.wesl` lays this body's cuts.
#[derive(Resource)]
struct Trunks(Vec<Anchored>);

/// The chest is found from the neck, the first row under the head narrower
/// than it by [`NECK`]: the head is 17 to 27 rows tall as it turns, so its top
/// says nothing of where the chest is.
const HEAD: usize = 12;
const NECK: f32 = 0.55;
const CHEST: std::ops::Range<usize> = 3..15;

fn measure(
    body: Option<Res<Body>>,
    images: Res<Assets<Image>>,
    trunks: Option<Res<Trunks>>,
    mut commands: Commands,
) {
    if trunks.is_some() {
        return;
    }
    let Some(sheet) = body.and_then(|body| images.get(&body.image)) else {
        return;
    };
    let Some(data) = sheet.data.as_deref() else {
        return;
    };
    let wide = sheet.width() as usize;
    let cell = ART.frame();
    let (tall, broad) = (cell.y as usize, cell.x as usize);
    let (across, down) = (ART.columns() as usize, ART.rows() as usize);
    let solid = |x: usize, y: usize| data.get((y * wide + x) * 4 + 3).is_some_and(|a| *a >= 128);
    let measured = (0..across * down)
        .map(|n| {
            let (left, top) = ((n % across) * broad, (n / across) * tall);
            let width = |y: usize| (left..left + broad).filter(|x| solid(*x, top + y)).count();
            let Some(head) = (0..tall).find(|y| width(*y) > 0) else {
                return Anchored::default();
            };
            let crown = (head..(head + HEAD).min(tall))
                .map(width)
                .max()
                .unwrap_or(0) as f32;
            let neck = (head + HEAD - 2..(head + HEAD + 18).min(tall))
                .find(|y| width(*y) as f32 <= crown * NECK)
                .unwrap_or(head + 20);
            let chest = neck + CHEST.start..(neck + CHEST.end).min(tall);
            let xs: Vec<usize> = chest
                .flat_map(|y| (0..broad).filter(move |x| solid(left + x, top + y)))
                .collect();
            if xs.is_empty() {
                return Anchored::default();
            }
            let middle = xs.iter().sum::<usize>() as f32 / xs.len() as f32;
            Anchored {
                across: (middle - broad as f32 / 2.0).round().clamp(-16.0, 15.0) as i8,
                chest: (neck + CHEST.start).min(63) as u8,
            }
        })
        .collect();
    commands.insert_resource(Trunks(measured));
}

fn anchor(trunks: Option<Res<Trunks>>, mut bodies: Query<(&Playing, &mut Anchored)>) {
    let Some(trunks) = trunks else {
        return;
    };
    for (playing, mut anchored) in &mut bodies {
        if let Some(trunk) = trunks.0.get(playing.index()) {
            anchored.set_if_neq(*trunk);
        }
    }
}

pub struct AdventurerPlugin;

impl Plugin for AdventurerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                ready
                    .run_if(resource_exists::<Adventure>)
                    .run_if(not(resource_exists::<Body>)),
                (shade, drive, lay_shadows, measure, anchor)
                    .chain()
                    .in_set(GameSet::Present),
            ),
        );
    }
}

/// Loaded as Adventure is chosen, so the body is drawn by the time the
/// server's copy of it arrives to be dressed.
fn ready(
    assets: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut commands: Commands,
) {
    commands.insert_resource(Body::load(&assets, &mut layouts));
}

#[derive(Component)]
pub struct Adventuring {
    point: Compass,
    motion: Motion,
    /// Left of a pickup under way, which nothing cuts short but itself.
    stooping: Option<Timer>,
    walked: f32,
    frame: u32,
    /// Counted past `frame`: one shown again a lap later is a new footfall.
    steps: u32,
}

impl Adventuring {
    /// The step a foot is down on, and whether it is the right: the frames
    /// the feet are widest apart side-on.
    pub fn planted(&self) -> Option<(u32, bool)> {
        let plants: &[u32] = match self.motion {
            Motion::Walk => &[2, 6],
            Motion::Run => &[0, 2],
            _ => return None,
        };
        let at = plants.iter().position(|plant| *plant == self.frame)?;
        Some((self.steps, at == 1))
    }
}

/// Pixels either side of the line of travel its prints land, and ahead.
pub const STANCE: f32 = 4.0;
pub const LEAD: f32 = 6.0;

/// World pixels a planted foot is carried by one frame, measured off the
/// side-on rows: frames step by the ground covered, so the feet do not skate.
const WALK_STRIDE: f32 = 4.25;
const RUN_STRIDE: f32 = 11.5;

/// The artist's: a walk or sprint starts on its second frame.
const SETS_OFF_AT: u32 = 1;

/// Long enough that the clock never turns a walk frame: [`drive`] does.
const UNTIMED: f32 = 3600.0;

/// `Facing` is here for the deeds, which only the rig would have given it.
pub(crate) fn player_body(drawn: &Body, at: Vec2) -> impl Bundle {
    (
        body(drawn, at),
        Facing::default(),
        Adventuring {
            point: Compass::South,
            motion: Motion::Idle,
            stooping: None,
            walked: 0.0,
            frame: 0,
            steps: 0,
        },
    )
}

#[allow(clippy::type_complexity, reason = "one query, read once")]
fn drive(
    mut commands: Commands,
    time: Res<Time>,
    mut asked: MessageReader<Requested>,
    mut put_down: MessageReader<ToGround>,
    mut bodies: Query<
        (
            Entity,
            &Velocity,
            &Gait,
            &mut Facing,
            &mut Adventuring,
            &mut Playing,
            &mut Sprite,
            Option<Mut<Working>>,
        ),
        With<Player>,
    >,
) {
    let took_up = asked.read().any(|asked| asked.deed == Deed::TakeUp);
    let set_down = put_down.read().count() > 0;
    for (who, velocity, gait, mut facing, mut drawn, mut playing, mut sprite, working) in
        &mut bodies
    {
        let gathered = working
            .as_ref()
            .is_some_and(|working| working.is_added() && working.doing() == Doing::Gather);
        // No rig of memao's ends a go on this body, so it is ended here: a
        // swing that never ended let one blow land and no other.
        if let Some(mut working) = working
            && working.run_on(time.delta())
        {
            commands.entity(who).remove::<Working>();
        }
        let stooped = drawn.stooping.as_mut().is_some_and(|left| {
            left.tick(time.delta());
            !left.is_finished()
        });
        if !stooped {
            drawn.stooping = None;
        }

        if let Some(turn) = Facing::of(velocity.0, *facing) {
            *facing = turn;
        }
        let stoops = !stooped && (gathered || took_up || set_down);
        if stoops {
            let (clip, _) = cut(Motion::Pickup, drawn.point);
            drawn.stooping = Some(Timer::from_seconds(
                clip.hold * clip.frames as f32,
                TimerMode::Once,
            ));
        }
        if drawn.stooping.is_none()
            && let Some(point) = turned(velocity.0)
        {
            drawn.point = point;
        }
        let motion = match (
            drawn.stooping.is_some(),
            velocity.0.length_squared() > 1e-4,
            gait,
        ) {
            (true, ..) => Motion::Pickup,
            (false, false, _) => Motion::Idle,
            (false, true, Gait::Walk) => Motion::Walk,
            (false, true, Gait::Run) => Motion::Run,
        };

        let (clip, flip) = cut(motion, drawn.point);
        let stride = match motion {
            Motion::Walk => Some(WALK_STRIDE),
            Motion::Run => Some(RUN_STRIDE),
            _ => None,
        };
        if motion != drawn.motion {
            drawn.walked = 0.0;
        }
        match stride {
            // A turn keeps its place in the stride.
            Some(stride) => {
                drawn.walked += velocity.0.length() * time.delta_secs();
                drawn.walked %= stride * clip.frames.max(1) as f32;
                let step = SETS_OFF_AT + (drawn.walked / stride) as u32;
                playing.enter(
                    Clip {
                        hold: UNTIMED,
                        ..clip
                    },
                    step,
                );
                let frame = step % clip.frames.max(1);
                playing.seek(frame);
                if frame != drawn.frame {
                    drawn.frame = frame;
                    drawn.steps = drawn.steps.wrapping_add(1);
                }
            }
            None if stoops => playing.restart(clip),
            None if motion == drawn.motion => {
                let at = playing.frame();
                playing.enter(clip, at);
            }
            None => playing.enter(clip, 0),
        }
        drawn.motion = motion;
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::fauna::Play;

    #[test]
    fn every_clip_faces_eight_ways_on_rows_of_its_own() {
        let mut rows = Vec::new();
        for motion in ART.motions() {
            for point in Compass::EVERY.into_iter().step_by(2) {
                assert_eq!(ART.drawn(motion, point), point, "{motion:?} {point:?}");
                let (clip, flip) = cut(motion, point);
                assert!(!flip);
                let play = if motion == Motion::Pickup {
                    Play::Once
                } else {
                    Play::Loop
                };
                assert!(clip.frames > 0 && clip.play == play, "{motion:?}");
                assert!(clip.column + clip.frames <= ART.columns());
                rows.push(clip.row);
            }
        }
        let laid = rows.len();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), laid);
        assert!(rows.iter().all(|row| *row < ART.rows()));
    }
}
