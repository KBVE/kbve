//! How a dragon is drawn: live, from its model, rather than from sheets.
//!
//! The model is lit by the matcap the exporter drew from the turntable's own
//! light, and rendered by a camera of its own at one texel an art pixel into
//! an image the dragon wears as its sprite. So it is pixelated as drawn art
//! is, whatever the canvas's zoom, and is a card like any other figure. Each
//! dragon's model and camera stand in a slot of their own out on their own
//! layer, so no camera sees another's model.

use std::f32::consts::{PI, TAU};
use std::time::Duration;

use crate::iso::Sprite;
use bevy::asset::uuid_handle;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::gltf::{Gltf, GltfAssetLabel, GltfMaterialName};
use bevy::image::ImageSampler;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;
use bevy::world_serialization::WorldInstanceReady;
use rareicon_world::art::{Motion, Play};
use rareicon_world::fauna::Gait;

use super::{ART, Dragon, KINSHIP};
use crate::actor::fauna::{CEILING, FLOOR, SATURATION, graded};
use crate::actor::shadow::{self, ShadowMaterial, Silhouette};
use crate::iso::K;

pub(crate) const MODEL: &str = "dragon/dragon.glb";
const MATCAP: &str = "dragon/dragon.matcap.png";
/// The exporter's `MATCAP_SCALE`: the matcap holds an eighth of its light.
const MATCAP_SCALE: f32 = 8.0;

/// The layer only the dragons' own cameras draw.
const LAYER: usize = 3;
/// A dragon's picture in art pixels, and the pixel its feet stand on: room
/// below them for what is nearer the camera than they are, a wing banked
/// down or the body keeled over, which reach 223 pixels.
const FRAME: UVec2 = UVec2::new(640, 640);
const FEET: Vec2 = Vec2::new(320.0, 400.0);
/// Model units to scene units, measured against the sheets it replaced: the
/// side-on idle is the same width in both.
const SCALE: f32 = 0.112;
/// How far apart the slots stand in the scene.
const APART: f32 = 1000.0;
/// How long one clip fades into the next.
const FADES: Duration = Duration::from_millis(250);
/// How fast its turn comes round, a fraction of the way each second.
const TURNS: f32 = 6.0;
/// In flight, how far it rolls into a turn for each radian a second it is
/// turning, how far at most, and how fast the roll follows.
const BANKS: f32 = 0.35;
const BANKS_AT_MOST: f32 = 0.6;
const ROLLS: f32 = 4.0;
/// A dead dragon keels over onto its side: how far, in radians, how long it
/// goes down into the crouch first, and how long it takes to go over.
const KEELS: f32 = 1.35;
const KEELS_AFTER: f32 = 0.35;
const KEELS_FOR: f32 = 0.8;
/// Coming in to land it lifts its nose, pivoting on its hind feet, so they
/// take the ground and the front come down after: how far, in radians, and
/// over what stretch of the landing it rises, peaks and settles. The hind
/// toes stand eight model units behind its middle.
const FLARES: f32 = 0.22;
const FLARE: [f32; 3] = [0.15, 0.45, 0.75];
const HIND: Vec3 = Vec3::new(0.0, 0.0, -8.0);

/// How far a stride is sped or slowed to keep its feet on the ground as its
/// pace runs up and eases off, against the pace the clip was set for.
const STRIDES: std::ops::RangeInclusive<f32> = 0.4..=1.6;
/// Seconds between pictures: the pose is painted twelve times a second, as
/// drawn animation is, while the picture is carried across the ground every
/// frame. Its camera sleeps between, and the image keeps the last one.
const STEP: f32 = 1.0 / 12.0;
/// How many bands its light is cut into, as drawn art steps its shading
/// rather than blending it, and how much of a band the dither moves an edge
/// by. Four put a dot grid across the wings nothing else in the field has.
const BANDS: f32 = 6.0;
const DITHER: f32 = 0.3;

pub struct LivePlugin;

impl Plugin for LivePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Matcap>::default())
            .init_resource::<Slots>()
            .add_systems(Startup, (load, compile))
            .add_systems(Update, ready.run_if(resource_exists::<Loading>))
            .add_systems(
                Update,
                rehearse.run_if(resource_exists::<Dragons>.and_then(run_once)),
            )
            .add_observer(unpaint);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Matcap {
    #[texture(0)]
    #[sampler(1)]
    skin: Handle<Image>,
    #[texture(2)]
    #[sampler(3)]
    light: Handle<Image>,
    /// What the matcap's light is multiplied back up by, how many bands the
    /// light is cut into (none, smooth, at 0) and how much the ordered dither
    /// spreads the edge between two.
    #[uniform(4)]
    scale: Vec4,
    /// [`super::super::graded`]'s grade, the one every bought pack is pulled
    /// into the field's palette by: saturation, floor, ceiling and kinship.
    #[uniform(5)]
    grade: Vec4,
    /// The field green kinship pulls toward, 0 to 1.
    #[uniform(6)]
    kin: Vec4,
}

