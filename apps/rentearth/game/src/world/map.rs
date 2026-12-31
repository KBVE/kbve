//! The map. M lays the planet over the screen as a ball seen square on,
//! drawn by a shader that works each pixel out to its cell (`map.wesl`), so
//! it reads from the whole planet down to one cell without a picture of
//! either being kept. Dragged it turns; scrolled it comes nearer.
//!
//! It opens as rareicon's does: out of the view the player had, pulled back
//! and turned north-up while it comes in, on the home island drawn from the
//! ground's own heights and biomes so the two cannot disagree.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::{DVec2, DVec3};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::actors::camera::{Eye, Followed, Orbit};
use crate::world::planet::Globe;
use crate::world::relief::{self, ABOUT, About, FINE, GLIMPSE, WHOLE_HIGH, WHOLE_WIDE};
use crate::world::space::Space;
use crate::world::terrain::Broad;

const SHADER: Handle<Shader> = uuid_handle!("a4c1f7d2-6b3e-4e58-9c07-5d2e81b6f3a9");
/// Of the planet's radius, half the picture's height: all of it, and a few
/// cells of it.
const WHOLE: f32 = 1.15;
const NEAREST: f32 = 5e-5;
/// Where it settles the first time: the island and the sea round it.
const SETTLED: f32 = 1.2e-4;
/// Long enough to read as pulling back rather than a cut, short enough not to
/// keep a player waiting on a glance. Rareicon's.
const EASE_SECS: f32 = 0.85;
/// The view it opens out of, in the eye's distances from what it follows.
const OPENS_AT: f32 = 6.0;

/// The island's picture: texels a side, and metres from home to its edge.
const TEXELS: usize = 384;
const HALF: f32 = 320.0;
/// The planet's land about home, coarser and wider, under the island's.
const LAND_TEXELS: usize = 512;
const LAND_HALF: f32 = 40_000.0;
/// Metres either side of the sea's level the picture's fourth channel tells
/// apart; the shore is its middle.
const SOUNDED: f32 = 16.0;
/// The city's picture: texels a side, metres kept clear round it, and the
/// metres of height its tones run over.
const TOWN_TEXELS: usize = 768;
const TOWN_MARGIN: f32 = 60.0;
const TOWN_TALL: f32 = 260.0;
/// Decks, then the heads of its towers.
const TOWN_TONES: (Vec3, Vec3) = (Vec3::new(0.10, 0.115, 0.14), Vec3::new(0.58, 0.61, 0.66));
const RELIEF: f32 = 2.5;
/// Toward the sun the relief is lit by, in the north-west as on a printed map.
const SUN: Vec3 = Vec3::new(-0.5, 0.62, -0.5);
/// Beach, forest, snow, rock, then the meadow they leave.
const TONES: [Vec3; 5] = [
    Vec3::new(0.62, 0.55, 0.36),
    Vec3::new(0.05, 0.15, 0.05),
    Vec3::new(0.85, 0.88, 0.92),
    Vec3::new(0.22, 0.21, 0.20),
    Vec3::new(0.16, 0.30, 0.08),
];
/// Nearer than this, the land about where the map looks is drawn finer than
/// the whole planet's picture, once the map has been still a moment.
const ABOUT_FROM: f32 = 0.3;
const STILL_SECS: f32 = 0.25;
/// The grid drawn while the cells are too fine to see, as in `space`.
const COARSE: f32 = 12.0;
const PIXELS_A_LINE: f32 = 40.0;

/// Whether the map is up, where on the planet it looks, and how near.
#[derive(Resource)]
pub struct MapView {
    pub open: bool,
    /// Nought shut, one settled; between while it eases either way.
    through: f32,
    /// The eye's turn and reach as it was opened, which it eases out of.
    from: (f32, f32),
    toward: DVec3,
    span: f32,
}

impl MapView {
    fn shown(&self) -> bool {
        self.through > 0.0
    }
}

