//! A level from Unreal, as data: the places mapdb names in it, and what
//! `scene.json` holds besides its meshes, spawned as entities.
//!
//! mapdb says what a place is: the city row (`cirrus`) with its lore, where
//! it stands (its `anchor_*` extensions, in the home cell's frame) and which
//! scene is its; and each landmark row naming it as its `settlement_ref`,
//! with the region of the scene it covers. `places()` reads them from the
//! baked registry, so the game, the site and the server agree on them.
//!
//! `scene.json` (written by `bake/scene_to_game.py`) holds every entity of
//! the level. The meshes are still `city`'s to draw and make solid; this
//! spawns the rest, under one root at the city's anchor:
//!
//! - decals, as forward decals (quads blended onto the depth below them;
//!   Bevy 0.20's clustered decals drew nothing on this deferred renderer),
//!   each with its material's tinted texture and roughness;
//! - the level's rect lights, as area lights, at the level's own balance
//!   against its sun (scaled by how much brighter ours is);
//! - its cameras, as named `View`s;
//! - its flying traffic, as `Traffic` markers (drawn later);
//! - each landmark, as a `Landmark` over its region.
//!
//! `Whereabouts` says which landmark the player stands in.

use std::collections::HashMap;
use std::sync::OnceLock;

use bevy::light::RectLight;
use bevy::pbr::decal::ForwardDecal;
use bevy::prelude::*;
use kbve_proto::kbve::common::v1::extension;
use serde::{Deserialize, Serialize};

use crate::actors::people::Player;

pub mod carve;
pub mod decal;
pub mod gate;
pub mod grass;
pub mod hover;
pub mod pieces;
pub mod surface;
pub use hover::{Hover, Hovered};
pub use pieces::{DRAW_BACKDROP, DRAW_GRASS, Part, Placed, Role, Solidity, Undrawn};

/// The city whose rows and scene these are.
pub const CITY: &str = "cirrus";
/// Where the city stands if its row says nothing: the home cell's frame.
const FALLBACK_ANCHOR: Vec3 = Vec3::new(900.0, 3_500.0, 0.0);
/// The furthest a level's light reaches here: Unreal's fill lights reached
/// kilometres, which costs every cluster they touch.
const LIGHT_REACH: f32 = 600.0;

/// A place mapdb names: the city or a landmark in it.
#[derive(Clone, Debug)]
pub struct Place {
    pub r#ref: String,
    pub name: String,
    pub description: Option<String>,
    pub lore: Option<String>,
    /// The city's: where its scene's origin stands in the home cell's frame,
    /// and its turn about up (radians).
    pub anchor: Option<(Vec3, f32)>,
    /// The station's: how far along the way from home to Ochre it lies, and
    /// metres off that line.
    pub between: Option<(f32, f32)>,
    /// A landmark's: the box of the scene it covers, in the city's frame.
    pub region: Option<(Vec3, Vec3)>,
    /// A landmark's: the level's camera that looks at it.
    pub view: Option<String>,
    /// The city's: its scene file under `assets/`.
    pub scene: Option<String>,
}

/// The city's row and its landmarks', read once from the baked mapdb.
pub fn places() -> &'static [Place] {
    static PLACES: OnceLock<Vec<Place>> = OnceLock::new();
    PLACES.get_or_init(|| places_of(CITY))
}

