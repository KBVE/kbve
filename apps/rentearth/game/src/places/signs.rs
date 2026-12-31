//! Holographic signs over Cirrus's streets: the marks of its own houses, hung
//! on whatever walls look onto a street, and a globe of light over the gap
//! between its decks. Their faces are drawn once, to one picture.

use std::f32::consts::TAU;

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::RenderTarget;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::city::Arrival;
use super::lamps::Pool;
use super::night::NIGHT;
use super::scene::{CityRoot, city_frame};
use super::solid::Layer;

pub struct SignsPlugin;

impl Plugin for SignsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<SignMaterial>::default())
            .add_systems(Startup, compile)
            .add_systems(PostStartup, letter)
            .add_systems(Update, (hang, rest).run_if(resource_exists::<Faces>));
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct SignMaterial {
    #[storage(0, read_only)]
    night: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    faces: Handle<Image>,
    /// x nought for signs, one for the globe.
    #[uniform(3)]
    what: Vec4,
}

const SHADER: Handle<Shader> = uuid_handle!("6c1f9e82-3b40-4d75-97a6-b8d2e5017f3c");

impl Material for SignMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("signs.wesl"),
            "rentearth/places/signs.wesl".to_owned(),
        ),
    );
}

/// A house's mark.
#[derive(Clone, Copy)]
enum Mark {
    Disc,
    Ring,
    Diamond,
    Bars,
    Twins,
}

struct House {
    name: &'static str,
    mark: Mark,
    /// Linear, over one to bloom.
    colour: Vec3,
}

const fn house(name: &'static str, mark: Mark, r: f32, g: f32, b: f32) -> House {
    House {
        name,
        mark,
        colour: Vec3::new(r, g, b),
    }
}

/// The houses of Cirrus, whose names are the same in every language.
const HOUSES: [House; 8] = [
    house("OCHRELINE", Mark::Disc, 1.6, 0.42, 0.06),
    house("MERIDIAN", Mark::Twins, 0.1, 0.75, 1.6),
    house("NIMBURA", Mark::Ring, 0.08, 1.35, 0.95),
    house("KESTRIC", Mark::Bars, 1.6, 0.08, 0.32),
    house("HALCYRA", Mark::Diamond, 0.75, 0.2, 1.6),
    house("ZEPHRINE", Mark::Ring, 1.4, 0.95, 0.2),
    house("QUILLUX", Mark::Diamond, 1.5, 0.1, 0.95),
    house("ORVANE", Mark::Bars, 0.25, 0.5, 1.7),
];

/// The picture: each house's face standing, in a row along its top half, and
/// lying, two to a row under that. Texels.
const PICTURE: u32 = 1024;
const TALL: Vec2 = Vec2::new(128.0, 512.0);
const LONG: Vec2 = Vec2::new(512.0, 128.0);

/// Where a house's face is in the picture, of one: standing or lying.
fn cell(house: usize, standing: bool) -> Rect {
    let (corner, size) = match standing {
        true => (Vec2::new(house as f32 * TALL.x, 0.0), TALL),
        false => (
            Vec2::new(
                (house % 2) as f32 * LONG.x,
                TALL.y + (house / 2) as f32 * LONG.y,
            ),
            LONG,
        ),
    };
    let all = PICTURE as f32;
    Rect::from_corners(corner / all, (corner + size) / all)
}

/// The signs' faces, and what draws them till they have been.
#[derive(Resource)]
struct Faces {
    camera: Entity,
    picture: Handle<Image>,
    hung: bool,
    /// Frames since they were hung.
    stood: u8,
}

