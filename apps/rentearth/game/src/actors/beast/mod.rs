//! Beasts: a pack of npcdb's cyber brute (Fab's SciFi Beast06, baked by
//! `bake/creature.sh scifi_beast06`) that stands about until the player comes
//! within its aggro range, roars, runs them down and strikes when it is close.
//! Shot, it flinches the way the shot came from; killed, it falls, sheds its
//! row's loot, lies a while and goes, and the pack is made up again later.
//!
//! Each is the baked .glb drawn as its own scene, played through one
//! animation graph of every sequence, cross-faded by `AnimationTransitions`,
//! at one of three levels of detail by distance (`*.lod<n>` meshes), in one
//! of its three skins. Its pace matches its gait: the walk and the run are
//! played at the speed the bake measured their feet going.
//!
//! The pack is put down round the player once the player stands on
//! something, on whatever is under each place: a deck's top, or the ground.

use std::collections::HashMap;
use std::time::Duration;

use bevy::animation::RepeatAnimation;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::VisibilityRange;
use bevy::gltf::{Gltf, GltfMaterialName, GltfMesh, GltfMeshName};
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use crate::world::anchor::{Carried, CarryApp, Rebased};
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use crate::actors::figure::{Figure, Force};
use crate::actors::people::Player;
use crate::actors::vat::{VatBake, VatMaterial, tag, untag};
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Assault, Blow, Foe, Harried, Shootable};
use crate::places::solid::Solids;

mod duty;

pub use duty::{Duty, Groups, Role};

pub struct BeastsPlugin;

impl Plugin for BeastsPlugin {
    fn build(&self, app: &mut App) {
        if crate::base::dev::get("RENTEARTH_BEASTS").is_some_and(|v| v == "0") {
            return;
        }
        app.init_resource::<Skins>()
            .init_resource::<VatMaterials>()
            .init_resource::<Groups>()
            .carry_resource::<Groups>()
            .carry::<Posed>()
            .carry::<Beast>()
            .add_message::<Assault>()
            .add_systems(Startup, load)
            .add_systems(
                Update,
                (loaded, pack, post, horde, duty::lead, think, walk_on).chain(),
            );
    }
}

const KIND: &str = "scifi_beast06";
const ROW: &str = "cyber-brute";
/// How many in a pack, how far from the player they are put down, and how
/// long after the last falls the pack is made up again.
const PACK: usize = 4;
const AROUND: f32 = 60.0;
/// How many places round the player are looked at for each of a pack.
const PLACES: usize = 12;
const REFILL: f32 = 45.0;
/// Metres over the ground past which the player has no pack put under them.
const OVERHEAD: f32 = 40.0;
/// Metres within which one turns on the player, closes to strike, and its
/// blow lands; seconds a body lies before it goes.
const AGGRO: f32 = 30.0;
const STRIKE: f32 = 2.6;
const LANDS: f32 = 3.3;
const LIES: f32 = 30.0;
/// What a blow takes off the player.
const BLOW: f32 = 8.0;
/// Metres within which its roar stuns the player, and seconds it does.
const DEAFENS: f32 = 7.0;
const DEAFENED: f32 = 3.0;
/// Radians a second it turns, and the share of a strike's sequence at which
/// the blow lands.
const TURN: f32 = 4.0;
const LANDS_AT: f32 = 0.45;
/// Metres from the eye each level of its detail is drawn to: the finest with
/// its skeleton, the other two from their vertex animation textures.
const LODS: [f32; 2] = [15.0, 45.0];
/// Its VAT levels.
const VAT_LEVELS: [u32; 2] = [1, 2];
/// Its bounds, for culling a VAT-drawn one: the mesh's own are at rest.
const BOUNDS: (Vec3, Vec3) = (Vec3::new(0.0, 1.1, 0.0), Vec3::new(1.5, 1.3, 1.5));
/// Seconds sequences cross-fade over.
const FADE: f32 = 0.2;
/// Where a shot strikes one: its chest, and how wide it is.
const SHOOTABLE: Shootable = Shootable {
    centre: 1.25,
    radius: 0.7,
};
/// Metres over its feet a beast sees from, and the player is seen at.
const EYES: f32 = 1.8;

fn dir() -> String {
    format!("creatures/{KIND}")
}

/// What the bake measured of each sequence.
#[derive(serde::Deserialize, Clone, Copy, Default)]
struct Measure {
    speed: f32,
    length: f32,
}

#[derive(serde::Deserialize, Default)]
struct Baked {
    sequences: HashMap<String, Measure>,
    skins: HashMap<String, HashMap<String, HashMap<String, String>>>,
}

/// The creature's file while it loads, then what draws and plays it.
#[derive(Resource)]
struct Loading(Handle<Gltf>);

#[derive(Resource)]
struct Kind {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    clips: HashMap<String, (AnimationNodeIndex, Measure)>,
    skins: HashMap<String, HashMap<String, HashMap<String, String>>>,
    /// Each VAT level: its bake, its meshes (with their first skin's
    /// material and name), and the distances it is drawn over.
    vats: Vec<VatLevel>,
}

struct VatLevel {
    level: u32,
    bake: VatBake,
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>, String)>,
    range: VisibilityRange,
}

/// Each VAT level's material for a part in a skin, made once and shared, so
/// a crowd of one skin is one draw: by (level, part, skin).
#[derive(Resource, Default)]
struct VatMaterials(HashMap<(u32, String, u8), Handle<VatMaterial>>);

/// The range a level of detail is drawn over.
fn range(level: usize) -> VisibilityRange {
    let start = match level {
        0 => 0.0,
        n => LODS.get(n - 1).copied().unwrap_or(f32::MAX),
    };
    let end = LODS.get(level).copied().unwrap_or(f32::MAX);
    VisibilityRange {
        start_margin: start..start,
        end_margin: end..end,
        use_aabb: false,
    }
}

impl Kind {
    fn clip(&self, name: &str) -> Option<(AnimationNodeIndex, Measure)> {
        self.clips.get(name).copied()
    }
}

