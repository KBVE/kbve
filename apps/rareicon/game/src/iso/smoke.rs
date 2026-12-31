//! Smoke from chimneys, as a grid of how thick it lies over the view, carried
//! by the wind. A step costs by the cell, however much smoke is in it.
//!
//! The grid lies on the art pixels the weather is drawn on (`iso::weather`),
//! right and down, so the smoke stays put as the view pans.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat, TextureId,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;
use rareicon_world::settlement::Building;
use rareicon_world::structures;

use super::K;
use super::globals::{Globals, Slot};
use crate::scenery::wind::Wind;
use crate::world::chunk::TILE_SIZE;

/// Art pixels to a cell.
pub const CELL: f32 = 16.0;

/// Cells across and down: more than a wide window's art, with room past its
/// edges for a plume to blow in from a chimney out of sight.
const SIZE: UVec2 = UVec2::new(96, 64);

/// World pixels a second in the hardest wind.
const CARRIED: f32 = 24.0;

/// Art pixels a second smoke rises, whatever the wind.
const RISES: f32 = 9.0;

/// Share of a cell's smoke that leaves by each side in a second.
const SPREADS: f32 = 0.5;

/// Over a quarter, a cell would give away more than it holds.
const SPREADS_AT_MOST: f32 = 0.2;

/// Seconds for smoke to thin to a little over a third.
const THINS: f32 = 6.0;

/// Cleared below this, before the thinning reaches subnormals, which are slow.
const FAINT: f32 = 1e-6;

/// Smoke a chimney lets out a second: a little over a cell's fill.
const PUFFS: f32 = 1.2;

/// How far over its roof a chimney's top stands.
const CHIMNEY: f32 = 1.5;

/// Art pixels past the grid a building is still looked at for its chimneys.
const LOOKED_PAST: f32 = 256.0;

/// Smoke let into the air at `at`, in art pixels; one fills a clear cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emit {
    pub at: Vec2,
    pub thick: f32,
}

/// How thick the smoke lies in each cell, nought to one, by rows going down
/// from `origin`, the grid's top left in art pixels.
#[derive(Resource, Clone, Debug)]
pub struct Smoke {
    origin: Vec2,
    size: UVec2,
    cells: Vec<f32>,
    spare: Vec<f32>,
}

impl Default for Smoke {
    fn default() -> Smoke {
        Smoke::clear(Vec2::ZERO, SIZE)
    }
}

impl Smoke {
    pub fn clear(origin: Vec2, size: UVec2) -> Smoke {
        let cells = vec![0.0; size.x as usize * size.y as usize];
        Smoke {
            origin,
            size,
            spare: cells.clone(),
            cells,
        }
    }

    /// Shared among the four cells nearest, so a source between two does not
    /// jump to one; what falls off the grid is lost.
    pub fn emit(&mut self, emit: Emit) {
        let place = (emit.at - self.origin) / CELL - 0.5;
        let corner = place.floor();
        let part = place - corner;
        for (dx, dy, share) in [
            (0, 0, (1.0 - part.x) * (1.0 - part.y)),
            (1, 0, part.x * (1.0 - part.y)),
            (0, 1, (1.0 - part.x) * part.y),
            (1, 1, part.x * part.y),
        ] {
            let (x, y) = (corner.x as i32 + dx, corner.y as i32 + dy);
            if let Some(index) = index(self.size, x, y) {
                let cell = &mut self.cells[index];
                *cell = (*cell + emit.thick.max(0.0) * share).min(1.0);
            }
        }
    }

    /// The grid moved by whole cells to lie from about `origin`, the smoke
    /// kept where it was on the world and the air come into it clear.
    pub fn follow(&mut self, origin: Vec2) {
        let shift = ((origin - self.origin) / CELL).round();
        if shift == Vec2::ZERO {
            return;
        }
        let (dx, dy) = (shift.x as i32, shift.y as i32);
        let (size, cells) = (self.size, &self.cells);
        fill(&mut self.spare, size, |x, y| {
            thick(cells, size, x + dx, y + dy)
        });
        std::mem::swap(&mut self.cells, &mut self.spare);
        self.origin += shift * CELL;
    }