/// A settlement's row and its landmarks', from the baked mapdb.
pub fn places_of(settlement: &str) -> Vec<Place> {
    crate::base::rows::maps()
        .object_defs
        .iter()
        .filter(|def| def.r#ref == settlement || def.settlement_ref.as_deref() == Some(settlement))
        .map(|def| {
            let ext: HashMap<&str, &extension::Value> = def
                .extensions
                .iter()
                .filter_map(|e| Some((e.key.as_str(), e.value.as_ref()?)))
                .collect();
            let number = |key: &str| match ext.get(key) {
                Some(extension::Value::FloatValue(v)) => Some(*v as f32),
                Some(extension::Value::IntValue(v)) => Some(*v as f32),
                _ => None,
            };
            let text = |key: &str| match ext.get(key) {
                Some(extension::Value::StringValue(v)) => Some(v.clone()),
                _ => None,
            };
            let anchor = match (number("anchor_x"), number("anchor_y"), number("anchor_z")) {
                (Some(x), Some(y), Some(z)) => Some((
                    Vec3::new(x, y, z),
                    number("anchor_heading").unwrap_or(0.0).to_radians(),
                )),
                _ => None,
            };
            Place {
                anchor,
                between: number("between_share").zip(number("between_aside")),
                region: text("region").and_then(|r| region(&r)),
                view: text("view"),
                scene: text("scene"),
                r#ref: def.r#ref.clone(),
                name: def.name.clone(),
                description: def.description.clone(),
                lore: def.lore.clone(),
            }
        })
        .collect()
}

/// A region written `x0 y0 z0 x1 y1 z1`, as its least and greatest corners.
fn region(said: &str) -> Option<(Vec3, Vec3)> {
    let n: Vec<f32> = said
        .split_whitespace()
        .map(|v| v.parse().ok())
        .collect::<Option<_>>()?;
    let [x0, y0, z0, x1, y1, z1] = n[..] else {
        return None;
    };
    let (a, b) = (Vec3::new(x0, y0, z0), Vec3::new(x1, y1, z1));
    Some((a.min(b), a.max(b)))
}

/// Where the city's scene stands: its row's anchor, else where it stood
/// before the row had one.
pub fn anchor() -> (Vec3, f32) {
    places()
        .iter()
        .find(|p| p.r#ref == CITY)
        .and_then(|p| p.anchor)
        .unwrap_or((FALLBACK_ANCHOR, 0.0))
}

pub fn city_name() -> &'static str {
    (places().iter().find(|p| p.r#ref == CITY)).map_or("", |p| &p.name)
}

/// The city's frame in the world as it is now laid out.
pub fn city_frame() -> Transform {
    let (at, turn) = anchor();
    let mut frame = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(turn));
    crate::world::anchor::Rebased::from_home(&crate::world::planet::now()).transform(&mut frame);
    frame
}

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry_resource::<pieces::Solidity>()
            .add_plugins((hover::HoverPlugin, grass::GrassPlugin, decal::DecalPlugin))
            .init_resource::<Whereabouts>()
            .init_resource::<pieces::Undrawn>()
            .add_systems(Startup, spawn)
            .add_systems(Update, (pieces::solidify, whereabouts))
            .add_plugins(bevy::pbr::MaterialPlugin::<gate::SealMaterial>::default())
            .add_systems(Startup, gate::compile)
            .add_systems(Update, (gate::build, gate::work).chain())
            .add_systems(Update, carve::build.after(pieces::solidify))
            .add_systems(
                PostUpdate,
                pieces::turn_mirrored.after(bevy::transform::TransformSystems::Propagate),
            );
        #[cfg(feature = "meshlets")]
        app.add_systems(
            Update,
            (
                pieces::name_meshlets,
                pieces::await_meshlets.run_if(any_with_component::<super::city::Loading>),
            ),
        );
    }
}

/// A camera the level was shown from, by its name in Unreal.
/// On one of the level's lights: its lumens by day, balanced against the
/// sun, which `city::dim` turns down as the eye opens to the night.
#[derive(Component, Debug)]
pub struct Balanced(pub f32);

#[derive(Component, Debug)]
pub struct View {
    pub name: String,
    pub fov_deg: Option<f32>,
}

/// On what everything of the city hangs under.
#[derive(Component)]
pub struct CityRoot;

/// A stream of flying traffic the level ran in Niagara: what it draws.
#[derive(Component, Debug)]
pub struct Traffic {
    pub system: String,
    pub pieces: Vec<String>,
}

/// A named part of the city, over its region (the city's frame).
#[derive(Component, Debug, Clone)]
pub struct Landmark {
    pub r#ref: String,
    pub name: String,
    pub min: Vec3,
    pub max: Vec3,
}

/// Which landmark the player stands in, if any.
#[derive(Resource, Default, Debug)]
pub struct Whereabouts(pub Option<Landmark>);

#[derive(Deserialize)]
struct SceneFile {
    entities: Vec<EntityFile>,
    #[serde(default)]
    views: Vec<ViewFile>,
    #[serde(default)]
    decal_materials: HashMap<String, DecalMaterialFile>,
    #[serde(default)]
    effects: HashMap<String, EffectInfo>,
    #[serde(default)]
    environment: serde_json::Value,
}

#[derive(Deserialize)]
struct EntityFile {
    name: String,
    at: [f32; 3],
    quat: [f32; 4],
    #[serde(default = "unit")]
    scale: [f32; 3],
    #[serde(default)]
    tags: Vec<String>,
    placed: Option<PlacedFile>,
    flags: Option<FlagsFile>,
    decal: Option<DecalFile>,
    light: Option<LightFile>,
    effect: Option<EffectFile>,
}

