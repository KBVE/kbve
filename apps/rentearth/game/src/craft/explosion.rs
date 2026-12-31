//! What is blown up: a flash, a fireball rolling into smoke and sparks, all
//! cards of one mesh thrown out by `explosion.wesl`, and the pieces thrown
//! from it, which trail smoke, fall and lie a while. Everything is pooled:
//! made once, hidden, and the longest used is taken when none is spare.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::world::terrain::{height, waterline};

const SHADER: Handle<Shader> = uuid_handle!("5d0e8a61-97c3-4b2f-a1d4-3e6f80b2c957");

/// How many of each there are at once.
const BLASTS: usize = 6;
const HITS: usize = 16;
const PUFFS: usize = 96;
const PIECES: usize = 64;
/// Seconds each lasts.
const BLAST: f32 = 2.8;
const HIT: f32 = 1.1;
const PUFF: f32 = 2.0;
const PIECE: f32 = 7.0;
const LIGHT: f32 = 0.5;
/// Its light at its brightest, in lumens a metre of it, and how far that
/// reaches, in its sizes.
const LUMENS: f32 = 6.0e7;
const REACH: f32 = 14.0;
/// Pieces one throws, how fast for each metre of it, and how long and how
/// often each trails smoke.
const THROWN: usize = 12;
const THROW: f32 = 4.5;
const TRAILS: f32 = 1.5;
const TRAILED: f32 = 0.09;
const GRAVITY: f32 = 9.8;

pub struct ExplosionPlugin;

impl Plugin for ExplosionPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<BlastMaterial>::default())
            .add_message::<Explode>()
            .add_systems(Startup, stock)
            .add_systems(
                PostUpdate,
                (fly, burst, fade)
                    .chain()
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(crate::base::state::world_runs),
            );
    }
}

/// Something blown up at a place, going that way, as big as `size` metres.
#[derive(Message, Clone, Copy, Debug)]
pub struct Explode {
    pub at: Vec3,
    pub velocity: Vec3,
    pub size: f32,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// All of it: the flash, the fire, the smoke and the pieces.
    Blast,
    /// A shot going home.
    Hit,
    /// A puff of smoke.
    Smoke,
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct BlastMaterial {
    #[uniform(0)]
    look: Vec4,
}

impl Material for BlastMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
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

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Toward the eye in the order blended things are drawn, over the sea.
    fn depth_bias(&self) -> f32 {
        200.0
    }
}

/// On a pooled part that shows: the seconds left of it.
#[derive(Component)]
struct Shows(f32);

/// A piece thrown off, how it goes and turns, and seconds until its next
/// puff and until its last.
#[derive(Component, Default)]
struct Piece {
    velocity: Vec3,
    turns: Vec3,
    size: Vec3,
    puff: f32,
    trails: f32,
    lies: bool,
}

#[derive(Component)]
struct Glare {
    full: f32,
}

/// Entities taken round and round, so the longest used is taken next.
#[derive(Default)]
struct Ring {
    all: Vec<Entity>,
    next: usize,
}

impl Ring {
    fn take(&mut self) -> Option<Entity> {
        let taken = *self.all.get(self.next)?;
        self.next = (self.next + 1) % self.all.len();
        Some(taken)
    }
}

#[derive(Resource, Default)]
struct Stock {
    blasts: Ring,
    hits: Ring,
    puffs: Ring,
    pieces: Ring,
    lights: Ring,
    thrown: u32,
}

/// A number in [0, 1) from a step, the same each run.
fn roll(step: u32) -> f32 {
    let mut z = step.wrapping_mul(0x9e37_79b9) ^ 0x51ed_270b;
    z = (z ^ (z >> 16)).wrapping_mul(0x85eb_ca6b);
    z = (z ^ (z >> 13)).wrapping_mul(0xc2b2_ae35);
    (z ^ (z >> 16)) as f32 / (u32::MAX as f32 + 1.0)
}

/// The `n`th way of `of` spread evenly over a sphere.
fn spread(n: usize, of: usize) -> Vec3 {
    let y = 1.0 - 2.0 * (n as f32 + 0.5) / of as f32;
    let a = n as f32 * 2.399_963;
    let out = (1.0 - y * y).sqrt();
    Vec3::new(a.cos() * out, y, a.sin() * out)
}

