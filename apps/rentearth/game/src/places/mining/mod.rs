//! Ore, and the mining of it: outcrops laid about the eye on a planet's
//! land (`lode`), shaped (`rock`), mined by anyone with a pick (`work`,
//! `swing`, `dust`, `hud`) and kept (`keep`).

mod dust;
mod hud;
mod keep;
pub mod lode;
mod rock;
mod swing;
pub mod work;

use std::collections::{HashMap, HashSet};

use avian3d::prelude::Collider;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::image::ImageLoaderSettings;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use kbve_i18n::I18n;

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press, Usable};
use crate::base::{Offload, Phase};
use crate::items::kinds::ItemDefs;
use crate::ui::language::keys::mining as words;
use crate::world::planet::Globe;
use lode::{Key, Kinds, Outcrop};
use rock::{Rock, SHAPES, STAGES};
use work::{Blow, Mine, Mining, Shapes, Vein, Veins, named, now};

/// Metres out outcrops are drawn, the last of it fading.
const DRAWN: f32 = 900.0;
const FADE: f32 = 150.0;
/// Metres the eye goes before they are looked for again, and up past which
/// they are not.
const MOVED: f64 = 50.0;
const HIGH: f32 = 2_500.0;
/// How many are set down a frame.
const SET_DOWN: usize = 12;
/// Seconds between looks at whether a vein has grown back.
const GROWS: f32 = 1.0;
/// What a step away from a vein, or a hop, is asked with.
const STEPS: [KeyCode; 9] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
];

pub struct MiningPlugin;

impl Plugin for MiningPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laid>()
            .init_resource::<Veins>()
            .init_resource::<Shapes>()
            .add_message::<Mine>()
            .add_message::<Blow>()
            .add_systems(Startup, (keep::load, swing::forge, dust::ready, draw))
            .add_systems(Update, (looked, lay).chain())
            .add_systems(
                Update,
                (
                    keep::recall,
                    ask,
                    step_away,
                    work::begin,
                    work::work,
                    swing::grip,
                    dust::burst,
                    dust::drift,
                    show,
                    hud::plate,
                )
                    .chain()
                    .in_set(Phase::React),
            )
            .add_systems(PostUpdate, swing::swing.in_set(Phase::Bend))
            .add_systems(Last, keep::write);
    }
}

/// What outcrops are drawn with: each shape's rock, what of it is solid, and
/// each kind's ore on each shape, from whole to nearly gone.
#[derive(Resource)]
pub struct Looks {
    rocks: Vec<(Handle<Mesh>, Collider)>,
    ores: Vec<Vec<[Handle<Mesh>; STAGES]>>,
    stone: [Handle<StandardMaterial>; 2],
    ore: Vec<Handle<StandardMaterial>>,
}

impl Looks {
    /// The stone of a body, and a kind's ore.
    fn of(
        &self,
        body: usize,
        kind: usize,
    ) -> (&Handle<StandardMaterial>, &Handle<StandardMaterial>) {
        (&self.stone[body.min(1)], &self.ore[kind])
    }
}

struct Shaped {
    rocks: Vec<(Mesh, Option<Collider>)>,
    ores: Vec<Vec<[Mesh; STAGES]>>,
    pictures: [Image; 3],
}

/// The rock's pictures on their way, and all an outcrop is drawn with made
/// from them.
#[derive(Resource)]
struct Drawing {
    pictures: [Handle<Image>; 3],
    making: Offload<Shaped>,
}

fn draw(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Drawing {
        pictures: [("color", true), ("normal", false), ("arm", false)].map(|(of, srgb)| {
            let picture = format!("textures/rock_face_03/1k/{of}.jpg");
            match srgb {
                true => assets.load(picture),
                false => assets
                    .load_builder()
                    .with_settings(|s: &mut ImageLoaderSettings| s.is_srgb = false)
                    .load(picture),
            }
        }),
        making: Offload::default(),
    });
}

/// The ground loads the same pictures to its own ends: these are copies, that
/// repeat and have mips.
fn shaped(mut pictures: [Image; 3]) -> Shaped {
    let [colour, normal, arm] = &mut pictures;
    for (image, format) in [
        (colour, TextureFormat::Rgba8UnormSrgb),
        (normal, TextureFormat::Rgba8Unorm),
        (arm, TextureFormat::Rgba8Unorm),
    ] {
        image.texture_descriptor.format = format;
        image.texture_view_descriptor = None;
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        crate::actors::model::mipmapped(image);
    }
    let rocks: Vec<Rock> = (0..SHAPES).map(Rock::shaped).collect();
    Shaped {
        ores: Kinds::get()
            .all
            .iter()
            .map(|kind| {
                (rocks.iter().enumerate())
                    .map(|(nth, rock)| rock.ore(nth, kind.crystal, kind.colours))
                    .collect()
            })
            .collect(),
        rocks: rocks.iter().map(|r| (r.mesh(), r.collider())).collect(),
        pictures,
    }
}

