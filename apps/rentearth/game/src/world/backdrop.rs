//! Deep space: the Milky Way and the nebulae along it, baked once into a cube
//! off the thread the first time the ship is out of the air, and the Sun with
//! its corona before them and its glare over all that is drawn
//! (`backdrop.wesl`).

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::actors::camera::{Eye, Followed};
use crate::base::Offloads;
use crate::world::planet::Globe;
use crate::world::sky::{Day, TILT};
use crate::world::space::{Bodies, SPACE_AT, Space};

const SHADER: Handle<Shader> = uuid_handle!("0c6f2d8b-4e17-4a93-b2d5-7f81a6c3e950");
/// The frame's word to the shaders out of the air ([`Told`]).
pub const TOLD: Handle<ShaderBuffer> = uuid_handle!("93b1e7f4-28d6-4c0a-9f35-e60c4d7ab218");
/// Texels across a face of the cube.
const SIDE: u32 = 640;
/// Metres off the eye the dome it is drawn on stands.
const DOME: f32 = 900.0;
/// Metres up by which all of it is seen.
const ALL_FROM: f32 = 45_000.0;
/// Radians the Sun's disk is drawn across from its middle: wider than the
/// true one, which is ten pixels.
const DISK: f32 = 0.0085;
/// The most light the cube holds, of the screen's white.
const BRIGHTEST: f32 = 0.2;
/// The way out of the Milky Way's plane, as the dome's own band has it
/// (`cloud_march.wesl`), and toward its middle.
const PLANE: Vec3 = Vec3::new(0.42, 0.55, 0.72);
const HEART: Vec3 = Vec3::new(0.8, -0.6, -0.1);

pub struct BackdropPlugin;

impl Plugin for BackdropPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Backdrop>::default())
            .init_resource::<Baking>()
            .add_systems(Startup, compile)
            .add_systems(Update, bake)
            .add_systems(PostUpdate, show.in_set(crate::base::Phase::Framed));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Backdrop {
    #[storage(0, read_only)]
    told: Handle<ShaderBuffer>,
    #[texture(1, dimension = "cube")]
    #[sampler(2)]
    sky: Handle<Image>,
    /// x: over all that is drawn, the glare alone.
    #[uniform(3)]
    glare: Vec4,
}

impl Material for Backdrop {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    /// Behind all else that lets light through, its glare over it.
    fn depth_bias(&self) -> f32 {
        match self.glare.x > 0.5 {
            true => 1.0e9,
            false => -1.1e7,
        }
    }

    /// The shader leaves out what stands in front of it.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

/// On the dome, with whether it is the Sun's glare.
#[derive(Component)]
struct Dome {
    glare: bool,
}

#[derive(Resource, Default)]
struct Baking {
    faces: Offloads<(usize, Vec<u8>)>,
    made: Vec<(usize, Vec<u8>)>,
    asked: bool,
}

fn compile(mut shaders: ResMut<Assets<Shader>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("backdrop.wesl"),
            "rentearth/backdrop.wesl".to_owned(),
        ),
    );
    crate::base::held::put_all(&mut buffers, &TOLD, &Told::default().held());
}