fn unit() -> [f32; 3] {
    [1.0; 3]
}

#[derive(Deserialize)]
struct PlacedFile {
    piece: String,
}

#[derive(Deserialize)]
struct FlagsFile {
    shadow: Option<bool>,
    collides: Option<bool>,
    visible: Option<bool>,
}

/// The piece catalog the bake writes beside the scene (`city.json`): each
/// piece's glTF, LODs and meshlet meshes. Its old `placed` table is the
/// scene's now, and not read.
#[derive(Deserialize)]
struct CatalogFile {
    pieces: HashMap<String, pieces::PieceFile>,
}

/// One placed piece of the scene: which, where (the city's frame), its tags
/// and flags as the level had them.
#[derive(Debug, Clone)]
pub struct Placement {
    pub piece: String,
    pub at: Transform,
    pub tags: Vec<String>,
    pub visible: bool,
    pub shadow: bool,
    pub collides: bool,
}

/// A piece put into the city after it was made: which, and where in the
/// city's frame, turned about up and sized.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Addition {
    pub piece: String,
    pub at: [f32; 3],
    pub yaw: f32,
    pub scale: f32,
    /// Sized along each axis, for a piece stretched as the level had it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 3]>,
    /// Turned as the level had it, for a piece not upright; `yaw` is unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quat: Option<[f32; 4]>,
    /// Drawn and not solid, where its hulls stand proud of what it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collides: Option<bool>,
}

impl Addition {
    pub fn place(&self) -> Transform {
        Transform {
            translation: Vec3::from_array(self.at),
            rotation: self
                .quat
                .map_or(Quat::from_rotation_y(self.yaw), Quat::from_array),
            scale: self.size.map_or(Vec3::splat(self.scale), Vec3::from_array),
        }
    }

    fn placement(&self) -> Placement {
        Placement {
            piece: self.piece.clone(),
            at: self.place(),
            tags: Vec::new(),
            visible: true,
            shadow: true,
            collides: self.collides.unwrap_or(true),
        }
    }
}

/// The file the additions are kept in, beside the scene's.
pub const ADDITIONS: &str = "additions.json";

/// The additions written in `dir`, or none.
pub fn additions(dir: &std::path::Path) -> Vec<Addition> {
    crate::base::kept::read(&dir.join(ADDITIONS)).unwrap_or_default()
}

/// A placement of the level taken out: every one of a piece, or the one
/// standing at `at`.
#[derive(Deserialize, Clone, Debug)]
pub struct Removal {
    pub piece: String,
    #[serde(default)]
    pub at: Option<[f32; 3]>,
}

impl Removal {
    fn takes(&self, piece: &str, at: Vec3) -> bool {
        self.piece == piece
            && self
                .at
                .is_none_or(|spot| Vec3::from_array(spot).distance(at) < 0.05)
    }
}

/// The file the removals are kept in, beside the scene's.
pub const REMOVALS: &str = "removals.json";

/// A baked scene, read once: its folder under `assets/`, every
/// placement, the piece catalog and each piece's collision, and the rest of
/// `scene.json` for the extras.
pub struct SceneData {
    pub folder: String,
    pub placements: Vec<Placement>,
    /// What each placement stands on, by index.
    pub rests: Vec<Option<surface::Rest>>,
    pub pieces: HashMap<String, pieces::PieceFile>,
    pub collision: Option<HashMap<String, pieces::CollisionFile>>,
    file: SceneFile,
}

/// The city's scene as its mapdb row names it, read once; none if the row
/// names none, its files are not there or are still LFS pointers, or
/// `RENTEARTH_CITY=0` leaves the city out.
pub fn data() -> Option<&'static SceneData> {
    static DATA: OnceLock<Option<SceneData>> = OnceLock::new();
    DATA.get_or_init(read).as_ref()
}