/// Each skin's materials, made once from the first's, by (skin, material).
#[derive(Resource, Default)]
struct Skins(HashMap<(u8, AssetId<StandardMaterial>), Handle<StandardMaterial>>);

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    let path = format!("{}/creature.glb", dir());
    if !crate::assets_dir().join(&path).is_file() {
        warn!("beast: no {path}; `bake/creature.sh {KIND}` makes it");
        return;
    }
    commands.insert_resource(Loading(assets.load(path)));
}

#[allow(clippy::too_many_arguments)]
fn loaded(
    mut commands: Commands,
    loading: Option<Res<Loading>>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    gltf_materials: Res<Assets<bevy::gltf::GltfMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut images: ResMut<Assets<Image>>,
    mut mesh_assets: ResMut<Assets<Mesh>>,
) {
    let Some(loading) = loading else {
        return;
    };
    let Some(gltf) = gltfs.get(&loading.0) else {
        return;
    };
    commands.remove_resource::<Loading>();
    let Some(scene) = gltf.scenes.first() else {
        warn!("beast: {KIND} has no scene");
        return;
    };
    let baked: Baked =
        crate::base::kept::read(&crate::assets_dir().join(format!("{}/creature.json", dir())))
            .unwrap_or_default();
    let mut graph = AnimationGraph::new();
    let mut clips = HashMap::new();
    for (name, clip) in &gltf.named_animations {
        let node = graph.add_clip(clip.clone(), 1.0, graph.root);
        let measure = baked
            .sequences
            .get(name.as_ref())
            .copied()
            .unwrap_or_default();
        clips.insert(name.to_string(), (node, measure));
    }
    let folder = crate::assets_dir().join(dir());
    let mut vats = Vec::new();
    // The far ones are drawn from their vertex animation textures;
    // `RENTEARTH_VAT=0` draws every level by the skeleton instead.
    let levels = match !crate::base::dev::get("RENTEARTH_VAT").is_some_and(|v| v == "0") {
        true => &VAT_LEVELS[..],
        false => &[],
    };
    for &level in levels {
        let Some(bake) = VatBake::read(&folder, level, &mut images) else {
            warn!("beast: no VAT level {level}; far ones are drawn by their skeleton");
            continue;
        };
        let parts = bake
            .meshes
            .iter()
            .filter_map(|name| {
                let mesh = gltf_meshes.get(gltf.named_meshes.get(name.as_str())?)?;
                let primitive = mesh.primitives.first()?;
                let material = gltf_materials.get(primitive.material.as_ref()?)?;
                let material = standard.add(bevy::pbr::gltf::standard_material_from_gltf_material(
                    material,
                ));
                // Its own copy, without the skin it was exported with: a mesh
                // with joints is drawn by the skinned pipeline, which wants
                // a skeleton bound that a VAT-drawn one has not.
                let mut bare = mesh_assets.get(&primitive.mesh)?.clone();
                bare.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
                bare.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
                Some((mesh_assets.add(bare), material, name.clone()))
            })
            .collect();
        vats.push(VatLevel {
            level,
            bake,
            parts,
            range: range(level as usize),
        });
    }
    info!(
        "beast: {KIND} with {} sequences, VAT levels {:?}",
        clips.len(),
        vats.iter().map(|v| v.level).collect::<Vec<_>>()
    );
    commands.insert_resource(Kind {
        scene: scene.clone(),
        graph: graphs.add(graph),
        clips,
        skins: baked.skins,
        vats,
    });
}

/// What one is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Standing,
    Roaring {
        left: f32,
    },
    Chasing,
    /// To its place at its duty.
    Walking,
    Striking {
        left: f32,
        landed: bool,
        length: f32,
    },
    Flinching {
        left: f32,
    },
    Fallen {
        left: f32,
    },
}

impl Carried for Beast {
    fn carry(&mut self, by: &Rebased) {
        self.yaw += by.yaw();
        self.route = None;
    }
}

/// Seconds a beast keeps a way over the decks before seeking it again.
const REROUTE_EVERY: f32 = 0.5;
/// Metres its quarry may move before the way is sought again sooner.
const REROUTE_MOVED: f32 = 1.5;

/// On a beast.
#[derive(Component)]
pub struct Beast {
    doing: Doing,
    /// Radians it faces, round up from +Z.
    yaw: f32,
    /// Metres a second over the ground now.
    speed: f32,
    skin: u8,
    /// Its health when last looked at: less now is a hit.
    health: f32,
    /// Which sequence it was last told to play.
    playing: &'static str,
    /// The way over the decks it last found, where its quarry was then and
    /// when: sought again only once it is old or the quarry has moved.
    route: Option<(Vec<Vec3>, Vec3, f32)>,
    /// Its model's animation player, once the model is in.
    player: Option<Entity>,
    /// How many strikes it has made and hits it has taken, to vary them,
    /// and which way the last hit came from: f, b, l or r.
    strikes: u32,
    hits: u32,
    hit_from: char,
    roared: bool,
    /// Its VAT-drawn parts, and the tag they play.
    vat_parts: Vec<Entity>,
    vat_tag: u32,
    /// Whether it is drawn from its VAT, its skeleton let go of.
    far: bool,
}

/// On one stood for a picture: where, and radians it faces.
#[derive(Component)]
pub struct Posed(pub Vec3, pub f32);

impl Carried for Posed {
    fn carry(&mut self, by: &Rebased) {
        self.0.carry(by);
        self.1 += by.yaw();
    }
}

impl Beast {
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn skin(&self) -> u8 {
        self.skin
    }
}

/// What a creature's VAT parts are made with.
#[derive(bevy::ecs::system::SystemParam)]
struct Drawing<'w> {
    vat_materials: ResMut<'w, VatMaterials>,
    vats: ResMut<'w, Assets<VatMaterial>>,
    standard: ResMut<'w, Assets<StandardMaterial>>,
    skins: ResMut<'w, Skins>,
    unmipped: ResMut<'w, crate::items::gear::Unmipped>,
    assets: Res<'w, AssetServer>,
}

