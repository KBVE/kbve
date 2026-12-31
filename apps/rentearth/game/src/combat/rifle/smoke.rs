//! A smoke grenade: G tosses one; it pours fog that hides what is across it.
//! The model is QTP-Media-House's; see `source/props/smoke_grenade/CREDITS.md`.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{FogVolume, VolumetricFog, VolumetricLight};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::places::solid::Layer;
use crate::world::terrain::height;

#[path = "shots.rs"]
mod shots;

const MODEL: &str = "models/smoke-grenade/grenade.glb";
/// Seconds into the toss that the hand lets go, and where it is then, from
/// the feet.
pub const LET_GO: f32 = 0.43;
const HAND: Vec3 = Vec3::new(0.2, 1.46, 0.77);
/// Metres a second it leaves the hand at, and of that how much more is upward
/// than where the eye looks.
const THROWN: f32 = 13.0;
const LOBBED: f32 = 0.25;
const GRAVITY: f32 = 15.0;
/// Of its speed, what a bounce keeps across the ground and off it, and the
/// speed under which it lies still.
const SKIDS: f32 = 0.55;
const BOUNCES: f32 = 0.3;
const STILL: f32 = 0.8;
/// Seconds from the hand to the first smoke, and seconds it pours.
const FUSE: f32 = 1.6;
const POURS: f32 = 14.0;
/// Metres about a pouring grenade that its smoke hides, grown to over its
/// first seconds.
const CLOUD: f32 = 4.5;
/// Seconds the smoke takes to stand, and to thin once the grenade is spent.
const STANDS_IN: f32 = 4.0;
const THINS_IN: f32 = 6.0;
/// How thick it stands, as the fog's density, and texels along a side of its
/// shape.
const THICK: f32 = 0.6;
/// Where its billows stand about the grenade, as shares of how wide it is,
/// and how wide each is.
const BILLOWS: [Vec3; 4] = [
    Vec3::new(0.16, 0.14, 0.1),
    Vec3::new(-0.2, 0.14, 0.12),
    Vec3::new(0.02, 0.13, -0.22),
    Vec3::new(-0.02, 0.36, 0.0),
];
const BILLOW: f32 = 0.72;
/// How many times over the sun lights it, to make up for that shading.
const LIT: f32 = 9.0;
const SIDE: usize = 32;

pub struct SmokePlugin;

impl Plugin for SmokePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(shots::ShotsPlugin)
            .init_resource::<Smokes>()
            .add_systems(Startup, look)
            .add_systems(Update, (toss, fly, pour, marched).chain());
    }
}

/// Where smoke stands now.
#[derive(Resource, Default)]
pub struct Smokes(pub Vec<(Vec3, f32)>);

impl Smokes {
    /// Whether smoke stands between `from` and `to`, or about either.
    pub fn hides(&self, from: Vec3, to: Vec3) -> bool {
        self.0.iter().any(|(at, about)| {
            let along = to - from;
            let t = match along.length_squared() > 1e-6 {
                true => ((*at - from).dot(along) / along.length_squared()).clamp(0.0, 1.0),
                false => 0.0,
            };
            (from + along * t).distance(*at) < *about
        })
    }
}

/// The smoke's shape.
#[derive(Resource)]
struct Look(Handle<Image>);

/// A grenade in the air or on the ground.
#[derive(Component)]
struct Grenade {
    going: Vec3,
    since: f32,
    cloud: Vec<Entity>,
}

/// A grenade's smoke.
#[derive(Component)]
struct Cloud;

fn look(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(Look(images.add(shape())));
}

/// A number from nought to one for a lattice point.
fn dice(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    (h ^ (h >> 13)) as f32 / u32::MAX as f32
}

/// Noise between the lattice points, smoothed.
fn smooth(p: Vec3) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (cell.x as i32, cell.y as i32, cell.z as i32);
    let at = |i: i32, j: i32, k: i32| dice(x + i, y + j, z + k);
    let along = |j: i32, k: i32| at(0, j, k) + (at(1, j, k) - at(0, j, k)) * f.x;
    let across = |k: i32| along(0, k) + (along(1, k) - along(0, k)) * f.y;
    across(0) + (across(1) - across(0)) * f.z
}