    pub fn is_clear(&self) -> bool {
        self.cells.iter().all(|cell| *cell == 0.0)
    }

    /// The grid as the shader samples it, a byte a cell.
    fn texels(&self, into: &mut Vec<u8>) {
        into.clear();
        into.extend(self.cells.iter().map(|cell| (cell * 255.0).round() as u8));
    }
}

/// `seconds` of smoke over the grid carried `carried` art pixels a second,
/// spread, then thinned. Past the grid's edge the air is clear.
pub fn step(smoke: &mut Smoke, carried: Vec2, seconds: f32) {
    let size = smoke.size;
    let from = -carried * seconds / CELL;
    let corner = from.floor();
    let part = from - corner;
    let (dx, dy) = (corner.x as i32, corner.y as i32);
    let cells = &smoke.cells;
    fill(&mut smoke.spare, size, |x, y| {
        let (x, y) = (x + dx, y + dy);
        let row = |y| thick(cells, size, x, y).lerp(thick(cells, size, x + 1, y), part.x);
        row(y).lerp(row(y + 1), part.y)
    });

    let share = (SPREADS * seconds).min(SPREADS_AT_MOST);
    let keeps = (-seconds / THINS).exp();
    let spare = &smoke.spare;
    fill(&mut smoke.cells, size, |x, y| {
        let here = thick(spare, size, x, y);
        let around = thick(spare, size, x - 1, y)
            + thick(spare, size, x + 1, y)
            + thick(spare, size, x, y - 1)
            + thick(spare, size, x, y + 1);
        match (here + (around - 4.0 * here) * share) * keeps {
            left if left < FAINT => 0.0,
            left => left.min(1.0),
        }
    });
}

fn fill(cells: &mut [f32], size: UVec2, at: impl Fn(i32, i32) -> f32) {
    let places = (0..size.y as i32).flat_map(|y| (0..size.x as i32).map(move |x| (x, y)));
    for (cell, (x, y)) in cells.iter_mut().zip(places) {
        *cell = at(x, y);
    }
}

fn index(size: UVec2, x: i32, y: i32) -> Option<usize> {
    let on = x >= 0 && y >= 0 && x < size.x as i32 && y < size.y as i32;
    on.then(|| y as usize * size.x as usize + x as usize)
}

fn thick(cells: &[f32], size: UVec2, x: i32, y: i32) -> f32 {
    index(size, x, y).map_or(0.0, |index| cells[index])
}

/// Where `scene` is drawn, in art pixels on the world, right and down.
pub fn art_of(scene: Vec3) -> Vec2 {
    let (right, upward) = (super::view() * Vec3::X, super::view() * Vec3::Y);
    Vec2::new(scene.dot(right), -scene.dot(upward)) * K
}

/// Art pixels a second the smoke goes in `wind`: carried with it over the
/// ground, and rising.
pub fn carried(wind: &Wind) -> Vec2 {
    let over = wind.heading * wind.strength * CARRIED / TILE_SIZE as f32;
    art_of(Vec3::new(over.x, 0.0, -over.y)) - Vec2::Y * RISES
}

/// The tops of a building's chimneys, in the scene: none for one without a
/// fire.
#[derive(Component, Debug, Default)]
pub struct Flues(Vec<Vec3>);