fn read() -> Option<SceneData> {
    if crate::base::dev::get("RENTEARTH_CITY").is_some_and(|v| v == "0") {
        return None;
    }
    let Some(file) = places()
        .iter()
        .find(|p| p.r#ref == CITY)
        .and_then(|p| p.scene.clone())
    else {
        warn!("scene: mapdb has no scene for {CITY}");
        return None;
    };
    read_at(&file)
}

/// A baked scene under `assets/` (its `scene.json`, with `city.json` and
/// `collision.json` beside it), read; none if its files are not there or
/// are still LFS pointers.
pub fn read_at(file: &str) -> Option<SceneData> {
    let folder = file.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
    let dir = crate::assets_dir().join(&folder);
    let parse = |name: &str| -> Result<String, String> {
        std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{name}: {e}"))
    };
    let found = (|| -> Result<(SceneFile, CatalogFile), String> {
        let scene = serde_json::from_str(&parse(file.rsplit('/').next().unwrap_or(file))?)
            .map_err(|e| format!("scene: {e}"))?;
        let catalog =
            serde_json::from_str(&parse("city.json")?).map_err(|e| format!("city.json: {e}"))?;
        Ok((scene, catalog))
    })();
    let (scene, catalog) = match found {
        Ok(found) => found,
        Err(error) => {
            warn!(
                "scene: {} not read ({error}); `bake/export_city.sh` makes it, \
                 `git lfs pull -I 'apps/rentearth/game/assets/{folder}/**' -X ''` fetches it",
                dir.display()
            );
            return None;
        }
    };
    // The pieces are LFS blobs and a clone fetches none (`.lfsconfig`'s
    // fetchexclude): pointers, not glTF, until pulled. One piece read says
    // which, as the fighter's model is checked.
    if let Some(piece) = catalog.pieces.values().next()
        && !pieces::fetched(&dir.join(&piece.gltf))
    {
        warn!(
            "scene: {folder}'s pieces are LFS pointers; \
             `git lfs pull -I 'apps/rentearth/game/assets/{folder}/**' -X ''` fetches them \
             (`git lfs checkout` after a pull). Not drawn until then."
        );
        return None;
    }
    #[cfg(feature = "meshlets")]
    let catalog = {
        let mut catalog = catalog;
        for piece in catalog.pieces.values_mut() {
            piece.sheer = pieces::sheer(&dir.join(&piece.gltf));
        }
        catalog
    };
    let collision = std::fs::read_to_string(dir.join("collision.json"))
        .ok()
        .and_then(|text| match serde_json::from_str(&text) {
            Ok(found) => Some(found),
            Err(error) => {
                warn!("scene: collision.json not read ({error}); colliding on full triangles");
                None
            }
        });
    let mut placements: Vec<Placement> = scene
        .entities
        .iter()
        .filter_map(|e| {
            let placed = e.placed.as_ref()?;
            let (at, turn) = pose(e.at, e.quat);
            let flags = e.flags.as_ref();
            Some(Placement {
                piece: placed.piece.clone(),
                at: Transform {
                    translation: at,
                    rotation: turn,
                    scale: Vec3::from_array(e.scale),
                },
                tags: e.tags.clone(),
                visible: flags.and_then(|f| f.visible).unwrap_or(true),
                shadow: flags.and_then(|f| f.shadow).unwrap_or(true),
                collides: flags.and_then(|f| f.collides).unwrap_or(true),
            })
        })
        .collect();
    let removed: Vec<Removal> = std::fs::read_to_string(dir.join(REMOVALS))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    placements.retain(|p| !removed.iter().any(|r| r.takes(&p.piece, p.at.translation)));
    // And what has been put in since: pieces of the same kit, kept in a
    // file of their own so that the city's export is never written to and
    // can be made again without losing them.
    let added = additions(&dir);
    placements.extend(
        added
            .iter()
            .filter(|add| catalog.pieces.contains_key(&add.piece))
            .map(Addition::placement),
    );
    let rests = surface::settle(&mut placements, collision.as_ref());
    Some(SceneData {
        folder,
        placements,
        rests,
        pieces: catalog.pieces,
        collision,
        file: scene,
    })
}

impl SceneData {
    /// How much brighter our sun is than the level's: what its lights are
    /// scaled by to stand against it as they did there.
    pub fn balance(&self) -> f32 {
        let their_sun = self.file.environment["sun"]["lux"].as_f64().unwrap_or(12.0) as f32;
        bevy::light::light_consts::lux::RAW_SUNLIGHT / their_sun.max(0.001)
    }

    /// The scene's rect and point lights, in its own frame, as bright against
    /// our sun as they were against the level's (`balance`).
    pub fn lights(&self, balance: f32) -> Vec<SceneLight> {
        let mut lights = Vec::new();
        for entity in &self.file.entities {
            let Some(light) = &entity.light else {
                continue;
            };
            let (at, turn) = pose(entity.at, entity.quat);
            // Unreal's candelas are pi times as many lumens over a flat
            // emitter and four pi from a point, and its unitless a 625th
            // of a candela; then brought up to our sun.
            let point = light.kind.as_deref() == Some("point");
            let spread = match point {
                true => 4.0 * std::f32::consts::PI,
                false => std::f32::consts::PI,
            };
            let lumens = match light.units.as_deref() {
                Some("CANDELAS") => light.intensity * spread,
                Some("UNITLESS") if point => light.intensity / 625.0 * spread,
                _ => light.intensity,
            } * balance;
            let colour = light.temperature.map(kelvin).unwrap_or_else(|| {
                let [r, g, b] = light.colour.unwrap_or([1.0, 1.0, 1.0]);
                Color::srgb(r, g, b)
            });
            let [width, height] = light.size.unwrap_or([1.0, 1.0]);
            lights.push(SceneLight {
                name: entity.name.clone(),
                at: match point {
                    true => Transform::from_translation(at),
                    false => Transform::from_translation(at).with_rotation(turn * facing_x()),
                },
                point,
                colour,
                lumens,
                range: light.range.min(LIGHT_REACH),
                width,
                height,
            });
        }
        lights
    }

    /// The scene's rect and point lights under `root`, as bright against our sun as
    /// they were against the level's (`balance`): how many.
    pub fn spawn_lights(&self, commands: &mut Commands, root: Entity, balance: f32) -> usize {
        let lights = self.lights(balance);
        for light in &lights {
            let kept = (
                Name::new(light.name.clone()),
                Balanced(light.lumens),
                light.at,
                ChildOf(root),
            );
            match light.point {
                true => commands.spawn((
                    PointLight {
                        color: light.colour,
                        intensity: light.lumens,
                        range: light.range,
                        ..default()
                    },
                    kept,
                )),
                false => commands.spawn((
                    RectLight {
                        color: light.colour,
                        intensity: light.lumens,
                        range: light.range,
                        width: light.width,
                        height: light.height,
                    },
                    kept,
                )),
            };
        }
        lights.len()
    }
}

/// One of a scene's lights, in its frame: a rect faces along its forward.
#[derive(Clone, Debug)]
pub struct SceneLight {
    pub name: String,
    pub at: Transform,
    pub point: bool,
    pub colour: Color,
    pub lumens: f32,
    pub range: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Deserialize)]