/// How thick the smoke is at `p`, each of its parts from nought to one across
/// the volume.
fn thick(p: Vec3) -> f32 {
    let from = (p - Vec3::splat(0.5)) * 2.7;
    let billows = smooth(p * 4.0) * 0.55 + smooth(p * 9.0) * 0.3 + smooth(p * 19.0) * 0.15;
    let edge = 1.0 - (from.length() + (billows - 0.5) * 0.7).clamp(0.0, 1.0);
    (edge * 2.2).clamp(0.0, 1.0) * (0.55 + 0.9 * billows).min(1.0)
}

fn shape() -> Image {
    let n = SIDE;
    let data: Vec<u8> = (0..n * n * n)
        .map(|at| {
            let (i, j, k) = (at % n, at / n % n, at / (n * n));
            let p = (Vec3::new(i as f32, j as f32, k as f32) + 0.5) / n as f32;
            (thick(p) * 255.0).round() as u8
        })
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: n as u32,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        ..default()
    });
    image
}

/// The grenade leaves the hand as the toss reaches the top of its swing.
fn toss(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut was: Local<f32>,
    player: Query<(&Figure, &Transform), With<Player>>,
    eye: Query<&GlobalTransform, With<Eye>>,
) {
    let Ok((figure, feet)) = player.single() else {
        return;
    };
    let let_go = *was < LET_GO && figure.tossed >= LET_GO && figure.tossed < LET_GO + 0.5;
    *was = figure.tossed;
    if !let_go {
        return;
    }
    let turn = Quat::from_rotation_y(figure.yaw);
    let from = feet.translation + turn * Vec3::new(-HAND.x, HAND.y, -HAND.z);
    let ahead = eye
        .single()
        .map(|eye| *eye.forward())
        .unwrap_or(turn * Vec3::NEG_Z);
    let going = (ahead + Vec3::Y * LOBBED).normalize_or_zero() * THROWN;
    commands.spawn((
        Grenade {
            going,
            since: 0.0,
            cloud: Vec::new(),
        },
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
        Transform::from_translation(from),
    ));
}

/// Thrown, it falls, and bounces off the ground and off what stands on it.
fn fly(
    time: Res<Time>,
    solids: Option<SpatialQuery>,
    mut grenades: Query<(&mut Grenade, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut grenade, mut place) in &mut grenades {
        grenade.since += dt;
        if grenade.going == Vec3::ZERO {
            continue;
        }
        grenade.going.y -= GRAVITY * dt;
        let step = grenade.going * dt;
        let met = Dir3::new(step).ok().and_then(|way| {
            solids.as_ref()?.cast_ray(
                place.translation,
                way,
                step.length() + 0.06,
                true,
                &SpatialQueryFilter::from_mask(Layer::Prop),
            )
        });
        let off = match met {
            Some(hit) => Some(hit.normal),
            None => {
                let to = place.translation + step;
                (to.y < height(to.x, to.z) + 0.06).then_some(Vec3::Y)
            }
        };
        match off {
            Some(off) => {
                let into = grenade.going.dot(off);
                let across = grenade.going - off * into;
                grenade.going = across * SKIDS - off * into * BOUNCES;
                if grenade.going.length() < STILL {
                    grenade.going = Vec3::ZERO;
                }
            }
            None => place.translation += step,
        }
        let floor = height(place.translation.x, place.translation.z) + 0.06;
        place.translation.y = place.translation.y.max(floor);
        let spin = grenade.going.length() * 2.5 * dt;
        place.rotate_local_x(spin);
        place.rotate_local_z(spin * 0.6);
    }
}

/// A grenade's smoke, to be thickened and spread.
type Standing = (With<Cloud>, Without<Grenade>);

