//! The starship's look while its engines run, as the kit's flying blueprint
//! has it and its landed one has not (`states.json`): its reactors lit their
//! blue, coming up as the engines start, once the launch has it shut, and
//! going down as they stop on the way back down. Its gas burns as its mains'
//! flames (`jets.rs`, in the gas's colours). And the kit's haze (`city.json`'s
//! effects, its Niagara smoke): soft puffs drifting where it placed them, the
//! way each faces.

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;

use crate::craft::launch::{Launch, Rig};
use crate::craft::ship::Parked;
use crate::craft::starship::{folder, states};
use crate::places::scene::pieces::Placed;

/// Seconds into the launch the engines start (its door shut), and how fast
/// they come up and die down, as a rate.
pub const ENGINES_AT: f32 = crate::craft::launch::DOOR.1 - 0.3;
const SPOOL: f32 = 1.2;

pub struct StarshipFxPlugin;

impl Plugin for StarshipFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (fit, level, dress, glow, haze, dim_haze, headlight, flare)
                .chain()
                .in_set(crate::base::Phase::React),
        );
    }
}

/// On the ship's root: how far its engines are running, nought to one.
#[derive(Component, Default)]
pub struct Engines(pub f32);

/// The headlight: lumens at full by night (brought down by the eye's
/// opening, as the city's lamps are), metres it reaches, its cone, where it
/// stands in the hull's frame (under the cockpit's glass; the hull faces
/// +z), and how far it looks down.
const HEADLIGHT: f32 = 1.0e10;
const HEADLIGHT_REACH: f32 = 600.0;
const HEADLIGHT_CONE: (f32, f32) = (0.3, 0.6);
const HEADLIGHT_AT: Vec3 = Vec3::new(5.07, 5.5, 36.5);
const HEADLIGHT_DIP: f32 = 0.25;
/// Daylight under which it comes on, and over which it is fully off.
const DUSK: (f32, f32) = (0.12, 0.4);

/// On the ship's headlight.
#[derive(Component)]
struct Headlight;

/// The light its mains' flames throw on its stern: lumens flat out by day,
/// metres it reaches and where it stands in the hull's frame, astern.
const FLARE: f32 = 1.2e8;
const FLARE_REACH: f32 = 70.0;
const FLARE_AT: Vec3 = Vec3::new(0.0, 7.5, -33.0);
const FLARE_COLOUR: Color = Color::srgb(0.45, 0.7, 1.0);

/// On that light.
#[derive(Component)]
struct Flare;

/// On a mesh lit as the engines run: its emissive at full.
#[derive(Component)]
struct Glows(LinearRgba);

/// Puffs a second from each vent, seconds each lives, metres a second it
/// drifts and how wide it grows, and how thick it is at its thickest.
const PUFFS: f32 = 1.5;
const PUFF_LIFE: f32 = 4.0;
const PUFF_DRIFT: f32 = 0.35;
const PUFF_SIZE: (f32, f32) = (0.6, 2.4);
const PUFF_THICK: f32 = 0.09;
/// Shades a puff fades through, each its own material.
const SHADES: usize = 24;

/// Where the kit's smoke rises, in the ship's frame, and the way it drifts.
#[derive(Component)]
struct Vent {
    way: Vec3,
    due: f32,
}

/// A puff of it: seconds lived, and the way it drifts.
#[derive(Component)]
struct Puff {
    age: f32,
    way: Vec3,
}

/// The puffs' quad and their shades, thickest first.
#[derive(Resource)]
struct HazeLook {
    quad: Handle<Mesh>,
    shades: Vec<Handle<StandardMaterial>>,
}

const HAZE: Vec3 = Vec3::new(0.85, 0.88, 0.92);

/// The haze, unlit, let down by as much as the eye's exposure opens under a
/// roof, so it is no brighter indoors than out.
fn dim_haze(
    roofed: Res<crate::world::sky::Roofed>,
    look: Option<Res<HazeLook>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut was: Local<f32>,
) {
    let Some(look) = look else {
        return;
    };
    if (roofed.0 - *was).abs() < 0.02 && !look.is_added() {
        return;
    }
    *was = roofed.0;
    let rgb = HAZE * crate::world::sky::opened_by(roofed.0).recip();
    for shade in &look.shades {
        if let Some(mut material) = materials.get_mut(shade) {
            let alpha = material.base_color.alpha();
            material.base_color = Color::srgba(rgb.x, rgb.y, rgb.z, alpha);
        }
    }
}

/// The kit's effects as the bake placed them.
#[derive(serde::Deserialize)]
struct Effects {
    #[serde(default)]
    effects: Vec<EffectAt>,
}

