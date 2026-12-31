//! The world map. Opening it pulls the view back off the slice of the world on
//! screen and turns it north-up, onto a drawing of the country round the
//! player: elevation, ponds and ground, baked on a worker from the same fields
//! the ground itself is built from, so the map cannot disagree with the world.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::ImageSampler;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::tasks::{block_on, poll_once};
use bevy::window::PrimaryWindow;
use bevy_tasker::SpawnedTask;
use rareicon_world::generated;
use rareicon_world::height::{LEVELS, level_value};
use rareicon_world::settle::{REGION, network};
use rareicon_world::settlement::settlements;
use rareicon_world::structures::{Ridge, houses};
use rareicon_world::terrain::{is_bare, is_dry, is_sunlit, is_water, water_depth};

use crate::GameSet;
use crate::actor::camera::{CameraAnchor, MainCamera, PixelZoom};
use crate::actor::player::Player;
use crate::iso;
use crate::ui::theme;
use crate::ui::widget::shadowed;
use crate::world::chunk::TILE_SIZE;
use crate::world::ready::Uncovered;
use crate::world::terrain::{
    CLIFF_DARK, CLIFF_HIGHLIGHT, CLIFF_LIGHT, CLIFF_MID, CLIFF_SHADOW, DIRT_CRUST, DIRT_PALETTE,
    DIRT_SHADOW, DRY_GRASS, DRY_GRASS_TIP, MOSS, PALETTE,
};

pub const TOGGLE: KeyCode = KeyCode::KeyM;

const SHADER: Handle<Shader> = uuid_handle!("c4b19e72-5a3d-4f86-9e07-1d2a8b6f3c51");

const TEXELS: u32 = 384;
const TILES_PER_TEXEL: i32 = 8;
pub(crate) const SPAN: i32 = TEXELS as i32 * TILES_PER_TEXEL;

/// Snapped so a player pacing about one spot never asks for a bake that
/// differs from the last by a texel.
const SNAP: i32 = 128;

/// Far enough from the bake's middle that its edge starts to show.
const STALE: i32 = SPAN / 5;

/// Tiles from the top of the screen to the bottom once the map has settled:
/// high enough to see the country, low enough that a town is its roofs.
const SETTLED_VIEW: f32 = 560.0;

/// The roofs and lanes are finer than the ground: a house is a texel or two
/// of the ground's and would be a smudge.
const ROOF_TILES: i32 = 2;
const ROOF_TEXELS: u32 = (SPAN / ROOF_TILES) as u32;

/// What a roof texel holds, past the lanes' one: which half of its ridge,
/// then which house, so neighbours in a row are not all one tile.
const LANE: u8 = 1;
const ROOF: u8 = 2;
const ROAD: u8 = 40;
const BRIDGE: u8 = 41;

/// Long enough to read as pulling back rather than a cut, short enough not to
/// keep a player waiting on a glance.
const EASE_SECS: f32 = 0.85;

const LABEL_SIZE: f32 = 13.0;

#[derive(Resource, Debug)]
pub struct WorldMap {
    pub open: bool,
    /// Zero shut, one settled; between while it eases either way.
    pub through: f32,
    /// How far the wheel has brought the settled map in, or sent it out.
    nearer: f32,
}

impl Default for WorldMap {
    fn default() -> Self {
        Self {
            open: false,
            through: 0.0,
            nearer: 1.0,
        }
    }
}

const NEAREST: f32 = 4.0;
const FARTHEST: f32 = 0.5;
const NOTCH: f32 = 1.2;

impl WorldMap {
    pub fn shown(&self) -> bool {
        self.through > 0.0
    }