/// Its fuse out, it pours smoke.
fn pour(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut smokes: ResMut<Smokes>,
    mut grenades: Query<(Entity, &mut Grenade, &Transform)>,
    mut clouds: Query<(&mut FogVolume, &mut Transform), Standing>,
) {
    smokes.0.clear();
    for (entity, mut grenade, place) in &mut grenades {
        let pouring = grenade.since - FUSE;
        if pouring < 0.0 {
            continue;
        }
        if pouring > POURS + THINS_IN {
            for billow in grenade.cloud.drain(..) {
                commands.entity(billow).despawn();
            }
            commands.entity(entity).despawn();
            continue;
        }
        let come = (pouring / STANDS_IN).min(1.0);
        let stands = come * (1.0 - ((pouring - POURS) / THINS_IN).clamp(0.0, 1.0));
        let wide = CLOUD * 2.0 * (0.25 + 0.75 * come.sqrt()) * (1.0 + 0.04 * pouring);
        smokes.0.push((
            place.translation + Vec3::Y * wide * 0.2,
            wide * 0.5 * stands,
        ));
        if grenade.cloud.is_empty() {
            grenade.cloud = BILLOWS
                .iter()
                .map(|_| {
                    commands
                        .spawn((
                            Cloud,
                            FogVolume {
                                fog_color: Color::WHITE,
                                density_factor: 0.0,
                                density_texture: Some(look.0.clone()),
                                absorption: 0.05,
                                scattering: 0.95,
                                scattering_asymmetry: 0.3,
                                light_intensity: LIT,
                                ..default()
                            },
                            Transform::from_translation(place.translation),
                        ))
                        .id()
                })
                .collect();
        }
        for (n, (billow, off)) in grenade.cloud.iter().zip(BILLOWS).enumerate() {
            if let Ok((mut fog, mut spread)) = clouds.get_mut(*billow) {
                fog.density_factor = THICK * stands;
                spread.translation = place.translation + off * wide;
                spread.scale = Vec3::splat(wide * BILLOW);
                spread.rotation = Quat::from_rotation_y(
                    n as f32 * 1.7 + time.elapsed_secs() * (0.04 + 0.01 * n as f32),
                );
            }
        }
    }
}

/// The eye marches fog, and the sun lights it, only while smoke stands.
fn marched(
    mut commands: Commands,
    clouds: Query<(), With<Cloud>>,
    eyes: Query<(Entity, Has<VolumetricFog>), With<Eye>>,
    suns: Query<(Entity, Has<VolumetricLight>), With<DirectionalLight>>,
) {
    let stands = !clouds.is_empty();
    for (eye, marching) in &eyes {
        match (stands, marching) {
            (true, false) => {
                commands.entity(eye).insert(VolumetricFog {
                    ambient_intensity: 0.0,
                    step_count: 16,
                    jitter: 1.0,
                    ..default()
                });
            }
            (false, true) => {
                commands.entity(eye).remove::<VolumetricFog>();
            }
            _ => {}
        }
    }
    for (sun, lighting) in &suns {
        match (stands, lighting) {
            (true, false) => {
                commands.entity(sun).insert(VolumetricLight);
            }
            (false, true) => {
                commands.entity(sun).remove::<VolumetricLight>();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smoke_is_thick_in_its_middle_and_gone_at_its_edge() {
        assert!(thick(Vec3::splat(0.5)) > 0.5);
        let n = 12;
        for i in 0..=n {
            for j in 0..=n {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                for face in [
                    Vec3::new(0.0, u, v),
                    Vec3::new(1.0, u, v),
                    Vec3::new(u, 0.0, v),
                    Vec3::new(u, 1.0, v),
                    Vec3::new(u, v, 0.0),
                    Vec3::new(u, v, 1.0),
                ] {
                    assert_eq!(thick(face), 0.0, "{face}");
                }
            }
        }
    }

    #[test]
    fn smoke_hides_what_is_across_it_and_not_what_is_beside_it() {
        let smokes = Smokes(vec![(Vec3::new(0.0, 1.0, 0.0), 3.0)]);
        assert!(smokes.hides(Vec3::new(-10.0, 1.0, 0.0), Vec3::new(10.0, 1.0, 0.0)));
        assert!(smokes.hides(Vec3::new(1.0, 1.0, 0.0), Vec3::new(30.0, 1.0, 0.0)));
        assert!(!smokes.hides(Vec3::new(-10.0, 1.0, 6.0), Vec3::new(10.0, 1.0, 6.0)));
        assert!(!smokes.hides(Vec3::new(5.0, 1.0, 0.0), Vec3::new(30.0, 1.0, 0.0)));
    }
}
