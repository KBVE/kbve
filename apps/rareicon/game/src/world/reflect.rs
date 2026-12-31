//! What stands at a pond's edge, shown again in it: every sheet the figure is
//! drawn from, turned over about the feet and cut off at the waterline.
//!
//! Found through the shadows, drawn from the figure. A shadow is one silhouette
//! of the base body, because clothing layers stacked would only darken it
//! twice; a reflection is the figure as it looks, so it takes the whole rig --
//! the shadow's siblings -- a quad to a layer, in the order they are worn.
//! Anything that casts a shadow is something standing up, which is the same
//! list as things that reflect, so nothing that spawns a figure had to learn
//! about this. What throws no silhouette -- a cart, a slime -- carries
//! [`Reflected`] instead.

use crate::iso::Sprite;
use bevy::asset::uuid_handle;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::TextureAtlasLayout;
use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;

use crate::actor::memao::STACK;
use crate::actor::shadow::{Pool, ShadowQuads, Silhouette};
use crate::iso::{self, Headings, Indexed, Nearer};
use crate::world::chunk::{CHUNK_SPAN, ChunkCoord, TILE_SIZE};
use crate::world::wade::Wading;
use crate::world::water::{MARGIN, SCALE, Wet};

/// Sort distance per layer: far under the gap between two figures.
const RANK_STEP: f32 = 0.001;

/// How much of the figure survives the water. Low: a pond shows a suggestion,
/// and a crisp copy reads as a second character standing on their head.
const STRENGTH: f32 = 0.38;

/// How much of the water's colour the reflection takes.
const TINT: f32 = 0.55;

/// Sideways pull, as a share of the cell's width, and how fast it runs.
const SWAY: f32 = 0.055;
const SWAY_SPEED: f32 = 0.9;

/// Every reflection of a sheet worn at one place in the stack, over one
/// mask. Its cell, how deep it wades and whose chunk's mask it reads are its
/// row of `iso::table`, read by its `MeshTag`: chunks of open sea share a mask,
/// and every change to a material prepares and binds it again.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct ReflectMaterial {
    #[uniform(2)]
    pub sway: Vec4,
    #[texture(3)]
    #[sampler(4)]
    pub sheet: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub mask: Handle<Image>,
    /// The layer's place in the figure's stack, in `x`; one in `y` where the
    /// sheet holds [`Indexed`] colours rather than colours.
    #[uniform(7)]
    pub rank: Vec4,
    #[texture(8, sample_type = "u_int")]
    pub table: Handle<Image>,
    #[texture(9)]
    pub palette: Option<Handle<Image>>,
}

impl Material for ReflectMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Outermost first, so it is the layer that writes the depth and every
    /// layer under it is hidden where it is drawn: each is see-through on its
    /// own, and blended one over another the body shows through the shirt.
    fn depth_bias(&self) -> f32 {
        -self.rank.x * RANK_STEP
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

/// Put together at startup: the view's constants go in front of the source.
const SHADER: Handle<Shader> = uuid_handle!("c41d7e9a-5b02-4f3e-8d61-2a9c0e7f4b18");

/// A body shown in the water as a figure is: its own sprite and each of its
/// children's, a quad to a layer, cut where its [`Wading`] says.
#[derive(Component, Default)]
pub struct Reflected;

/// Which layer of which figure has been given a quad, and the quad's row, so
/// nothing is doubled.
///
/// Only the half turned over onto the water: the half under it is hidden by
/// the surface, which crosses a wader where the bed is sunk under them.
#[derive(Resource, Default)]
struct Mirrored(HashMap<Entity, (Entity, u32)>);

/// Everything two [`ReflectMaterial`]s can differ in: sheet, palette, mask and
/// place in the stack.
type Kind = (AssetId<Image>, Option<AssetId<Image>>, AssetId<Image>, u32);

#[derive(Resource, Default)]
struct Reflections(HashMap<Kind, Handle<ReflectMaterial>>);

pub struct ReflectPlugin;

impl Plugin for ReflectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mirrored>()
            .init_resource::<Reflections>()
            .add_plugins(MaterialPlugin::<ReflectMaterial>::default())
            .add_systems(Startup, (compile, rehearse))
            .add_systems(PostUpdate, mirror.in_set(crate::iso::Placing));
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const TABLE_WIDE: u32 = {}u;\nconst MASK_SCALE: f32 = {SCALE:?};\n\
                 const CHUNK_SPAN: f32 = {CHUNK_SPAN:?};\nconst MASK_MARGIN: f32 = {:?};\n{}",
                iso::shader_constants(),
                iso::table::WIDE,
                (MARGIN * TILE_SIZE) as f32,
                include_str!("reflect.wesl")
            ),
            "rareicon/world/reflect.wesl",
        ),
    );
}

