//! What stands thrown on the ground: one field of how high the ground and
//! whatever is built on it stand over each half tile, round the player, and
//! the sun it is thrown by. A cliff throws its shadow as a house does.
//! Whatever draws the ground -- the lawn, its tufts, the kit's streets and
//! floors -- reads it where it is drawn and hands the shade on in the canvas
//! alpha, and the shown pass lays it with the clouds' and the craft's as the
//! most of the three. A cloud over a house's shadow is one shade, not two.

use std::sync::Arc;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, ShaderType, TextureDimension, TextureFormat};

use super::{CREST, Kit, Occluder};
use crate::actor::player::Player;
use crate::scenery::kit_material::KitMaterial;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
use crate::world::daylight::{TimeOfDay, sun_stepped};

pub struct ShadePlugin;

impl Plugin for ShadePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shade>()
            .init_resource::<Relief>()
            .add_systems(Startup, compile)
            .add_systems(PostUpdate, (lay, follow_the_sun, show).chain());
    }
}

/// The field and how it is read, as every material over the ground takes it.
#[derive(Resource, Default)]
pub struct Shade {
    pub field: Option<Handle<Image>>,
    pub view: ShadeView,
    round: Option<ChunkCoord>,
}

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct ShadeView {
    /// The field's south-west corner in tiles, texels a tile, texels a side.
    pub at: Vec4,
    /// Ground run per tile of height in tiles, the shade a sunlit shadow
    /// lays, and the most height a shadow is thrown from.
    pub thrown: Vec4,
    /// The shade laid at the foot of a wall, whatever the sun.
    pub near: Vec4,
}

/// Half tiles: a house's eaves stand half a tile past its room, so every
/// edge the field holds lands on a texel's.
pub(crate) const PER_TILE: u32 = 2;

/// Tiles of height a texel's whole value stands for.
const TALLEST: f32 = 16.0;

/// Each laid chunk's ground, a texel a half tile, rows south first, as threes:
/// the top of whatever of the ground's own stands there -- a boulder -- the
/// ground under it, and which habitat's lawn it is. Worked out with the
/// chunk's blocks, off the frame.
#[derive(Resource, Default)]
pub(crate) struct Relief(pub(crate) HashMap<ChunkCoord, Arc<[u8]>>);