/// Cards of fire, sparks and a flash, as the shader reads them: the way
/// each is thrown, its corners, its own number and its kind.
fn cards(fire: usize, sparks: usize, flash: bool) -> Mesh {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uv: Vec<[f32; 2]> = Vec::new();
    let mut own: Vec<[f32; 2]> = Vec::new();
    let mut indices = Vec::new();
    let kinds = std::iter::repeat_n((0.0, fire), fire)
        .chain(std::iter::repeat_n((1.0, sparks), sparks))
        .chain(std::iter::repeat_n((2.0, 1), usize::from(flash)));
    let mut nth = 0;
    let mut last = -1.0;
    for (i, (kind, of)) in kinds.enumerate() {
        nth = if kind == last { nth + 1 } else { 0 };
        last = kind;
        let number = roll(i as u32);
        let way = match kind {
            0.0 if of == 1 => Vec3::ZERO,
            0.0 => spread(nth, of) * (0.25 + 0.6 * roll(i as u32 + 91)),
            1.0 => spread(nth, of) * (0.4 + 0.8 * roll(i as u32 + 47)),
            _ => Vec3::ZERO,
        };
        let first = positions.len() as u32;
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            positions.push(way.to_array());
            uv.push(corner);
            own.push([number, kind]);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|c| first + c));
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, own)
    .with_inserted_indices(Indices::U32(indices))
}