#[derive(ShaderType, Clone, Debug, PartialEq)]
struct Seen {
    right: Vec4,
    up: Vec4,
    toward: Vec4,
    here: Vec4,
    coarse: Vec4,
    home: IVec4,
    /// The eye's right, up and way again, along the world's axes: the
    /// planet's radius, the picture's half-width and whether it is baked.
    right_laid: Vec4,
    up_laid: Vec4,
    toward_laid: Vec4,
    /// The player on the picture, in radii from its middle; whether on this
    /// side of the planet; how opaque the whole map is.
    mark: Vec4,
    /// The city's picture: its middle on the world's ground, its half-width,
    /// and whether there is one.
    town: Vec4,
    /// The land's picture: its half-width, and whether it is baked.
    land: Vec4,
    /// Whether the whole planet's picture is baked.
    whole: Vec4,
    /// The picture about a place: its east, with its reach in radii; its
    /// north, with whether it is baked; the way to its middle.
    about_right: Vec4,
    about_up: Vec4,
    about_toward: Vec4,
    corners: [Vec4; 12],
    faces: [UVec4; 20],
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Chart {
    #[uniform(0)]
    seen: Seen,
    #[texture(1)]
    #[sampler(2)]
    island: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    town: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    land: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    whole: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    about: Handle<Image>,
}

struct Town {
    texels: Vec<u8>,
    middle: Vec2,
    half: f32,
}

#[derive(Resource)]
struct Baking(crate::base::Offload<(Vec<u8>, Vec<u8>, Option<Town>)>);

/// The whole planet's picture: a coarse glimpse first, then the full one.
#[derive(Resource)]
struct BakingWhole {
    glimpse: crate::base::Offload<relief::Whole>,
    full: crate::base::Offload<relief::Whole>,
    broad: [Vec3; 8],
}

/// The picture about a place: the one drawn, the one being baked, and how
/// long the view has kept still.
#[derive(Resource, Default)]
struct Survey {
    work: crate::base::Offload<(About, Vec<u8>)>,
    laid: Option<About>,
    asked: Option<About>,
    last: Option<(DVec3, f32)>,
    still: f32,
}

impl UiMaterial for Chart {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Component)]
struct Sheet;

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        // `RENTEARTH_MAP=<span>` starts with the map up at that nearness.
        // `RENTEARTH_MAP_THROUGH=0.4` holds it that far through its ease.
        let number = |name: &str| crate::base::dev::get(name).and_then(|v| v.parse::<f32>().ok());
        let span = number("RENTEARTH_MAP");
        let held = number("RENTEARTH_MAP_THROUGH").map(|at| at.clamp(0.0, 1.0));
        app.add_plugins(UiMaterialPlugin::<Chart>::default())
            .insert_resource(MapView {
                open: span.is_some() || held.is_some(),
                through: 0.0,
                from: (0.0, NEAREST),
                toward: DVec3::Y,
                span: span.unwrap_or(SETTLED),
            })
            .add_systems(Startup, compile)
            .add_systems(PostStartup, spawn)
            .init_resource::<Survey>()
            .add_systems(Update, charted.run_if(resource_exists::<Baking>))
            .add_systems(Update, begin_whole)
            .add_systems(Update, wholly.run_if(resource_exists::<BakingWhole>))
            .add_systems(Update, (survey, surveyed).chain().after(turn))
            .add_systems(
                Update,
                (
                    turn,
                    move |time: Res<Time>, mut view: ResMut<MapView>| ease(&time, &mut view, held),
                    show,
                )
                    .chain(),
            );
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(include_str!("map.wesl"), "rentearth/map.wesl".to_owned()),
    );
}