/// A figure's reflection drawn once under the cover, so its pipeline is
/// compiled there: compiled on the frame the first figure came to a bank, it
/// held one 0.28 s.
fn rehearse(
    mut commands: Commands,
    mut quads: ResMut<ShadowQuads>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut reflections: ResMut<Assets<ReflectMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let material = reflections.add(ReflectMaterial {
        sway: Vec4::ZERO,
        sheet: Handle::default(),
        mask: Handle::default(),
        rank: Vec4::ZERO,
        table: iso::table::TABLE,
        palette: None,
    });
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        quads.of(&mut meshes, 64, 48),
        material,
    );
}

/// A chunk in one word of a row, sixteen bits a side: as far out as `f32` tells
/// one world pixel from the next.
fn packed(chunk: ChunkCoord) -> u32 {
    (chunk.0.x as u32 & 0xffff) | (chunk.0.y as u32) << 16
}

/// One quad per layer of a figure, kept on the water under it. Hidden rather
/// than despawned when a figure walks away from the bank: a player crossing a
/// shore would otherwise spawn and drop a stack of them every few frames.
#[allow(clippy::too_many_arguments)]
fn mirror(
    mut commands: Commands,
    wet: Res<Wet>,
    mut mirrored: ResMut<Mirrored>,
    mut quads: ResMut<ShadowQuads>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut reflections, mut kept, mut table): (
        ResMut<Assets<ReflectMaterial>>,
        ResMut<Reflections>,
        ResMut<iso::table::Table>,
    ),
    layouts: Res<Assets<TextureAtlasLayout>>,
    images: Res<Assets<Image>>,
    (silhouettes, reflected): (
        Query<&ChildOf, With<Silhouette>>,
        Query<Entity, With<Reflected>>,
    ),
    rigs: Query<(
        &GlobalTransform,
        Option<&Children>,
        Option<&ChildOf>,
        Option<&Nearer>,
    )>,
    wading: Query<&Wading>,
    headings: Res<Headings>,
    worn: Query<
        (
            &Sprite,
            &Transform,
            &GlobalTransform,
            Option<&Anchor>,
            &InheritedVisibility,
            Option<&Indexed>,
        ),
        (Without<Silhouette>, Without<Pool>),
    >,
    // Disjoint from `worn` by the filter, not by the components: both touch
    // `Transform`, and bevy takes a shared component for a conflict whatever
    // else the two ask for.
    mut drawn: Query<
        (
            &mut MeshMaterial3d<ReflectMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        Without<Sprite>,
    >,
) {
    mirrored.0.retain(|layer, (quad, slot)| {
        if worn.contains(*layer) {
            return true;
        }
        table.give(*slot);
        commands.entity(*quad).despawn();
        false
    });

    let mut used = bevy::platform::collections::HashSet::new();
    let found = silhouettes
        .iter()
        .map(ChildOf::parent)
        .filter(|rig| !reflected.contains(*rig))
        .chain(&reflected);
    for rig in found {
        let Ok((at, stack, worn_by, nearer)) = rigs.get(rig) else {
            continue;
        };
        // The body's own sprite first, then what it wears.
        let stack = || std::iter::once(rig).chain(stack.into_iter().flatten().copied());
        let feet = at.translation().truncate();
        let water = wet.mask_at(feet);
        if water.is_none() {
            for layer in stack() {
                if let Some(&(quad, _)) = mirrored.0.get(&layer)
                    && let Ok((_, _, mut visibility)) = drawn.get_mut(quad)
                {
                    visibility.set_if_neq(Visibility::Hidden);
                }
            }
            continue;
        }
        let heading = headings
            .of(rig)
            .or_else(|| worn_by.and_then(|figure| headings.of(figure.parent())))
            .or_else(|| headings.near(feet));
        // On a bridge's deck the figure stands over the water, and is turned
        // over about the water's surface, not about its own feet.
        let over = rareicon_world::bridge::height(feet);
        // A figure standing in the water is reflected from where the water
        // cuts them, not from their feet, and what is under it is not
        // reflected at all.
        // A body drawn nearer to keep its lowest row out of the ground meets
        // the water that far under its feet, and turns over there.
        let under = nearer.map_or(0.0, |nearer| iso::cards::under_the_feet(nearer.0));
        let foot = iso::on_the_grid_heading(iso::standing(feet) - Vec3::Y * (2.0 * over), heading)
            - iso::along_the_ground() * Vec3::Z * (under / (iso::K * iso::squash()));
        let sunk = under
            + wading
                .get(rig)
                .ok()
                .or_else(|| worn_by.and_then(|figure| wading.get(figure.parent()).ok()))
                .filter(|wading| wading.wet())
                .map_or(0.0, Wading::waterline);

        let chunk = packed(ChunkCoord::from_world(feet));

        for layer in stack() {
            let Ok((sprite, worn_at, placed, anchor, seen, indexed)) = worn.get(layer) else {
                continue;
            };
            // The quad is cut for the cell it draws: one cut for a larger cell
            // reflects the empty air beside the figure.
            let Some((cell, size)) = cell_of(sprite, &layouts, &images) else {
                continue;
            };

            let size = size * placed.scale().truncate().abs();
            let middle = placed.translation().truncate()
                - anchor.map_or(Vec2::ZERO, |anchor| anchor.0) * size;
            let low = middle - size / 2.0 - feet;

            let showing = water.clone().filter(|_| seen.get());

            let Some(&(quad, slot)) = mirrored.0.get(&layer) else {
                // Only once there is water for it: every figure in the
                // world would otherwise carry a stack of hidden quads.
                if showing.is_none() {
                    continue;
                }
                let Some(slot) = table.take() else {
                    continue;
                };
                let spawned = commands
                    .spawn((
                        // Unit square, sized by its scale: see `reflect.wesl`.
                        Mesh3d(quads.cut(&mut meshes, UVec2::ONE, 1, 0)),
                        MeshMaterial3d::<ReflectMaterial>::default(),
                        MeshTag::new(slot),
                        Transform::from_translation(foot),
                        Visibility::Hidden,
                        // Drawn well away from its own quad, which is cut in
                        // world pixels.
                        NoFrustumCulling,
                    ))
                    .id();
                mirrored.0.insert(layer, (spawned, slot));
                continue;
            };

            let Ok((mut handle, mut transform, mut visibility)) = drawn.get_mut(quad) else {
                continue;
            };

            let Some((mask, ..)) = showing else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            visibility.set_if_neq(Visibility::Inherited);
            let wanted = Transform::from_translation(foot).with_scale(size.extend(1.0));
            if *transform != wanted {
                *transform = wanted;
            }

            let [cx, cy, cz, cw] = cell.to_array().map(f32::to_bits);
            let [lx, ly] = low.to_array().map(f32::to_bits);
            table.write(slot, [cx, cy, cz, cw, sunk.to_bits(), lx, ly, chunk]);
            // Worn in the order the figure wears it; the body itself sorts by
            // where it stands, and is the bottom of its stack.
            let rank = match layer == rig {
                true => 0.0,
                false => worn_at.translation.z / STACK,
            };
            let palette = indexed.map(|indexed| &indexed.0);
            let key = (
                sprite.image.id(),
                palette.map(Handle::id),
                mask.id(),
                rank.to_bits(),
            );
            used.insert(key);
            let material = kept
                .0
                .entry(key)
                .or_insert_with(|| {
                    reflections.add(ReflectMaterial {
                        sway: Vec4::new(SWAY, SWAY_SPEED, STRENGTH, TINT),
                        sheet: sprite.image.clone(),
                        mask: mask.clone(),
                        rank: Vec4::new(rank, f32::from(u8::from(palette.is_some())), 0.0, 0.0),
                        table: iso::table::TABLE,
                        palette: palette.cloned(),
                    })
                })
                .clone();
            if handle.0 != material {
                handle.0 = material;
            }
        }
    }
    // Only what is reflected now: kept, every pond's mask a figure ever
    // waded past stayed loaded long after its chunk was let go.
    kept.0.retain(|key, _| used.contains(key));
}