struct DecalFile {
    material: Option<String>,
    half_size: [f32; 3],
}

#[derive(Deserialize)]
struct DecalMaterialFile {
    texture: Option<String>,
    roughness: Option<f32>,
}

#[derive(Deserialize)]
struct LightFile {
    kind: Option<String>,
    intensity: f32,
    units: Option<String>,
    colour: Option<[f32; 3]>,
    temperature: Option<f32>,
    range: f32,
    size: Option<[f32; 2]>,
}

#[derive(Deserialize)]
struct EffectFile {
    system: String,
}

#[derive(Deserialize, Clone)]
struct EffectInfo {
    #[serde(default)]
    pieces: Vec<String>,
}

#[derive(Deserialize)]
struct ViewFile {
    name: String,
    at: [f32; 3],
    quat: [f32; 4],
    fov_deg: Option<f32>,
}

/// How far a forward decal stands off what it lies on, metres. On it
/// exactly, the quad and the floor were the same depth and the depth test
/// went either way pixel by pixel, which way changing with TAA's jitter each
/// frame: the decals flickered in patches. Bevy's decal is made to float:
/// it projects its texture back down onto what is under it (the parallax
/// in `get_forward_decal_info`), and fades over [`DECAL_FADE`].
const DECAL_LIFT: f32 = 0.03;

/// How far a forward decal fades into what is under it, metres.
const DECAL_FADE: f32 = 0.5;

/// A decal projects along its local +x, onto a surface facing -x; a forward
/// decal is a quad facing its local +y. This turns +y onto -x (and the
/// quad's x onto the decal's y, its z onto z).
fn facing_away_x() -> Quat {
    Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
}

/// The scene's frame has a light face along its local +x (Unreal's); Bevy's
/// faces along -z. This turns -z onto +x.
fn facing_x() -> Quat {
    Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)
}