/// A creature's VAT-drawn parts under `root`, each level over its range,
/// playing `clip` from `began`; their entities.
fn vat_parts(
    commands: &mut Commands,
    root: Entity,
    kind: &Kind,
    skin: u8,
    clip: &str,
    began: f32,
    drawing: &mut Drawing,
) -> Vec<Entity> {
    let mut made = Vec::new();
    for vat in &kind.vats {
        let (index, _) = vat.bake.clips.get(clip).copied().unwrap_or((0, 1.0));
        for (mesh, base, name) in &vat.parts {
            let key = (vat.level, name.clone(), skin);
            let material = match drawing.vat_materials.0.get(&key) {
                Some(material) => material.clone(),
                None => {
                    let skinned = skinned(kind, skin, name, base, drawing);
                    let Some(standard) = drawing.standard.get(&skinned).cloned() else {
                        continue;
                    };
                    let material = drawing.vats.add(vat.bake.material(standard));
                    drawing.vat_materials.0.insert(key, material.clone());
                    material
                }
            };
            made.push(
                commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material),
                        tag(index, 1.0, began),
                        Aabb::from_min_max(BOUNDS.0 - BOUNDS.1, BOUNDS.0 + BOUNDS.1),
                        vat.range.clone(),
                        Transform::default(),
                        ChildOf(root),
                    ))
                    .id(),
            );
        }
    }
    made
}

/// A part's StandardMaterial in a skin, made once and shared.
fn skinned(
    kind: &Kind,
    skin: u8,
    name: &str,
    base: &Handle<StandardMaterial>,
    drawing: &mut Drawing,
) -> Handle<StandardMaterial> {
    let key = (skin, base.id());
    let made = match (skin, drawing.skins.0.get(&key)) {
        (1, _) => base.clone(),
        (_, Some(made)) => made.clone(),
        (skin, None) => {
            let made = reskinned(
                kind,
                skin,
                name,
                base,
                &mut drawing.standard,
                &drawing.assets,
            )
            .unwrap_or_else(|| base.clone());
            drawing.skins.0.insert(key, made.clone());
            made
        }
    };
    drawing.unmipped.0.push(made.clone());
    made
}

/// On a creature: the area its pack belongs to, a landmark's ref, or
/// `wilds` outside every landmark. Whether it is a [`Foe`] is the area's.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Area(pub String);

/// Whether an area's creatures are foes: `RENTEARTH_FOES=<ref>,<ref>` names
/// the hostile areas (by default `wilds`, outside every landmark: in the
/// city the beasts are at home and keep to their own), `all` every one,
/// `none` none.
pub fn hostile(area: &str) -> bool {
    static FOES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let foes = FOES.get_or_init(|| {
        crate::base::dev::get("RENTEARTH_FOES")
            .unwrap_or("wilds")
            .split(',')
            .map(|s| s.trim().to_owned())
            .collect()
    });
    hostile_in(foes, area)
}

fn hostile_in(foes: &[String], area: &str) -> bool {
    foes.iter().any(|f| f == "all" || f == area) && !foes.iter().any(|f| f == "none")
}

/// The pack's state: when it was last whole.
#[derive(Default)]
struct Pack {
    since_whole: f32,
    spawned: bool,
}

/// The pack put down round the player once there is a player standing, and
/// made up again a while after it has thinned.
#[allow(clippy::too_many_arguments)]
fn pack(
    mut commands: Commands,
    time: Res<Time>,
    kind: Option<Res<Kind>>,
    player: Query<&Transform, With<Player>>,
    beasts: Query<&Beast>,
    solids: Solids,
    mut drawing: Drawing,
    landmarks: Query<&crate::places::scene::Landmark>,
    (mut state, mut settled): (Local<Pack>, Local<f32>),
    sight: crate::actors::sight::Sight,
) {
    let (Some(kind), Ok(at)) = (kind, player.single()) else {
        return;
    };
    // Waits for the player to have been put where they start.
    *settled += time.delta_secs();
    if *settled < 3.0 {
        return;
    }
    let alive = beasts
        .iter()
        .filter(|b| !matches!(b.doing, Doing::Fallen { .. }))
        .count();
    if state.spawned && alive >= PACK {
        state.since_whole = 0.0;
        return;
    }
    state.since_whole += time.delta_secs();
    if state.spawned && state.since_whole < REFILL {
        return;
    }
    state.spawned = true;
    state.since_whole = 0.0;
    let seed = time.elapsed_secs().to_bits();
    // The pack is the area's the player is in, and a foe if that area's are.
    let area = crate::places::scene::landmark_at(at.translation, &landmarks)
        .map_or("wilds".to_owned(), |l| l.r#ref);
    let foe = hostile(&area);
    // A wild pack is put down only where the beasts are foes; the city's own
    // are at their duties (`post`).
    if !foe {
        state.spawned = true;
        return;
    }
    // `RENTEARTH_PACK_AT=<m>` puts it down nearer, for a shot of a fight.
    let around = crate::base::dev::get("RENTEARTH_PACK_AT")
        .and_then(|m| m.parse().ok())
        .unwrap_or(AROUND);
    let mut put = 0;
    let missing = PACK.saturating_sub(alive);
    for i in 0..PLACES {
        if put == missing {
            break;
        }
        let nth = (i * 5 % PLACES) as f32;
        let turn = (nth + (seed % 97) as f32 * 0.01) * std::f32::consts::TAU / PLACES as f32;
        let place = at.translation.xz() + Vec2::from_angle(turn) * around;
        if crate::world::terrain::height(place.x, place.y) < crate::world::terrain::waterline() {
            continue;
        }
        let y = ground(&solids, place, at.translation.y + 2.0);
        if overhead(at.translation.y, y) || sight.sees(Vec3::new(place.x, y, place.y)) {
            continue;
        }
        put += 1;
        let skin = 1 + ((seed as usize + i * 7) % 3) as u8;
        spawn_beast(
            &mut commands,
            &kind,
            &mut drawing,
            &time,
            Vec3::new(place.x, y, place.y),
            turn + std::f32::consts::PI,
            skin,
            &area,
            foe,
        );
    }
    if put > 0 {
        info!("beast: a pack of {put} put down {around} m round the player, of {area}");
    }
}

/// Whether a player at `feet` is too high over `ground` to be set on from it.
fn overhead(feet: f32, ground: f32) -> bool {
    feet - ground > OVERHEAD
}

/// A beast put down at `at` facing `yaw` in a skin, of an area: its body,
/// its skeleton's model and its VAT parts. Its entity.
#[allow(clippy::too_many_arguments)]
fn spawn_beast(
    commands: &mut Commands,
    kind: &Kind,
    drawing: &mut Drawing,
    time: &Time,
    at: Vec3,
    yaw: f32,
    skin: u8,
    area: &str,
    foe: bool,
) -> Entity {
    let (name, vitals) = Vitals::creature(ROW).unwrap_or_else(|| {
        error!("npcdb has no {ROW} row with stats");
        ("Cyber Brute".to_owned(), Vitals::adventurer())
    });
    let root = commands
        .spawn((
            Name::new(name),
            vitals,
            SHOOTABLE,
            crate::actors::select::Targetable,
            Area(area.to_owned()),
            Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)),
            Visibility::default(),
        ))
        .id();
    if foe {
        commands.entity(root).insert(Foe);
    }
    // Near, drawn by its skeleton; further, from its VAT.
    commands
        .spawn((
            WorldAssetRoot(kind.scene.clone()),
            Transform::default(),
            Visibility::default(),
            ChildOf(root),
        ))
        .observe(dress);
    let began = time.elapsed_secs_wrapped();
    let vat_parts = vat_parts(commands, root, kind, skin, "idle", began, drawing);
    let vat_tag = vat_parts.first().map_or(0, |_| tag(0, 1.0, began).value);
    commands.entity(root).insert(Beast {
        doing: Doing::Standing,
        yaw,
        speed: 0.0,
        skin,
        health: vitals.health.now,
        playing: "",
        route: None,
        player: None,
        strikes: 0,
        hits: 0,
        hit_from: 'f',
        roared: false,
        vat_parts,
        vat_tag,
        far: false,
    });
    root
}