    /// One rule for both ways a key arrives: a war has wiped `ButtonInput`
    /// before this could read it, and hands its keys over itself.
    pub fn heard(&mut self, key: KeyCode) {
        if key == TOGGLE {
            self.open = !self.open;
        } else if self.open && key == KeyCode::Escape {
            self.open = false;
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, PartialEq)]
struct MapMaterial {
    /// Screen to ground: the columns of the pose's inverse, tiles a physical pixel.
    #[uniform(0)]
    unturn: Vec4,
    /// The screen's middle in tiles from the bake's south-west corner; how
    /// opaque; how far turned.
    #[uniform(1)]
    middle: Vec4,
    /// The player in tiles from the bake's south-west corner; the bake's span
    /// in tiles; whether there is a bake to show.
    #[uniform(2)]
    marks: Vec4,
    #[texture(3)]
    #[sampler(4)]
    chart: Handle<Image>,
    #[texture(5, sample_type = "u_int")]
    roofs: Handle<Image>,
    /// Physical pixels an art pixel, the world's own, so the map is drawn in
    /// the pixels the ground under it was.
    #[uniform(6)]
    art: Vec4,
}

impl UiMaterial for MapMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

struct Baked {
    origin: IVec2,
    texels: Vec<u8>,
    roofs: Vec<u8>,
}

#[derive(Resource)]
struct Chart {
    material: Handle<MapMaterial>,
    /// Clear, for [`rehearse`].
    shut: Handle<MapMaterial>,
    root: Entity,
    origin: Option<IVec2>,
    baking: Option<SpawnedTask<Baked>>,
    /// When it was started, in seconds of the app's time.
    baked_at: f32,
}

#[derive(Component)]
pub(crate) struct MapRoot;

/// The map drawn for this frame, its [`Framing`] with it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Drawn;

/// How the map last drew the ground: what a pin is placed by and a press on
/// the map is read by.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Framing {
    posed: Mat2,
    middle: Vec2,
    /// Half the window, in its logical pixels.
    screen: Vec2,
    scale: f32,
    /// Settled north-up and fully shown.
    pub(crate) settled: bool,
    pub(crate) shown: bool,
}

impl Framing {
    /// The settled map over `middle`, a pixel a tile, in a window of `size`.
    #[cfg(test)]
    pub(crate) fn settled_over(middle: Vec2, size: Vec2) -> Self {
        Self {
            posed: pose(1.0, 1.0, 1.0),
            middle,
            screen: size / 2.0,
            scale: 1.0,
            settled: true,
            shown: true,
        }
    }

    /// Where `tile` lies on screen, in the interface's pixels.
    pub(crate) fn on_screen(&self, tile: Vec2) -> Vec2 {
        let off = self.posed * (tile - self.middle);
        (self.screen + Vec2::new(off.x, -off.y)) / self.scale
    }

    /// The tile under a point in the interface's pixels.
    pub(crate) fn tile_at(&self, logical: Vec2) -> Vec2 {
        let off = logical * self.scale - self.screen;
        self.middle + self.posed.inverse() * Vec2::new(off.x, -off.y)
    }

    /// How many tiles `logical` of the interface's pixels take in, level.
    pub(crate) fn tiles_across(&self, logical: f32) -> f32 {
        logical * self.scale / self.posed.x_axis.length()
    }

    /// Whether a point in the interface's pixels is on the window.
    pub(crate) fn inside(&self, logical: Vec2) -> bool {
        logical.cmpge(Vec2::ZERO).all() && logical.cmple(self.screen * 2.0 / self.scale).all()
    }
}

#[derive(Component)]
struct Named {
    middle: Vec2,
    /// Tiles it covers: the larger place keeps its name where two would
    /// print over each other, as a town over its own dock.
    area: i32,
    /// Logical pixels across, roughly, before it has been laid out.
    width: f32,
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<MapMaterial>::default())
            .init_resource::<WorldMap>()
            .init_resource::<Framing>()
            .add_systems(Startup, (compile, raise))
            .add_observer(shut)
            .add_systems(Update, (toggle, wheel).in_set(GameSet::Input))
            .add_systems(
                Update,
                (ease, draw).chain().in_set(GameSet::Present).in_set(Drawn),
            )
            .add_systems(Update, rehearse.in_set(GameSet::Present))
            .add_systems(
                Update,
                keep_baked
                    .run_if(resource_exists::<Uncovered>.or_else(|map: Res<WorldMap>| map.open))
                    .in_set(GameSet::Streaming),
            );
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!("{}{}", tones(), include_str!("map.wesl")),
            "rareicon/ui/map.wesl",
        ),
    );
}

