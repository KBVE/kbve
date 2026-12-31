//! What a boss's fight is drawn with: light made of scrolling glyphs
//! (`glyph.wesl`) and the marks on the floor of what is coming
//! (`mark.wesl`). Both keep their own time by the globals' clock, so each is
//! written once and not again.

use bevy::asset::uuid_handle;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

const GLYPHS: Handle<Shader> = uuid_handle!("7be0c1d4-52a9-4f6e-9d31-0c8e57a2f461");
const MARKS: Handle<Shader> = uuid_handle!("d4130f9a-86e7-4b02-a5cc-31f97b60e8d2");

/// The matrix's green, and the red of what is about to strike.
pub const NEON: Vec3 = Vec3::new(0.06, 1.0, 0.22);
pub const DANGER: Vec3 = Vec3::new(1.0, 0.12, 0.04);
/// A time that does not come.
const NEVER: f32 = 1e6;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        MaterialPlugin::<GlyphMaterial>::default(),
        MaterialPlugin::<MarkMaterial>::default(),
    ))
    .add_systems(Startup, (compile, kit));
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    for (handle, words, name) in [
        (&GLYPHS, include_str!("glyph.wesl"), "rentearth/glyph.wesl"),
        (&MARKS, include_str!("mark.wesl"), "rentearth/mark.wesl"),
    ] {
        let _ = shaders.insert(handle, Shader::from_wesl(words, name.to_owned()));
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct GlyphMaterial {
    #[uniform(0)]
    tint: Vec4,
    #[uniform(1)]
    grid: Vec4,
    #[uniform(2)]
    life: Vec4,
}

impl GlyphMaterial {
    /// A solid's faces, `cells` glyphs across and down each.
    pub fn faces(colour: Vec3, bright: f32, cells: Vec2) -> Self {
        Self {
            tint: colour.extend(bright),
            grid: cells.extend(1.6).extend(0.0),
            life: Vec4::new(0.0, NEVER, 0.0, 0.0),
        }
    }

    /// A wall that goes up at `now` over `rise` seconds.
    pub fn wall(colour: Vec3, bright: f32, cells: Vec2, now: f32, rise: f32) -> Self {
        Self {
            tint: colour.extend(bright),
            grid: cells.extend(2.2).extend(1.0),
            life: Vec4::new(now, NEVER, rise, 1.0),
        }
    }

    /// Goes at `now`, over `falls` seconds.
    pub fn gone(mut self, now: f32, falls: f32) -> Self {
        self.life.y = now;
        self.life.w = falls;
        self
    }

    pub fn coloured(&mut self, colour: Vec3) {
        self.tint = colour.extend(self.tint.w);
    }
}

impl Material for GlyphMaterial {
    fn fragment_shader() -> ShaderRef {
        GLYPHS.into()
    }

    /// Both faces: a wall is seen from within it and from without.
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
        AlphaMode::Add
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct MarkMaterial {
    #[uniform(0)]
    tint: Vec4,
    #[uniform(1)]
    state: Vec4,
}

impl MarkMaterial {
    /// A disc `radius` across from its middle, filling from `now` over `fills`.
    pub fn disc(now: f32, fills: f32, radius: f32) -> Self {
        Self {
            tint: DANGER.extend(2.6),
            state: Vec4::new(now, fills, 0.0, radius),
        }
    }

    /// A ring that runs out to `radius` from `now` over `runs`.
    pub fn ring(now: f32, runs: f32, radius: f32) -> Self {
        Self {
            tint: DANGER.extend(3.2),
            state: Vec4::new(now, runs, 1.0, radius),
        }
    }
}

impl Material for MarkMaterial {
    fn fragment_shader() -> ShaderRef {
        MARKS.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

/// The meshes and the materials every fight shares.
#[derive(Resource)]
pub struct Kit {
    pub cube: Handle<Mesh>,
    /// Open at both ends, a metre high and a metre from its middle.
    pub tube: Handle<Mesh>,
    /// Flat, a metre from its middle to its edge.
    pub floor: Handle<Mesh>,
    pub faces: Handle<GlyphMaterial>,
    pub hot: Handle<GlyphMaterial>,
    pub core: Handle<StandardMaterial>,
    pub line: Handle<StandardMaterial>,
    pub locked: Handle<StandardMaterial>,
}

pub(super) fn kit(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut glyphs: ResMut<Assets<GlyphMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
) {
    let mut lit = |base: Color, glow: LinearRgba, alpha_mode: AlphaMode| {
        standard.add(StandardMaterial {
            base_color: base,
            emissive: glow,
            unlit: alpha_mode == AlphaMode::Add,
            alpha_mode,
            perceptual_roughness: 0.25,
            ..default()
        })
    };
    commands.insert_resource(Kit {
        cube: meshes.add(Cuboid::from_length(1.0)),
        tube: meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(96).without_caps()),
        floor: meshes.add(Plane3d::new(Vec3::Y, Vec2::ONE)),
        faces: glyphs.add(GlyphMaterial::faces(NEON, 2.6, Vec2::splat(6.0))),
        hot: glyphs.add(GlyphMaterial::faces(NEON, 4.0, Vec2::splat(4.0))),
        core: lit(
            Color::srgb(0.004, 0.02, 0.008),
            LinearRgba::rgb(0.0, 0.05, 0.01),
            AlphaMode::Opaque,
        ),
        line: lit(
            Color::linear_rgba(1.2, 0.1, 0.04, 0.5),
            LinearRgba::BLACK,
            AlphaMode::Add,
        ),
        locked: lit(
            Color::linear_rgba(9.0, 1.2, 0.4, 1.0),
            LinearRgba::BLACK,
            AlphaMode::Add,
        ),
    });
}

/// On what is drawn for a while: seconds left of it.
#[derive(Component)]
pub struct Brief(pub f32);

pub(super) fn fade(
    mut commands: Commands,
    time: Res<Time>,
    mut brief: Query<(Entity, &mut Brief)>,
) {
    for (entity, mut left) in &mut brief {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(entity).try_despawn();
        }
    }
}

/// Light only: it neither casts a shadow nor takes one.
pub fn light() -> impl Bundle {
    (NotShadowCaster, NotShadowReceiver)
}

/// A cube of glyphs `side` across: a dark one, and its light round it.
pub fn cube(commands: &mut Commands, kit: &Kit, faces: Handle<GlyphMaterial>, side: f32) -> Entity {
    commands
        .spawn((
            Mesh3d(kit.cube.clone()),
            MeshMaterial3d(kit.core.clone()),
            NotShadowCaster,
            Transform::from_scale(Vec3::splat(side)),
            children![(
                Mesh3d(kit.cube.clone()),
                MeshMaterial3d(faces),
                light(),
                Transform::from_scale(Vec3::splat(1.02)),
            )],
        ))
        .id()
}

/// A column of glyphs going up from `at` and gone in `lasts` seconds.
pub fn pillar(
    commands: &mut Commands,
    kit: &Kit,
    glyphs: &mut Assets<GlyphMaterial>,
    at: Vec3,
    (wide, high): (f32, f32),
    (colour, now, lasts): (Vec3, f32, f32),
) {
    let cells = Vec2::new((wide * 9.0).round().max(6.0), (high * 1.8).round());
    let material = GlyphMaterial::wall(colour, 4.5, cells, now, lasts * 0.2)
        .gone(now + lasts * 0.4, lasts * 0.6);
    commands.spawn((
        Brief(lasts),
        Mesh3d(kit.tube.clone()),
        MeshMaterial3d(glyphs.add(material)),
        light(),
        Transform::from_translation(at + Vec3::Y * high / 2.0)
            .with_scale(Vec3::new(wide, high, wide)),
    ));
}
