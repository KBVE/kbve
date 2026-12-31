//! What plants, grass and stones are drawn with: one material in a few
//! kinds, and every mesh of them, grown once off the frame thread.

use std::sync::Arc;

use bevy::asset::uuid_handle;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::grow::{self, Kind, Low};
use super::paint::{self, Picture};
use super::wild::Life;
use crate::world::anchor::Rebased;
use crate::world::planet::Globe;
use crate::world::wind::Wind;

pub type Planted = ExtendedMaterial<StandardMaterial, Flora>;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Flora {
    /// What `flora.wesl` reads: its header says which is which.
    #[uniform(100)]
    slots: [Vec4; 4],
    #[storage(101, read_only)]
    tread: Handle<ShaderBuffer>,
    #[storage(102, read_only)]
    sun: Handle<ShaderBuffer>,
    #[texture(103)]
    #[sampler(104)]
    detail: Option<Handle<Image>>,
}

impl MaterialExtension for Flora {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("4c1f9b72-58e3-4d06-b7a9-0e62d35fc814");
/// The way to what lights the land, which leaves let through
/// (`base::held`).
const SUN: Handle<ShaderBuffer> = uuid_handle!("a97e2d50-1b64-4f38-92cd-74f08be6135a");
/// How far the light turns before the leaves are told, as a chord.
const TURNED: f32 = 0.01;

/// Metres trees are drawn near, and to, as meshes; and as cards.
pub const NEAR: f32 = 45.0;
pub const MIDDLE: f32 = 190.0;
pub const FAR: f32 = 900.0;
/// Of far woods, past single trees' cards.
pub const WOODS: f32 = 3_000.0;
/// Metres grass is drawn blade by blade, and to, in tufts.
pub const BLADES: f32 = 28.0;
pub const TUFTS: f32 = 78.0;
/// And to, in broad blades.
pub const SWARD: f32 = 260.0;

/// Meshes to each kind.
pub const VARIANTS: usize = 5;
/// Blades to a tile of grass close by and further off.
const NEAR_BLADES: usize = 1_000;
const FAR_BLADES: usize = 340;

/// Metres out and up each far picture holds.
pub type Frames = [(f32, f32); 16];

#[derive(Resource)]
pub struct Nursery {
    /// By kind, variant, and whether from close by.
    trees: Vec<[[Handle<Mesh>; 2]; VARIANTS]>,
    lows: Vec<[Handle<Mesh>; VARIANTS]>,
    /// By whether dry, variant, and whether from close by.
    turf: Vec<[[Handle<Mesh>; 2]; 2]>,
    pub plants: Handle<Planted>,
    pub soft: Handle<Planted>,
    pub cards: Handle<Planted>,
    pub woods: Handle<Planted>,
    pub blades: Handle<Planted>,
    pub tufts: Handle<Planted>,
    pub sward: Handle<Planted>,
    pub stone: Handle<Planted>,
    /// And as a dry world's dust has stained it.
    pub rust: Handle<Planted>,
    /// Small life's, by [`Life::look`].
    pub looks: [Handle<Planted>; 4],
    lives: Vec<Handle<Mesh>>,
    pub frames: Arc<Frames>,
}

impl Nursery {
    pub fn tree(&self, kind: Kind, variant: usize, near: bool) -> Handle<Mesh> {
        self.trees[kind as usize][variant % VARIANTS][near as usize].clone()
    }

    pub fn low(&self, kind: Low, variant: usize) -> Handle<Mesh> {
        self.lows[kind as usize][variant % VARIANTS].clone()
    }

    pub fn turf(&self, dry: bool, variant: usize, near: bool) -> Handle<Mesh> {
        self.turf[dry as usize][variant % 2][near as usize].clone()
    }

    pub fn life(&self, life: Life) -> Handle<Mesh> {
        self.lives[life as usize].clone()
    }