/// The ground's own palettes, so the map is coloured by the one definition.
fn tones() -> String {
    let rgb = |c: [f32; 3]| format!("vec3<f32>({:.4}, {:.4}, {:.4})", c[0], c[1], c[2]);
    let ramp = |name: &str, colours: [[u8; 3]; 5]| {
        let all: Vec<String> = colours.iter().map(|c| rgb(unit(*c))).collect();
        format!("const {name} = array<vec3<f32>, 5>({});\n", all.join(", "))
    };
    let habitats = rareicon_world::habitat::all();
    let lawns: Vec<String> = habitats
        .iter()
        .flat_map(lawn_ramps)
        .flatten()
        .map(rgb)
        .collect();
    [
        format!("const HABITATS: u32 = {}u;\n", habitats.len()),
        format!(
            "const LAWN_RAMPS = array<vec3<f32>, {}>({});\n",
            lawns.len(),
            lawns.join(", ")
        ),
        ramp(
            "EARTH_RAMP",
            [
                DIRT_SHADOW,
                DIRT_PALETTE[0],
                DIRT_PALETTE[1],
                DIRT_PALETTE[2],
                DIRT_CRUST,
            ],
        ),
        ramp(
            "ROCK_RAMP",
            [
                CLIFF_SHADOW,
                CLIFF_DARK,
                CLIFF_MID,
                CLIFF_LIGHT,
                CLIFF_HIGHLIGHT,
            ],
        ),
        format!("const LEVELS: f32 = {LEVELS}.0;\n"),
    ]
    .concat()
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| v as f32 / 255.0)
}

/// A habitat's shade, sun and dry ramps, darkest first: the lawn's colours as
/// the world draws them, each swapped for the habitat's own as the lawn's
/// shader swaps them.
fn lawn_ramps(habitat: &rareicon_world::habitat::Habitat) -> [[[f32; 3]; 5]; 3] {
    let lawn = rareicon_world::habitat::lawn(habitat);
    let own = |c: Option<&rareicon_world::ground::Color>, baked: [u8; 3]| {
        c.map_or_else(|| unit(baked), |c| [c.r, c.g, c.b])
    };
    let grass: [[f32; 3]; 3] = std::array::from_fn(|k| own(lawn.grass.get(k), PALETTE[k]));
    let dry = own(lawn.dry.as_ref(), DRY_GRASS);
    let tip = own(lawn.dry_tip.as_ref(), DRY_GRASS_TIP);
    // Moss is the grass's darkest tone taken down as far as the world's is.
    let (moss, darkest) = (unit(MOSS), unit(PALETTE[0]));
    let moss: [f32; 3] = std::array::from_fn(|k| grass[0][k] * moss[k] / darkest[k]);
    let crust = unit(DIRT_CRUST);
    [
        [moss, grass[0], grass[1], grass[2], tip],
        [grass[0], grass[1], grass[2], tip, crust],
        [moss, grass[1], dry, tip, crust],
    ]
}