impl Material for Matcap {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("6d0c8f2e-4b1a-4f7e-9a53-1c2e7b8d9f04");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            include_str!("live.wesl"),
            "rareicon/actor/fauna/dragon/live.wesl",
        ),
    );
}

/// Held until the model's clips are in.
#[derive(Resource)]
struct Loading {
    gltf: Handle<Gltf>,
    scene: Handle<WorldAsset>,
    body: Handle<Matcap>,
    ink: Handle<StandardMaterial>,
}

/// Everything a dragon is drawn with. Until it exists there are no dragons.
#[derive(Resource)]
pub struct Dragons {
    scene: Handle<WorldAsset>,
    body: Handle<Matcap>,
    ink: Handle<StandardMaterial>,
    graph: Handle<AnimationGraph>,
    /// Each motion's node in the graph, the speed it is played at, and how
    /// long its clip is in its own seconds.
    nodes: HashMap<Motion, (AnimationNodeIndex, f32, f32)>,
    /// The silhouette's quad, cut to the picture with the feet on `FEET`.
    quad: Handle<Mesh>,
}

/// Which slots a dragon is painted in, so one let go is taken again rather
/// than the slots running out along the axis until the floats are too coarse
/// to draw a model at.
#[derive(Resource, Default)]
pub(super) struct Slots(Vec<bool>);

impl Slots {
    fn take(&mut self) -> usize {
        match self.0.iter().position(|taken| !taken) {
            Some(free) => {
                self.0[free] = true;
                free
            }
            None => {
                self.0.push(true);
                self.0.len() - 1
            }
        }
    }
}

fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut bodies: ResMut<Assets<Matcap>>,
    mut inks: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Loading {
        gltf: assets.load(MODEL),
        scene: assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL)),
        body: bodies.add(Matcap {
            skin: assets.load(GltfAssetLabel::Texture(0).from_asset(MODEL)),
            light: assets.load(MATCAP),
            scale: Vec4::new(MATCAP_SCALE, bands(), DITHER, 0.0),
            grade: grade(),
            kin: Vec3::from_array(crate::actor::fauna::KINSHIP).extend(255.0) / 255.0,
        }),
        ink: inks.add(StandardMaterial {
            base_color: {
                let [r, g, b, _] = graded([0, 0, 0, u8::MAX], KINSHIP);
                Color::srgb_u8(r, g, b)
            },
            unlit: true,
            ..default()
        }),
    });
}

/// [`BANDS`], or `RAREICON_DRAGON_BANDS=N` (0 for smooth) to try another.
fn bands() -> f32 {
    crate::dev::asked("dragon_bands")
        .and_then(|bands| bands.trim().parse().ok())
        .unwrap_or(BANDS)
}

/// The grade bought packs get, or with `RAREICON_DRAGON_GRADE=0` none, to see
/// what it is doing.
fn grade() -> Vec4 {
    match crate::dev::asked("dragon_grade").as_deref() {
        Some("0") => Vec4::new(1.0, 0.0, 1.0, 0.0),
        _ => Vec4::new(SATURATION, FLOOR, CEILING, KINSHIP),
    }
}

/// The name each motion's clip has in the model.
fn clip_name(motion: Motion) -> Option<&'static str> {
    Some(match motion {
        Motion::Idle => "idle",
        Motion::Walk => "walk",
        Motion::Run => "run",
        Motion::Rise => "rise",
        Motion::Fly => "fly",
        Motion::Sink => "sink",
        Motion::Special => "special",
        Motion::Attack => "attack",
        _ => return None,
    })
}