    fn materials(&self) -> [&Handle<Planted>; 13] {
        let [birds, flies, motes, hares] = &self.looks;
        [
            &self.plants,
            &self.soft,
            &self.cards,
            &self.woods,
            &self.blades,
            &self.tufts,
            &self.sward,
            &self.stone,
            &self.rust,
            birds,
            flies,
            motes,
            hares,
        ]
    }
}

/// The nursery as grown, before the GPU has it.
struct Grown {
    trees: Vec<[[Mesh; 2]; VARIANTS]>,
    lows: Vec<[Mesh; VARIANTS]>,
    turf: Vec<[[Mesh; 2]; 2]>,
    lives: Vec<Mesh>,
    leaves: Image,
    pictures: [Image; 2],
    grain: Image,
    frames: Frames,
}

fn grown() -> Grown {
    let leaves = Picture::leaves();
    let [mut colours, mut normals] = Picture::blanks();
    let mut frames: Frames = [(1.0, 1.0); 16];
    for kind in Kind::ALL {
        for (view, n) in kind.pictures().enumerate() {
            let sprout = grow::tree(kind, view as u32, true);
            frames[n] = sprout.reach();
            leaves.portray(
                &sprout,
                (view as f32 * 1.9, kind == Kind::Boulder),
                frames[n],
                n,
                &mut colours,
                &mut normals,
            );
        }
    }
    Grown {
        trees: Kind::ALL
            .into_iter()
            .map(|kind| {
                std::array::from_fn(|seed| {
                    [false, true].map(|fine| grow::tree(kind, seed as u32, fine).mesh())
                })
            })
            .collect(),
        lows: Low::ALL
            .into_iter()
            .map(|kind| std::array::from_fn(|seed| grow::low(kind, seed as u32).mesh()))
            .collect(),
        turf: [false, true]
            .into_iter()
            .map(|dry| {
                [1, 2].map(|seed| {
                    [
                        grow::turf(FAR_BLADES, 1, seed + 5, dry).mesh(),
                        grow::turf(NEAR_BLADES, 2, seed, dry).mesh(),
                    ]
                })
            })
            .collect(),
        lives: Life::ALL.map(|life| life.mesh().mesh()).into(),
        leaves: leaves.image(true),
        pictures: [colours.image(true), normals.image(false)],
        grain: paint::grain(),
        frames,
    }
}

pub struct FloraPlugin;

impl Plugin for FloraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Planted>::default())
            .add_systems(Startup, (compile, hold))
            .add_systems(
                Update,
                (
                    raise.run_if(not(resource_exists::<Nursery>)),
                    (follow_wind, follow_sun).run_if(resource_exists::<Nursery>),
                ),
            );
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("flora.wesl"),
            "rentearth/terrain/flora.wesl".to_owned(),
        ),
    );
}

fn hold(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put(&mut buffers, &SUN, Vec4::Y);
}

/// The wind's slots and the origin's.
fn blown(wind: &Wind, globe: &Globe) -> [Vec4; 3] {
    let [a, b] = wind.slots();
    let tiled = globe.tiled_origin();
    let gusts = wind.gust_origin(globe.pattern_origin());
    [a, b, Vec4::new(tiled.x, tiled.y, gusts, 0.0)]
}