/// Which part of a sheet a sprite is showing, in texture coordinates and
/// turned over as the sprite is, and how big it is drawn before scale.
///
/// Nothing for a sprite that is not showing a cell of an atlas. A rig carries
/// children that are not layers of the figure, and taking the whole of one's
/// sheet for its cell drew the entire sheet squashed onto a figure-sized quad:
/// a pale block hanging off everybody who waded in.
fn cell_of(
    sprite: &Sprite,
    layouts: &Assets<TextureAtlasLayout>,
    images: &Assets<Image>,
) -> Option<(Vec4, Vec2)> {
    // A baked figure shows a rectangle of a page rather than a cell of a grid.
    let (cell, size) = if let Some(rect) = sprite.rect {
        let page = images.get(&sprite.image)?.size().as_vec2();
        (
            Vec4::new(
                rect.min.x / page.x,
                rect.min.y / page.y,
                rect.width() / page.x,
                rect.height() / page.y,
            ),
            rect.size(),
        )
    } else {
        let atlas = sprite.texture_atlas.as_ref()?;
        let layout = layouts.get(&atlas.layout)?;
        let cell = *layout.textures.get(atlas.index)?;
        let sheet = layout.size.as_vec2();
        (
            Vec4::new(
                cell.min.x as f32 / sheet.x,
                cell.min.y as f32 / sheet.y,
                cell.width() as f32 / sheet.x,
                cell.height() as f32 / sheet.y,
            ),
            cell.size().as_vec2(),
        )
    };
    let cell = match sprite.flip_x {
        true => Vec4::new(cell.x + cell.z, cell.y, -cell.z, cell.w),
        false => cell,
    };
    Some((cell, sprite.custom_size.unwrap_or(size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Vec2 = Vec2::new(8.0, 8.0);
    const WEST: Vec2 = Vec2::new(8.0 - 3.0 * CHUNK_SPAN, 8.0 - CHUNK_SPAN);

    /// How many frames the materials were written in.
    #[derive(Resource, Default)]
    struct Written(u32);

    fn sea(at: impl IntoIterator<Item = Vec2>) -> App {
        let mut app = App::new();
        app.init_resource::<Mirrored>()
            .init_resource::<Reflections>()
            .init_resource::<ShadowQuads>()
            .init_resource::<iso::table::Table>()
            .init_resource::<Headings>()
            .init_resource::<Written>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<ReflectMaterial>>()
            .insert_resource(Wet::flooded(at))
            .add_systems(
                Update,
                (
                    mirror,
                    |materials: Res<Assets<ReflectMaterial>>, mut written: ResMut<Written>| {
                        written.0 += u32::from(materials.is_changed());
                    },
                )
                    .chain(),
            );
        app
    }

    fn figure(app: &mut App, sheet: &Handle<Image>, at: Vec2) -> Entity {
        let at = Transform::from_translation(at.extend(0.0));
        app.world_mut()
            .spawn((
                Reflected,
                Sprite {
                    image: sheet.clone(),
                    rect: Some(Rect::new(0.0, 0.0, 1.0, 1.0)),
                    ..default()
                },
                at,
                GlobalTransform::from(at),
                InheritedVisibility::VISIBLE,
            ))
            .id()
    }

    fn sheet(app: &mut App) -> Handle<Image> {
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default())
    }

    fn worn_by(app: &App, figure: Entity) -> AssetId<ReflectMaterial> {
        let (quad, _) = app.world().resource::<Mirrored>().0[&figure];
        app.world()
            .get::<MeshMaterial3d<ReflectMaterial>>(quad)
            .unwrap()
            .0
            .id()
    }

    /// Twin of the shader's.
    fn corner_of(word: u32) -> Vec2 {
        let side =
            |bits: u32| (bits as i32 >> 16) as f32 * CHUNK_SPAN - (MARGIN * TILE_SIZE) as f32;
        Vec2::new(side(word << 16), side(word))
    }

    #[test]
    fn figures_in_two_chunks_of_open_sea_each_keep_their_own_corner() {
        let mut app = sea([HERE, WEST]);
        let sheet = sheet(&mut app);
        let figures = [HERE, WEST].map(|at| (figure(&mut app, &sheet, at), at));
        // A quad is laid on the first frame and dressed on the second.
        app.update();
        app.update();

        assert_eq!(app.world().resource::<Assets<ReflectMaterial>>().len(), 1);
        for (figure, at) in figures {
            let (_, slot) = app.world().resource::<Mirrored>().0[&figure];
            let row = app.world().resource::<iso::table::Table>().row(slot);
            let (_, corner, scale) = app.world().resource::<Wet>().mask_at(at).unwrap();
            assert_eq!(corner_of(row[7]), corner);
            assert_eq!(scale, SCALE);
        }

        let before = app.world().resource::<Written>().0;
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<Written>().0,
            before,
            "a still frame wrote the materials"
        );
    }

    #[test]
    fn one_sheet_in_two_palettes_is_two_materials() {
        let mut app = sea([HERE]);
        let [sheet, red, blue] = std::array::from_fn(|_| sheet(&mut app));
        let [a, b] = [red, blue].map(|palette| {
            let figure = figure(&mut app, &sheet, HERE);
            app.world_mut().entity_mut(figure).insert(Indexed(palette));
            figure
        });
        app.update();
        app.update();
        assert_ne!(worn_by(&app, a), worn_by(&app, b));
    }
}