/// Builds the graph once the clips are in. Every clip but the idle is played
/// at the pace the npcdb row gives it, so a stride covers the ground it was
/// tuned to and a take-off ends when [`Dragon::step`] says it has. The idle
/// has no such pace to keep and is played as it was made.
fn ready(
    mut commands: Commands,
    loading: Res<Loading>,
    gltfs: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut quads: ResMut<shadow::ShadowQuads>,
) {
    let Some(gltf) = gltfs.get(&loading.gltf) else {
        return;
    };
    let mut graph = AnimationGraph::new();
    let mut nodes = HashMap::default();
    for motion in ART.motions() {
        let Some(handle) = clip_name(motion).and_then(|name| gltf.named_animations.get(name))
        else {
            warn!("the dragon's model has no clip for {motion:?}");
            continue;
        };
        let Some(clip) = clips.get(handle) else {
            return;
        };
        let drawn = ART.frames(motion) as f32 * ART.hold(motion);
        let speed = match motion {
            Motion::Idle => 1.0,
            _ => clip.duration() / drawn.max(f32::EPSILON),
        };
        nodes.insert(
            motion,
            (
                graph.add_clip(handle.clone(), 1.0, graph.root),
                speed,
                clip.duration(),
            ),
        );
    }
    commands.insert_resource(Dragons {
        scene: loading.scene.clone(),
        body: loading.body.clone(),
        ink: loading.ink.clone(),
        graph: graphs.add(graph),
        nodes,
        quad: quads.cut(&mut meshes, FRAME, FEET.y as u32, FEET.x as u32),
    });
    commands.remove_resource::<Loading>();
}

/// A slot past any a dragon is painted in, for the rehearsal's model.
const REHEARSED_IN: f32 = 64.0;

/// A dragon painted once under the loading cover, its camera and its model
/// as a dragon in play has them, so the body's and the outline's pipelines
/// for a painter's view are compiled there, not on the frame the first
/// dragon comes into sight. Both go when the cover lifts.
fn rehearse(
    mut commands: Commands,
    dragons: Res<Dragons>,
    mut images: ResMut<Assets<Image>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let at = Vec3::X * APART * REHEARSED_IN;
    let mut image =
        Image::new_target_texture(FRAME.x, FRAME.y, TextureFormat::Rgba8UnormSrgb, None);
    image.sampler = ImageSampler::nearest();
    let image = images.add(image);
    commands.spawn((
        crate::rehearse::rehearsal(rehearsing.as_deref()),
        painter_camera(at, image),
    ));
    commands
        .spawn((
            crate::rehearse::rehearsal(rehearsing.as_deref()),
            WorldAssetRoot(dragons.scene.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(SCALE)),
            RenderLayers::layer(LAYER),
        ))
        .observe(dress);
}

/// The camera that paints the model standing at `at` into `image`.
fn painter_camera(at: Vec3, image: Handle<Image>) -> impl Bundle {
    // The camera is lifted off the model so its feet land on `FEET`.
    let below_middle = (FEET.y - FRAME.y as f32 / 2.0) / K;
    (
        Camera3d::default(),
        Camera {
            order: -3,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        RenderTarget::Image(image.into()),
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        bevy::light::cluster::ClusterConfig::Single,
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::WindowSize,
            scale: 1.0 / K,
            near: -500.0,
            far: 500.0,
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_translation(at + crate::iso::view() * Vec3::Y * below_middle)
            .with_rotation(crate::iso::view()),
        RenderLayers::layer(LAYER),
    )
}

/// A dragon not yet given its picture.
#[derive(Component)]
pub(super) struct Unpainted;

/// The model and camera that paint a dragon, out on their own layer.
#[derive(Component)]
pub(super) struct Painter {
    slot: usize,
    /// Where its model stands in the scene.
    at: Vec3,
    camera: Entity,
    model: Entity,
    image: Handle<Image>,
    player: Option<Entity>,
    playing: Option<Motion>,
    /// The dragon's `since` last frame, so a breath begun again is played
    /// again.
    since: f32,
    /// Radians it is turned from facing south, and rolled into a turn.
    yaw: f32,
    roll: f32,
    /// Radians it has gone over onto its side, dead.
    keel: f32,
    /// Seconds since the last picture.
    clock: f32,
}

impl Painter {
    pub(super) fn image(&self) -> &Handle<Image> {
        &self.image
    }
}

/// Where its sprite is anchored, carried `up` pixels off its feet.
pub(super) fn anchor(up: f32) -> Anchor {
    Anchor(Vec2::new(
        FEET.x / FRAME.x as f32 - 0.5,
        0.5 - (FEET.y + up) / FRAME.y as f32,
    ))
}

/// The silhouette samples the whole picture.
pub(super) const WHOLE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 1.0);