fn looked(
    mut commands: Commands,
    drawing: Option<ResMut<Drawing>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(mut drawing) = drawing else {
        return;
    };
    if !drawing.making.busy()
        && let [Some(a), Some(b), Some(c)] = drawing.pictures.each_ref().map(|p| images.get(p))
    {
        let pictures = [a, b, c].map(Image::clone);
        drawing.making.start(move || shaped(pictures));
    }
    let Some(shaped) = drawing.making.done() else {
        return;
    };
    commands.remove_resource::<Drawing>();
    let [colour, normal, arm] = shaped.pictures.map(|picture| images.add(picture));
    let stone = [Color::srgb(0.95, 0.95, 0.97), Color::srgb(0.7, 0.6, 0.55)].map(|tint| {
        materials.add(StandardMaterial {
            base_color: tint,
            base_color_texture: Some(colour.clone()),
            normal_map_texture: Some(normal.clone()),
            occlusion_texture: Some(arm.clone()),
            metallic_roughness_texture: Some(arm.clone()),
            perceptual_roughness: 1.0,
            metallic: 0.0,
            ..default()
        })
    });
    let ore = Kinds::get()
        .all
        .iter()
        .map(|kind| {
            let lit = kind.colours[0] * 0.5 + kind.colours[1] * 0.5;
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: if kind.crystal { 0.12 } else { 0.38 },
                metallic: if kind.crystal { 0.0 } else { 0.55 },
                reflectance: 0.7,
                emissive: lit * kind.glow * 0.3,
                ..default()
            })
        })
        .collect();
    commands.insert_resource(Looks {
        rocks: shaped
            .rocks
            .into_iter()
            .map(|(mesh, solid)| {
                let solid = solid.unwrap_or_else(|| Collider::sphere(0.8));
                (meshes.add(mesh), solid)
            })
            .collect(),
        ores: shaped
            .ores
            .into_iter()
            .map(|shapes| {
                let shapes = shapes.into_iter();
                shapes
                    .map(|stages| stages.map(|mesh| meshes.add(mesh)))
                    .collect()
            })
            .collect(),
        stone,
        ore,
    });
}

/// The outcrops set down, of which body's land.
#[derive(Resource, Default)]
struct Laid {
    of: Option<(usize, u32)>,
    down: HashMap<Key, Entity>,
    finding: Offload<Vec<Outcrop>>,
    waiting: Vec<Outcrop>,
    /// Where they were last looked for about.
    about: Option<DVec3>,
}

/// On the ore of an outcrop: how far gone it is drawn.
#[derive(Component)]
struct Ore(usize);

/// Outcrops set down about the eye, and taken up behind it.
#[allow(clippy::too_many_arguments)]
fn lay(
    mut commands: Commands,
    mut laid: ResMut<Laid>,
    looks: Option<Res<Looks>>,
    globe: Res<Globe>,
    space: Option<Res<crate::world::space::Space>>,
    defs: Res<ItemDefs>,
    tongue: Res<I18n>,
    eye: Query<&GlobalTransform, With<Eye>>,
) {
    let (Some(looks), Ok(eye)) = (looks, eye.single()) else {
        return;
    };
    let laid = &mut *laid;
    let of = (globe.body, globe.land.seed);
    if laid.of != Some(of) {
        for (_, outcrop) in laid.down.drain() {
            commands.entity(outcrop).try_despawn();
        }
        laid.finding.cancel();
        laid.waiting.clear();
        laid.about = None;
        laid.of = Some(of);
    }
    if space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    if let Some(found) = laid.finding.done() {
        let kept: HashSet<Key> = found.iter().map(|o| o.key).collect();
        laid.down.retain(|key, outcrop| {
            let keep = kept.contains(key);
            if !keep {
                commands.entity(*outcrop).try_despawn();
            }
            keep
        });
        laid.waiting = found;
        laid.waiting.retain(|o| !laid.down.contains_key(&o.key));
    }
    let eye = eye.translation();
    let about = globe.out_ground(eye) - globe.centre;
    let moved = laid.about.is_none_or(|was| was.distance(about) > MOVED);
    if moved && !laid.finding.busy() && eye.y < HIGH {
        laid.about = Some(about);
        let globe = *globe;
        laid.finding
            .start(move || lode::lodes(&globe, about, f64::from(DRAWN)));
    }
    for _ in 0..laid.waiting.len().min(SET_DOWN) {
        let Some(outcrop) = laid.waiting.pop() else {
            break;
        };
        let Some(at) = globe.back_ground(outcrop.at) else {
            continue;
        };
        let entity = set_down(&mut commands, &looks, &globe, &outcrop, at);
        commands
            .entity(entity)
            .insert(called(&tongue, &defs, outcrop.kind, true));
        laid.down.insert(outcrop.key, entity);
    }
}