fn pose(at: [f32; 3], quat: [f32; 4]) -> (Vec3, Quat) {
    (
        Vec3::from_array(at),
        Quat::from_xyzw(quat[0], quat[1], quat[2], quat[3]).normalize(),
    )
}

/// A colour temperature as linear RGB, after Tanner Helland's fit of the
/// blackbody curve: near enough for a lamp's tint.
fn kelvin(k: f32) -> Color {
    let t = (k / 100.0).clamp(10.0, 400.0);
    let r = if t <= 66.0 {
        255.0
    } else {
        329.7 * (t - 60.0).powf(-0.1332)
    };
    let g = if t <= 66.0 {
        99.47 * t.ln() - 161.12
    } else {
        288.12 * (t - 60.0).powf(-0.0755)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.52 * (t - 10.0).ln() - 305.04
    };
    Color::srgb_u8(
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
    )
}

fn spawn(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut decal_materials: ResMut<Assets<decal::DecalMaterial>>,
) {
    let Some(data) = data() else {
        return;
    };
    let scene = &data.file;
    let folder = data.folder.clone();
    let root = commands
        .spawn((
            Name::new(CITY),
            CityRoot,
            city_frame(),
            Visibility::default(),
        ))
        .id();
    // Surfaces first: a piece's scene is restyled as it comes in.
    let surfaces = crate::world::surface::read(&data.folder, &assets);
    commands.queue(move |world: &mut World| {
        world
            .resource_mut::<crate::world::surface::Surfaces>()
            .add(surfaces);
    });
    pieces::spawn(&mut commands, &assets, data, root, city_frame());

    let balance = data.balance();

    // RENTEARTH_SCENE_DECALS=0 leaves the decals out, to see what they add.
    let decals_wanted = crate::base::dev::get("RENTEARTH_SCENE_DECALS").is_none_or(|v| v != "0");
    let mut made: HashMap<String, Handle<decal::DecalMaterial>> = HashMap::new();
    let lights = data.spawn_lights(&mut commands, root, balance);
    let (mut decals, mut traffic) = (0, 0);
    for entity in &scene.entities {
        let (at, turn) = pose(entity.at, entity.quat);
        if let Some(decal) = entity.decal.as_ref().filter(|_| decals_wanted) {
            let key = decal.material.clone().unwrap_or_default();
            let material = made
                .entry(key.clone())
                .or_insert_with(|| {
                    let file = scene.decal_materials.get(&key);
                    decal_materials.add(decal::DecalMaterial {
                        base: StandardMaterial {
                            base_color_texture: file
                                .and_then(|f| f.texture.as_ref())
                                .map(|t| assets.load(format!("{folder}/{t}"))),
                            perceptual_roughness: file.and_then(|f| f.roughness).unwrap_or(0.8),
                            // No reflection of its own. Unreal's decals change
                            // the surface under them (its colour, its
                            // roughness); a forward decal is a surface of its
                            // own blended over it, and lit glossy (the
                            // puddles' roughness is 0.1) it mirrored the sky
                            // at the low angles a deck is seen at: a blue,
                            // nearly clear sheet over the tiles. With no
                            // reflectance Bevy takes all specular away,
                            // grazing too, and a decal only colours what is
                            // under it.
                            reflectance: 0.0,
                            alpha_mode: AlphaMode::Blend,
                            ..default()
                        },
                        extension: decal::Laid { fade: DECAL_FADE },
                    })
                })
                .clone();
            // The decal's box: depth along its local x (the way it
            // projects), across its y and z. A forward decal is a quad
            // facing its local +y, laid on what is under it.
            let [_, high, wide] = decal.half_size;
            let rotation = turn * facing_away_x();
            commands.spawn((
                Name::new(entity.name.clone()),
                ForwardDecal,
                MeshMaterial3d(material),
                Transform {
                    // Lifted off the surface the way the quad faces.
                    translation: at + rotation * Vec3::Y * DECAL_LIFT,
                    rotation,
                    scale: Vec3::new(high * 2.0, 1.0, wide * 2.0),
                },
                ChildOf(root),
            ));
            decals += 1;
        }
        if let Some(effect) = &entity.effect {
            commands.spawn((
                Name::new(entity.name.clone()),
                Traffic {
                    system: effect.system.clone(),
                    pieces: scene
                        .effects
                        .get(&effect.system)
                        .map(|e| e.pieces.clone())
                        .unwrap_or_default(),
                },
                Transform::from_translation(at).with_rotation(turn),
                ChildOf(root),
            ));
            traffic += 1;
        }
    }
    for view in &scene.views {
        let (at, turn) = pose(view.at, view.quat);
        commands.spawn((
            Name::new(view.name.clone()),
            View {
                name: view.name.clone(),
                fov_deg: view.fov_deg,
            },
            Transform::from_translation(at).with_rotation(turn),
            ChildOf(root),
        ));
    }
    let mut landmarks = 0;
    for place in places() {
        if let Some((min, max)) = place.region {
            commands.spawn((
                Name::new(place.name.clone()),
                Landmark {
                    r#ref: place.r#ref.clone(),
                    name: place.name.clone(),
                    min,
                    max,
                },
                Transform::from_translation((min + max) * 0.5),
                ChildOf(root),
            ));
            landmarks += 1;
        }
    }
    info!(
        "scene: {decals} decals, {lights} lights, {traffic} traffic, {} views, {landmarks} landmarks",
        scene.views.len()
    );
}