/// Gives each new dragon its picture: the image it wears, the camera and the
/// model that paint it, and the silhouette that shadows it.
pub(super) fn paint(
    mut commands: Commands,
    dragons: Res<Dragons>,
    mut images: ResMut<Assets<Image>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    mut slots: ResMut<Slots>,
    new: Query<(Entity, &crate::actor::shadow::Lit), With<Unpainted>>,
) {
    for (body, lit) in &new {
        let slot = slots.take();
        let at = Vec3::X * APART * slot as f32;

        let mut image =
            Image::new_target_texture(FRAME.x, FRAME.y, TextureFormat::Rgba8UnormSrgb, None);
        image.sampler = ImageSampler::nearest();
        let image = images.add(image);

        let camera = commands.spawn(painter_camera(at, image.clone())).id();

        let model = commands
            .spawn((
                WorldAssetRoot(dragons.scene.clone()),
                Transform::from_translation(at).with_scale(Vec3::splat(SCALE)),
                RenderLayers::layer(LAYER),
                PaintedFor(body),
            ))
            .observe(dress)
            .id();

        commands.spawn((
            ChildOf(body),
            Silhouette,
            shadow::Shape(dragons.quad.clone()),
            shadow::Ink(inks.add(ShadowMaterial {
                ink: shadow::ink(),
                cell: WHOLE,
                throw: lit.throw.extend(0.0).extend(0.0),
                sheet: image.clone(),
            })),
            Transform::from_xyz(0.0, 0.0, shadow::SILHOUETTE_Z),
            // `iso::shadow` draws only a silhouette that can be seen.
            Visibility::Inherited,
        ));

        commands.entity(body).remove::<Unpainted>().insert((
            Sprite {
                image: image.clone(),
                ..default()
            },
            anchor(0.0),
            Painter {
                slot,
                at,
                camera,
                model,
                image,
                player: None,
                playing: None,
                since: 0.0,
                yaw: 0.0,
                roll: 0.0,
                keel: 0.0,
                clock: STEP,
            },
        ));
    }
}

/// How far its nose is lifted coming in to land, 0 to 1: up over the glide,
/// highest as the hind feet reach for the ground, and level again once the
/// front are down.
fn flaring(dragon: &Dragon) -> f32 {
    if dragon.doing != super::Doing::Sinking {
        return 0.0;
    }
    let through = dragon.since / (ART.frames(Motion::Sink) as f32 * ART.hold(Motion::Sink));
    let [rises, peaks, settles] = FLARE;
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    match through {
        t if t < peaks => ease(((t - rises) / (peaks - rises)).clamp(0.0, 1.0)),
        t => 1.0 - ease(((t - peaks) / (settles - peaks)).clamp(0.0, 1.0)),
    }
}

/// The dragon a model paints.
#[derive(Component)]
struct PaintedFor(Entity);

/// Once the model is in: every part on the painters' layer, the body lit by
/// the matcap and the outline inked, and the skeleton given the clips.
fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    dragons: Res<Dragons>,
    children: Query<&Children>,
    named: Query<&GltfMaterialName>,
    players: Query<(), With<AnimationPlayer>>,
    painted_for: Query<&PaintedFor>,
    mut painters: Query<&mut Painter>,
) {
    for part in children.iter_descendants(ready.entity) {
        let mut part_commands = commands.entity(part);
        part_commands.insert(RenderLayers::layer(LAYER));
        if let Ok(GltfMaterialName(name)) = named.get(part) {
            part_commands.remove::<MeshMaterial3d<StandardMaterial>>();
            match name.as_str() {
                "outline" => part_commands.insert(MeshMaterial3d(dragons.ink.clone())),
                _ => part_commands.insert(MeshMaterial3d(dragons.body.clone())),
            };
        }
        if players.contains(part) {
            part_commands.insert((
                AnimationGraphHandle(dragons.graph.clone()),
                AnimationTransitions::new(),
            ));
            if let Ok(PaintedFor(body)) = painted_for.get(ready.entity)
                && let Ok(mut painter) = painters.get_mut(*body)
            {
                painter.player = Some(part);
            }
        }
    }
}

/// A dragon gone takes its camera and model with it, and gives up its slot.
fn unpaint(
    gone: On<Remove<Painter>>,
    mut commands: Commands,
    painters: Query<&Painter>,
    mut slots: ResMut<Slots>,
) {
    let Ok(painter) = painters.get(gone.entity) else {
        return;
    };
    commands.entity(painter.camera).despawn();
    commands.entity(painter.model).despawn();
    if let Some(taken) = slots.0.get_mut(painter.slot) {
        *taken = false;
    }
}

