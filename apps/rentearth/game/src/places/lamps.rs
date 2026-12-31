//! The city's small lights: lamps, beacons and a craft's, each a glow turned
//! to the eye and never smaller than a spot on the screen, so a city far off
//! is still lit. All of one kind are one mesh. The street's lamps throw a
//! pool of light by night as well.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::night::{NIGHT, Night};
use super::scene::{CityRoot, Role, data};

pub struct LampsPlugin;

impl Plugin for LampsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BulbMaterial>::default())
            .add_systems(Startup, compile)
            .add_systems(PostStartup, hang)
            .add_systems(Update, light.run_if(resource_changed::<Night>));
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct BulbMaterial {
    #[storage(0, read_only)]
    night: Handle<ShaderBuffer>,
}

impl Default for BulbMaterial {
    fn default() -> Self {
        Self { night: NIGHT }
    }
}

const SHADER: Handle<Shader> = uuid_handle!("93a7de15-60f4-4c2b-8b1a-d5e2f07c4968");

impl Material for BulbMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("bulb.wesl"),
            "rentearth/places/bulb.wesl".to_owned(),
        ),
    );
}

/// One glow of a mesh of them.
#[derive(Clone, Copy)]
pub struct Bulb {
    pub at: Vec3,
    /// The way it shines; nought, every way.
    pub face: Vec3,
    /// Linear, over one to bloom.
    pub colour: Vec3,
    pub radius: f32,
    /// Seconds from one flash to the next, or [`Bulb::STEADY`] or
    /// [`Bulb::ALWAYS`].
    pub blink: f32,
}

impl Bulb {
    /// Lit by night alone, and by day as well.
    pub const STEADY: f32 = 0.0;
    pub const ALWAYS: f32 = -1.0;
}

/// Glows as one mesh, `bulb.wesl`'s: a quad each, all its corners where the
/// bulb is.
pub fn bulbs(all: &[Bulb]) -> Mesh {
    let mut places = Vec::new();
    let (mut faces, mut corners, mut sizes) = (Vec::new(), Vec::new(), Vec::new());
    let (mut colours, mut order) = (Vec::new(), Vec::new());
    for (n, bulb) in all.iter().enumerate() {
        let phase = (n as f32 * 0.618).fract();
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]] {
            places.push(bulb.at.to_array());
            faces.push(bulb.face.to_array());
            corners.push(corner);
            sizes.push([bulb.radius, bulb.blink]);
            colours.push(bulb.colour.extend(phase).to_array());
        }
        let first = n as u32 * 4;
        order.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, faces)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sizes)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(order))
}

const WARM: Vec3 = Vec3::new(2.2, 1.35, 0.6);
const RED: Vec3 = Vec3::new(3.0, 0.16, 0.08);
const ICE: Vec3 = Vec3::new(0.5, 1.3, 2.0);

/// What a street's lamp throws by night: lumens, and metres.
const POOL: f32 = 3_000_000.0;
const POOL_REACH: f32 = 26.0;
const POOL_TINT: Color = Color::srgb(1.0, 0.76, 0.46);

/// The pieces lit at their tops: which, the height, the glow's size and
/// colour, its blink, and whether it throws a pool.
const LIT: [(&str, f32, f32, Vec3, f32, bool); 9] = [
    (
        "street_lights__sm_street_lamp_01",
        6.2,
        2.6,
        WARM,
        0.0,
        true,
    ),
    (
        "street_lights__sm_street_lamp_02",
        6.2,
        2.6,
        WARM,
        0.0,
        true,
    ),
    (
        "street_lights__sm_street_lamp_03",
        1.1,
        0.7,
        WARM,
        0.0,
        false,
    ),
    (
        "street_lights__sm_street_antenna_01",
        8.5,
        0.9,
        ICE,
        0.0,
        false,
    ),
    (
        "street_lights__sm_street_antenna_02",
        6.4,
        0.9,
        ICE,
        0.0,
        false,
    ),
    ("antennas__sm_antenna_01", 22.3, 2.2, RED, 2.0, false),
    ("antennas__sm_antenna_02", 5.4, 1.0, RED, 2.4, false),
    ("antennas__sm_antenna_03", 38.4, 2.6, RED, 1.8, false),
    ("antennas__sm_antenna_04", 5.4, 1.0, RED, 2.4, false),
];