#[derive(serde::Deserialize)]
struct EffectAt {
    at: [f32; 3],
    quat: [f32; 4],
}

/// A soft round spot, white, its alpha falling off to its edge.
fn spot() -> Image {
    const SIDE: u32 = 64;
    let mut data = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIDE as f32 * 2.0 - Vec2::ONE;
            let a = (1.0 - d.length()).clamp(0.0, 1.0).powf(1.6);
            data.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

fn fit(
    mut commands: Commands,
    rig: Option<Res<Rig>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut meshes, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<Image>>),
    mut done: Local<bool>,
) {
    let (false, Some(rig), Some(_)) = (*done, rig, states()) else {
        return;
    };
    *done = true;
    commands.entity(rig.root).insert(Engines::default());
    commands.spawn((
        Name::new("headlight"),
        Headlight,
        SpotLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            intensity: 0.0,
            range: HEADLIGHT_REACH,
            inner_angle: HEADLIGHT_CONE.0,
            outer_angle: HEADLIGHT_CONE.1,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(HEADLIGHT_AT)
            .looking_to(Vec3::new(0.0, -HEADLIGHT_DIP, 1.0), Vec3::Y),
        ChildOf(rig.hull),
    ));
    commands.spawn((
        Name::new("engine flare"),
        Flare,
        PointLight {
            color: FLARE_COLOUR,
            intensity: 0.0,
            range: FLARE_REACH,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(FLARE_AT),
        ChildOf(rig.hull),
    ));
    let placed: Option<Effects> =
        crate::base::kept::read(&crate::assets_dir().join(format!("{}/city.json", folder())));
    let vents = placed.map(|p| p.effects).unwrap_or_default();
    if !vents.is_empty() {
        let texture = images.add(spot());
        let shades = (0..SHADES)
            .map(|n| {
                let thick = PUFF_THICK * (1.0 - n as f32 / SHADES as f32);
                materials.add(StandardMaterial {
                    base_color: Color::srgba(HAZE.x, HAZE.y, HAZE.z, thick),
                    base_color_texture: Some(texture.clone()),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .collect();
        commands.insert_resource(HazeLook {
            quad: meshes.add(Rectangle::new(1.0, 1.0)),
            shades,
        });
        for (n, vent) in vents.iter().enumerate() {
            let turn = Quat::from_array(vent.quat).normalize();
            commands.spawn((
                Name::new("haze"),
                Vent {
                    way: turn * Vec3::Z,
                    due: n as f32 * 0.37,
                },
                Transform::from_translation(Vec3::from_array(vent.at)),
                Visibility::default(),
                ChildOf(rig.hull),
            ));
        }
    }
}

/// The engines run once the ship is shut and while it is flown.
fn level(time: Res<Time>, launch: Res<Launch>, mut roots: Query<(&mut Engines, Has<Parked>)>) {
    for (mut engines, parked) in &mut roots {
        let on = !parked || launch.t >= ENGINES_AT;
        let wanted = if on { 1.0 } else { 0.0 };
        let next = engines.0 + (wanted - engines.0) * (1.0 - (-SPOOL * time.delta_secs()).exp());
        let next = if (next - wanted).abs() < 1e-3 {
            wanted
        } else {
            next
        };
        if next != engines.0 {
            engines.0 = next;
        }
    }
}

/// The reactors' meshes given an emissive of their own as their glTFs come
/// in.
#[allow(clippy::type_complexity)]
fn dress(
    mut commands: Commands,
    fresh: Query<
        (Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>),
        Added<GltfMaterialName>,
    >,
    up: Query<(&ChildOf, Option<&Placed>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(states) = states() else {
        return;
    };
    for (mesh, name, material) in &fresh {
        // The placement it is part of.
        let (mut at, mut piece) = (mesh, None);
        while let Ok((parent, placed)) = up.get(at) {
            if let Some(placed) = placed {
                piece = Some(placed.piece.as_str());
                break;
            }
            at = parent.parent();
        }
        let Some(lit) = states
            .lit
            .iter()
            .find(|l| Some(l.piece.as_str()) == piece && l.material == name.0)
        else {
            continue;
        };
        let Some(mut own) = materials.get(&material.0).cloned() else {
            continue;
        };
        let [r, g, b] = lit.colour;
        let full = LinearRgba::rgb(r, g, b) * lit.intensity;
        own.base_color = Color::BLACK;
        own.emissive = LinearRgba::BLACK;
        commands
            .entity(mesh)
            .insert((MeshMaterial3d(materials.add(own)), Glows(full)));
    }
}

/// Lit as far as the engines run.
fn glow(
    engines: Query<&Engines>,
    glows: Query<(&Glows, &MeshMaterial3d<StandardMaterial>)>,
    fresh: Query<(), Added<Glows>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut was: Local<f32>,
) {
    let level = engines.iter().next().map_or(0.0, |e| e.0);
    if (level - *was).abs() <= 1e-4 && fresh.is_empty() {
        return;
    }
    *was = level;
    for (Glows(full), material) in &glows {
        if let Some(mut own) = materials.get_mut(&material.0) {
            own.emissive = *full * level;
        }
    }
}

/// The haze: puffs let out of each vent, drifting and spreading as they thin,
/// turned to face the eye.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn haze(
    mut commands: Commands,
    time: Res<Time>,
    look: Option<Res<HazeLook>>,
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    mut vents: Query<(&mut Vent, &Transform, &ChildOf), Without<Puff>>,
    mut puffs: Query<
        (
            Entity,
            &mut Puff,
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
            &ChildOf,
        ),
        Without<Vent>,
    >,
    bearers: Query<&GlobalTransform, (Without<Puff>, Without<Vent>)>,
) {
    let Some(look) = look else {
        return;
    };
    let dt = time.delta_secs();
    for (mut vent, at, parent) in &mut vents {
        vent.due -= dt;
        if vent.due > 0.0 {
            continue;
        }
        vent.due += 1.0 / PUFFS;
        commands.spawn((
            Name::new("puff"),
            Puff {
                age: 0.0,
                way: vent.way,
            },
            Mesh3d(look.quad.clone()),
            MeshMaterial3d(look.shades[0].clone()),
            Transform::from_translation(at.translation).with_scale(Vec3::splat(PUFF_SIZE.0)),
            bevy::light::NotShadowCaster,
            ChildOf(parent.parent()),
        ));
    }
    let eye = eye.single().ok().map(|e| e.translation());
    for (puff, mut state, mut at, mut material, parent) in &mut puffs {
        state.age += dt;
        let share = state.age / PUFF_LIFE;
        if share >= 1.0 {
            commands.entity(puff).despawn();
            continue;
        }
        at.translation += (state.way * PUFF_DRIFT + Vec3::Y * PUFF_DRIFT * 0.5) * dt;
        at.scale = Vec3::splat(PUFF_SIZE.0 + (PUFF_SIZE.1 - PUFF_SIZE.0) * share);
        // Thickest a share in, thinning to nothing.
        let thick = (share / 0.2).min(1.0) * (1.0 - share);
        let shade = ((1.0 - thick) * (SHADES - 1) as f32).round() as usize;
        if material.0 != look.shades[shade] {
            material.0 = look.shades[shade].clone();
        }
        if let (Some(eye), Ok(bearer)) = (eye, bearers.get(parent.parent())) {
            let world = bearer.transform_point(at.translation);
            let facing = Transform::from_translation(world)
                .looking_at(eye, Vec3::Y)
                .rotation;
            at.rotation = bearer.rotation().inverse() * facing;
        }
    }
}

/// The flames' light as hard as they burn.
fn flare(
    day: Option<Res<crate::world::sky::Day>>,
    feel: Option<Res<crate::craft::feel::Feel>>,
    mut lamps: Query<&mut PointLight, With<Flare>>,
) {
    let (Some(day), Some(feel)) = (day, feel) else {
        return;
    };
    let lumens = FLARE * (feel.power + 0.5 * feel.drive) / day.gain().sqrt();
    for mut lamp in &mut lamps {
        if (lamp.intensity - lumens).abs() > lumens.max(1.0) * 0.01 {
            lamp.intensity = lumens;
        }
    }
}

/// The headlight burns as the engines run and the day goes, at its lumens
/// over the eye's opening.
fn headlight(
    day: Option<Res<crate::world::sky::Day>>,
    engines: Query<&Engines>,
    mut lamps: Query<&mut SpotLight, With<Headlight>>,
) {
    let Some(day) = day else {
        return;
    };
    let running = engines.iter().next().map_or(0.0, |e| e.0);
    let dark = 1.0 - ((day.light() - DUSK.0) / (DUSK.1 - DUSK.0)).clamp(0.0, 1.0);
    let lumens = HEADLIGHT * running * dark / day.gain();
    for mut lamp in &mut lamps {
        if (lamp.intensity - lumens).abs() > lumens.max(1.0) * 0.01 {
            lamp.intensity = lumens;
        }
    }
}