fn raise(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<MapMaterial>>,
) {
    let shut = MapMaterial {
        unturn: Vec4::ZERO,
        middle: Vec4::ZERO,
        marks: Vec4::ZERO,
        chart: images.add(chart_image(1, vec![0; 4])),
        roofs: images.add(roof_image(1, vec![0])),
        art: Vec4::ONE,
    };
    let material = materials.add(shut.clone());
    let shut = materials.add(shut);
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                display: Display::None,
                ..default()
            },
            MaterialNode(material.clone()),
            ZIndex(theme::MAP_LAYER),
            MapRoot,
            super::shut::Shuttable,
        ))
        .with_children(|map| {
            for row in settlements() {
                map.spawn((
                    Named {
                        middle: row.origin.as_vec2() + row.extent.as_vec2() / 2.0,
                        area: row.extent.x * row.extent.y,
                        width: row.name.chars().count() as f32 * LABEL_SIZE * 0.6,
                    },
                    shadowed(row.name.clone(), LABEL_SIZE, theme::INK),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                ));
            }
        })
        .id();
    commands.insert_resource(Chart {
        material,
        shut,
        root,
        origin: None,
        baking: None,
        baked_at: 0.0,
    });
}

fn chart_image(side: u32, texels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

fn roof_image(side: u32, texels: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::R8Uint,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The houses as roofs, each half of its ridge apart so the light can tell
/// them, and the settlements' lanes and squares under them. A generated place
/// is drawn once something has laid it out; laying out every one in sight for
/// the map would push out the ones the world round the player is using.
fn roof(origin: IVec2) -> Vec<u8> {
    let side = ROOF_TEXELS as i32;
    let mut texels = vec![0u8; (side * side) as usize];
    let index = |tile: IVec2| {
        let at = (tile - origin).div_euclid(IVec2::splat(ROOF_TILES));
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(IVec2::splat(side)).all())
            .then(|| (at.y * side + at.x) as usize)
    };
    let low = origin.div_euclid(IVec2::splat(REGION));
    let high = (origin + SPAN).div_euclid(IVec2::splat(REGION));
    let laid: Vec<_> = (low.y..=high.y)
        .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
        .filter_map(generated::laid)
        .collect();
    let rows = settlements().iter().chain(
        laid.iter()
            .flat_map(|place| std::iter::once(&place.row).chain(&place.dock)),
    );
    for row in rows {
        let low = row.origin.max(origin);
        let high = (row.origin + row.extent).min(origin + SPAN);
        for y in (low.y..high.y).step_by(ROOF_TILES as usize) {
            for x in (low.x..high.x).step_by(ROOF_TILES as usize) {
                let tile = IVec2::new(x, y);
                if row.trodden(tile)
                    && let Some(at) = index(tile)
                {
                    texels[at] = LANE;
                }
            }
        }
    }
    // A province's ways once something has worked them out: asking for one
    // that is not routes nothing and finds none.
    let first = low.div_euclid(IVec2::splat(network::PROVINCE));
    let last = high.div_euclid(IVec2::splat(network::PROVINCE));
    for y in first.y..=last.y {
        for x in first.x..=last.x {
            let province = IVec2::new(x, y);
            if !network::is_built(province) {
                continue;
            }
            for road in network::roads_in(province).iter() {
                let half = road.grade.half_width();
                for pair in road.points.windows(2) {
                    let (from, to) = (pair[0], pair[1]);
                    let steps = from.distance(to).ceil().max(1.0) as i32;
                    for step in 0..=steps {
                        let at = from.lerp(to, step as f32 / steps as f32);
                        let low = (at - half).floor().as_ivec2();
                        let high = (at + half).ceil().as_ivec2();
                        for ty in low.y..=high.y {
                            for tx in low.x..=high.x {
                                let tile = IVec2::new(tx, ty);
                                if (tile.as_vec2() + 0.5).distance(at) <= half
                                    && let Some(at) = index(tile)
                                    && texels[at] == 0
                                {
                                    texels[at] = ROAD;
                                }
                            }
                        }
                    }
                }
                for span in &road.bridges {
                    let (along, across) = if span.along_x {
                        (IVec2::X, IVec2::Y)
                    } else {
                        (IVec2::Y, IVec2::X)
                    };
                    for run in 0..span.length as i32 {
                        for side in 0..span.width as i32 {
                            if let Some(at) = index(span.low + along * run + across * side) {
                                texels[at] = BRIDGE;
                            }
                        }
                    }
                }
            }
        }
    }
    let raised = laid
        .iter()
        .flat_map(|place| place.houses.iter().map(|raised| raised.house));
    for house in houses().chain(raised) {
        let size = house.plan.size();
        // Out to the walls' outer faces, which the eaves overhang.
        let low = house.corner - IVec2::ONE;
        let high = house.corner + size + IVec2::ONE;
        let middle = (low + high).as_vec2() / 2.0;
        let variant = (house.id % 16) as u8 * 2;
        for y in (low.y..high.y).step_by(ROOF_TILES as usize) {
            for x in (low.x..high.x).step_by(ROOF_TILES as usize) {
                let centre = Vec2::new(x as f32, y as f32) + ROOF_TILES as f32 / 2.0;
                // Lit from the north-west: the north or west slope faces it.
                let shaded = match house.plan.ridge {
                    Ridge::EastWest => centre.y < middle.y,
                    Ridge::NorthSouth => centre.x > middle.x,
                };
                if let Some(at) = index(IVec2::new(x, y)) {
                    texels[at] = ROOF + u8::from(shaded) + variant;
                }
            }
        }
    }
    texels
}

/// A texel a sample: elevation, pond, which grass, bare earth.
fn bake(middle: IVec2) -> Baked {
    let origin = middle - IVec2::splat(SPAN / 2);
    let mut texels = Vec::with_capacity((TEXELS * TEXELS * 4) as usize);
    for row in 0..TEXELS as i32 {
        for col in 0..TEXELS as i32 {
            let tile = origin + IVec2::new(col, row) * TILES_PER_TEXEL + TILES_PER_TEXEL / 2;
            let height = level_value(tile.as_vec2()) / LEVELS as f32;
            let pond = if is_water(tile) {
                0.5 + 0.5 * water_depth(tile)
            } else {
                0.0
            };
            texels.extend_from_slice(&[
                (height.clamp(0.0, 1.0) * 255.0).round() as u8,
                (pond * 255.0).round() as u8,
                tone_of(tile),
                // Its own channel so it can be read between texels: a patch
                // a texel wide drawn by index comes out square.
                if is_bare(tile) { 255 } else { 0 },
            ]);
        }
    }
    Baked {
        origin,
        texels,
        roofs: roof(origin),
    }
}

/// The fleck that picks a tile's grass tone is finer than a texel, so a texel
/// takes its region's tone and not a fleck's: shade, sun or dry, three to a
/// habitat.
fn tone_of(tile: IVec2) -> u8 {
    let tone = if is_dry(tile) {
        2
    } else {
        u8::from(is_sunlit(tile))
    };
    rareicon_world::habitat::index_at(tile) as u8 * 3 + tone
}

fn shut(shut: On<super::shut::Shut>, roots: Query<(), With<MapRoot>>, mut map: ResMut<WorldMap>) {
    if roots.contains(shut.entity) {
        map.open = false;
    }
}

pub(crate) fn toggle(keys: Res<ButtonInput<KeyCode>>, mut map: ResMut<WorldMap>) {
    for key in keys.get_just_pressed() {
        map.heard(*key);
    }
}

/// `RAREICON_MAP=0.4` holds the map that far through its ease, for a shot of
/// the pull-back as well as of the settled map.
fn held() -> Option<f32> {
    std::env::var("RAREICON_MAP")
        .ok()
        .and_then(|at| at.trim().parse::<f32>().ok())
        .map(|at| at.clamp(0.0, 1.0))
}

fn wheel(mut wheel: MessageReader<MouseWheel>, mut map: ResMut<WorldMap>) {
    let travel: f32 = wheel
        .read()
        .map(|event| match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / 100.0,
        })
        .sum();
    if travel != 0.0 && map.shown() {
        map.nearer = (map.nearer * NOTCH.powf(travel)).clamp(FARTHEST, NEAREST);
    }
}