/// The towers' corners, marked for what flies by: a box's plan in the city's
/// frame and the heights it is lit at.
const SLABS: [([f32; 4], &[f32]); 2] = [
    (
        [178.0, -180.0, 453.0, -35.0],
        &[180.0, 330.0, 520.0, 735.0, 864.0],
    ),
    (
        [617.0, -180.0, 892.0, -35.0],
        &[180.0, 330.0, 520.0, 735.0, 864.0],
    ),
];
/// The drums', each a ring of them: its middle, how wide, how high.
const DRUMS: [[f32; 4]; 4] = [
    [458.0, 547.0, 200.0, 138.0],
    [1185.0, 503.0, 198.0, 120.0],
    [458.0, 547.0, 152.0, 216.0],
    [362.0, -661.0, 84.0, 480.0],
];
const RINGED: usize = 8;

/// A lamp that lights the street by night, at so many lumens.
#[derive(Component)]
pub struct Pool(pub f32);

/// The city's lamps and beacons, hung once its placements are known.
fn hang(
    mut commands: Commands,
    root: Query<Entity, With<CityRoot>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BulbMaterial>>,
) {
    let (Some(data), Ok(root)) = (data(), root.single()) else {
        return;
    };
    let mut all = Vec::new();
    let mut pools = 0;
    for placement in &data.placements {
        if placement.role() != Role::City || !placement.visible {
            continue;
        }
        let Some((_, high, radius, colour, blink, pool)) = LIT
            .iter()
            .find(|(piece, ..)| placement.piece.starts_with(piece))
        else {
            continue;
        };
        let at = placement.at.transform_point(Vec3::Y * *high);
        all.push(Bulb {
            at,
            face: Vec3::ZERO,
            colour: *colour,
            radius: *radius,
            blink: *blink,
        });
        if *pool {
            commands.spawn((
                Pool(POOL),
                PointLight {
                    color: POOL_TINT,
                    intensity: 0.0,
                    range: POOL_REACH,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(at + Vec3::Y * 0.4),
                Visibility::Hidden,
                ChildOf(root),
            ));
            pools += 1;
        }
    }
    let beacon = |at: Vec3| Bulb {
        at,
        face: Vec3::ZERO,
        colour: RED,
        radius: 4.5,
        blink: 2.2,
    };
    for ([x0, z0, x1, z1], heights) in SLABS {
        for high in heights {
            all.extend(
                [[x0, z0], [x1, z0], [x1, z1], [x0, z1]]
                    .map(|[x, z]| beacon(Vec3::new(x, *high, z))),
            );
        }
    }
    for [x, z, radius, high] in DRUMS {
        all.extend((0..RINGED).map(|n| {
            let turn = n as f32 / RINGED as f32 * std::f32::consts::TAU;
            let out = Vec2::from_angle(turn) * radius;
            beacon(Vec3::new(x + out.x, high, z + out.y))
        }));
    }
    info!("lamps: {} glows, {pools} pools", all.len());
    commands.spawn((
        Name::new("lamps"),
        Mesh3d(meshes.add(bulbs(&all))),
        MeshMaterial3d(materials.add(BulbMaterial::default())),
        NotShadowCaster,
        ChildOf(root),
    ));
}

/// The pools come up at dusk, and are out of the lights' reckoning by day;
/// `cast` sets how bright.
pub(super) fn light(night: Res<Night>, mut pools: Query<&mut Visibility, With<Pool>>) {
    for mut seen in &mut pools {
        seen.set_if_neq(match night.0 > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bulb_is_four_corners_where_it_hangs() {
        let one = Bulb {
            at: Vec3::new(1.0, 2.0, 3.0),
            face: Vec3::ZERO,
            colour: Vec3::ONE,
            radius: 1.0,
            blink: Bulb::STEADY,
        };
        let mesh = bulbs(&[one, one]);
        assert_eq!(mesh.count_vertices(), 8);
        assert_eq!(mesh.indices().map(Indices::len), Some(12));
    }
}