fn stock(
    mut commands: Commands,
    mut shaders: ResMut<Assets<Shader>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Assets<BlastMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("explosion.wesl"),
            "rentearth/explosion.wesl".to_owned(),
        ),
    );
    let mut card = |mesh: Mesh, look: Vec4, of: usize| Ring {
        all: {
            let (mesh, look) = (meshes.add(mesh), looks.add(BlastMaterial { look }));
            (0..of)
                .map(|_| {
                    commands
                        .spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(look.clone()),
                            MeshTag::new(0),
                            Transform::default(),
                            Visibility::Hidden,
                            NoFrustumCulling,
                            NotShadowCaster,
                            NotShadowReceiver,
                        ))
                        .id()
                })
                .collect()
        },
        next: 0,
    };
    let blasts = card(
        cards(18, 26, true),
        Vec4::new(BLAST, 1.0, 0.85, 0.0),
        BLASTS,
    );
    let hits = card(cards(1, 7, true), Vec4::new(HIT, 0.9, 0.3, 0.0), HITS);
    let puffs = card(cards(1, 0, false), Vec4::new(PUFF, 0.0, 0.4, 0.0), PUFFS);
    let shapes = [
        meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        meshes.add(Tetrahedron::default()),
    ];
    let metal = materials.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.07, 0.075),
        metallic: 0.5,
        perceptual_roughness: 0.65,
        ..default()
    });
    let ember = materials.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.06, 0.04),
        emissive: LinearRgba::rgb(5.0, 1.2, 0.2),
        ..default()
    });
    let pieces = (0..PIECES)
        .map(|n| {
            commands
                .spawn((
                    Piece::default(),
                    Mesh3d(shapes[n % 2].clone()),
                    MeshMaterial3d(if n % 5 == 0 { &ember } else { &metal }.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    let lights = (0..BLASTS)
        .map(|_| {
            commands
                .spawn((
                    Glare { full: 0.0 },
                    PointLight {
                        color: Color::srgb(1.0, 0.6, 0.28),
                        intensity: 0.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    commands.insert_resource(Stock {
        blasts,
        hits,
        puffs,
        pieces: Ring {
            all: pieces,
            next: 0,
        },
        lights: Ring {
            all: lights,
            next: 0,
        },
        thrown: 0,
    });
}

/// Whatever was blown up this frame, laid on parts of the pool.
fn burst(
    mut commands: Commands,
    time: Res<Time>,
    stock: Option<ResMut<Stock>>,
    mut asked: MessageReader<Explode>,
) {
    let Some(mut stock) = stock else {
        return;
    };
    let stock = &mut *stock;
    let began = MeshTag::new(time.elapsed_secs_wrapped().to_bits());
    for &Explode {
        at,
        velocity,
        size,
        what,
    } in asked.read()
    {
        stock.thrown = stock.thrown.wrapping_add(1);
        let turn = roll(stock.thrown) * std::f32::consts::TAU;
        let (ring, lasts) = match what {
            What::Blast => (&mut stock.blasts, BLAST),
            What::Hit => (&mut stock.hits, HIT),
            What::Smoke => (&mut stock.puffs, PUFF),
        };
        if let Some(card) = ring.take() {
            commands.entity(card).insert((
                began.clone(),
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_y(turn))
                    .with_scale(Vec3::splat(size)),
                Visibility::Inherited,
                Shows(lasts),
            ));
        }
        if what != What::Blast {
            continue;
        }
        if let Some(light) = stock.lights.take() {
            commands.entity(light).insert((
                Glare {
                    full: LUMENS * size,
                },
                Transform::from_translation(at),
                Visibility::Inherited,
                Shows(LIGHT),
            ));
        }
        for n in 0..THROWN {
            let Some(piece) = stock.pieces.take() else {
                break;
            };
            let mut dice = || {
                stock.thrown = stock.thrown.wrapping_add(1);
                roll(stock.thrown)
            };
            let way = (spread(n, THROWN) + Vec3::Y * 0.5).normalize();
            let shape = Vec3::new(
                0.1 + 0.2 * dice(),
                0.03 + 0.08 * dice(),
                0.1 + 0.25 * dice(),
            );
            let thrown = Piece {
                velocity: velocity * 0.6 + way * size * THROW * (0.4 + dice()),
                turns: (Vec3::new(dice(), dice(), dice()) - 0.5) * 24.0,
                size: shape * size * 0.5,
                puff: TRAILED * dice(),
                trails: if n % 3 == 0 { TRAILS } else { 0.0 },
                lies: false,
            };
            commands.entity(piece).insert((
                Transform::from_translation(at + way * size * 0.2).with_scale(thrown.size),
                thrown,
                Visibility::Inherited,
                Shows(PIECE),
            ));
        }
    }
}

/// Pieces fly, fall and come to lie, trailing smoke to begin with.
fn fly(
    time: Res<Time>,
    mut smoke: MessageWriter<Explode>,
    mut pieces: Query<(&mut Piece, &Shows, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut piece, left, mut at) in &mut pieces {
        if left.0 < 1.0 {
            at.scale = piece.size * left.0.max(0.01);
        }
        if piece.lies {
            continue;
        }
        piece.velocity.y -= GRAVITY * dt;
        piece.velocity *= (-0.25 * dt).exp();
        at.translation += piece.velocity * dt;
        at.rotation = (Quat::from_scaled_axis(piece.turns * dt) * at.rotation).normalize();
        let floor = height(at.translation.x, at.translation.z).max(waterline());
        if at.translation.y <= floor {
            at.translation.y = floor;
            piece.lies = true;
        }
        piece.trails -= dt;
        piece.puff -= dt;
        if piece.trails > 0.0 && piece.puff <= 0.0 {
            piece.puff = TRAILED;
            smoke.write(Explode {
                at: at.translation,
                velocity: Vec3::ZERO,
                size: 0.6,
                what: What::Smoke,
            });
        }
    }
}

/// What shows is hidden again once its seconds are out, and the lights die.
#[allow(clippy::type_complexity)]
fn fade(
    mut commands: Commands,
    time: Res<Time>,
    mut shown: Query<(
        Entity,
        &mut Shows,
        &mut Visibility,
        Option<(&Glare, &mut PointLight)>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, mut left, mut seen, light) in &mut shown {
        left.0 -= dt;
        if let Some((glare, mut light)) = light {
            let share = (left.0 / LIGHT).clamp(0.0, 1.0);
            light.intensity = glare.full * share * share;
            light.range = glare.full / LUMENS * REACH;
        }
        if left.0 <= 0.0 {
            *seen = Visibility::Hidden;
            commands.entity(entity).remove::<Shows>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(100),
            ))
            .init_resource::<Assets<Shader>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<BlastMaterial>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_message::<Explode>()
            .add_systems(Startup, stock)
            .add_systems(Update, (fly, burst, fade).chain());
        app
    }

    #[test]
    fn blown_up_again_and_again_nothing_is_spawned_and_all_of_it_goes() {
        let mut app = app();
        app.update();
        let parts = |app: &mut App| {
            let mut all = app.world_mut().query::<&Visibility>();
            let seen = all.iter(app.world());
            let shown = seen.filter(|seen| **seen != Visibility::Hidden).count();
            (all.iter(app.world()).count(), shown)
        };
        let made = parts(&mut app).0;
        for _ in 0..20 {
            app.world_mut().write_message(Explode {
                at: Vec3::Y * 500.0,
                velocity: Vec3::ZERO,
                size: 3.0,
                what: What::Blast,
            });
            app.update();
        }
        let (now, shown) = parts(&mut app);
        assert_eq!(now, made);
        assert!(shown >= BLASTS + PIECES, "{shown} shown");
        for _ in 0..((PIECE + PUFF) / 0.1) as usize + 5 {
            app.update();
        }
        assert_eq!(parts(&mut app), (made, 0));
    }

    #[test]
    fn a_piece_comes_to_lie_on_the_ground() {
        let mut app = app();
        app.update();
        let floor = height(20.0, 20.0).max(waterline());
        app.world_mut().write_message(Explode {
            at: Vec3::new(20.0, floor + 3.0, 20.0),
            velocity: Vec3::ZERO,
            size: 2.0,
            what: What::Blast,
        });
        for _ in 0..50 {
            app.update();
        }
        let mut pieces = app.world_mut().query::<(&Piece, &Shows, &Transform)>();
        let mut thrown = 0;
        for (piece, _, at) in pieces.iter(app.world()) {
            let ground = height(at.translation.x, at.translation.z).max(waterline());
            assert!(piece.lies && (at.translation.y - ground).abs() < 1e-3);
            thrown += 1;
        }
        assert_eq!(thrown, THROWN);
    }
}