/// Where the chimneys of `house` stand out of its roof: one over each fire,
/// as `structures::house` carries a fire's breast up through the roof.
pub fn flues(house: &structures::House) -> Vec<Vec3> {
    let room = house.origin() / TILE_SIZE as f32;
    let ground = super::ground_at(room + house.plan.size().as_vec2() / 2.0);
    let top = f32::from(house.plan.storeys()) * structures::STOREY + CHIMNEY;
    house
        .plan
        .furnish
        .iter()
        .filter(|furnish| structures::fire(furnish.piece))
        .map(|furnish| {
            let tiles = room + furnish.tile.as_vec2() + Vec2::splat(0.5);
            super::scene(tiles, ground + top)
        })
        .collect()
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SmokeMaterial {
    /// [`super::globals::GLOBALS`]: where the view is and the hour's light.
    #[texture(0, sample_type = "float", filterable = false)]
    globals: Handle<Image>,
    /// [`TEXELS`], sampled between cells so no cell's edge is drawn.
    #[texture(1)]
    #[sampler(2)]
    smoke: Handle<Image>,
}

impl Material for SmokeMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

const SHADER: Handle<Shader> = uuid_handle!("8d4f1c27-35a9-4e6b-b0d2-7c19e5a3f846");

/// The grid as a texture, written in place on the GPU as `iso::globals` is.
pub const TEXELS: Handle<Image> = uuid_handle!("3a7e5b90-1c4d-4f28-9e63-b5d0a8c2f417");

/// This frame's grid, a byte a cell, for the render world to send.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
struct Texels(Vec<u8>);

/// The quad the smoke is drawn on, a child of the shown one.
#[derive(Resource)]
struct Sheet {
    quad: Entity,
}

pub struct SmokePlugin;

impl Plugin for SmokePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<SmokeMaterial>::default())
            .add_plugins(ExtractResourcePlugin::<Texels>::default())
            .init_resource::<Smoke>()
            .init_resource::<Texels>()
            .add_systems(Startup, (compile, make))
            .add_systems(PostStartup, spread)
            .add_systems(Update, find)
            .add_systems(PostUpdate, blow);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, send.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        super::wesl(
            format!(
                "{}{}",
                super::shader_constants(),
                include_str!("smoke.wesl")
            ),
            "rareicon/iso/smoke.wesl",
        ),
    );
}

fn make(mut images: ResMut<Assets<Image>>) {
    let mut image = Image::new_fill(
        Extent3d {
            width: SIZE.x,
            height: SIZE.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0],
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    let _ = images.insert(TEXELS.id(), image);
}

fn spread(
    canvas: Option<Res<super::Canvas>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
    mut commands: Commands,
) {
    let Some(canvas) = canvas else { return };
    let material = || SmokeMaterial {
        globals: super::globals::GLOBALS,
        smoke: TEXELS,
    };
    let quad = commands
        .spawn((
            Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
            MeshMaterial3d(materials.add(material())),
            Transform::from_xyz(0.0, 0.0, 0.25),
            RenderLayers::layer(super::SHOWN),
            Visibility::Hidden,
            ChildOf(canvas.quad),
        ))
        .id();
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial3d(materials.add(material())),
        Transform::from_xyz(0.0, -10_000.0, 0.25),
        RenderLayers::layer(super::SHOWN),
        ChildOf(canvas.quad),
        crate::rehearse::rehearsal(rehearsing.as_deref()),
    ));
    commands.insert_resource(Sheet { quad });
}

/// Each building near the grid has its chimneys found once what is built
/// round it is known; a building raised again has them found again.
fn find(
    smoke: Res<Smoke>,
    unfound: Query<(Entity, &Building), Without<Flues>>,
    rebuilt: Query<Entity, (Changed<Building>, With<Flues>)>,
    mut commands: Commands,
) {
    for building in &rebuilt {
        commands.entity(building).remove::<Flues>();
    }
    let near = Rect::from_corners(smoke.origin, smoke.origin + smoke.size.as_vec2() * CELL)
        .inflate(LOOKED_PAST);
    for (entity, building) in &unfound {
        let tiles = building.corner.as_vec2() + Vec2::splat(0.5);
        let world = tiles * TILE_SIZE as f32;
        if !near.contains(art_of(super::scene(tiles, 0.0))) || !super::sites_known(world) {
            continue;
        }
        let middle = (building.corner.as_vec2() + building.size.as_vec2() / 2.0) * TILE_SIZE as f32;
        let found = [world, middle]
            .into_iter()
            .filter_map(structures::house_at)
            .find(|house| house.id == building.house)
            .map_or_else(Vec::new, |house| flues(&house));
        commands.entity(entity).insert(Flues(found));
    }
}