/// The city's own put down at their duties once the player first stands
/// in it: the guardians at their post, the patrol on its loop, the loner
/// far off. Not foes, in their own city.
#[allow(clippy::too_many_arguments)]
fn post(
    mut commands: Commands,
    time: Res<Time>,
    kind: Option<Res<Kind>>,
    player: Query<&Transform, With<Player>>,
    solids: Solids,
    mut drawing: Drawing,
    mut groups: ResMut<Groups>,
    landmarks: Query<&crate::places::scene::Landmark>,
    mut settled: Local<f32>,
) {
    let (Some(kind), Ok(at)) = (kind, player.single()) else {
        return;
    };
    *settled += time.delta_secs();
    if *settled < 3.0
        || !groups.0.is_empty()
        || crate::base::dev::get("RENTEARTH_CITY_BEASTS").is_some_and(|v| v == "0")
    {
        return;
    }
    let Some(area) = crate::places::scene::landmark_at(at.translation, &landmarks).map(|l| l.r#ref)
    else {
        return;
    };
    groups.0 = duty::plan(&solids, at.translation);
    if groups.0.is_empty() {
        return;
    }
    let foe = hostile(&area);
    let mut counts = Vec::new();
    for (index, group) in groups.0.iter().enumerate() {
        for slot in group.role.slots() {
            let duty = Duty { group: index, slot };
            let Some((place, yaw)) = groups.place(&duty) else {
                continue;
            };
            let y = ground(&solids, place.xz(), place.y + 1.5);
            let beast = spawn_beast(
                &mut commands,
                &kind,
                &mut drawing,
                &time,
                Vec3::new(place.x, y, place.z),
                yaw,
                group.role.skin(),
                &area,
                foe,
            );
            commands.entity(beast).insert(duty);
        }
        counts.push((group.role, group.role.slots().len()));
    }
    info!(
        "beast: the city's own at their duties in {area}: {counts:?}, the player at {:.1}, anchors {:?}",
        at.translation,
        groups
            .0
            .iter()
            .map(|g| (g.role, g.anchor.round()))
            .collect::<Vec<_>>()
    );
}

/// The ground under a place: a prop's top below `under`, or the terrain.
fn ground(solids: &Solids, at: Vec2, under: f32) -> f32 {
    solids
        .top(at, under)
        .unwrap_or_else(|| crate::world::terrain::height(at.x, at.y))
}

/// Once its model is in: its player given the graph, its levels of detail
/// their ranges, and its materials its skin.
#[allow(clippy::too_many_arguments)]
fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    kind: Res<Kind>,
    children: Query<&Children>,
    players: Query<(), With<AnimationPlayer>>,
    meshes: Query<&GltfMeshName>,
    materials: Query<(&MeshMaterial3d<StandardMaterial>, &GltfMaterialName)>,
    parents: Query<&ChildOf>,
    mut beasts: Query<&mut Beast>,
    mut drawing: Drawing,
) {
    let Some(mut beast) = parents
        .get(ready.entity)
        .ok()
        .and_then(|of| beasts.get_mut(of.parent()).ok())
    else {
        return;
    };
    for part in children.iter_descendants(ready.entity) {
        if players.contains(part) {
            commands
                .entity(part)
                .try_insert(AnimationTransitions::new());
            beast.player = Some(part);
        }
        if let Some(level) = meshes
            .get(part)
            .ok()
            .and_then(|m| crate::items::gear::level_of(&m.0))
        {
            // The coarser levels are drawn from the VAT, where there is one.
            if level > 0 && !kind.vats.is_empty() {
                commands.entity(part).try_insert(Visibility::Hidden);
            } else {
                commands.entity(part).try_insert(range(level));
            }
        }
        if let Ok((material, name)) = materials.get(part) {
            let made = skinned(&kind, beast.skin, &name.0, &material.0, &mut drawing);
            commands.entity(part).try_insert(MeshMaterial3d(made));
        }
    }
}