fn ease(time: Res<Time>, mut map: ResMut<WorldMap>, mut hold: Local<Option<Option<f32>>>) {
    if let Some(at) = *hold.get_or_insert_with(held) {
        map.open = true;
        map.through = at;
        return;
    }
    let step = time.delta_secs() / EASE_SECS;
    let through = if map.open {
        (map.through + step).min(1.0)
    } else {
        (map.through - step).max(0.0)
    };
    if through != map.through {
        map.through = through;
    }
}

/// A map up on a bake older than this is baked again, for the places and
/// ways worked out since.
const REBAKE_SECS: f32 = 20.0;

fn keep_baked(
    time: Res<Time>,
    map: Res<WorldMap>,
    players: Query<&Transform, With<Player>>,
    mut chart: ResMut<Chart>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<MapMaterial>>,
) {
    if let Some(task) = chart.baking.as_mut() {
        let Some(baked) = block_on(poll_once(task)) else {
            return;
        };
        chart.baking = None;
        chart.origin = Some(baked.origin);
        if let Some(mut material) = materials.get_mut(&chart.material) {
            let stale = std::mem::replace(
                &mut material.chart,
                images.add(chart_image(TEXELS, baked.texels)),
            );
            images.remove(&stale);
            let stale = std::mem::replace(
                &mut material.roofs,
                images.add(roof_image(ROOF_TEXELS, baked.roofs)),
            );
            images.remove(&stale);
        }
        return;
    }
    let Some(at) = players.iter().next() else {
        return;
    };
    let tile = (at.translation.truncate() / TILE_SIZE as f32)
        .floor()
        .as_ivec2();
    let fresh = chart.origin.is_some_and(|origin| {
        let off = (tile - (origin + SPAN / 2)).abs();
        off.max_element() < STALE
    });
    let old = time.elapsed_secs() - chart.baked_at > REBAKE_SECS;
    if fresh && !(map.open && old) {
        return;
    }
    let middle = (tile.as_vec2() / SNAP as f32).round().as_ivec2() * SNAP;
    chart.baked_at = time.elapsed_secs();
    chart.baking = Some(bevy_tasker::spawn(async move { bake(middle) }));
}