/// Turns each dragon's model as it is turned and plays what it is doing, and
/// wakes its camera when a picture is due.
pub(super) fn pose(
    time: Res<Time>,
    dragons: Res<Dragons>,
    mut bodies: Query<(&Dragon, &mut Painter, Option<&crate::museum::Shown>)>,
    mut models: Query<&mut Transform, Without<Painter>>,
    mut cameras: Query<&mut Camera>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for (dragon, mut painter, shown) in &mut bodies {
        let pace = shown.map_or(1.0, |shown| match shown.paused {
            true => 0.0,
            false => shown.speed,
        });
        painter.clock += time.delta_secs();
        let paints = painter.clock >= STEP;
        if paints {
            painter.clock = (painter.clock - STEP).min(STEP);
        }
        if let Ok(mut camera) = cameras.get_mut(painter.camera)
            && camera.is_active != paints
        {
            camera.is_active = paints;
        }

        // The short way round, eased; the rate it comes round at is what it
        // banks by.
        let delta = time.delta_secs();
        let wanted = -dragon.bearing.to_radians();
        let gap = (wanted - painter.yaw + PI).rem_euclid(TAU) - PI;
        let turned = gap * (TURNS * delta).min(1.0);
        painter.yaw = (painter.yaw + turned).rem_euclid(TAU);
        let aloft = dragon.lift / super::ALOFT;
        let rate = if delta > 0.0 { turned / delta } else { 0.0 };
        let bank = (-BANKS * rate).clamp(-BANKS_AT_MOST, BANKS_AT_MOST) * aloft;
        painter.roll += (bank - painter.roll) * (ROLLS * delta).min(1.0);
        // Over onto its side as a weight falls, slowly and then all at once;
        // stood up again, if it is ever raised, the way a roll eases out.
        painter.keel = match dragon.doing {
            super::Doing::Fallen => {
                let over = ((dragon.since - KEELS_AFTER) / KEELS_FOR).clamp(0.0, 1.0);
                KEELS * over * over
            }
            _ => painter.keel * (1.0 - (ROLLS * delta).min(1.0)),
        };
        if paints && let Ok(mut model) = models.get_mut(painter.model) {
            let turned = crate::iso::along_the_ground()
                * Quat::from_rotation_y(painter.yaw)
                * Quat::from_rotation_z(painter.roll + painter.keel);
            let flare = Quat::from_rotation_x(-FLARES * flaring(dragon));
            // About the hind feet, which stay where they are.
            let hind = HIND * SCALE;
            model.rotation = turned * flare;
            model.translation = painter.at + turned * (hind - flare * hind);
        }

        let motion = dragon.motion();
        let again = motion == Motion::Attack && dragon.since < painter.since;
        painter.since = dragon.since;
        let Some(player) = painter.player else {
            continue;
        };
        let Ok((mut player, mut transitions)) = players.get_mut(player) else {
            continue;
        };
        let Some(&(node, speed, lasts)) = dragons.nodes.get(&motion) else {
            continue;
        };
        if painter.playing != Some(motion) || again {
            let playing = transitions.play(&mut player, node, FADES);
            playing.set_speed(speed * pace).replay();
            // Killed standing it goes down into the landing's crouch from
            // where the feet touch, not from the air the landing starts in.
            if dragon.doing == super::Doing::Fallen && dragon.lift <= 0.0 {
                playing.seek_to(lasts * super::TOUCHES_DOWN);
            }
            if ART.toward(motion, dragon.turn).play != Play::Once {
                playing.repeat();
            }
            painter.playing = Some(motion);
        }
        let stride = match motion {
            Motion::Walk => {
                (dragon.speed / Gait::Walk.speed()).clamp(*STRIDES.start(), *STRIDES.end())
            }
            Motion::Run => {
                (dragon.speed / Gait::Run.speed()).clamp(*STRIDES.start(), *STRIDES.end())
            }
            // The museum's pace can change under a clip already playing.
            _ if shown.is_some() => 1.0,
            _ => continue,
        };
        if let Some(playing) = player.animation_mut(node) {
            playing.set_speed(speed * stride * pace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lifts_its_nose_coming_in_and_is_level_once_down() {
        let lasts = ART.frames(Motion::Sink) as f32 * ART.hold(Motion::Sink);
        let mut d = Dragon::new(IVec2::ZERO);
        d.doing = super::super::Doing::Sinking;
        let at = |d: &mut Dragon, through: f32| {
            d.since = through * lasts;
            flaring(d)
        };
        assert_eq!(at(&mut d, 0.0), 0.0);
        assert_eq!(at(&mut d, FLARE[1]), 1.0);
        assert_eq!(at(&mut d, 1.0), 0.0);
        d.doing = super::super::Doing::Standing;
        assert_eq!(flaring(&d), 0.0);
    }
}