/// A copy of a material with another skin's maps, by the name its slot has
/// in the bake (`creature_Body`, `creature_Armor`).
fn reskinned(
    kind: &Kind,
    skin: u8,
    slot: &str,
    material: &Handle<StandardMaterial>,
    standard: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
) -> Option<Handle<StandardMaterial>> {
    let maps = kind.skins.get(&skin.to_string())?;
    let (_, files) = maps.iter().find(|(name, _)| slot.contains(name.as_str()))?;
    let mut made = standard.get(material)?.clone();
    let load = |key: &str| {
        files
            .get(key)
            .map(|file| assets.load::<Image>(format!("{}/{file}", dir())))
    };
    if let Some(base) = load("base") {
        made.base_color_texture = Some(base);
    }
    if let Some(normal) = load("normal") {
        made.normal_map_texture = Some(normal);
    }
    if let Some(orm) = load("orm") {
        made.metallic_roughness_texture = Some(orm.clone());
        made.occlusion_texture = Some(orm);
    }
    if let Some(glow) = load("emissive") {
        made.emissive_texture = Some(glow);
    }
    Some(standard.add(made))
}

/// The sequence a beast should be playing, and whether it loops.
fn sequence(beast: &Beast) -> (&'static str, bool) {
    // Each skin has its own way of standing and of walking.
    let (idle, walk) = match beast.skin % 2 {
        0 => ("idle_2", "walk_2"),
        _ => ("idle", "walk"),
    };
    match beast.doing {
        Doing::Standing => (idle, true),
        Doing::Roaring { .. } => ("rage", false),
        Doing::Chasing | Doing::Walking if beast.speed > 3.0 => ("run", true),
        Doing::Chasing | Doing::Walking if beast.speed > 0.3 => (walk, true),
        Doing::Walking => (idle, true),
        Doing::Chasing => (walk, true),
        Doing::Striking { .. } => (strike(beast.strikes), false),
        Doing::Flinching { .. } => (flinch(beast.hit_from, beast.hits), false),
        Doing::Fallen { .. } => (["death_1", "death_2"][beast.hits as usize % 2], false),
    }
}

/// The strike it makes, of its six in turn.
fn strike(strikes: u32) -> &'static str {
    const STRIKES: [&str; 6] = [
        "attack_1", "attack_2", "attack_3", "attack_4", "attack_5", "attack_6",
    ];
    STRIKES[strikes as usize % 6]
}

/// How it takes a hit from `from` (f, b, l or r): one of the two it has
/// for each way.
fn flinch(from: char, hits: u32) -> &'static str {
    let [first, second] = match from {
        'f' => ["hit_f", "hit_f_2"],
        'b' => ["hit_b", "hit_b_2"],
        'l' => ["hit_l", "hit_l_2"],
        _ => ["hit_r", "hit_r_2"],
    };
    match hits % 2 {
        0 => first,
        _ => second,
    }
}

/// Which way a hit comes from, by where its shooter is from a beast
/// facing `yaw`: ahead, behind, or to a side.
fn hit_from(to_shooter: Vec2, yaw: f32) -> char {
    use std::f32::consts::{FRAC_PI_4, PI, TAU};
    let off = (to_shooter.x.atan2(to_shooter.y) - yaw + PI).rem_euclid(TAU) - PI;
    match off {
        off if off.abs() < FRAC_PI_4 => 'f',
        off if off.abs() > 3.0 * FRAC_PI_4 => 'b',
        off if off > 0.0 => 'l',
        _ => 'r',
    }
}