/// The landmark a point (the home cell's frame) stands in: the smallest
/// whose region holds it, so a tower on a deck names the tower.
pub fn landmark_at(at: Vec3, landmarks: &Query<&Landmark>) -> Option<Landmark> {
    let local = city_frame().compute_affine().inverse().transform_point3(at);
    landmarks
        .iter()
        .filter(|l| local.cmpge(l.min).all() && local.cmple(l.max).all())
        .min_by(|a, b| {
            let size = |l: &Landmark| (l.max - l.min).element_product();
            size(a).total_cmp(&size(b))
        })
        .cloned()
}

/// Which landmark the player stands in: the smallest whose region holds
/// them, so a tower on a deck names the tower.
fn whereabouts(
    player: Query<&GlobalTransform, With<Player>>,
    landmarks: Query<&Landmark>,
    mut whereabouts: ResMut<Whereabouts>,
) {
    let Ok(at) = player.single() else {
        return;
    };
    let here = landmark_at(at.translation(), &landmarks);
    if here.as_ref().map(|l| &l.r#ref) != whereabouts.0.as_ref().map(|l| &l.r#ref) {
        match &here {
            Some(l) => info!("whereabouts: {}", l.name),
            None => info!("whereabouts: out of {CITY}'s landmarks"),
        }
        whereabouts.0 = here;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_city_and_its_landmarks_come_from_mapdb() {
        let city = places()
            .iter()
            .find(|p| p.r#ref == CITY)
            .expect("mapdb has the city's row");
        assert!(
            city.lore.as_deref().is_some_and(|l| !l.is_empty()),
            "the city has lore"
        );
        assert!(city.anchor.is_some(), "the city says where it stands");
        assert!(city.scene.is_some(), "the city names its scene");
        let landmarks: Vec<_> = places().iter().filter(|p| p.region.is_some()).collect();
        assert!(landmarks.len() >= 5, "{landmarks:?}");
        for l in landmarks {
            let (min, max) = l.region.expect("filtered");
            assert!(min.cmplt(max).all(), "{}: an empty region", l.r#ref);
            assert!(l.lore.is_some(), "{} has no lore", l.r#ref);
        }
    }

    #[test]
    fn a_region_reads_as_its_corners_either_way_round() {
        assert_eq!(
            region("10 0 5 -10 4 -5"),
            Some((Vec3::new(-10.0, 0.0, -5.0), Vec3::new(10.0, 4.0, 5.0)))
        );
        assert_eq!(region("1 2 3"), None);
        assert_eq!(region("a b c d e f"), None);
    }

    #[test]
    fn lights_turn_to_face_along_x() {
        let forward = facing_x() * Vec3::NEG_Z;
        assert!(forward.abs_diff_eq(Vec3::X, 1e-6), "{forward}");
    }

    #[test]
    fn a_decal_quad_faces_back_up_the_way_it_projects() {
        let up = facing_away_x() * Vec3::Y;
        assert!(up.abs_diff_eq(Vec3::NEG_X, 1e-6), "{up}");
        assert!((facing_away_x() * Vec3::X).abs_diff_eq(Vec3::Y, 1e-6));
    }

    #[test]
    fn a_warm_light_is_redder_than_a_cool_one() {
        let warm = kelvin(3000.0).to_srgba();
        let cool = kelvin(9000.0).to_srgba();
        assert!(warm.red > warm.blue && cool.blue > cool.red);
    }
}