/// The cube begun the first time the ship is out of the air, and the domes
/// put up once all its faces are in.
fn bake(
    mut commands: Commands,
    space: Res<Space>,
    mut baking: ResMut<Baking>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Assets<Backdrop>>,
) {
    if !baking.asked {
        if space.at.is_none() {
            return;
        }
        baking.asked = true;
        for face in 0..6 {
            baking.faces.start(move || (face, baked(face, SIDE)));
        }
        return;
    }
    if baking.faces.is_empty() {
        return;
    }
    let made = baking.faces.done();
    baking.made.extend(made);
    if baking.made.len() < 6 {
        return;
    }
    let mut faces = std::mem::take(&mut baking.made);
    faces.sort_by_key(|(face, _)| *face);
    let sky = images.add(cube(
        faces.into_iter().flat_map(|(_, texels)| texels).collect(),
    ));
    let sphere = Sphere::new(DOME).mesh().uv(32, 18);
    let Ok(sphere) = sphere.with_inverted_winding() else {
        return;
    };
    let dome = meshes.add(sphere);
    for glare in [false, true] {
        commands.spawn((
            Name::new(["deep space", "the sun's glare"][usize::from(glare)]),
            Dome { glare },
            crate::world::space::Aloft,
            crate::world::anchor::Unmoored,
            Mesh3d(dome.clone()),
            MeshMaterial3d(looks.add(Backdrop {
                told: TOLD,
                sky: sky.clone(),
                glare: Vec4::X * f32::from(u8::from(glare)),
            })),
            Visibility::Hidden,
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

fn cube(texels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// What the shaders out of the air are told each frame.
#[derive(Default)]
struct Told {
    toward_sun: Vec3,
    /// How much of the Sun is lit, and how much of it no planet hides.
    sun: f32,
    clear: f32,
    lux: f32,
    /// How far the stars have gone round their axis.
    turn: f32,
    fade: f32,
    /// The planet the world is on, as drawn.
    planet: Vec4,
}

impl Told {
    fn held(&self) -> [Vec4; 4] {
        let axis = Quat::from_rotation_x(TILT.to_radians()) * Vec3::Z;
        [
            self.toward_sun.extend(self.sun),
            axis.extend(self.turn),
            Vec4::new(self.fade, self.clear, DISK, self.lux),
            self.planet,
        ]
    }
}

/// Of the Sun, toward `sun`, how much a ball `radius` across its middle and
/// `to` from the eye leaves seen.
fn unhidden(sun: Vec3, to: Vec3, radius: f32) -> f32 {
    let away = to.length().max(1.0);
    let wide = (radius / away).clamp(0.0, 1.0).asin();
    let apart = sun.angle_between(to);
    smooth((apart - wide + DISK) / (2.0 * DISK))
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How much of deep space is seen `up` metres over the ground.
pub fn shown(up: f32) -> f32 {
    smooth((up - SPACE_AT) / (ALL_FROM - SPACE_AT))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    globe: Res<Globe>,
    (space, bodies, day): (Res<Space>, Option<Res<Bodies>>, Res<Day>),
    eye: Query<&Transform, (With<Eye>, Without<Dome>)>,
    anchor: Query<&Transform, (With<Followed>, Without<Dome>, Without<Eye>)>,
    mut domes: Query<(&Dome, &mut Transform, &mut Visibility)>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let (Some(at), Some(bodies), Ok(eye), Ok(anchor)) =
        (space.at, bodies, eye.single(), anchor.single())
    else {
        for (_, _, mut seen) in &mut domes {
            seen.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let from = at + globe.planetward(eye.translation - anchor.translation);
    let toward_sun = day.sun();
    let clear = (bodies.0.iter())
        .map(|body| {
            unhidden(
                toward_sun,
                globe.turned(body.centre - from),
                body.radius as f32,
            )
        })
        .fold(1.0, f32::min);
    let up = bodies.clearance(from) as f32;
    let told = Told {
        toward_sun,
        sun: 1.0,
        clear,
        lux: bevy::light::light_consts::lux::RAW_SUNLIGHT,
        turn: day.month * std::f32::consts::TAU + crate::world::spin::now() as f32,
        fade: shown(up),
        planet: space.ball.map_or(Vec4::ZERO, |ball| {
            let radius = bodies.0.get(globe.body).map_or(0.0, |body| body.radius);
            ball.centre.extend(radius as f32 * ball.scale)
        }),
    };
    crate::base::held::put_all(&mut buffers, &TOLD, &told.held());
    let glares = told.fade * told.sun * clear > 0.0 && eye.forward().dot(toward_sun) > 0.0;
    for (dome, mut at, mut seen) in &mut domes {
        at.set_if_neq(Transform::from_translation(eye.translation));
        seen.set_if_neq(match told.fade > 0.0 && (!dome.glare || glares) {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

fn dice(cell: IVec3, seed: u32) -> f32 {
    let mut h = (cell.x as u32).wrapping_mul(0x9e37_79b1)
        ^ (cell.y as u32).wrapping_mul(0x85eb_ca77)
        ^ (cell.z as u32).wrapping_mul(0xc2b2_ae3d)
        ^ seed.wrapping_mul(0x27d4_eb2f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise at `p`, nought to one.
pub fn noise(p: Vec3, seed: u32) -> f32 {
    let floor = p.floor();
    let c = floor.as_ivec3();
    let f = p - floor;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let at = |x, y, z| dice(c + IVec3::new(x, y, z), seed);
    let along = |y, z| at(0, y, z).lerp(at(1, y, z), f.x);
    let face = |z| along(0, z).lerp(along(1, z), f.y);
    face(0).lerp(face(1), f.z)
}

/// [`noise`] at `octaves` sizes, each half the last, nought to one.
pub fn fbm(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let turn = Quat::from_axis_angle(Vec3::new(0.48, 0.6, 0.64), 1.1);
    let (mut q, mut amp, mut sum, mut whole) = (p, 0.5, 0.0, 0.0);
    for n in 0..octaves {
        sum += noise(q, seed.wrapping_add(n)) * amp;
        whole += amp;
        q = turn * q * 2.03;
        amp *= 0.55;
    }
    sum / whole
}

/// A nebula: the way to it, radians it spreads, its thin gas's colour and its
/// heart's.
struct Nebula {
    way: Vec3,
    wide: f32,
    outer: Vec3,
    heart: Vec3,
    seed: u32,
}

const NEBULAE: [Nebula; 4] = [
    Nebula {
        way: Vec3::new(0.75, -0.1, -0.35),
        wide: 0.42,
        outer: Vec3::new(0.1, 0.22, 0.42),
        heart: Vec3::new(0.62, 0.3, 0.34),
        seed: 11,
    },
    Nebula {
        way: Vec3::new(-0.55, 0.75, -0.25),
        wide: 0.34,
        outer: Vec3::new(0.06, 0.26, 0.32),
        heart: Vec3::new(0.3, 0.55, 0.6),
        seed: 29,
    },
    Nebula {
        way: Vec3::new(-0.7, -0.35, 0.65),
        wide: 0.38,
        outer: Vec3::new(0.3, 0.12, 0.2),
        heart: Vec3::new(0.7, 0.44, 0.26),
        seed: 47,
    },
    Nebula {
        way: Vec3::new(0.25, 0.35, 0.9),
        wide: 0.3,
        outer: Vec3::new(0.12, 0.14, 0.36),
        heart: Vec3::new(0.4, 0.36, 0.66),
        seed: 71,
    },
];

/// The light of the sky along `way`, of the screen's white, and how thick
/// with faint stars it is there.
fn sky(way: Vec3) -> (Vec3, f32) {
    let bent = Vec3::new(
        fbm(way * 2.1, 3, 101),
        fbm(way * 2.1, 3, 131),
        fbm(way * 2.1, 3, 151),
    ) - 0.5;
    let plane = PLANE.normalize();
    let heart = (HEART - plane * HEART.dot(plane)).normalize();
    let off = way.dot(plane) + bent.x * 0.1;
    let bulge = smooth((way.dot(heart) + 0.25) / 1.2);
    let band = (-(off / (0.13 + 0.1 * bulge)).powi(2)).exp();
    let clumps = fbm(way * 8.0 + bent * 4.0, 6, 3);
    let lanes = fbm(way * 10.0 + bent * 6.0, 6, 7);
    let dust = smooth((lanes - 0.45) / 0.11) * (-((off - 0.015) / 0.075).powi(2)).exp();
    let milk = band * (0.25 + 0.75 * bulge) * smooth((clumps - 0.36) / 0.34) * (1.0 - 0.94 * dust);
    let tint = Vec3::new(0.62, 0.72, 1.0).lerp(Vec3::new(1.0, 0.8, 0.58), bulge * band);
    let mut light = tint * milk * 0.075;
    for nebula in &NEBULAE {
        let near = 1.0 - way.angle_between(nebula.way) / nebula.wide + bent.y * 0.9;
        if near <= 0.0 {
            continue;
        }
        let mask = smooth(near);
        let p = way * 8.0 + bent * 5.0;
        let gas = fbm(p, 6, nebula.seed);
        let wisps = 1.0 - (fbm(p * 1.7 + bent * 2.0, 5, nebula.seed + 9) * 2.0 - 1.0).abs();
        let dark = smooth((fbm(p * 1.3, 5, nebula.seed + 17) - 0.5) / 0.15);
        let thick = smooth((gas - 0.4) / 0.28) * mask;
        let hot = thick * thick * smooth((wisps - 0.7) / 0.28);
        let glow = nebula.outer * thick * (0.45 + 0.55 * wisps.powi(4)) + nebula.heart * hot * 0.9;
        light += glow * (1.0 - 0.75 * dark * mask) * 0.15;
    }
    (
        light,
        0.14 + 0.86 * band * (0.3 + 0.7 * bulge) * (1.0 - dust),
    )
}

/// The way to the middle of texel `x`, `y` of `face`, as a cube is sampled.
fn way_of(face: usize, x: u32, y: u32, side: u32) -> Vec3 {
    let at = |n: u32| (n as f32 + 0.5) / side as f32 * 2.0 - 1.0;
    let (u, v) = (at(x), at(y));
    match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    }
    .normalize()
}

/// A face of the cube: the light's square root, fine where it is dark.
fn baked(face: usize, side: u32) -> Vec<u8> {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut texels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (light, stars) = sky(way_of(face, x, y, side));
            // Half a step of grain, so a smooth glow shows no contours.
            let grain = (dice(IVec3::new(x as i32, y as i32, face as i32), 5) - 0.5) / 255.0;
            let kept = light / BRIGHTEST;
            texels.extend([kept.x, kept.y, kept.z].map(|part| byte(part.max(0.0).sqrt() + grain)));
            texels.push(byte(stars));
        }
    }
    texels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_planet_before_the_sun_hides_it_and_one_beside_it_does_not() {
        let sun = Vec3::X;
        assert_eq!(unhidden(sun, Vec3::X * 1.0e8, 6.0e6), 0.0);
        assert_eq!(unhidden(sun, Vec3::Y * 1.0e8, 6.0e6), 1.0);
        assert_eq!(unhidden(sun, Vec3::NEG_X * 1.0e8, 6.0e6), 1.0);
        let limb = Vec3::new(1.0, 0.06f32.asin().tan(), 0.0) * 1.0e8;
        let half = unhidden(sun, limb, 6.0e6);
        assert!(half > 0.1 && half < 0.9, "{half} of it at the limb");
    }

    #[test]
    fn deep_space_is_dark_with_a_band_round_it_and_never_glares() {
        let plane = PLANE.normalize();
        let across = plane.any_orthonormal_vector();
        let (mut band, mut pole) = (0.0, 0.0);
        for n in 0..64 {
            let round = n as f32 / 64.0 * std::f32::consts::TAU;
            let way = Quat::from_axis_angle(plane, round) * across;
            band += sky(way).0.length() / 64.0;
            let high = (plane * 3.0 + way * 0.4).normalize();
            pole += sky(high).0.length() / 64.0;
        }
        assert!(band > pole, "the band {band}, off it {pole}");
        for face in 0..6 {
            for texel in baked(face, 24).chunks(4) {
                let most = texel[..3].iter().copied().max().unwrap();
                let light = (f32::from(most) / 255.0).powi(2) * BRIGHTEST;
                assert!(light < 0.19, "{light} of white");
            }
        }
    }

    #[test]
    fn the_cubes_faces_meet() {
        for (a, b) in [
            (way_of(0, 0, 320, 640), way_of(4, 639, 320, 640)),
            (way_of(4, 320, 0, 640), way_of(2, 320, 639, 640)),
            (way_of(5, 0, 320, 640), way_of(0, 639, 320, 640)),
        ] {
            assert!(a.angle_between(b) < 0.01, "{a} and {b}");
        }
    }
}