/// Each beast decides what to do, turns and goes, and plays what it does.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn think(
    mut commands: Commands,
    time: Res<Time>,
    kind: Option<Res<Kind>>,
    mut beasts: Query<
        (
            Entity,
            &mut Beast,
            &mut Transform,
            &Vitals,
            Has<Foe>,
            Option<&Duty>,
            Option<&Area>,
            Option<&crate::combat::hostile::Struck>,
            Option<&Posed>,
        ),
        Without<Player>,
    >,
    mut groups: ResMut<Groups>,
    mut player: Query<
        (Entity, &Transform, &mut Vitals, &mut Figure),
        (With<Player>, Without<Beast>),
    >,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
    mut shed: MessageWriter<crate::items::loose::Shed>,
    mut slain: MessageWriter<crate::combat::hostile::Slain>,
    mut assaults: MessageWriter<Assault>,
    smokes: Option<Res<crate::combat::rifle::smoke::Smokes>>,
    (mut harried, mut tags, eye, nav, decks, sight): (
        Query<(Entity, &GlobalTransform, &mut Harried), Without<Beast>>,
        Query<&mut MeshTag>,
        Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
        Option<Res<crate::actors::people::nav::Nav>>,
        Option<Res<crate::actors::people::decks::Decks>>,
        crate::actors::sight::Sight,
    ),
) {
    let now = time.elapsed_secs_wrapped();
    let eye = eye.single().map(|e| e.translation()).ok();
    let Some(kind) = kind else {
        return;
    };
    let dt = time.delta_secs();
    let Ok((player, target, mut target_vitals, mut figure)) = player.single_mut() else {
        return;
    };
    // The beasts leave the player be while they are down.
    let player_down = figure.fallen.is_some();
    let baits: Vec<(Entity, Vec3)> = harried
        .iter()
        .filter(|(.., harried)| harried.open)
        .map(|(entity, place, _)| (entity, place.translation()))
        .collect();
    let mut woken = false;
    for (entity, mut beast, mut at, vitals, was_foe, duty, area, shot, posed) in &mut beasts {
        // It goes for whichever is nearer: the player, or what of theirs is
        // out to be gone for.
        let player_off = target.translation.xz().distance(at.translation.xz());
        let bait = baits
            .iter()
            .map(|(bait, place)| (*bait, *place, place.xz().distance(at.translation.xz())))
            .filter(|(.., off)| *off < player_off && *off < AGGRO)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let quarry = bait.map_or(target.translation, |(_, place, _)| place);
        let down = bait.is_none() && player_down;
        let to = quarry.xz() - at.translation.xz();
        let away = to.length();
        let hit = vitals.health.now < beast.health - 0.01;
        beast.health = vitals.health.now;
        // One of the city's, shot, turns its whole group on the shooter;
        // calmed, its group goes back to its duty.
        let mut foe = was_foe;
        let home_hostile = area.is_some_and(|a| hostile(&a.0));
        if let Some(duty) = duty {
            if hit {
                groups.provoke(duty.group);
            }
            let provoked = groups.provoked(duty.group);
            if provoked && !was_foe {
                commands.entity(entity).insert(Foe);
            } else if !provoked && was_foe && !home_hostile {
                commands.entity(entity).remove::<Foe>();
                beast.roared = false;
            }
            foe = provoked || (was_foe && home_hostile);
        }
        // Where its duty has it, if it is at one and not turned on anyone.
        let duty_place = duty.filter(|_| !foe).and_then(|d| groups.place(d));
        let measure = |name: &str| kind.clip(name).map(|(_, m)| m).unwrap_or_default();
        beast.doing = match beast.doing {
            Doing::Fallen { left } if left - dt <= 0.0 && !sight.sees(at.translation) => {
                commands.entity(entity).despawn();
                continue;
            }
            Doing::Fallen { left } => Doing::Fallen { left: left - dt },
            _ if vitals.health.now <= 0.0 => {
                commands
                    .entity(entity)
                    .remove::<(Shootable, crate::actors::select::Targetable)>();
                let seed = entity.to_bits() ^ time.elapsed().as_nanos() as u64;
                for item in crate::combat::hostile::loot(ROW, crate::combat::hostile::rolls(seed)) {
                    shed.write(crate::items::loose::Shed {
                        item,
                        at: at.translation,
                    });
                }
                slain.write(crate::combat::hostile::Slain {
                    npc_ref: ROW.into(),
                });
                Doing::Fallen { left: LIES }
            }
            _ if hit && !matches!(beast.doing, Doing::Striking { .. }) => {
                beast.hits += 1;
                // From where the shot was fired, the ally's as the player's.
                let came = shot.map_or(to, |shot| shot.from.xz() - at.translation.xz());
                beast.hit_from = hit_from(came, beast.yaw);
                Doing::Flinching {
                    left: measure(flinch(beast.hit_from, beast.hits)).length.max(0.3),
                }
            }
            Doing::Flinching { left } if left > dt => Doing::Flinching { left: left - dt },
            Doing::Roaring { left } if left > dt => Doing::Roaring { left: left - dt },
            Doing::Striking {
                left,
                landed,
                length,
            } if left > dt => {
                // A blow lands where its quarry still is: the player unless
                // they are rolling clear of it, a drone unless it has got
                // out of the way.
                let landed = landed
                    || (left < length * (1.0 - LANDS_AT) && {
                        match bait {
                            Some((bait, ..)) if away < LANDS => {
                                if let Ok((.., mut harried)) = harried.get_mut(bait) {
                                    harried.blows.push(Blow {
                                        amount: BLOW,
                                        from: at.translation + Vec3::Y * EYES,
                                    });
                                    assaults.write(Assault {
                                        by: entity,
                                        on: bait,
                                    });
                                }
                            }
                            None if away < LANDS && !down && figure.rolling.is_none() => {
                                let force = Force::of(BLOW, target_vitals.health.now);
                                target_vitals.health.spend(BLOW);
                                let felled = target_vitals.health.now <= 0.0;
                                figure.strike(target.translation, at.translation, force);
                                assaults.write(Assault {
                                    by: entity,
                                    on: player,
                                });
                                if felled {
                                    figure.fallen = Some(0.0);
                                    figure.floored = false;
                                }
                            }
                            _ => {}
                        }
                        true
                    });
                Doing::Striking {
                    left: left - dt,
                    landed,
                    length,
                }
            }
            // At a duty: to its place, or standing in it.
            _ if duty_place.is_some_and(|(p, _)| {
                let off = p.xz().distance(at.translation.xz());
                off > if beast.doing == Doing::Walking {
                    0.4
                } else {
                    1.0
                }
            }) =>
            {
                Doing::Walking
            }
            _ if duty_place.is_some() => Doing::Standing,
            // Out of reach, down, or hidden in smoke: it stands, and roars
            // again when it next finds the player.
            // Only a foe turns on the player.
            _ if !foe
                || away > AGGRO
                || down
                || smokes.as_ref().is_some_and(|smokes| {
                    smokes.hides(at.translation + Vec3::Y * EYES, quarry + Vec3::Y * EYES)
                }) =>
            {
                if away > AGGRO {
                    beast.roared = false;
                }
                Doing::Standing
            }
            _ if !beast.roared => {
                beast.roared = true;
                if bait.is_none() && away < DEAFENS {
                    figure.stun(DEAFENED);
                }
                Doing::Roaring {
                    left: measure("rage").length.max(0.5),
                }
            }
            _ if away < STRIKE => {
                beast.strikes += 1;
                let length = measure(strike(beast.strikes)).length.max(0.4);
                Doing::Striking {
                    left: length,
                    landed: false,
                    length,
                }
            }
            _ => Doing::Chasing,
        };
        if let (Doing::Striking { landed: false, .. }, Some((bait, ..))) = (beast.doing, bait)
            && let Ok((.., mut harried)) = harried.get_mut(bait)
        {
            harried.warned = Some(at.translation);
        }
        // Chasing, it goes by the built places' navmesh, which knows a deck
        // from the one over it; off it, the way the player's flow field
        // leads, round what stands between; near, or off both, straight at
        // them.
        let heading = match beast.doing {
            Doing::Chasing if away > STRIKE * 2.0 => decks
                .as_ref()
                .and_then(|decks| {
                    let kept = beast.route.as_ref().is_some_and(|(_, then, when)| {
                        then.distance(quarry) < REROUTE_MOVED
                            && (now - when).rem_euclid(3600.0) < REROUTE_EVERY
                    });
                    if !kept {
                        beast.route =
                            (decks.route(at.translation, quarry)).map(|route| (route, quarry, now));
                    }
                    ahead(&mut beast.route.as_mut()?.0, at.translation)
                })
                .or_else(|| {
                    nav.as_ref()
                        .filter(|_| bait.is_none())
                        .and_then(|nav| nav.toward_player(at.translation.xz()))
                })
                .unwrap_or(to),
            Doing::Walking => duty_place.map_or(to, |(p, _)| p.xz() - at.translation.xz()),
            Doing::Standing => duty_place.map_or(to, |(_, yaw)| Vec2::new(yaw.sin(), yaw.cos())),
            _ => to,
        };
        // Facing its way whenever it is not fallen or mid-blow.
        if away > 0.01
            && (matches!(
                beast.doing,
                Doing::Chasing | Doing::Roaring { .. } | Doing::Striking { .. } | Doing::Walking
            ) || (duty_place.is_some() && beast.doing == Doing::Standing))
        {
            let wanted = heading.x.atan2(heading.y);
            let gap = (wanted - beast.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            beast.yaw += gap.clamp(-TURN * dt, TURN * dt);
        }
        // Walks while near, runs to close a gap.
        let behind = duty_place.map_or(0.0, |(p, _)| p.xz().distance(at.translation.xz()));
        let wanted = match beast.doing {
            // Keeping its place: walking, at a run when it has fallen well
            // behind, slowing as it comes to it.
            Doing::Walking if behind > 6.0 => measure("run").speed.max(3.5),
            Doing::Walking => measure("walk").speed.max(1.5).min(behind * 1.5 + 0.3),
            Doing::Chasing if away > 8.0 => measure("run").speed.max(3.5),
            Doing::Chasing => measure("walk").speed.max(1.5),
            _ => 0.0,
        };
        beast.speed += (wanted - beast.speed) * (1.0 - (-6.0 * dt).exp());
        if let Some(Posed(stood, yaw)) = posed {
            (beast.doing, beast.speed, beast.yaw) = (Doing::Standing, 0.0, *yaw);
            if at.translation != *stood {
                at.translation = *stood;
            }
        }
        // Written only when it turns: a touched root has its whole drawn
        // tree carried again.
        let facing = Quat::from_rotation_y(beast.yaw);
        if at.rotation != facing {
            at.rotation = facing;
        }
        // What it plays.
        let (name, looped) = sequence(&beast);
        retag(&kind, &mut beast, name, &mut tags, now);
        let Some((node, measure)) = kind.clip(name) else {
            continue;
        };
        let Some(Ok((mut animation, mut transitions))) = beast.player.map(|p| players.get_mut(p))
        else {
            continue;
        };
        // Far, its VAT is drawn and its skeleton let go of: bevy evaluates a
        // paused clip as it does a playing one.
        let edge = LODS[0] + if beast.far { 1.0 } else { 3.0 };
        beast.far =
            !kind.vats.is_empty() && eye.is_some_and(|eye| eye.distance(at.translation) > edge);
        // One skeleton a frame taken up again: bevy readies all its bones then.
        if !beast.far && beast.playing.is_empty() && std::mem::replace(&mut woken, true) {
            continue;
        }
        if let Some(player) = beast.player {
            match (beast.far, beast.playing.is_empty()) {
                (true, false) => {
                    animation.stop_all();
                    *transitions = AnimationTransitions::new();
                    beast.playing = "";
                    commands.entity(player).try_remove::<AnimationGraphHandle>();
                }
                (false, true) => {
                    commands
                        .entity(player)
                        .try_insert(AnimationGraphHandle(kind.graph.clone()));
                }
                _ => {}
            }
        }
        if beast.far {
            continue;
        }
        if beast.playing != name {
            let fresh = beast.playing.is_empty();
            let playing = transitions.play(&mut animation, node, Duration::from_secs_f32(FADE));
            playing.set_repeat(if looped {
                RepeatAnimation::Forever
            } else {
                RepeatAnimation::Never
            });
            // Where the VAT had it.
            if fresh && !kind.vats.is_empty() && measure.length > 0.0 {
                let (_, speed, began) = untag(beast.vat_tag);
                let since = (now - began).rem_euclid(3600.0) * speed;
                playing.seek_to(match looped {
                    true => since % measure.length,
                    false => since.min(measure.length),
                });
            }
            beast.playing = name;
        }
        // The gait played at the pace it goes, so its feet keep to the ground.
        if let Some(active) = animation.animation_mut(node)
            && measure.speed > 0.1
        {
            active.set_speed(pace(beast.speed, measure.speed));
        }
    }
}

/// How fast a gait is played for a creature going at `speed`.
fn pace(speed: f32, measured: f32) -> f32 {
    (speed / measured).clamp(0.3, 2.0)
}

/// Its VAT parts told what to play: a new sequence from now, or the same
/// at a new speed from the same place in it.
fn retag(kind: &Kind, beast: &mut Beast, name: &str, tags: &mut Query<&mut MeshTag>, now: f32) {
    let Some(vat) = kind.vats.first() else {
        return;
    };
    let Some((index, _)) = vat
        .bake
        .clips
        .get(name)
        .or_else(|| vat.bake.clips.get("idle"))
        .copied()
    else {
        return;
    };
    let speed = match kind.clip(name) {
        Some((_, measure)) if measure.speed > 0.1 => pace(beast.speed, measure.speed),
        _ => 1.0,
    };
    let (clip, was, began) = untag(beast.vat_tag);
    let value = if clip != index {
        tag(index, speed, now).value
    } else if (speed - was).abs() >= 0.1 {
        // As far into the sequence as it was: since * was == since' * speed.
        let since = (now - began).rem_euclid(3600.0);
        tag(index, speed, now - since * was / speed.max(0.1)).value
    } else {
        return;
    };
    beast.vat_tag = value;
    for part in &beast.vat_parts {
        if let Ok(mut tag) = tags.get_mut(*part) {
            tag.value = value;
        }
    }
}

/// `RENTEARTH_HORDE=<n>`: a crowd of `n` drawn from the VAT alone, in rows
/// before the player, each walking, running or standing in place: what a
/// crowd costs, and a look at it.
#[allow(clippy::too_many_arguments)]
fn horde(
    mut commands: Commands,
    time: Res<Time>,
    kind: Option<Res<Kind>>,
    player: Query<&Transform, With<Player>>,
    solids: Solids,
    mut drawing: Drawing,
    mut done: Local<bool>,
    mut settled: Local<f32>,
) {
    static COUNT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let count = *COUNT.get_or_init(|| {
        crate::base::dev::get("RENTEARTH_HORDE")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    });
    let (Some(kind), Ok(at)) = (kind, player.single()) else {
        return;
    };
    *settled += time.delta_secs();
    if *done || count == 0 || *settled < 3.0 {
        return;
    }
    *done = true;
    let side = (count as f32).sqrt().ceil() as usize;
    let gaits = ["walk", "run", "idle"];
    for i in 0..count {
        let (row, column) = (i / side, i % side);
        let place = at.translation.xz()
            + Vec2::new(
                (column as f32 - side as f32 / 2.0) * 3.0,
                -20.0 - row as f32 * 3.0,
            );
        let y = ground(&solids, place, at.translation.y + 2.0);
        let root = commands
            .spawn((
                Transform::from_xyz(place.x, y, place.y),
                Visibility::default(),
            ))
            .id();
        let skin = 1 + (i % 3) as u8;
        // Each its own way into its sequence, so the crowd is not in step.
        let began = time.elapsed_secs_wrapped() - (i as f32 * 0.37) % 3.0;
        vat_parts(
            &mut commands,
            root,
            &kind,
            skin,
            gaits[i % gaits.len()],
            began,
            &mut drawing,
        );
    }
    info!("beast: a horde of {count} drawn from the VAT");
}

/// Each beast goes the way it faces at its speed, slid along whatever is in
/// its way, and stood on what is under it.
fn walk_on(time: Res<Time>, mut beasts: Query<(&Beast, &mut Transform)>, solids: Solids) {
    let dt = time.delta_secs();
    for (beast, mut at) in &mut beasts {
        if beast.speed < 0.01 {
            continue;
        }
        let way = Vec2::new(beast.yaw.sin(), beast.yaw.cos());
        let to = solids.slide(at.translation, way * beast.speed, dt, None);
        let y = ground(&solids, to, at.translation.y + 1.0);
        // A drop of more than a storey is not taken.
        if at.translation.y - y > 3.0 {
            continue;
        }
        at.translation = Vec3::new(to.x, y, to.y);
    }
}

/// The way to the route's next corner, the corners already reached dropped.
fn ahead(route: &mut Vec<Vec3>, at: Vec3) -> Option<Vec2> {
    let reached = route
        .iter()
        .take_while(|p| p.xz().distance(at.xz()) <= 0.5)
        .count();
    route.drain(..reached);
    route.first().map(|p| p.xz() - at.xz())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pack_is_put_under_one_flying_over() {
        assert!(!overhead(12.0, 10.0));
        assert!(!overhead(-30.0, -60.0), "low over Ochre's low ground");
        assert!(overhead(80.0, 10.0));
    }

    fn beast(doing: Doing, speed: f32) -> Beast {
        Beast {
            doing,
            yaw: 0.0,
            speed,
            skin: 1,
            health: 1.0,
            playing: "",
            route: None,
            player: None,
            strikes: 0,
            hits: 0,
            hit_from: 'f',
            roared: true,
            vat_parts: Vec::new(),
            vat_tag: 0,
            far: false,
        }
    }

    #[test]
    fn the_row_gives_a_brute_its_health_and_at_least_one_drop() {
        let (name, vitals) = Vitals::creature(ROW).expect("npcdb has the cyber brute");
        assert_eq!(name, "Cyber Brute");
        assert_eq!(vitals.health.most, 240.0);
        let mut roll = crate::combat::hostile::rolls(11);
        for _ in 0..500 {
            let dropped = crate::combat::hostile::loot(ROW, &mut roll);
            assert!((1..=2).contains(&dropped.len()), "{dropped:?}");
        }
    }

    #[test]
    fn an_area_is_hostile_by_its_tag() {
        let foes = |s: &str| s.split(',').map(str::to_owned).collect::<Vec<_>>();
        assert!(hostile_in(&foes("all"), "wilds"));
        assert!(hostile_in(&foes("cirrus-docks"), "cirrus-docks"));
        assert!(!hostile_in(&foes("cirrus-docks"), "wilds"));
        assert!(!hostile_in(&foes("none"), "wilds"));
    }

    #[test]
    fn a_hit_is_taken_from_where_it_came() {
        // Facing +Z: a shooter ahead, behind, and to either side.
        assert_eq!(hit_from(Vec2::new(0.0, 5.0), 0.0), 'f');
        assert_eq!(hit_from(Vec2::new(0.0, -5.0), 0.0), 'b');
        assert_eq!(hit_from(Vec2::new(5.0, 0.0), 0.0), 'l');
        assert_eq!(hit_from(Vec2::new(-5.0, 0.0), 0.0), 'r');
        assert_eq!(flinch('l', 2), "hit_l");
        assert_eq!(flinch('l', 3), "hit_l_2");
        assert_eq!(strike(5), "attack_6");
        assert_eq!(strike(6), "attack_1");
    }
    #[test]
    fn a_chase_runs_when_fast_and_walks_when_slow() {
        assert_eq!(sequence(&beast(Doing::Chasing, 4.0)).0, "run");
        assert_eq!(sequence(&beast(Doing::Chasing, 1.0)).0, "walk");
        let (death, looped) = sequence(&beast(Doing::Fallen { left: 1.0 }, 0.0));
        assert_eq!((death, looped), ("death_1", false));
    }

    #[test]
    fn the_baked_sequences_are_all_there() {
        let path = crate::assets_dir().join(format!("{}/creature.json", dir()));
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let baked: Baked = serde_json::from_str(&text).unwrap();
        for name in [
            "idle", "walk", "run", "rage", "hit_f", "death_1", "attack_1", "attack_4",
        ] {
            assert!(baked.sequences.contains_key(name), "{name}");
        }
        assert!(baked.sequences["run"].speed > baked.sequences["walk"].speed);
    }

    #[test]
    fn a_kept_route_does_not_turn_back_to_a_corner_passed() {
        let mut route = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 5.0)];
        assert_eq!(ahead(&mut route, Vec3::ZERO), Some(Vec2::new(2.0, 0.0)));
        assert_eq!(
            ahead(&mut route, Vec3::new(1.8, 0.0, 0.2)).map(|d| d.y > 0.0),
            Some(true)
        );
        let past = ahead(&mut route, Vec3::new(2.0, 0.0, 1.0)).unwrap();
        assert!(past.y > 0.0 && past.x.abs() < 1e-6);
        assert_eq!(route.len(), 1);
    }
}