/// The faces drawn, by a camera of their own.
fn letter(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    if super::scene::data().is_none() {
        return;
    }
    let picture = images.add(Image::new_target_texture(
        PICTURE,
        PICTURE,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: -20,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            RenderTarget::Image(picture.clone().into()),
        ))
        .id();
    for (n, house) in HOUSES.iter().enumerate() {
        for standing in [true, false] {
            let at = cell(n, standing);
            let panel = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Percent(at.min.x * 100.0),
                        top: Val::Percent(at.min.y * 100.0),
                        width: Val::Percent(at.width() * 100.0),
                        height: Val::Percent(at.height() * 100.0),
                        flex_direction: match standing {
                            true => FlexDirection::Column,
                            false => FlexDirection::Row,
                        },
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        column_gap: Val::Px(18.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    UiTargetCamera(camera),
                ))
                .id();
            mark(&mut commands, panel, house.mark);
            let letters: Vec<String> = match standing {
                true => house.name.chars().map(String::from).collect(),
                false => vec![house.name.to_string()],
            };
            let size = match standing {
                true => 372.0 / letters.len() as f32,
                false => (620.0 / house.name.len() as f32).min(84.0),
            };
            for said in letters {
                commands.spawn((
                    Text::new(said),
                    TextFont {
                        font: crate::ui::display(),
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    TextColor(Color::WHITE),
                    ChildOf(panel),
                ));
            }
        }
    }
    commands.insert_resource(Faces {
        camera,
        picture,
        hung: false,
        stood: 0,
    });
}