fn spawn(
    mut commands: Commands,
    globe: Res<Globe>,
    mut view: ResMut<MapView>,
    mut charts: ResMut<Assets<Chart>>,
    mut images: ResMut<Assets<Image>>,
    eye: Query<Entity, With<Eye>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    commands.insert_resource(Baking(crate::base::Offload::started(|| {
        (bake(HALF, TEXELS), bake(LAND_HALF, LAND_TEXELS), town())
    })));
    let (corners, faces) = hexglobe::icosahedron();
    let (face, weights) = globe.planet.seat(globe.home);
    let home = DVec3::from_array(globe.planet.centre(globe.home));
    view.toward = home;
    commands.spawn((
        Sheet,
        UiTargetCamera(eye),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        // Under the bars and the clock, which stay readable over it.
        GlobalZIndex(-1),
        Visibility::Hidden,
        MaterialNode(charts.add(Chart {
            seen: Seen {
                right: Vec4::X,
                up: Vec4::Y,
                toward: Vec4::Z,
                here: home.as_vec3().extend(globe.planet.frequency as f32),
                coarse: Vec4::new(COARSE, home.x as f32, home.y as f32, home.z as f32),
                home: IVec4::new(
                    face as i32,
                    weights[0] as i32,
                    weights[1] as i32,
                    weights[2] as i32,
                ),
                corners: corners.map(|way| DVec3::from_array(way).as_vec3().extend(0.0)),
                right_laid: Vec4::X,
                up_laid: Vec4::Z,
                toward_laid: Vec4::Y,
                mark: Vec4::ZERO,
                town: Vec4::ZERO,
                land: Vec4::ZERO,
                whole: Vec4::ZERO,
                about_right: Vec4::ZERO,
                about_up: Vec4::ZERO,
                about_toward: Vec4::ZERO,
                faces:
                    faces.map(|held| UVec4::new(held[0] as u32, held[1] as u32, held[2] as u32, 0)),
            },
            island: images.add(picture(1, vec![0; 4])),
            town: images.add(picture(1, vec![0; 4])),
            land: images.add(picture(1, vec![0; 4])),
            whole: images.add(picture(1, vec![0; 4])),
            about: images.add(picture(1, vec![0; 4])),
        })),
    ));
}

fn picture(side: usize, texels: Vec<u8>) -> Image {
    oblong(side, side, texels)
}