/// The grid kept over the view, its chimneys let out and the wind's step
/// taken, and sent while there is any smoke to draw.
fn blow(
    time: Res<Time>,
    wind: Res<Wind>,
    sheet: Option<Res<Sheet>>,
    flues: Query<&Flues>,
    mut smoke: ResMut<Smoke>,
    mut texels: ResMut<Texels>,
    mut shown: Query<&mut Visibility>,
    mut globals: ResMut<Globals>,
) {
    let Some(sheet) = sheet else { return };
    let Some((pan, _)) = super::view_on_the_world() else {
        return;
    };
    let reach = SIZE.as_vec2() * CELL;
    smoke.follow(((Vec2::new(pan.x, -pan.y) - reach / 2.0) / CELL).floor() * CELL);
    let seconds = time.delta_secs();
    let was_clear = smoke.is_clear();
    for top in flues.iter().flat_map(|flues| &flues.0) {
        smoke.emit(Emit {
            at: art_of(*top),
            thick: PUFFS * seconds,
        });
    }
    if !(was_clear && smoke.is_clear()) {
        step(&mut smoke, carried(&wind), seconds);
        smoke.texels(&mut texels.0);
    }
    let showing = match smoke.is_clear() {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    if let Ok(mut visibility) = shown.get_mut(sheet.quad) {
        visibility.set_if_neq(showing);
    }
    Globals::set(
        &mut globals,
        Slot::Smoke,
        smoke.origin.extend(reach.x).extend(reach.y),
    );
}

/// Only on a frame the grid or the texture changed.
fn send(
    texels: Option<Res<Texels>>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut written: Local<Option<TextureId>>,
) {
    let (Some(texels), Some(target)) = (texels, images.get(TEXELS.id())) else {
        return;
    };
    let texture = target.texture.id();
    let whole = (SIZE.x * SIZE.y) as usize;
    if texels.0.len() != whole || (!texels.is_changed() && *written == Some(texture)) {
        return;
    }
    *written = Some(texture);
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &target.texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        &texels.0,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE.x),
            rows_per_image: None,
        },
        Extent3d {
            width: SIZE.x,
            height: SIZE.y,
            depth_or_array_layers: 1,
        },
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: u32 = 41;
    const MIDDLE: i32 = 20;
    const FRAME: f32 = 1.0 / 60.0;
    const ORIGIN: Vec2 = Vec2::new(-160.0, 320.0);

    fn wind(heading: Vec2, strength: f32) -> Vec2 {
        heading * strength * CARRIED
    }

    fn centre(x: i32, y: i32) -> Vec2 {
        ORIGIN + (Vec2::new(x as f32, y as f32) + 0.5) * CELL
    }

    fn air() -> Smoke {
        Smoke::clear(ORIGIN, UVec2::splat(SIDE))
    }

    fn puffed(thick: f32) -> Smoke {
        let mut smoke = air();
        smoke.emit(Emit {
            at: centre(MIDDLE, MIDDLE),
            thick,
        });
        smoke
    }

    fn blow(smoke: &mut Smoke, wind: Vec2, frames: usize) {
        for _ in 0..frames {
            step(smoke, wind, FRAME);
        }
    }

    fn at(smoke: &Smoke, x: i32, y: i32) -> f32 {
        thick(&smoke.cells, smoke.size, x, y)
    }

    fn total(smoke: &Smoke) -> f32 {
        smoke.cells.iter().sum()
    }

    /// The middle of all the smoke, in cells.
    fn middle(smoke: &Smoke) -> Vec2 {
        let mut sum = Vec2::ZERO;
        for y in 0..SIDE as i32 {
            for x in 0..SIDE as i32 {
                sum += Vec2::new(x as f32, y as f32) * at(smoke, x, y);
            }
        }
        sum / total(smoke)
    }

    #[test]
    fn it_drifts_downwind_as_far_as_the_wind_is_strong() {
        for heading in [
            Vec2::X,
            Vec2::NEG_X,
            Vec2::Y,
            Vec2::NEG_Y,
            Wind::default().heading,
        ] {
            for strength in [0.5, 1.0] {
                let mut smoke = puffed(1.0);
                blow(&mut smoke, wind(heading, strength), 120);
                let went = middle(&smoke) - Vec2::splat(MIDDLE as f32);
                let wanted = heading * strength * CARRIED * 2.0 / CELL;
                assert!(
                    (went - wanted).length() < 0.05,
                    "went {went} of {wanted} cells"
                );
            }
        }
    }

    #[test]
    fn a_plume_is_thinner_the_further_downwind() {
        let mut smoke = air();
        let wind = wind(Vec2::X, 1.0);
        for _ in 0..600 {
            smoke.emit(Emit {
                at: centre(MIDDLE, MIDDLE),
                thick: FRAME,
            });
            step(&mut smoke, wind, FRAME);
        }
        let along: Vec<f32> = (1..=12).map(|x| at(&smoke, MIDDLE + x, MIDDLE)).collect();
        assert!(along.is_sorted_by(|near, far| near > far), "{along:?}");
        assert!(
            at(&smoke, MIDDLE + 4, MIDDLE) > 10.0 * at(&smoke, MIDDLE - 4, MIDDLE),
            "as much upwind as down"
        );
    }

    #[test]
    fn it_thins_by_the_second_whatever_the_frame_rate() {
        for (frames, seconds) in [(60, FRAME), (20, 1.0 / 20.0)] {
            let mut smoke = puffed(1.0);
            for _ in 0..frames {
                step(&mut smoke, wind(Vec2::X, 0.5), seconds);
            }
            let left = total(&smoke);
            assert!(
                (left - (-1.0 / THINS).exp()).abs() < 1e-3,
                "{left} left after a second at {seconds}"
            );
        }
    }

    #[test]
    fn it_clears_altogether_in_the_end() {
        let mut smoke = puffed(1.0);
        blow(&mut smoke, wind(Vec2::X, 0.0), 60 * 120);
        assert!(smoke.cells.iter().all(|cell| *cell == 0.0));
    }

    #[test]
    fn it_stays_between_nought_and_one() {
        let mut smoke = air();
        for frame in 0..400 {
            for x in 0..SIDE as i32 {
                smoke.emit(Emit {
                    at: centre(x, MIDDLE),
                    thick: 3.0,
                });
            }
            let gust = wind(Vec2::from_angle(frame as f32), (frame % 3) as f32 / 2.0);
            step(&mut smoke, gust, [FRAME, 0.25, 0.0, 5.0][frame % 4]);
            assert!(
                smoke.cells.iter().all(|cell| (0.0..=1.0).contains(cell)),
                "out of bounds at {frame}"
            );
        }
    }

    #[test]
    fn it_spreads_evenly_in_still_air() {
        let mut smoke = puffed(1.0);
        blow(&mut smoke, wind(Vec2::X, 0.0), 180);
        let here = at(&smoke, MIDDLE, MIDDLE);
        assert!(here < 0.5, "it did not spread: {here}");
        for y in 0..=MIDDLE {
            for x in 0..=MIDDLE {
                let one = at(&smoke, MIDDLE + x, MIDDLE + y);
                for (x, y) in [(-x, y), (x, -y), (-x, -y), (y, x)] {
                    let other = at(&smoke, MIDDLE + x, MIDDLE + y);
                    assert!((one - other).abs() < 1e-5, "uneven at {x}, {y}");
                }
            }
        }
    }

    #[test]
    fn it_takes_up_the_same_room_however_much_there_is() {
        let mut full = air();
        for y in 0..SIDE as i32 {
            for x in 0..SIDE as i32 {
                full.emit(Emit {
                    at: centre(x, y),
                    thick: 1.0,
                });
            }
        }
        for mut smoke in [air(), full] {
            let room = smoke.cells.capacity() + smoke.spare.capacity();
            blow(&mut smoke, wind(Wind::default().heading, 0.55), 600);
            assert_eq!(smoke.cells.len(), (SIDE * SIDE) as usize);
            assert_eq!(smoke.cells.capacity() + smoke.spare.capacity(), room);
            assert!(
                !smoke.cells.iter().any(|cell| cell.is_subnormal()),
                "a subnormal costs more than a nought"
            );
        }
    }

    #[test]
    fn it_rises_where_it_is_let_in_and_nowhere_off_the_grid() {
        let smoke = puffed(0.5);
        assert_eq!(at(&smoke, MIDDLE, MIDDLE), 0.5);
        assert_eq!(total(&smoke), 0.5);

        let mut between = air();
        between.emit(Emit {
            at: centre(3, 5) + CELL / 2.0,
            thick: 0.8,
        });
        for (x, y) in [(3, 5), (4, 5), (3, 6), (4, 6)] {
            assert!((at(&between, x, y) - 0.2).abs() < 1e-6);
        }

        let mut off = air();
        for (x, y) in [(-2, 4), (4, -2), (SIDE as i32 + 1, 4), (4, SIDE as i32 + 1)] {
            off.emit(Emit {
                at: centre(x, y),
                thick: 1.0,
            });
        }
        assert_eq!(total(&off), 0.0);
    }

    #[test]
    fn following_the_view_keeps_the_smoke_where_it_was_on_the_world() {
        let mut smoke = puffed(1.0);
        let at = centre(MIDDLE, MIDDLE);
        smoke.follow(ORIGIN + Vec2::new(3.0, -2.0) * CELL);
        assert_eq!(total(&smoke), 1.0);
        let place = ((at - smoke.origin) / CELL).floor().as_ivec2();
        assert_eq!(at_cell(&smoke, place), 1.0);

        smoke.follow(smoke.origin + Vec2::new(CELL * SIDE as f32, 0.0));
        assert!(smoke.is_clear(), "smoke the view left behind came with it");
    }

    #[test]
    fn still_air_only_lets_it_rise_and_a_harder_wind_carries_it_further() {
        let still = carried(&Wind {
            strength: 0.0,
            heading: Vec2::X,
        });
        assert!(still.x.abs() < 1e-5 && still.y < 0.0, "{still}");
        for heading in [Vec2::X, Vec2::Y, Wind::default().heading] {
            let blown = |strength| carried(&Wind { strength, heading }) - still;
            let (soft, hard) = (blown(0.5), blown(1.0));
            assert!((hard - soft * 2.0).length() < 1e-4, "{soft} {hard}");
            assert!(hard.length() > 1.0);
        }
    }

    #[test]
    fn a_house_with_a_fire_has_a_chimney_over_its_roof_for_each() {
        let Some((house, fires)) = structures::houses().find_map(|house| {
            let fires = house
                .plan
                .furnish
                .iter()
                .filter(|furnish| structures::fire(furnish.piece))
                .count();
            (fires > 0).then_some((house, fires))
        }) else {
            panic!("no house in the world has a fire");
        };
        let tops = flues(&house);
        assert_eq!(tops.len(), fires);
        let roof = f32::from(house.plan.storeys()) * structures::STOREY;
        let room = house.origin() / TILE_SIZE as f32;
        let ground = crate::iso::ground_at(room + house.plan.size().as_vec2() / 2.0);
        for top in tops {
            assert!(top.y > ground + roof, "{top} under the roof");
            let tile = Vec2::new(top.x, -top.z) - room;
            let size = house.plan.size().as_vec2();
            assert!(
                tile.cmpge(Vec2::ZERO).all() && tile.cmple(size).all(),
                "{tile}"
            );
        }
        let bare = structures::houses()
            .find(|house| !house.plan.furnish.iter().any(|f| structures::fire(f.piece)));
        if let Some(bare) = bare {
            assert!(flues(&bare).is_empty());
        }
    }

    fn at_cell(smoke: &Smoke, at: IVec2) -> f32 {
        thick(&smoke.cells, smoke.size, at.x, at.y)
    }
}