/// What the cursor calls a vein.
fn called(tongue: &I18n, defs: &ItemDefs, kind: usize, ore: bool) -> Usable {
    let named = named(defs, &Kinds::get().all[kind].ore);
    let key = if ore { words::VEIN } else { words::SPENT };
    Usable(tongue.fmt(key, &[("ore", &named)]))
}

fn set_down(
    commands: &mut Commands,
    looks: &Looks,
    globe: &Globe,
    outcrop: &Outcrop,
    at: Vec3,
) -> Entity {
    let key = outcrop.key;
    let shape = ((key.roll(31) * SHAPES as f32) as usize).min(SHAPES - 1);
    let up = globe
        .turned_ground(outcrop.up)
        .lerp(Vec3::Y, 0.4)
        .normalize();
    let turn = Quat::from_rotation_arc(Vec3::Y, up)
        * Quat::from_rotation_y(key.roll(32) * std::f32::consts::TAU);
    let (rock, solid) = &looks.rocks[shape];
    let (stone, ore) = looks.of(globe.body, outcrop.kind);
    let drawn = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: DRAWN - FADE..DRAWN,
        use_aabb: false,
    };
    commands
        .spawn((
            Name::new("outcrop"),
            Vein {
                key,
                kind: outcrop.kind,
                shape,
            },
            Transform {
                translation: at,
                rotation: turn,
                scale: Vec3::splat(0.9 + 0.45 * key.roll(33)),
            },
            Visibility::default(),
            super::solid::prop(solid.clone()),
            children![
                (
                    Mesh3d(rock.clone()),
                    MeshMaterial3d(stone.clone()),
                    drawn.clone(),
                ),
                (
                    Ore(0),
                    Mesh3d(looks.ores[outcrop.kind][shape][0].clone()),
                    MeshMaterial3d(ore.clone()),
                    drawn,
                ),
            ],
        ))
        .id()
}

/// Each vein drawn with the ore it has left, and called worked out with
/// none.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    time: Res<Time>,
    looks: Option<Res<Looks>>,
    worked: Res<Veins>,
    defs: Res<ItemDefs>,
    tongue: Res<I18n>,
    mut veins: Query<(&Vein, &Children, &mut Usable)>,
    mut ores: Query<(&mut Ore, &mut Mesh3d, &mut Visibility)>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < GROWS && !worked.is_changed() && !tongue.is_changed() {
        return;
    }
    *since = 0.0;
    let Some(looks) = looks else {
        return;
    };
    let now = now();
    for (vein, children, mut usable) in &mut veins {
        let kind = &Kinds::get().all[vein.kind];
        let left = worked.left(vein.key, kind, now);
        let stage = STAGES - (left * STAGES as u32).div_ceil(kind.holds) as usize;
        if tongue.is_changed() {
            *usable = called(&tongue, &defs, vein.kind, left > 0);
        }
        for child in children {
            let Ok((mut ore, mut mesh, mut seen)) = ores.get_mut(*child) else {
                continue;
            };
            if ore.0 == stage {
                continue;
            }
            ore.0 = stage;
            match looks.ores[vein.kind][vein.shape].get(stage) {
                Some(whole) => {
                    mesh.0 = whole.clone();
                    *seen = Visibility::Inherited;
                }
                None => *seen = Visibility::Hidden,
            }
            *usable = called(&tongue, &defs, vein.kind, left > 0);
        }
    }
}

/// The player clicking a vein in reach asks to mine it.
fn ask(
    press: Res<Press>,
    pointed: Res<Pointed>,
    veins: Query<(), With<Vein>>,
    player: Query<Entity, (With<Player>, With<Figure>)>,
    mut asks: MessageWriter<Mine>,
) {
    if let Some(vein) = pointed.clicked(&press)
        && veins.contains(vein)
        && let Ok(who) = player.single()
    {
        asks.write(Mine { who, vein });
    }
}

/// The player walking off leaves it.
fn step_away(keys: Res<ButtonInput<KeyCode>>, mut player: Query<&mut Mining, With<Player>>) {
    if let Ok(mut mining) = player.single_mut()
        && !mining.done
        && keys.any_pressed(STEPS)
    {
        mining.done = true;
    }
}