fn oblong(wide: usize, high: usize, texels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: wide as u32,
            height: high as u32,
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

/// A picture with all of [`relief::LEVELS`].
fn levelled(wide: usize, high: usize, texels: Vec<u8>) -> Image {
    let mut image = oblong(0, 0, Vec::new());
    image.texture_descriptor.size = Extent3d {
        width: wide as u32,
        height: high as u32,
        depth_or_array_layers: 1,
    };
    image.texture_descriptor.mip_level_count = relief::LEVELS as u32;
    image.data = Some(texels);
    image
}

/// The ground `half` metres about home from straight above, `texels` a
/// side, east right and north up: its colour by biome, lit and shadowed from
/// the north-west, and in the fourth channel its height about the sea's
/// level.
fn bake(half: f32, texels: usize) -> Vec<u8> {
    let step = 2.0 * half / texels as f32;
    let place = |n: usize| -half + (n as f32 + 0.5) * step;
    // Home's, wherever the world is laid by the time a thread gets to it.
    let globe = Globe::home();
    let heights: Vec<f32> = (0..texels * texels)
        .map(|n| crate::world::terrain::height_on(globe, place(n % texels), place(n / texels)))
        .collect();
    let last = texels as isize - 1;
    let high = |i: isize, j: isize| {
        heights[j.clamp(0, last) as usize * texels + i.clamp(0, last) as usize]
    };
    // A shadow fades in over this much height, more on a coarser picture.
    let soft = 1.8 * step;
    let sun = SUN.normalize();
    let along = sun.xz().normalize();
    let rise = sun.y / sun.xz().length() * step;
    let mut out = Vec::with_capacity(texels * texels * 4);
    for (n, &y) in heights.iter().enumerate() {
        let (i, j) = ((n % texels) as isize, (n / texels) as isize);
        let (x, z) = (place(n % texels), place(n / texels));
        let slope = Vec2::new(
            high(i + 1, j) - high(i - 1, j),
            high(i, j + 1) - high(i, j - 1),
        ) / (2.0 * step);
        let normal = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
        // Stood up further for the light alone, as a printed relief is.
        let stood = Vec3::new(-slope.x * RELIEF, 1.0, -slope.y * RELIEF).normalize();
        // Higher ground toward the sun stands between it and here.
        let shadow = (1..=24)
            .map(|k| {
                let far = k as f32 * 2.0;
                let there = (Vec2::new(i as f32, j as f32) + along * far).round();
                let over = high(there.x as isize, there.y as isize) - (y + far * rise);
                (over / soft).clamp(0.0, 1.0)
            })
            .fold(0.0, f32::max);
        let [beach, forest, snow, rock, ..] = crate::world::terrain::biome_at(
            globe,
            DVec2::new(x as f64, z as f64),
            y,
            normal.y,
            -40.0,
        );
        let meadow = (1.0 - beach - forest - snow - rock).max(0.0);
        let tone = TONES[0] * beach
            + TONES[1] * forest
            + TONES[2] * snow
            + TONES[3] * rock
            + TONES[4] * meadow;
        let lit = 0.8 + 1.5 * (stood.dot(sun) - sun.y).clamp(-0.45, 0.4);
        let colour = tone * lit * (1.0 - 0.45 * shadow);
        let level = 0.5 + (y - crate::world::terrain::SEA) / (2.0 * SOUNDED);
        for part in [colour.x, colour.y, colour.z, level] {
            out.push((part.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    out
}

fn charted(
    mut commands: Commands,
    mut baking: ResMut<Baking>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<Chart>>,
    sheet: Query<&MaterialNode<Chart>, With<Sheet>>,
) {
    let Some((texels, land, town)) = baking.0.done() else {
        return;
    };
    commands.remove_resource::<Baking>();
    let Some(mut chart) = sheet.single().ok().and_then(|held| charts.get_mut(&held.0)) else {
        return;
    };
    let stale = std::mem::replace(&mut chart.island, images.add(picture(TEXELS, texels)));
    images.remove(&stale);
    chart.seen.toward_laid.w = 1.0;
    let stale = std::mem::replace(&mut chart.land, images.add(picture(LAND_TEXELS, land)));
    images.remove(&stale);
    chart.seen.land = Vec4::new(LAND_HALF, 1.0, 0.0, 0.0);
    if let Some(town) = town {
        let stale = std::mem::replace(
            &mut chart.town,
            images.add(picture(TOWN_TEXELS, town.texels)),
        );
        images.remove(&stale);
        chart.seen.town = town.middle.extend(town.half).extend(1.0);
    }
}

/// The whole planet's picture is baked once the ground textures' colours
/// are known, as it is painted with them.
fn begin_whole(mut commands: Commands, broad: Option<Res<Broad>>, mut begun: Local<bool>) {
    let (false, Some(broad)) = (*begun, broad) else {
        return;
    };
    *begun = true;
    let broad = broad.0;
    commands.insert_resource(BakingWhole {
        glimpse: crate::base::Offload::started(move || {
            let land = &crate::world::terrain::land::STARTER;
            relief::whole(land, WHOLE_WIDE / GLIMPSE, 1, threads(1), Some(broad))
        }),
        full: default(),
        broad,
    });
}

/// Threads a picture is baked on: one in `of` of those there are.
fn threads(of: usize) -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()) / of
}

fn wholly(
    mut commands: Commands,
    mut baking: ResMut<BakingWhole>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<Chart>>,
    sheet: Query<&MaterialNode<Chart>, With<Sheet>>,
    arrival: Option<Res<crate::places::city::Arrival>>,
    mut begun: Local<bool>,
) {
    // The full one waits for the loading to be done, and then takes only
    // some of the threads.
    if !*begun
        && matches!(
            arrival.as_deref(),
            Some(crate::places::city::Arrival::Arrived)
        )
    {
        *begun = true;
        let broad = baking.broad;
        baking.full.start(move || {
            let land = &crate::world::terrain::land::STARTER;
            let began = std::time::Instant::now();
            let made = relief::whole(land, WHOLE_WIDE, FINE, threads(3), Some(broad));
            info!("map: the whole planet's picture took {:?}", began.elapsed());
            made
        });
    }
    let (made, side) = match baking.full.done() {
        Some(made) => {
            commands.remove_resource::<BakingWhole>();
            (made, 1)
        }
        None => match baking.glimpse.done() {
            Some(made) => (made, GLIMPSE),
            None => return,
        },
    };
    let Some(mut chart) = sheet.single().ok().and_then(|held| charts.get_mut(&held.0)) else {
        return;
    };
    let (wide, high) = (WHOLE_WIDE / side, WHOLE_HIGH / side);
    // Round the planet the picture's east edge meets its west.
    let mut round = |mut image: Image| {
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            ..ImageSamplerDescriptor::linear()
        });
        images.add(image)
    };
    let whole = round(oblong(wide, high, made.map));
    let ground = round(levelled(wide, high * 2, made.ground));
    commands.insert_resource(crate::world::space::WholeLand(ground));
    let stale = std::mem::replace(&mut chart.whole, whole);
    images.remove(&stale);
    chart.seen.whole.x = 1.0;
}

/// Once the map is near and has been still a moment, the land about where it
/// looks is baked for it, unless what is drawn already shows it.
fn survey(
    time: Res<Time>,
    view: Res<MapView>,
    sheet: Query<&ComputedNode, With<Sheet>>,
    mut survey: ResMut<Survey>,
    broad: Option<Res<Broad>>,
) {
    let now = (view.toward, view.span);
    if survey.last != Some(now) {
        survey.last = Some(now);
        survey.still = 0.0;
        return;
    }
    survey.still += time.delta_secs();
    if !view.open || view.span > ABOUT_FROM || survey.still < STILL_SECS {
        return;
    }
    let size = sheet
        .single()
        .map_or(Vec2::new(16.0, 9.0), |node| node.size());
    let wide = (size.x / size.y.max(1.0)).max(1.0) as f64;
    let span = view.span as f64;
    let shown = |at: &Option<About>| at.is_some_and(|at| at.covers(view.toward, span, wide));
    if shown(&survey.laid) || shown(&survey.asked) {
        return;
    }
    let (right, up) = frame(view.toward);
    let at = About::for_view(view.toward, right, up, span, wide);
    survey.asked = Some(at);
    let broad = broad.map(|broad| broad.0);
    survey.work.start(move || {
        let land = &crate::world::terrain::land::STARTER;
        (at, relief::about(land, at, broad))
    });
}

fn surveyed(
    mut survey: ResMut<Survey>,
    mut images: ResMut<Assets<Image>>,
    mut charts: ResMut<Assets<Chart>>,
    sheet: Query<&MaterialNode<Chart>, With<Sheet>>,
) {
    let Some((at, texels)) = survey.work.done() else {
        return;
    };
    survey.laid = Some(at);
    survey.asked = None;
    let Some(mut chart) = sheet.single().ok().and_then(|held| charts.get_mut(&held.0)) else {
        return;
    };
    let stale = std::mem::replace(&mut chart.about, images.add(picture(ABOUT, texels)));
    images.remove(&stale);
    let drawn = &mut chart.seen;
    drawn.about_right = at.right.as_vec3().extend(at.half as f32);
    drawn.about_up = at.up.as_vec3().extend(1.0);
    drawn.about_toward = at.toward.as_vec3().extend(0.0);
}

/// The city from straight above: every triangle of it laid on the ground,
/// the highest kept, toned by how high it stands, the taller throwing shadow
/// on the lower as the island's hills do.
fn town() -> Option<Town> {
    let triangles = crate::places::city::plan();
    let all = || triangles.iter().flatten().map(|at| at.xz());
    let least = all().reduce(Vec2::min)?;
    let greatest = all().reduce(Vec2::max)?;
    let middle = (least + greatest) / 2.0;
    let half = (greatest - least).max_element() / 2.0 + TOWN_MARGIN;
    let floor = triangles
        .iter()
        .flatten()
        .map(|at| at.y)
        .fold(f32::MAX, f32::min);
    let step = 2.0 * half / TOWN_TEXELS as f32;
    let edge = Vec2::splat(TOWN_TEXELS as f32 - 1.0);

    let mut heights = vec![f32::MIN; TOWN_TEXELS * TOWN_TEXELS];
    for corners in &triangles {
        let [a, b, c] = corners.map(|at| (at.xz() - middle + half) / step);
        let area = (b - a).perp_dot(c - a);
        // Seen edge on, a wall: its roof is drawn by the triangles over it.
        if area.abs() < 1e-4 {
            continue;
        }
        let low = a.min(b).min(c).floor().max(Vec2::ZERO);
        let high = a.max(b).max(c).ceil().min(edge);
        if low.x > high.x || low.y > high.y {
            continue;
        }
        for j in low.y as usize..=high.y as usize {
            for i in low.x as usize..=high.x as usize {
                let at = Vec2::new(i as f32 + 0.5, j as f32 + 0.5);
                let shares = Vec3::new(
                    (b - at).perp_dot(c - at),
                    (c - at).perp_dot(a - at),
                    (a - at).perp_dot(b - at),
                ) / area;
                if shares.min_element() < 0.0 {
                    continue;
                }
                let y = shares.x * corners[0].y + shares.y * corners[1].y + shares.z * corners[2].y;
                let held = &mut heights[j * TOWN_TEXELS + i];
                *held = held.max(y);
            }
        }
    }

    let last = TOWN_TEXELS as isize - 1;
    let high = |i: isize, j: isize| {
        heights[j.clamp(0, last) as usize * TOWN_TEXELS + i.clamp(0, last) as usize]
    };
    let sun = SUN.normalize();
    let along = sun.xz().normalize();
    let rise = sun.y / sun.xz().length() * step;
    let mut texels = Vec::with_capacity(heights.len() * 4);
    for (n, &y) in heights.iter().enumerate() {
        if y == f32::MIN {
            texels.extend([0; 4]);
            continue;
        }
        let (i, j) = ((n % TOWN_TEXELS) as isize, (n / TOWN_TEXELS) as isize);
        let shadow = (1..=40)
            .map(|k| {
                let there = (Vec2::new(i as f32, j as f32) + along * k as f32).round();
                let over = high(there.x as isize, there.y as isize) - (y + k as f32 * rise);
                (over / 6.0).clamp(0.0, 1.0)
            })
            .fold(0.0, f32::max);
        // An edge with nothing as high beyond it: lit toward the sun, inked
        // away from it, so a roof reads as a roof.
        let toward = high(i + along.x.signum() as isize, j + along.y.signum() as isize);
        let away = high(i - along.x.signum() as isize, j - along.y.signum() as isize);
        let edge = if y - toward > 3.0 {
            1.25
        } else if y - away > 3.0 {
            0.6
        } else {
            1.0
        };
        let up = ((y - floor) / TOWN_TALL).clamp(0.0, 1.0).powf(0.6);
        let colour = TOWN_TONES.0.lerp(TOWN_TONES.1, up) * edge * (1.0 - 0.5 * shadow);
        for part in [colour.x, colour.y, colour.z, 1.0] {
            texels.push((part.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    Some(Town {
        texels,
        middle,
        half,
    })
}

fn ease(time: &Time, view: &mut MapView, held: Option<f32>) {
    if let Some(at) = held {
        view.through = at;
        return;
    }
    let step = time.delta_secs() / EASE_SECS;
    let through = match view.open {
        true => (view.through + step).min(1.0),
        false => (view.through - step).max(0.0),
    };
    if through != view.through {
        view.through = through;
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the player is on the planet: the fighter's place out of the air,
/// or whoever the camera follows.
fn here(globe: &Globe, space: &Space, followed: Option<&Transform>) -> Option<DVec3> {
    match space.at {
        Some(at) => Some(globe.grounded(at).normalize()),
        None => followed.map(|at| DVec3::from_array(globe.way(at.translation))),
    }
}

/// The eye's right and up for a way it looks from, north kept up.
fn frame(toward: DVec3) -> (DVec3, DVec3) {
    let right = DVec3::Y.cross(toward);
    let right = match right.length_squared() < 1e-12 {
        true => DVec3::X,
        false => right.normalize(),
    };
    (right, toward.cross(right))
}

#[allow(clippy::too_many_arguments)]
fn turn(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    globe: Res<Globe>,
    space: Res<Space>,
    orbit: Res<Orbit>,
    followed: Query<&Transform, With<Followed>>,
    sheet: Query<&ComputedNode, With<Sheet>>,
    mut view: ResMut<MapView>,
) {
    // Out of the air M is the system's (`system_map`).
    if space.at.is_some() {
        view.open = false;
        return;
    }
    if keys.just_pressed(KeyCode::KeyM) || (view.open && keys.just_pressed(KeyCode::Escape)) {
        keys.reset(KeyCode::Escape);
        view.open = !view.open;
        if view.open && !view.shown() {
            // The shorter way round to north.
            let turned = (orbit.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            view.from = (
                turned,
                orbit.distance * OPENS_AT / globe.planet.radius as f32,
            );
        }
        // It opens on the player, as near as it was left.
        if let (true, Some(here)) = (view.open, here(&globe, &space, followed.single().ok())) {
            view.toward = here;
        }
    }
    if !view.open {
        return;
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_A_LINE,
    };
    if lines != 0.0 {
        view.span = (view.span * (-lines * 0.15).exp()).clamp(NEAREST, WHOLE);
    }
    if buttons.any_pressed([MouseButton::Left, MouseButton::Right]) && motion.delta != Vec2::ZERO {
        // The ground under the pointer stays under it.
        let high = sheet.single().map_or(720.0, |node| node.size().y.max(1.0));
        let pulled = motion.delta.as_dvec2() * (2.0 * view.span / high) as f64;
        let (right, up) = frame(view.toward);
        view.toward = (view.toward - right * pulled.x + up * pulled.y).normalize();
    }
}

fn show(
    view: Res<MapView>,
    globe: Res<Globe>,
    space: Res<Space>,
    followed: Query<&Transform, With<Followed>>,
    mut sheet: Query<(&mut Visibility, &MaterialNode<Chart>), With<Sheet>>,
    mut charts: ResMut<Assets<Chart>>,
) {
    let Ok((mut seen, chart)) = sheet.single_mut() else {
        return;
    };
    seen.set_if_neq(match view.shown() {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    });
    if !view.shown() {
        return;
    }
    let Some(was) = charts.get(&chart.0).map(|c| &c.seen) else {
        return;
    };
    let mut drawn = was.clone();
    // Pulled back in a hurry and settled gently: the turn lags the fade, so
    // the first frames are the world itself, only paler.
    let turned = smoothstep(0.05, 1.0, view.through);
    let opaque = smoothstep(0.0, 0.35, view.through);
    let near = view.from.1.min(view.span);
    let span = near * (view.span / near).powf(turned);
    let (sin, cos) = ((view.from.0 * (1.0 - turned)) as f64).sin_cos();
    let (right, up) = frame(view.toward);
    let (right, up) = (right * cos + up * sin, up * cos - right * sin);
    drawn.right = right.as_vec3().extend(0.0);
    drawn.up = up.as_vec3().extend(0.0);
    drawn.toward = view.toward.as_vec3().extend(span);
    // Along the world's axes and worked out here in doubles: a pixel of the
    // island is a ten-millionth of the radius, finer than the shader's
    // floats tell two ways apart.
    drawn.right_laid = globe
        .turned_ground(right)
        .extend(globe.planet.radius as f32);
    drawn.up_laid = globe.turned_ground(up).extend(HALF);
    drawn.toward_laid = globe.turned_ground(view.toward).extend(drawn.toward_laid.w);
    drawn.mark.w = opaque;
    if let Some(here) = here(&globe, &space, followed.single().ok()) {
        drawn.here = here.as_vec3().extend(drawn.here.w);
        let off = here - view.toward;
        drawn.mark.x = off.dot(right) as f32;
        drawn.mark.y = off.dot(up) as f32;
        drawn.mark.z = if here.dot(view.toward) > 0.0 {
            1.0
        } else {
            0.0
        };
    }
    // A still map is left as it is: a touched material is prepared again.
    if drawn != *was
        && let Some(mut chart) = charts.get_mut(&chart.0)
    {
        chart.seen = drawn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn north_is_up_and_east_is_right() {
        let toward = DVec3::from_array(hexglobe::towards(0.6, 0.6));
        let (right, up) = frame(toward);
        assert!(up.y > 0.0);
        assert!(right.dot(DVec3::from_array(hexglobe::towards(0.6, 0.7))) > 0.0);
        assert!((right.cross(up) - toward).length() < 1e-12);
    }
}