/// A height in tiles as the field holds it.
pub(crate) fn level(tiles: f32) -> u8 {
    ((tiles / TALLEST).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The ground under a field `side` texels a side from `origin`, in threes as
/// [`Relief`] has them, a chunk's row at a time; nought where a chunk is not
/// laid yet.
fn relieved(origin: IVec2, side: usize, relief: &Relief) -> Vec<[u8; 3]> {
    let mut field = vec![[0u8; 3]; side * side];
    let wide = (CHUNK_TILES * PER_TILE) as usize;
    for (chunk_y, rows) in field.chunks_mut(side * wide).enumerate() {
        for x in 0..side / wide {
            let coord = ChunkCoord::from_tile(
                origin + IVec2::new((x * wide) as i32, (chunk_y * wide) as i32) / PER_TILE as i32,
            );
            let Some(laid) = relief.0.get(&coord) else {
                continue;
            };
            for (row, from) in rows.chunks_mut(side).zip(laid.chunks(wide * 3)) {
                row[x * wide..(x + 1) * wide].copy_from_slice(from.as_chunks::<3>().0);
            }
        }
    }
    field
}

/// A building's shadow against a figure's, thrown the same way: half as far,
/// or a street of houses is a street in the dark.
const SHORTER: f32 = 0.5;

/// Twin of `THROW` in `actor/shadow.wesl`.
const FIGURE_THROW: f32 = 2.0;

/// The furthest a shadow lies from what throws it, in tiles: a tower at dusk
/// would otherwise lay its shade over half a town.
const REACH: f32 = 3.0;

/// Against a cloud's shade: under one, so a shadow under a cloud is the
/// cloud's.
const INK: f32 = 0.9;

/// At a wall's foot, and how much of that the night keeps.
const NEAR_INK: f32 = 0.5;
const NIGHT_NEAR: f32 = 0.4;

/// Ground run per tile of height, in tiles: a figure's throw lifted from the
/// screen onto the ground the way `actor/shadow.wesl` lays it.
fn run(sun: f32) -> Vec2 {
    let up = (crate::iso::view() * Vec3::Y).y;
    let slant = crate::actor::shadow::throw_at(sun) * FIGURE_THROW * up * SHORTER;
    let across = crate::iso::view() * Vec3::X;
    let toward = crate::iso::along_the_ground() * Vec3::Z;
    let scene = across * slant.x - toward * (slant.y / crate::iso::squash());
    Vec2::new(scene.x, -scene.z)
}

/// Each box's room, south-west to north-east in tiles, at its height, laid
/// into a field `side` texels a side from `origin`.
fn laid(origin: IVec2, side: usize, rooms: impl Iterator<Item = (Vec2, Vec2, f32)>) -> Vec<u8> {
    let mut field = vec![0u8; side * side];
    let per = PER_TILE as f32;
    let last = side as f32 - 1.0;
    for (low, high, tall) in rooms {
        let value = level(tall).max(1);
        let first = ((low - origin.as_vec2()) * per - 0.5)
            .ceil()
            .max(Vec2::ZERO);
        let end = ((high - origin.as_vec2()) * per - 0.5)
            .floor()
            .min(Vec2::splat(last));
        if first.x > end.x || first.y > end.y {
            continue;
        }
        for y in first.y as usize..=end.y as usize {
            for texel in &mut field[y * side + first.x as usize..=y * side + end.x as usize] {
                *texel = (*texel).max(value);
            }
        }
    }
    field
}

fn lay(
    mut shade: ResMut<Shade>,
    mut images: ResMut<Assets<Image>>,
    occluders: Query<&Occluder>,
    changed: Query<(), Changed<Occluder>>,
    mut removed: RemovedComponents<Occluder>,
    player: Query<&Transform, With<Player>>,
    relief: Res<Relief>,
) {
    let removed = removed.read().count() > 0;
    let Ok(at) = player.single() else { return };
    let here = ChunkCoord::from_world(at.translation.truncate());
    if shade.round == Some(here) && changed.is_empty() && !removed && !relief.is_changed() {
        return;
    }
    let reach = crate::world::LOAD_RADIUS * CHUNK_TILES as i32;
    let origin = here.origin_tile() - IVec2::splat(reach);
    let side = ((2 * reach + CHUNK_TILES as i32) as u32 * PER_TILE) as usize;
    let ground = relieved(origin, side, &relief);
    let built = laid(
        origin,
        side,
        occluders.iter().map(|occluder| {
            (
                occluder.low + occluder.eaves,
                occluder.high - occluder.eaves,
                occluder.top - CREST * 0.5,
            )
        }),
    );
    // Red the top of whatever stands there, green the ground's own, blue whose
    // lawn it is.
    let field = ground
        .iter()
        .zip(&built)
        .flat_map(|([top, ground, habitat], built)| [*top.max(built), *ground, *habitat, 255])
        .collect();
    let image = Image::new(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        field,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    shade.field = Some(images.add(image));
    shade.view.at = Vec4::new(
        origin.x as f32,
        origin.y as f32,
        PER_TILE as f32,
        side as f32,
    );
    shade.round = Some(here);
}

fn follow_the_sun(clock: Res<TimeOfDay>, mut shade: ResMut<Shade>) {
    let sun = sun_stepped(clock.clock);
    let run = run(sun);
    let highest = (REACH / run.length().max(1e-3)).min(TALLEST);
    let thrown = run.extend(sun * INK).extend(highest);
    let near = Vec4::new(
        NEAR_INK * (NIGHT_NEAR + (1.0 - NIGHT_NEAR) * sun),
        0.0,
        0.0,
        0.0,
    );
    if shade.view.thrown != thrown || shade.view.near != near {
        shade.view.thrown = thrown;
        shade.view.near = near;
    }
}

/// Compared through `get` first: `get_mut` alone re-uploads the kit's bind
/// group, and this is asked every frame.
fn show(shade: Res<Shade>, kit: Option<Res<Kit>>, mut materials: ResMut<Assets<KitMaterial>>) {
    let Some(kit) = kit else { return };
    if let Some(drawn) = materials.get(&kit.material)
        && (drawn.field != shade.field || drawn.shade != shade.view)
        && let Some(mut drawn) = materials.get_mut(&kit.material)
    {
        drawn.field = shade.field.clone();
        drawn.shade = shade.view;
    }
}

const GROUND: Handle<Shader> = uuid_handle!("8d2f4a17-6b3e-4c90-a1d5-3e7f92b0c468");
const FIELD: Handle<Shader> = uuid_handle!("c41e9b26-0f7a-4d38-9e52-b6a0d3f18e7c");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &GROUND,
        crate::iso::wesl(
            format!(
                "const TILE: f32 = {:?};\n{}",
                TILE_SIZE as f32,
                include_str!("ground_shade.wesl"),
            ),
            "embedded://rareicon/ground_shade.wesl",
        ),
    );
    let _ = shaders.insert(
        &FIELD,
        crate::iso::wesl(
            format!(
                "const TALLEST: f32 = {TALLEST:?};\n{}",
                include_str!("built_shade.wesl"),
            ),
            "embedded://rareicon/built_shade.wesl",
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_is_laid_and_its_eaves_left_open() {
        let field = laid(
            IVec2::ZERO,
            8,
            [(Vec2::new(1.0, 1.0), Vec2::new(2.5, 2.0), 4.0)].into_iter(),
        );
        let at = |x: usize, y: usize| field[y * 8 + x];
        assert_eq!(at(2, 2), 64);
        assert_eq!(at(4, 3), 64);
        assert_eq!(at(1, 2), 0);
        assert_eq!(at(5, 2), 0);
        assert_eq!(at(2, 4), 0);
    }

    #[test]
    fn a_shadow_is_thrown_further_by_a_low_sun() {
        assert!(run(0.4).length() > run(1.0).length());
        assert!(run(1.0).length() > 0.0);
    }
}