/// Ground east and north to screen right and up, in logical pixels a tile:
/// the game's own view at `turned` zero, the map's north-up one at one.
fn pose(turned: f32, near: f32, far: f32) -> Mat2 {
    let yaw = iso::YAW * (1.0 - turned);
    let pitch = iso::PITCH + (90.0 - iso::PITCH) * turned;
    let view = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(-pitch.to_radians());
    let (right, up) = (view * Vec3::X, view * Vec3::Y);
    let k = near * (far / near).powf(turned);
    Mat2::from_cols(Vec2::new(right.x, up.x), Vec2::new(-right.z, -up.z)) * k
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A clear map drawn while a world's cover is up, so the first opening is
/// not the frame its pipeline compiles on. Play's camera is off under the
/// cover; the menu's draws to the same format, which is all the key holds.
#[derive(Component)]
struct Rehearsed;

fn rehearse(
    chart: Res<Chart>,
    uncovered: Option<Res<Uncovered>>,
    menu: Query<(Entity, &Camera), With<super::start::MenuCamera>>,
    staged: Query<Entity, With<Rehearsed>>,
    mut commands: Commands,
) {
    let drawing = menu.iter().find(|(_, camera)| camera.is_active);
    match (uncovered.is_none(), drawing) {
        (true, Some((camera, _))) if staged.is_empty() => {
            commands.spawn((
                Rehearsed,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(1.0),
                    height: Val::Px(1.0),
                    ..default()
                },
                MaterialNode(chart.shut.clone()),
                UiTargetCamera(camera),
            ));
        }
        (true, _) => {}
        (false, _) => {
            for node in &staged {
                commands.entity(node).despawn();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    map: Res<WorldMap>,
    chart: Res<Chart>,
    zoom: Res<PixelZoom>,
    scale: Res<UiScale>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<&CameraAnchor, With<MainCamera>>,
    players: Query<&Transform, With<Player>>,
    mut materials: ResMut<Assets<MapMaterial>>,
    mut roots: Query<&mut Node, (With<MaterialNode<MapMaterial>>, Without<Named>)>,
    mut names: Query<(&Named, &mut Node, &mut TextColor)>,
    mut framing: ResMut<Framing>,
) {
    let Ok(mut root) = roots.get_mut(chart.root) else {
        return;
    };
    if !map.shown() && framing.shown {
        framing.shown = false;
    }
    let display = if map.shown() {
        Display::Flex
    } else {
        Display::None
    };
    if root.display != display {
        root.display = display;
    }
    if !map.shown() {
        return;
    }
    let Ok(window) = window.single() else {
        return;
    };
    let middle = camera.single().map_or(Vec2::ZERO, |anchor| anchor.0) / TILE_SIZE as f32;
    let player = players
        .iter()
        .next()
        .map_or(middle, |at| at.translation.truncate() / TILE_SIZE as f32);

    // Pulled back in a hurry and settled gently: the turn lags the fade so the
    // first frames are the world itself, only paler.
    let turned = smoothstep(0.05, 1.0, map.through);
    let opaque = smoothstep(0.0, 0.35, map.through);
    let near = iso::K * zoom.shown;
    let far = window.height() / SETTLED_VIEW * map.nearer;
    let posed = pose(turned, near, far);

    let art = (zoom.level.max(1) as f32 * window.scale_factor())
        .floor()
        .max(1.0);
    let unturn = posed.inverse() / window.scale_factor();
    // Settled, the middle keeps to the art pixels' grid, or every pixel of the
    // map would swim as the player walked under it.
    let middle = if turned >= 1.0 {
        let pitch = Vec2::new(unturn.x_axis.x, unturn.y_axis.y).abs() * art;
        (middle / pitch).round() * pitch
    } else {
        middle
    };
    let origin = chart.origin.unwrap_or(IVec2::ZERO).as_vec2();
    let wanted = MapMaterial {
        unturn: Vec4::new(
            unturn.x_axis.x,
            unturn.x_axis.y,
            unturn.y_axis.x,
            unturn.y_axis.y,
        ),
        middle: (middle - origin).extend(opaque).extend(turned),
        marks: (player - origin)
            .extend(SPAN as f32)
            .extend(if chart.origin.is_some() { 1.0 } else { 0.0 }),
        chart: Handle::default(),
        roofs: Handle::default(),
        art: Vec4::new(art, 0.0, 0.0, 0.0),
    };
    if let Some(shown) = materials.get(&chart.material)
        && (shown.unturn != wanted.unturn
            || shown.middle != wanted.middle
            || shown.marks != wanted.marks
            || shown.art != wanted.art)
        && let Some(mut material) = materials.get_mut(&chart.material)
    {
        material.unturn = wanted.unturn;
        material.middle = wanted.middle;
        material.marks = wanted.marks;
        material.art = wanted.art;
    }

    let screen = Vec2::new(window.width(), window.height()) / 2.0;
    framing.set_if_neq(Framing {
        posed,
        middle,
        screen,
        scale: scale.0,
        settled: map.through >= 1.0,
        shown: true,
    });
    let ink = theme::INK.with_alpha(smoothstep(0.6, 1.0, map.through));
    let mut ranked: Vec<_> = names.iter_mut().collect();
    ranked.sort_by_key(|(named, ..)| std::cmp::Reverse(named.area));
    let mut taken: Vec<Rect> = Vec::new();
    for (named, mut node, mut colour) in ranked {
        let off = posed * (named.middle - middle);
        let centre = (screen + Vec2::new(off.x, -off.y)) / scale.0;
        let at = centre - Vec2::new(named.width / 2.0, LABEL_SIZE * 0.7);
        let room = Rect::from_corners(at, at + Vec2::new(named.width, LABEL_SIZE * 1.4));
        let inside = centre.cmpge(Vec2::ZERO).all() && centre.cmple(screen * 2.0 / scale.0).all();
        let clear = taken.iter().all(|other| other.intersect(room).is_empty());
        let shown = inside && clear;
        if shown {
            taken.push(room);
        }
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        if shown {
            node.left = Val::Px(at.x);
            node.top = Val::Px(at.y);
        }
        if colour.0 != ink {
            colour.0 = ink;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bake_charts_both_land_and_water() {
        let started = std::time::Instant::now();
        let baked = bake(IVec2::ZERO);
        eprintln!("bake took {:?}", started.elapsed());
        assert_eq!(baked.texels.len(), (TEXELS * TEXELS * 4) as usize);
        let ponds = baked.texels.chunks(4).filter(|t| t[1] > 0).count();
        let land = baked.texels.chunks(4).len() - ponds;
        assert!(ponds > 0 && land > ponds);
    }

    #[test]
    fn the_grasslands_ramps_are_the_worlds_own() {
        use rareicon_world::ground::Biome;
        use rareicon_world::habitat::{all, index_of};
        let grassland = lawn_ramps(&all()[index_of(Biome::Grassland)]);
        let baked = [
            [MOSS, PALETTE[0], PALETTE[1], PALETTE[2], DRY_GRASS_TIP],
            [
                PALETTE[0],
                PALETTE[1],
                PALETTE[2],
                DRY_GRASS_TIP,
                DIRT_CRUST,
            ],
            [MOSS, PALETTE[1], DRY_GRASS, DRY_GRASS_TIP, DIRT_CRUST],
        ];
        for (ramp, baked) in grassland.iter().zip(baked) {
            for (colour, baked) in ramp.iter().zip(baked) {
                let bytes = colour.map(|c| (c * 255.0).round() as u8);
                assert_eq!(bytes, baked);
            }
        }
    }

    #[test]
    fn each_habitat_paints_the_map_its_own_greens() {
        use rareicon_world::habitat::all;
        assert!(all().len() * 3 <= u8::MAX as usize + 1);
        let ramps: Vec<_> = all().iter().map(lawn_ramps).collect();
        for (at, ramp) in ramps.iter().enumerate() {
            for other in &ramps[at + 1..] {
                assert_ne!(ramp[1], other[1], "{}", all()[at].r#ref);
            }
        }
    }

    #[test]
    fn a_bake_tells_the_habitats_apart() {
        let baked = bake(IVec2::ZERO);
        let habitats: std::collections::BTreeSet<u8> =
            baked.texels.chunks(4).map(|t| t[2] / 3).collect();
        assert!(habitats.len() > 1, "one habitat over {SPAN} tiles");
    }

    #[test]
    fn a_press_reads_back_to_the_tile_it_was_drawn_at() {
        let framing = Framing {
            posed: pose(1.0, 60.0, 2.0),
            middle: Vec2::new(100.0, -40.0),
            screen: Vec2::new(640.0, 360.0),
            scale: 1.0,
            ..default()
        };
        let tile = Vec2::new(130.0, -10.0);
        let drawn = framing.on_screen(tile);
        assert!(
            drawn.x > 640.0 && drawn.y < 360.0,
            "north-east is up and right"
        );
        assert!((framing.tile_at(drawn) - tile).length() < 1e-3);
    }

    #[test]
    fn the_settled_pose_is_north_up() {
        let posed = pose(1.0, 60.0, 2.0);
        assert!((posed * Vec2::X - Vec2::new(2.0, 0.0)).length() < 1e-4);
        assert!((posed * Vec2::Y - Vec2::new(0.0, 2.0)).length() < 1e-4);
    }
}
