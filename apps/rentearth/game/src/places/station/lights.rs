//! Lights read from far off, the station's own and the ships' about it: pad
//! edges, strobes on its farthest reaches, and ships on their way in and out
//! along its lanes. Each set is one mesh of quads, moved and flashed by
//! `lights.wesl`, so a lane's ships cost the frame nothing.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::visitors::Visitor;
use super::{Pad, Pads, Station};
use crate::places::scene::SceneData;

const SHADER: Handle<Shader> = uuid_handle!("b84d1f60-e2a7-4935-8c6b-05d9f73ea412");

const AMBER: Vec3 = Vec3::new(1.0, 0.62, 0.22);
const WHITE: Vec3 = Vec3::new(0.85, 0.93, 1.0);
const RED: Vec3 = Vec3::new(1.0, 0.1, 0.06);
const GREEN: Vec3 = Vec3::new(0.15, 1.0, 0.4);
const BLUE: Vec3 = Vec3::new(0.4, 0.68, 1.0);

/// Lanes out from the station, ships on each, and metres from its middle
/// they begin and end at.
const LANES: usize = 7;
const SHIPS: usize = 8;
const LANE: (f32, f32) = (1_500.0, 70_000.0);

/// One set of lights' look.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct Lit {
    /// Radius in metres, fewest pixels, and metres off it is seen from and to.
    #[uniform(0)]
    shape: Vec4,
}

impl Lit {
    pub fn new(radius: f32, pixels: f32, from: f32, to: f32) -> Self {
        Self {
            shape: Vec4::new(radius, pixels, from, to),
        }
    }
}

impl Material for Lit {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// How a light burns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Burn {
    Steady,
    /// Times a second, and how far through one it starts.
    Flash(f32, f32),
    /// On the way along `by`, so many times a second, and how far it starts.
    Run {
        by: Vec3,
        rate: f32,
        from: f32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub at: Vec3,
    pub colour: Vec3,
    pub bright: f32,
    pub burn: Burn,
}

/// The lights as the one mesh their shader draws.
pub fn mesh(lights: &[Light]) -> Mesh {
    let many = lights.len() * 4;
    let mut at = Vec::with_capacity(many);
    let mut by = Vec::with_capacity(many);
    let mut corners = Vec::with_capacity(many);
    let mut burns = Vec::with_capacity(many);
    let mut colours = Vec::with_capacity(many);
    let mut indices = Vec::with_capacity(lights.len() * 6);
    for light in lights {
        let first = at.len() as u32;
        let (run, burn) = match light.burn {
            Burn::Steady => (Vec3::ZERO, [0.0, 0.0]),
            Burn::Flash(rate, from) => (Vec3::ZERO, [rate, from]),
            Burn::Run { by, rate, from } => (by, [-rate, from]),
        };
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            at.push(light.at.to_array());
            by.push(run.to_array());
            corners.push(corner);
            burns.push(burn);
            colours.push(light.colour.extend(light.bright).to_array());
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, by)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, burns)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(indices))
}

/// A set of lights, drawn where its parent has it.
pub fn set(mesh: Handle<Mesh>, look: Handle<Lit>) -> impl Bundle {
    (
        Mesh3d(mesh),
        MeshMaterial3d(look),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    )
}

/// Round a pad's deck, and a pair running in over its outer edge one after
/// the other.
fn edge(pad: &Pad) -> Vec<Light> {
    let across = pad.out.cross(Vec3::Y);
    let on = |x: f32, z: f32| {
        pad.deck + Vec3::Y * 0.4 + pad.out * pad.half.x * x + across * pad.half.y * z
    };
    let mut lights = Vec::new();
    for (x, z) in [
        (-0.96, -0.96),
        (-0.96, 0.0),
        (-0.96, 0.96),
        (0.0, -0.96),
        (0.0, 0.96),
        (0.96, -0.96),
        (0.96, 0.96),
    ] {
        lights.push(Light {
            at: on(x, z),
            colour: AMBER,
            bright: 2.6,
            burn: Burn::Steady,
        });
    }
    for step in 0..4 {
        lights.push(Light {
            at: on(0.96, 0.0) + pad.out * (4.0 + 14.0 * (3 - step) as f32),
            colour: GREEN,
            bright: 3.5,
            burn: Burn::Flash(0.8, 1.0 - step as f32 * 0.12),
        });
    }
    lights
}

/// Strobes on the farthest placements of the station's six ways.
fn strobes(at: &[Vec3]) -> Vec<Light> {
    [
        (Vec3::Y, RED),
        (Vec3::NEG_Y, RED),
        (Vec3::X, WHITE),
        (Vec3::NEG_X, WHITE),
        (Vec3::Z, WHITE),
        (Vec3::NEG_Z, WHITE),
    ]
    .into_iter()
    .filter_map(|(way, colour)| {
        let far = at.iter().max_by(|a, b| a.dot(way).total_cmp(&b.dot(way)))?;
        Some(Light {
            at: *far + way * 6.0,
            colour,
            bright: 9.0,
            burn: Burn::Flash(0.55, f32::from(u8::from(colour == RED)) * 0.5),
        })
    })
    .collect()
}