/// Grown on the first frames, and the land bare until it is.
fn raise(
    mut commands: Commands,
    mut task: Local<crate::base::Offload<Grown>>,
    (wind, globe): (Res<Wind>, Res<Globe>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Planted>>,
) {
    if !task.busy() {
        task.start(grown);
        return;
    }
    let Some(grown) = task.done() else {
        return;
    };
    let leaves = images.add(grown.leaves);
    let [colours, normals] = grown.pictures.map(|picture| images.add(picture));
    let grain = images.add(grown.grain);
    let held = blown(&wind, &globe);
    let leafy = |texture: Option<Handle<Image>>| StandardMaterial {
        alpha_mode: match texture {
            Some(_) => AlphaMode::Mask(paint::CUT),
            None => AlphaMode::Opaque,
        },
        base_color_texture: texture,
        perceptual_roughness: 0.85,
        reflectance: 0.25,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    let mut made = |base: StandardMaterial, first: Vec4, detail: Option<Handle<Image>>| {
        materials.add(Planted {
            base,
            extension: Flora {
                slots: [first, held[0], held[1], held[2]],
                tread: crate::world::surface::TREADS,
                sun: SUN,
                detail,
            },
        })
    };
    let (plant, card, grass, stone) = (0.0, 1.0, 2.0, 3.0);
    let stony = StandardMaterial {
        perceptual_roughness: 0.85,
        reflectance: 0.35,
        ..default()
    };
    let nursery = Nursery {
        plants: made(
            leafy(Some(leaves.clone())),
            Vec4::new(plant, 0.0, 0.0, 0.0),
            None,
        ),
        soft: made(leafy(Some(leaves)), Vec4::new(plant, 0.0, 0.0, 1.0), None),
        cards: made(
            leafy(Some(colours.clone())),
            Vec4::new(card, MIDDLE * 0.94, FAR, 0.0),
            Some(normals.clone()),
        ),
        woods: made(
            leafy(Some(colours)),
            Vec4::new(card, FAR * 0.85, WOODS, 0.0),
            Some(normals),
        ),
        blades: made(leafy(None), Vec4::new(grass, 0.0, BLADES, 0.0), None),
        tufts: made(
            leafy(None),
            Vec4::new(grass, BLADES * 0.8, TUFTS, 0.0),
            None,
        ),
        sward: made(leafy(None), Vec4::new(8.0, TUFTS * 0.75, SWARD, 0.0), None),
        looks: [4.0, 5.0, 6.0, 7.0]
            .map(|kind| made(leafy(None), Vec4::new(kind, 0.0, 45.0, 0.0), None)),
        stone: made(
            stony.clone(),
            Vec4::new(stone, 0.0, 0.0, 0.0),
            Some(grain.clone()),
        ),
        rust: made(stony, Vec4::new(stone, 0.0, 0.0, 1.0), Some(grain)),
        trees: grown
            .trees
            .into_iter()
            .map(|variants| variants.map(|lods| lods.map(|mesh| meshes.add(mesh))))
            .collect(),
        lows: grown
            .lows
            .into_iter()
            .map(|variants| variants.map(|mesh| meshes.add(mesh)))
            .collect(),
        lives: grown
            .lives
            .into_iter()
            .map(|mesh| meshes.add(mesh))
            .collect(),
        turf: grown
            .turf
            .into_iter()
            .map(|variants| variants.map(|lods| lods.map(|mesh| meshes.add(mesh))))
            .collect(),
        frames: Arc::new(grown.frames),
    };
    commands.insert_resource(nursery);
}

/// A new wind or a moved world, told to every plant once.
fn follow_wind(
    (wind, globe): (Res<Wind>, Res<Globe>),
    nursery: Res<Nursery>,
    mut moved: MessageReader<Rebased>,
    mut materials: ResMut<Assets<Planted>>,
) {
    let moved = moved.read().count() > 0;
    if !moved && !wind.is_changed() && !nursery.is_added() {
        return;
    }
    let held = blown(&wind, &globe);
    for handle in nursery.materials() {
        if let Some(mut material) = materials.get_mut(handle) {
            material.extension.slots[1..].copy_from_slice(&held);
        }
    }
}

/// Where the sun stands, or the moon when it is the brighter.
fn follow_sun(
    lamps: Query<(&DirectionalLight, &GlobalTransform)>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut was: Local<Vec3>,
) {
    let brightest = lamps
        .iter()
        .max_by(|(a, _), (b, _)| a.illuminance.total_cmp(&b.illuminance));
    let Some((_, at)) = brightest else {
        return;
    };
    let way = at.back().as_vec3();
    if way.distance(*was) < TURNED {
        return;
    }
    *was = way;
    crate::base::held::put(&mut buffers, &SUN, way.extend(0.0));
}