/// A house's mark, seventy texels across.
fn mark(commands: &mut Commands, panel: Entity, mark: Mark) {
    const ACROSS: f32 = 70.0;
    let frame = commands
        .spawn((
            Node {
                width: Val::Px(ACROSS),
                height: Val::Px(ACROSS),
                margin: UiRect::all(Val::Px(6.0)),
                flex_shrink: 0.0,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let shape = |commands: &mut Commands, wide: f32, high: f32, left: Option<f32>, round: bool| {
        commands
            .spawn((
                Node {
                    width: Val::Px(wide),
                    height: Val::Px(high),
                    position_type: match left {
                        Some(_) => PositionType::Absolute,
                        None => PositionType::Relative,
                    },
                    left: left.map_or(Val::Auto, Val::Px),
                    border: UiRect::all(Val::Px(8.0)),
                    border_radius: match round {
                        true => BorderRadius::MAX,
                        false => BorderRadius::ZERO,
                    },
                    ..default()
                },
                BorderColor::all(Color::WHITE),
                ChildOf(frame),
            ))
            .id()
    };
    match mark {
        Mark::Disc => {
            let disc = shape(commands, ACROSS, ACROSS, None, true);
            commands.spawn((
                Node {
                    width: Val::Percent(60.0),
                    height: Val::Percent(60.0),
                    margin: UiRect::all(Val::Auto),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                ChildOf(disc),
            ));
        }
        Mark::Ring => {
            shape(commands, ACROSS, ACROSS, None, true);
        }
        Mark::Twins => {
            shape(commands, 44.0, 44.0, Some(0.0), true);
            shape(commands, 44.0, 44.0, Some(26.0), true);
        }
        Mark::Diamond => {
            let square = shape(commands, 50.0, 50.0, Some(10.0), false);
            commands
                .entity(square)
                .insert(UiTransform::from_rotation(Rot2::degrees(45.0)));
        }
        Mark::Bars => {
            for high in [28.0, ACROSS, 46.0] {
                let bar = shape(commands, 18.0, high, None, false);
                commands.entity(bar).insert(BackgroundColor(Color::WHITE));
            }
        }
    }
}

/// A sign hung: its house, standing or lying, where its middle is, which way
/// it faces and how big it is.
struct Sign {
    house: usize,
    standing: bool,
    at: Vec3,
    face: Vec3,
    size: Vec2,
}

const MOST: usize = 72;
/// The streets looked along for walls, in the city's frame, and how far
/// apart.
const STREETS: Rect = Rect {
    min: Vec2::new(60.0, -440.0),
    max: Vec2::new(560.0, 150.0),
};
const APART: f32 = 16.0;
/// A floor higher than this is a roof.
const STREET: f32 = 14.0;
const LOOK: f32 = 60.0;
/// Metres off its wall a sign hangs, and from the next one.
const OFF: f32 = 1.2;
const ALONE: f32 = 19.0;
/// How far a wall may be out of true behind a sign.
const TRUE: f32 = 3.5;

fn chance(n: u32) -> f32 {
    let n = (n ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b);
    let n = (n ^ (n >> 13)).wrapping_mul(0xc2b2_ae35);
    ((n ^ (n >> 16)) >> 8) as f32 / (1 << 24) as f32
}

/// Once the city is solid, its signs are hung on the walls that look onto
/// its streets.
fn hang(
    mut commands: Commands,
    arrival: Option<Res<Arrival>>,
    mut faces: ResMut<Faces>,
    root: Query<Entity, With<CityRoot>>,
    spatial: SpatialQuery,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SignMaterial>>,
) {
    let (Some(arrival), Ok(root)) = (arrival, root.single()) else {
        return;
    };
    if faces.hung || !arrival.here() {
        return;
    }
    faces.hung = true;
    let signs = found(&spatial);
    info!("signs: {} hung", signs.len());
    let material = |what: f32| SignMaterial {
        night: NIGHT,
        faces: faces.picture.clone(),
        what: Vec4::new(what, 0.0, 0.0, 0.0),
    };
    commands.spawn((
        Name::new("signs"),
        Mesh3d(meshes.add(mesh(&signs))),
        MeshMaterial3d(materials.add(material(0.0))),
        NotShadowCaster,
        NotShadowReceiver,
        ChildOf(root),
    ));
    commands.spawn((
        Name::new("globe of light"),
        Mesh3d(meshes.add(ball())),
        MeshMaterial3d(materials.add(material(1.0))),
        Transform::from_translation(GLOBE).with_scale(Vec3::splat(GLOBE_RADIUS)),
        NotShadowCaster,
        NotShadowReceiver,
        ChildOf(root),
    ));
    // The lowest throw their colour on the street.
    let mut low: Vec<&Sign> = signs.iter().collect();
    low.sort_by(|a, b| a.at.y.total_cmp(&b.at.y));
    for sign in low.into_iter().take(LIT) {
        let colour = HOUSES[sign.house].colour;
        commands.spawn((
            Pool(SPILL),
            PointLight {
                color: Color::LinearRgba(LinearRgba::rgb(colour.x, colour.y, colour.z) * 0.6),
                intensity: 0.0,
                range: SPILL_REACH,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(sign.at + sign.face * 4.0 - Vec3::Y * sign.size.y * 0.3),
            Visibility::Hidden,
            ChildOf(root),
        ));
    }
}

/// The globe's ball, with the attributes the signs' shader reads.
fn ball() -> Mesh {
    let ball = Sphere::new(1.0).mesh().uv(64, 32);
    let white = vec![[1.0f32; 4]; ball.count_vertices()];
    let across = vec![[0.0f32; 2]; ball.count_vertices()];
    ball.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, white)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, across)
}

/// How many signs throw light, its lumens, and metres.
const LIT: usize = 16;
const SPILL: f32 = 3_000_000.0;
const SPILL_REACH: f32 = 34.0;
/// The globe of light's middle, in the city's frame, and its size.
const GLOBE: Vec3 = Vec3::new(232.0, 46.0, 52.0);
const GLOBE_RADIUS: f32 = 17.0;

fn found(spatial: &SpatialQuery) -> Vec<Sign> {
    let props = SpatialQueryFilter::from_mask(Layer::Prop);
    let city = city_frame();
    let turn = city.rotation;
    let cast = |from: Vec3, way: Vec3, far: f32| {
        let way = Dir3::new(turn * way).ok()?;
        spatial.cast_ray(city.transform_point(from), way, far, true, &props)
    };
    let mut spots: Vec<(u32, Vec2)> = Vec::new();
    let (across, down) = (
        (STREETS.width() / APART) as u32,
        (STREETS.height() / APART) as u32,
    );
    for i in 0..across {
        for k in 0..down {
            let n = i * 97 + k;
            let shift = Vec2::new(chance(n), chance(n + 7_000)) * APART * 0.6;
            let at = STREETS.min + Vec2::new(i as f32, k as f32) * APART + shift;
            spots.push((n, at));
        }
    }
    spots.sort_by(|a, b| chance(a.0 + 31).total_cmp(&chance(b.0 + 31)));
    let mut signs: Vec<Sign> = Vec::new();
    for (n, spot) in spots {
        let Some(floor) = cast(Vec3::new(spot.x, 130.0, spot.y), Vec3::NEG_Y, 160.0) else {
            continue;
        };
        let floor = 130.0 - floor.distance;
        if !(-2.0..STREET).contains(&floor) {
            continue;
        }
        for k in 0..4 {
            if signs.len() >= MOST {
                return signs;
            }
            let pick = n * 13 + k * 5;
            let standing = chance(pick + 1) < 0.62;
            let grown = 0.7 + chance(pick + 2) * 0.7;
            let size = match standing {
                true => Vec2::new(5.0, 20.0),
                false => Vec2::new(18.0, 4.5),
            } * grown;
            let rise = match standing {
                true => 7.0 + chance(pick + 3) * 22.0,
                false => 7.0 + chance(pick + 3) * 14.0,
            };
            let from = Vec3::new(spot.x, floor + rise + size.y * 0.5, spot.y);
            let way = Quat::from_rotation_y(k as f32 * TAU / 4.0) * Vec3::X;
            let Some(hit) = cast(from, way, LOOK) else {
                continue;
            };
            let face = turn.inverse() * hit.normal;
            if hit.distance < 6.0 || face.y.abs() > 0.1 {
                continue;
            }
            let face = face.with_y(0.0).normalize();
            let wall = from + way * hit.distance;
            let right = Vec3::Y.cross(face);
            // Every corner has the same wall behind it, and nothing before.
            const BEFORE: f32 = 4.0;
            let flush = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]]
                .into_iter()
                .all(|[x, y]| {
                    let corner = wall + right * x * size.x * 0.46 + Vec3::Y * y * size.y * 0.46;
                    cast(corner + face * BEFORE, -face, BEFORE + TRUE)
                        .is_some_and(|hit| hit.distance > BEFORE - TRUE)
                });
            let at = wall + face * OFF;
            if !flush || signs.iter().any(|other| other.at.distance(at) < ALONE) {
                continue;
            }
            signs.push(Sign {
                house: (chance(pick + 4) * HOUSES.len() as f32) as usize % HOUSES.len(),
                standing,
                at,
                face,
                size,
            });
        }
    }
    signs
}

/// Every sign, as one mesh: uv in the picture, uv_b across its own face, and
/// in its colour's alpha when it flickers.
fn mesh(signs: &[Sign]) -> Mesh {
    let (mut places, mut faces) = (Vec::new(), Vec::new());
    let (mut uvs, mut across) = (Vec::new(), Vec::new());
    let (mut colours, mut order) = (Vec::new(), Vec::new());
    for (n, sign) in signs.iter().enumerate() {
        let right = Vec3::Y.cross(sign.face);
        let from = cell(sign.house, sign.standing);
        for [x, y] in [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0f32]] {
            let at = sign.at + right * (x - 0.5) * sign.size.x + Vec3::Y * (0.5 - y) * sign.size.y;
            places.push(at.to_array());
            faces.push(sign.face.to_array());
            uvs.push((from.min + from.size() * Vec2::new(x, y)).to_array());
            across.push([x, y]);
            let colour = HOUSES[sign.house].colour;
            colours.push(colour.extend(chance(n as u32 + 77)).to_array());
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
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, across)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(order))
}

/// The faces drawn, their camera sees no more.
fn rest(mut faces: ResMut<Faces>, mut cameras: Query<&mut Camera>) {
    const DRAWN: u8 = 90;
    if !faces.hung || faces.stood > DRAWN {
        return;
    }
    faces.stood += 1;
    if faces.stood > DRAWN
        && let Ok(mut camera) = cameras.get_mut(faces.camera)
    {
        camera.is_active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_faces_share_a_part_of_the_picture() {
        let cells: Vec<Rect> = (0..HOUSES.len())
            .flat_map(|n| [cell(n, true), cell(n, false)])
            .collect();
        for (i, a) in cells.iter().enumerate() {
            assert!(a.min.cmpge(Vec2::ZERO).all() && a.max.cmple(Vec2::ONE).all());
            for b in &cells[i + 1..] {
                assert!(a.intersect(*b).is_empty(), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_sign_faces_away_from_its_wall() {
        let sign = Sign {
            house: 0,
            standing: true,
            at: Vec3::ZERO,
            face: Vec3::Z,
            size: Vec2::ONE,
        };
        let mesh = mesh(&[sign]);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(at)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("places");
        };
        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(at[i]));
        assert!((b - a).cross(c - a).z > 0.0);
    }
}