/// Ships far out on the lanes to and from the station, each the light of its
/// engines: white-blue leaving, amber coming in with them turned from the eye.
fn lanes() -> Vec<Light> {
    let mut lights = Vec::new();
    for lane in 0..LANES {
        let round = lane as f32 / LANES as f32 * std::f32::consts::TAU + 0.35;
        let rise = [0.07, -0.05, 0.14, 0.02, -0.11, 0.18, -0.02][lane % 7];
        let out = Vec3::new(round.cos(), rise, round.sin()).normalize();
        let aside = out.cross(Vec3::Y).normalize() * 260.0;
        let (near, far) = (out * LANE.0, out * LANE.1);
        for ship in 0..SHIPS {
            let from = (ship as f32 + (lane * 7 % 5) as f32 * 0.2) / SHIPS as f32;
            let leaving = ship % 2 == 0;
            let (at, by, colour) = match leaving {
                true => (near + aside, far - near, BLUE),
                false => (far - aside, near - far, AMBER),
            };
            lights.push(Light {
                at,
                colour,
                bright: if leaving { 5.0 } else { 3.5 },
                burn: Burn::Run {
                    by,
                    rate: 1.0 / (150.0 + 13.0 * lane as f32),
                    from: from.fract(),
                },
            });
        }
    }
    lights
}

/// A visiting ship's own: red to port, green to starboard, a white flash
/// astern over the fin.
fn running() -> Vec<Light> {
    vec![
        Light {
            at: Vec3::new(-4.6, 0.3, 1.0),
            colour: RED,
            bright: 3.0,
            burn: Burn::Steady,
        },
        Light {
            at: Vec3::new(4.6, 0.3, 1.0),
            colour: GREEN,
            bright: 3.0,
            burn: Burn::Steady,
        },
        Light {
            at: Vec3::new(0.0, 2.2, 4.5),
            colour: WHITE,
            bright: 8.0,
            burn: Burn::Flash(0.9, 0.0),
        },
    ]
}

/// What every visitor is dressed in.
#[derive(Resource)]
struct Running(Handle<Mesh>, Handle<Lit>);

pub struct LightsPlugin;

impl Plugin for LightsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Lit>::default())
            .add_systems(Startup, compile)
            .add_systems(PostStartup, light)
            .add_systems(Update, dress);
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("lights.wesl"),
            "rentearth/lights.wesl".to_owned(),
        ),
    );
}

fn light(
    mut commands: Commands,
    station: Query<Entity, With<Station>>,
    pads: Res<Pads>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Assets<Lit>>,
) {
    commands.insert_resource(Running(
        meshes.add(mesh(&running())),
        looks.add(Lit::new(0.6, 1.4, 1.0, 9_000.0)),
    ));
    let (Ok(root), Some(data)) = (station.single(), super::data()) else {
        return;
    };
    let edges: Vec<Light> = pads.0.iter().flat_map(edge).collect();
    let sets = [
        ("pad lights", edges, Lit::new(0.6, 1.6, 1.0, 60_000.0)),
        (
            "strobes",
            strobes(&placed(data)),
            Lit::new(4.0, 2.2, 20.0, super::SEEN_TO as f32),
        ),
        ("lanes", lanes(), Lit::new(16.0, 2.2, 900.0, 300_000.0)),
    ];
    for (name, lights, look) in sets {
        commands.spawn((
            Name::new(name),
            Transform::default(),
            set(meshes.add(mesh(&lights)), looks.add(look)),
            ChildOf(root),
        ));
    }
}

fn placed(data: &SceneData) -> Vec<Vec3> {
    (data.placements.iter())
        .filter(|p| p.visible)
        .map(|p| p.at.translation)
        .collect()
}

fn dress(
    mut commands: Commands,
    running: Option<Res<Running>>,
    visitors: Query<Entity, Added<Visitor>>,
) {
    let Some(running) = running else {
        return;
    };
    for ship in &visitors {
        commands.spawn((
            Name::new("running lights"),
            Transform::default(),
            set(running.0.clone(), running.1.clone()),
            ChildOf(ship),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pads_lights_lie_on_its_edge_and_lead_in_from_outside_it() {
        let pad = Pad {
            deck: Vec3::new(10.0, 5.0, -30.0),
            out: Vec3::X,
            half: Vec2::new(13.0, 20.0),
        };
        let lights = edge(&pad);
        for light in &lights {
            let off = light.at - pad.deck;
            match light.burn {
                Burn::Steady => {
                    let on = (off.xz().abs() / pad.half).max_element();
                    assert!(on > 0.9 && on <= 1.0, "{on} of the way to its edge");
                }
                _ => assert!(off.dot(pad.out) > pad.half.x, "out past it"),
            }
        }
    }

    #[test]
    fn the_lanes_ships_keep_off_the_station_and_the_mesh_holds_every_light() {
        let lights = lanes();
        for light in &lights {
            let Burn::Run { by, .. } = light.burn else {
                panic!("a ship on a lane stands still");
            };
            for t in [0.0, 0.5, 1.0] {
                assert!((light.at + by * t).length() > 1_000.0);
            }
        }
        assert_eq!(mesh(&lights).count_vertices(), lights.len() * 4);
    }
}
