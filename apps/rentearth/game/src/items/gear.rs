//! What a figure wears, piece by piece: a slot each (head, torso, back, hands,
//! legs, feet, weapon), each piece from an outfit, so a helmet from one goes
//! with boots from another, and a piece comes off or is changed alone. A pack
//! is put down while its wearer sits.
//!
//! An outfit is baked for each character by `bake/outfit.sh`: one file a
//! slot under `models/<character>/gear/<outfit>/`, and beside them
//! `<outfit>.json`, which names each piece's file, the body's bones it
//! covers and how many levels of detail it has. Its maps are shared by every
//! character and piece (`gear/textures`, named by their contents), so a
//! piece worn by a second character costs its points and no more maps.
//!
//! A piece is its own scene under the figure's model, its skins moved onto
//! the body's joints by name: the body plays it at no cost a frame. It is
//! drawn at one of its levels of detail by the distance from the eye ([`Lod`]),
//! shown and hidden rather than a `VisibilityRange`, which left the sun's
//! shadow without it.
//!
//! The body under it is drawn without what is covered: a figure's body mesh
//! is the bare one with every triangle wholly on covered bones left out,
//! made once for each set of bones covered and shared by all who wear the
//! same. A helmet hides the hair.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::gltf::GltfMeshName;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use crate::actors::model::{Covered, Joints, Worn};

pub struct GearPlugin;

impl Plugin for GearPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Manifests>()
            .init_resource::<Cuts>()
            .init_resource::<Unmipped>()
            .add_systems(
                Update,
                (dress, cover, clothed, mipmap, put_down, set_down, detail).chain(),
            );
    }
}

/// Where on the body a piece is worn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Head,
    Torso,
    Back,
    Hands,
    Legs,
    Feet,
    Weapon,
}

impl Slot {
    pub const ALL: [Slot; 7] = [
        Slot::Head,
        Slot::Torso,
        Slot::Back,
        Slot::Hands,
        Slot::Legs,
        Slot::Feet,
        Slot::Weapon,
    ];

    /// Its name in an outfit's manifest.
    pub fn name(self) -> &'static str {
        match self {
            Slot::Head => "head",
            Slot::Torso => "torso",
            Slot::Back => "back",
            Slot::Hands => "hands",
            Slot::Legs => "legs",
            Slot::Feet => "feet",
            Slot::Weapon => "weapon",
        }
    }

    pub fn named(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|slot| slot.name() == name)
    }
}

/// On a figure: the outfit each of its slots is worn from. A slot not named
/// is bare; one an outfit has no piece for stays bare.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Wears(pub BTreeMap<Slot, String>);

impl Wears {
    /// Every slot from one outfit.
    pub fn outfit(name: &str) -> Self {
        Self(
            Slot::ALL
                .into_iter()
                .map(|slot| (slot, name.to_owned()))
                .collect(),
        )
    }

    /// As [`Wears::parse`] reads it.
    pub fn said(&self) -> String {
        let worn: Vec<String> = self
            .0
            .iter()
            .map(|(slot, outfit)| format!("{}={outfit}", slot.name()))
            .collect();
        worn.join(",")
    }

    /// Read as `RENTEARTH_OUTFIT` takes it: an outfit's name for all of it,
    /// or `slot=outfit` pairs, comma separated, for pieces of several
    /// (`soldier_v1,head=0` is the soldier bareheaded); `0` or empty for none.
    pub fn parse(text: &str) -> Self {
        let mut wears = Self::default();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some((slot, outfit)) => {
                    let Some(slot) = Slot::named(slot.trim()) else {
                        warn!("gear: no slot {slot}");
                        continue;
                    };
                    match outfit.trim() {
                        "" | "0" => wears.0.remove(&slot),
                        outfit => wears.0.insert(slot, outfit.to_owned()),
                    };
                }
                None if part == "0" => wears.0.clear(),
                None => wears.0.extend(Wears::outfit(part).0),
            }
        }
        wears
    }
}

/// An outfit as baked for a character: its pieces by slot.
#[derive(serde::Deserialize, Debug, Default)]
struct Manifest {
    #[serde(default)]
    pieces: HashMap<String, Piece>,
}

#[derive(serde::Deserialize, Debug, Clone)]
struct Piece {
    /// Under the character's `gear` folder.
    file: String,
    #[serde(default)]
    covers: Vec<String>,
    #[serde(default)]
    hides_hair: bool,
    #[serde(default = "one")]
    lods: usize,
}

fn one() -> usize {
    1
}

/// Each character's outfits as read, by (character, outfit); None for one
/// it has not been baked for.
#[derive(Resource, Default)]
struct Manifests(HashMap<String, HashMap<String, Option<Manifest>>>);

fn gear_dir(cast: &str) -> String {
    format!("models/{cast}/gear")
}

/// The manifest of an outfit as baked for a character, on disk, which the
/// weapon's holds are read from.
pub fn manifest_path(cast: &str, outfit: &str) -> std::path::PathBuf {
    crate::assets_dir().join(format!("{}/{outfit}.json", gear_dir(cast)))
}

impl Manifests {
    /// Read once, the first time it is asked for.
    fn load(&mut self, cast: &str, outfit: &str) {
        if self.0.get(cast).is_some_and(|of| of.contains_key(outfit)) {
            return;
        }
        let path = manifest_path(cast, outfit);
        let read = crate::base::kept::read(&path);
        if read.is_none() {
            warn!(
                "gear: no {}; `bake/outfit.sh {outfit} {cast}` makes it",
                path.display()
            );
        }
        let of = self.0.entry(cast.to_owned()).or_default();
        of.insert(outfit.to_owned(), read);
    }

    fn get(&self, cast: &str, outfit: &str) -> Option<&Manifest> {
        self.0.get(cast)?.get(outfit)?.as_ref()
    }
}

/// On a figure: the pieces it has on, each slot's outfit and the scene drawn
/// for it, and the body's bones they cover.
#[derive(Component, Default)]
pub struct Dressed {
    on: BTreeMap<Slot, (String, Entity)>,
    covers: BTreeSet<String>,
    hides_hair: bool,
    /// What the body and hair were last drawn for: they are drawn again
    /// when that changes.
    drawn: Option<(BTreeSet<String>, bool)>,
}

/// On a figure once every piece it wears is in and its body is drawn for
/// them, until what it wears changes.
#[derive(Component)]
pub struct Clothed;

/// On a piece's scene once it is in and hung on the body.
#[derive(Component)]
struct Fitted;

/// On a piece's scene: the figure wearing it, its slot, and the manifest it
/// came from, where a weapon's holds are.
#[derive(Component)]
pub struct WornPiece {
    pub figure: Entity,
    pub slot: Slot,
    pub outfit: String,
    pub manifest: std::path::PathBuf,
    /// Its glTF, under the assets.
    pub path: String,
    lods: usize,
}

/// Each figure's pieces put on and taken off to match what it wears, once
/// its model is in.
fn dress(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut manifests: ResMut<Manifests>,
    mut figures: Query<(Entity, &Worn, &Wears, Option<&mut Dressed>)>,
    ready: Query<Ref<Joints>>,
    scenes: Query<(), With<WornPiece>>,
) {
    for (figure, worn, wears, mut dressed) in &mut figures {
        let Ok(joints) = ready.get(worn.model) else {
            continue;
        };
        // A model made anew has other joints: what hung on the old ones is
        // taken off, and put on these below.
        if let (true, Some(dressed)) = (joints.is_changed(), dressed.as_mut()) {
            for (_, scene) in std::mem::take(&mut dressed.on).into_values() {
                commands.entity(scene).try_despawn();
            }
            dressed.drawn = None;
            commands
                .entity(figure)
                .remove::<(Clothed, crate::actors::model::Weapon)>();
        }
        for outfit in wears.0.values() {
            manifests.load(&worn.cast, outfit);
        }
        let manifests = &*manifests;
        let wants = || {
            (wears.0.iter()).filter_map(|(&slot, outfit)| {
                let piece = manifests.get(&worn.cast, outfit)?.pieces.get(slot.name())?;
                Some((slot, (outfit.as_str(), piece)))
            })
        };
        // Worn as it is and every piece still there: left untouched, as most
        // figures are on most frames.
        let still_on = |dressed: &Dressed| {
            dressed.on.len() == wants().count()
                && wants().all(|(slot, (outfit, _))| {
                    (dressed.on.get(&slot))
                        .is_some_and(|(o, scene)| o == outfit && scenes.contains(*scene))
                })
        };
        if dressed.as_deref().is_some_and(still_on) {
            continue;
        }
        let is_new = dressed.is_none();
        let mut fresh = Dressed::default();
        let dressed = match dressed {
            Some(dressed) => dressed.into_inner(),
            None => &mut fresh,
        };
        // What went with a model since unmade is not on.
        dressed.on.retain(|_, (_, scene)| scenes.contains(*scene));
        if still_on(dressed) {
            if is_new {
                commands.entity(figure).insert(fresh);
            }
            continue;
        }
        let wanted: BTreeMap<Slot, (&str, &Piece)> = wants().collect();
        commands.entity(figure).remove::<Clothed>();
        // Off: what is no longer worn, or worn from another outfit.
        let gone: Vec<Slot> = dressed
            .on
            .iter()
            .filter(|(slot, (outfit, _))| wanted.get(slot).is_none_or(|(o, _)| o != outfit))
            .map(|(slot, _)| *slot)
            .collect();
        for slot in gone {
            if let Some((_, scene)) = dressed.on.remove(&slot) {
                commands.entity(scene).try_despawn();
            }
            if slot == Slot::Weapon {
                commands
                    .entity(figure)
                    .remove::<crate::actors::model::Weapon>();
            }
        }
        // On: what is newly worn.
        for (slot, (outfit, piece)) in &wanted {
            if dressed.on.contains_key(slot) {
                continue;
            }
            let path = format!("{}/{}", gear_dir(&worn.cast), piece.file);
            if !crate::assets_dir().join(&path).is_file() {
                warn!("gear: no {path}");
                continue;
            }
            let mut scene = commands.spawn((
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(path.clone()))),
                Transform::default(),
                ChildOf(worn.model),
                WornPiece {
                    figure,
                    slot: *slot,
                    outfit: outfit.to_string(),
                    manifest: manifest_path(&worn.cast, outfit),
                    path: path.clone(),
                    lods: piece.lods,
                },
            ));
            scene.observe(fit);
            if *slot == Slot::Weapon {
                scene.observe(crate::actors::model::arm);
            }
            dressed.on.insert(*slot, (outfit.to_string(), scene.id()));
        }
        dressed.covers = wanted
            .values()
            .flat_map(|(_, piece)| piece.covers.iter().cloned())
            .collect();
        dressed.hides_hair = wanted.values().any(|(_, piece)| piece.hides_hair);
        // The body and hair drawn again for it.
        dressed.drawn = None;
        if is_new {
            commands.entity(figure).insert(fresh);
        }
    }
}

/// What a seated figure puts down, the pack and the weapon: the name of its
/// still copy, its foot and middle as it is worn (it is stood on that), and
/// the primitives of its finest mesh.
struct Put {
    slot: Slot,
    name: &'static str,
    foot: Vec3,
    parts: usize,
}

const PUT: [Put; 2] = [
    Put {
        slot: Slot::Back,
        name: SET_DOWN,
        foot: PACK_FOOT,
        parts: 3,
    },
    Put {
        slot: Slot::Weapon,
        name: RIFLE_DOWN,
        foot: RIFLE_FOOT,
        parts: 1,
    },
];

/// Metres over where a piece is set down nothing may stand for it to be
/// set there.
const CLEAR_OVER: f32 = 1.2;
/// Radians a rifle stood beside a chair leans in toward it.
const LEAN: f32 = 0.12;

fn put_of(slot: Slot) -> Option<&'static Put> {
    PUT.iter().find(|p| p.slot == slot)
}

/// A pack or a slung weapon is not drawn while its wearer sits: each went
/// through the chair. Nor is a rifle laid on a table.
fn put_down(
    mut commands: Commands,
    packs: Query<(Entity, &WornPiece, Option<&Visibility>)>,
    figures: Query<(
        &crate::actors::figure::Figure,
        Has<crate::items::tabletop::RifleLaid>,
    )>,
) {
    for (scene, piece, seen) in &packs {
        if put_of(piece.slot).is_none() {
            continue;
        }
        let seated = figures
            .get(piece.figure)
            .is_ok_and(|(f, laid)| f.seated || (laid && piece.slot == Slot::Weapon));
        let wanted = match seated {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        };
        if seen != Some(&wanted) {
            commands.entity(scene).insert(wanted);
        }
    }
}

pub(crate) const PACK_FOOT: Vec3 = Vec3::new(0.01, 1.07, -0.205);
/// The rifle slung on the back is upright, 1.2 m from its butt up.
pub(crate) const RIFLE_FOOT: Vec3 = Vec3::new(0.155, 0.718, -0.226);
pub(crate) const SET_DOWN: &str = "pack set down";
pub(crate) const RIFLE_DOWN: &str = "rifle set down";

/// On a piece set down beside a chair, for the figure sat in it.
#[derive(Component)]
struct SetDown(Entity, Slot);

/// A pack's still meshes, made once for each glTF: its finest mesh's
/// parts as loaded, then copied without their joints, which drawn without
/// a skeleton the renderer refused.
#[derive(Default)]
pub(crate) struct StillPacks {
    loading: HashMap<String, Vec<Handle<Mesh>>>,
    still: HashMap<String, Vec<Handle<Mesh>>>,
}

impl StillPacks {
    /// The still parts of the piece at `path`, once they are made.
    pub(crate) fn get(
        &mut self,
        path: &str,
        parts: usize,
        assets: &AssetServer,
        meshes: &mut Assets<Mesh>,
    ) -> Option<Vec<Handle<Mesh>>> {
        if let Some(done) = self.still.get(path) {
            return Some(done.clone());
        }
        let loading = self.loading.entry(path.to_string()).or_insert_with(|| {
            (0..parts)
                .map(|part| {
                    assets.load(
                        GltfAssetLabel::Primitive {
                            mesh: 0,
                            primitive: part,
                        }
                        .from_asset(path.to_string()),
                    )
                })
                .collect()
        });
        let loaded: Option<Vec<Mesh>> = loading.iter().map(|h| meshes.get(h).cloned()).collect();
        let still: Vec<Handle<Mesh>> = loaded?
            .into_iter()
            .map(|mut mesh| {
                mesh.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
                mesh.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
                meshes.add(mesh)
            })
            .collect();
        self.loading.remove(path);
        self.still.insert(path.to_string(), still.clone());
        Some(still)
    }
}

/// A seated figure's pack and rifle are set down where their chair has them,
/// by the side they got in on, upright: still copies of what they wear,
/// stood on their feet. Up again, they are taken back up.
#[allow(clippy::too_many_arguments)]
fn set_down(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    packs: Query<&WornPiece>,
    (chairs, spatial): (
        Query<(&crate::places::scene::pieces::Placed, &GlobalTransform)>,
        Option<avian3d::prelude::SpatialQuery>,
    ),
    figures: Query<(
        &crate::actors::figure::Figure,
        Option<&crate::craft::seat::Sitting>,
    )>,
    down: Query<(Entity, &SetDown, &ChildOf)>,
    mut made: Local<StillPacks>,
) {
    for (prop, of, on) in &down {
        let still = figures
            .get(of.0)
            .is_ok_and(|(f, s)| f.seated && s.is_some_and(|s| s.chair == on.parent()));
        if !still {
            commands.entity(prop).despawn();
        }
    }
    for piece in &packs {
        let Some(put) = put_of(piece.slot) else {
            continue;
        };
        let Ok((figure, Some(seat))) = figures.get(piece.figure) else {
            continue;
        };
        let already = down
            .iter()
            .any(|(_, of, _)| of.0 == piece.figure && of.1 == piece.slot);
        if !figure.seated || already {
            continue;
        }
        let Some(parts) = made.get(&piece.path, put.parts, &assets, &mut meshes) else {
            continue;
        };
        let Some((chair, seen)) = chairs
            .get(seat.chair)
            .ok()
            .and_then(|(placed, seen)| Some((crate::craft::seat::chair_of(placed)?, seen)))
        else {
            continue;
        };
        // The side its chair has it on, or the other where that is not open
        // floor: a stool swivelled to its table had the pack under it.
        let open = |side: f32| {
            let spot = match piece.slot {
                Slot::Weapon => chair.rifle,
                _ => chair.pack,
            } * Vec3::new(side, 1.0, 1.0);
            let foot = seen.transform_point(seat.swivel * spot);
            spatial.as_ref().is_none_or(|spatial| {
                spatial
                    .cast_ray(
                        foot + Vec3::Y * CLEAR_OVER,
                        Dir3::NEG_Y,
                        CLEAR_OVER + 0.2,
                        true,
                        &avian3d::prelude::SpatialQueryFilter::from_mask(
                            crate::places::solid::Layer::Prop,
                        ),
                    )
                    .is_none_or(|hit| hit.distance > CLEAR_OVER - 0.1)
            })
        };
        let sided = [seat.side, -seat.side]
            .into_iter()
            .find(|side| open(*side))
            .unwrap_or(seat.side);
        let side = Vec3::new(sided, 1.0, 1.0);
        let (spot, stood) = match piece.slot {
            Slot::Weapon => {
                let spot = chair.rifle * side;
                (spot, Quat::from_rotation_z(LEAN * spot.x.signum()))
            }
            _ => (
                chair.pack * side,
                Quat::from_rotation_y(sided * chair.pack_turn),
            ),
        };
        let at = Transform::from_rotation(seat.swivel)
            * Transform::from_translation(spot)
            * Transform::from_rotation(stood)
            * Transform::from_translation(-put.foot);
        let prop = commands
            .spawn((
                Name::new(put.name),
                SetDown(piece.figure, piece.slot),
                at,
                Visibility::default(),
                ChildOf(seat.chair),
            ))
            .id();
        for (part, mesh) in parts.into_iter().enumerate() {
            commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d::<StandardMaterial>(
                    assets.load(format!("{}#Material{part}/std", piece.path)),
                ),
                Transform::default(),
                ChildOf(prop),
            ));
        }
    }
}

/// Metres from the eye each level of a piece's detail is drawn to, finest
/// first; the last is drawn beyond.
const GEAR_LODS: [f32; 2] = [12.0, 40.0];

/// The range a piece's `level` of `levels` is drawn over.
fn lod_range(level: usize, levels: usize) -> Option<Lod> {
    if levels <= 1 {
        return None;
    }
    let start = match level {
        0 => 0.0,
        n => GEAR_LODS.get(n - 1).copied().unwrap_or(f32::MAX),
    };
    let end = match level + 1 < levels {
        true => GEAR_LODS.get(level).copied().unwrap_or(f32::MAX),
        false => f32::MAX,
    };
    Some(Lod(start..end))
}

/// On a level of a piece's detail: the distances from the eye it is drawn over.
#[derive(Component, Clone, Debug, PartialEq)]
struct Lod(std::ops::Range<f32>);

fn detail(
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    mut levels: Query<(&Lod, &GlobalTransform, &mut Visibility), Without<Covered>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for (lod, at, mut visibility) in &mut levels {
        let shown = match lod
            .0
            .contains(&at.translation().distance(eye.translation()))
        {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        };
        visibility.set_if_neq(shown);
    }
}

/// A level of detail by a mesh's name, `<slot><n>.lod<level>`.
pub(crate) fn level_of(mesh: &str) -> Option<usize> {
    mesh.rsplit_once(".lod")?.1.parse().ok()
}

/// A piece's skins moved onto the body's own joints, by name: it came with a
/// copy of the skeleton at rest, which nothing plays, and bound to the
/// body's it goes wherever the body does. Each of its levels of detail is
/// given its range, and its maps their mips.
#[allow(clippy::too_many_arguments)]
fn fit(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    pieces: Query<(&WornPiece, &ChildOf)>,
    children: Query<&Children>,
    joints: Query<&Joints>,
    names: Query<&Name>,
    mut skins: Query<&mut SkinnedMesh>,
    meshes: Query<&GltfMeshName>,
    materials: Query<&MeshMaterial3d<StandardMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut unmipped: ResMut<Unmipped>,
) {
    let Ok((piece, of)) = pieces.get(ready.entity) else {
        return;
    };
    let Ok(Joints(body)) = joints.get(of.parent()) else {
        return;
    };
    commands.entity(ready.entity).try_insert(Fitted);
    let mut hung = 0;
    for part in children.iter_descendants(ready.entity) {
        if let Ok(mut skin) = skins.get_mut(part) {
            for joint in &mut skin.joints {
                if let Some(on) = names.get(*joint).ok().and_then(|n| body.get(n.as_str())) {
                    *joint = *on;
                    hung += 1;
                }
            }
        }
        if let Some(range) = meshes
            .get(part)
            .ok()
            .and_then(|mesh| level_of(&mesh.0))
            .and_then(|level| lod_range(level, piece.lods))
        {
            commands.entity(part).try_insert(range);
        }
        if let Ok(material) = materials.get(part) {
            if standard.get(&material.0).is_some_and(blended)
                && let Some(mut cut) = standard.get_mut(&material.0)
            {
                cut_out(&mut cut);
            }
            unmipped.0.push(material.0.clone());
        }
    }
    info!(
        "gear: {} hung on {hung} of the body's joints",
        piece.slot.name()
    );
}

/// Where an outfit's opacity map cuts a piece, as `bake/outfit_to_glb.py`
/// sets it; the exporter writes such a material blended.
const CUT: f32 = 0.5;

fn blended(material: &StandardMaterial) -> bool {
    material.alpha_mode == AlphaMode::Blend
}

/// A blended piece drawn cut out: blended, it wrote no depth, and its far
/// side drew over its near one where the pack's top showed sky through.
fn cut_out(material: &mut StandardMaterial) {
    if blended(material) {
        material.alpha_mode = AlphaMode::Mask(CUT);
    }
}

/// The body's triangles on covered bones left out, made once for each set of
/// bones and shared, by (bare mesh, bones covered).
#[derive(Resource, Default)]
struct Cuts(HashMap<(AssetId<Mesh>, Vec<String>), Handle<Mesh>>);

/// On a body part: the mesh it had before any was left out.
#[derive(Component)]
struct Bare(Handle<Mesh>);

/// Each figure's body drawn without what its pieces cover, and its hair
/// hidden under a helmet, when what it wears changes.
#[allow(clippy::too_many_arguments)]
fn cover(
    mut commands: Commands,
    mut figures: Query<(&Worn, &mut Dressed)>,
    children: Query<&Children>,
    parts: Query<(&GltfMeshName, Option<&Bare>, &Mesh3d, Option<&SkinnedMesh>)>,
    names: Query<&Name>,
    pieces: Query<(), With<WornPiece>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cuts: ResMut<Cuts>,
) {
    for (worn, mut dressed) in &mut figures {
        let drawn = (dressed.drawn.as_ref())
            .is_some_and(|(covers, hair)| *covers == dressed.covers && *hair == dressed.hides_hair);
        if drawn {
            continue;
        }
        let want = (dressed.covers.clone(), dressed.hides_hair);
        let covered: Vec<String> = want.0.iter().cloned().collect();
        let mut done = true;
        let mut stack = vec![worn.model];
        while let Some(at) = stack.pop() {
            for child in children.get(at).into_iter().flatten() {
                // A piece's own parts are not the body's.
                if !pieces.contains(*child) {
                    stack.push(*child);
                }
            }
            let Ok((name, bare, mesh, skin)) = parts.get(at) else {
                continue;
            };
            if name.0.starts_with("Hair_") {
                match want.1 {
                    true => {
                        commands
                            .entity(at)
                            .try_insert((Covered, Visibility::Hidden));
                    }
                    false => {
                        commands
                            .entity(at)
                            .try_remove::<Covered>()
                            .try_insert(Visibility::Inherited);
                    }
                }
                continue;
            }
            if !name.0.contains("BodyMesh") {
                continue;
            }
            let bare = bare.map_or_else(|| mesh.0.clone(), |b| b.0.clone());
            let Some(skin) = skin else {
                continue;
            };
            let drawn = match covered.is_empty() {
                true => Some(bare.clone()),
                false => {
                    let key = (bare.id(), covered.clone());
                    match cuts.0.get(&key) {
                        Some(cut) => Some(cut.clone()),
                        None => {
                            let bones: Vec<bool> = skin
                                .joints
                                .iter()
                                .map(|joint| {
                                    names.get(*joint).is_ok_and(|n| want.0.contains(n.as_str()))
                                })
                                .collect();
                            let cut = meshes
                                .get(&bare)
                                .and_then(|mesh| without(mesh, &bones))
                                .map(|mesh| meshes.add(mesh));
                            if let Some(cut) = &cut {
                                cuts.0.insert(key, cut.clone());
                            }
                            cut
                        }
                    }
                }
            };
            match drawn {
                Some(drawn) => {
                    commands.entity(at).try_insert((Mesh3d(drawn), Bare(bare)));
                }
                None => done = false,
            }
        }
        if done {
            dressed.drawn = Some(want);
        }
    }
}

fn clothed(
    mut commands: Commands,
    figures: Query<(Entity, &Dressed), Without<Clothed>>,
    fitted: Query<(), With<Fitted>>,
) {
    for (figure, dressed) in &figures {
        let all_in = dressed
            .on
            .values()
            .all(|(_, scene)| fitted.contains(*scene));
        if all_in && dressed.drawn.is_some() {
            commands.entity(figure).insert(Clothed);
        }
    }
}

/// A skinned mesh with every triangle whose corners all hang most on a
/// covered joint (`covered[joint index]`) left out; None if it is not yet a
/// skinned, indexed mesh.
fn without(mesh: &Mesh, covered: &[bool]) -> Option<Mesh> {
    let (
        Some(VertexAttributeValues::Uint16x4(joints)),
        Some(VertexAttributeValues::Float32x4(weights)),
        Some(indices),
    ) = (
        mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX),
        mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT),
        mesh.indices(),
    )
    else {
        return None;
    };
    let hidden: Vec<bool> = joints
        .iter()
        .zip(weights)
        .map(|(joint, weight)| {
            let most = (0..4)
                .max_by(|a, b| weight[*a].total_cmp(&weight[*b]))
                .unwrap_or(0);
            covered.get(joint[most] as usize).copied().unwrap_or(false)
        })
        .collect();
    let all: Vec<u32> = indices.iter().map(|i| i as u32).collect();
    let kept: Vec<u32> = all
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| !tri.iter().all(|i| hidden[*i as usize]))
        .flatten()
        .copied()
        .collect();
    let mut cut = mesh.clone();
    cut.insert_indices(Indices::U32(kept));
    Some(cut)
}

/// The pieces' materials waiting for their maps to be in, to be given their
/// mips: a piece's maps are files of their own, and come in after it.
#[derive(Resource, Default)]
pub(crate) struct Unmipped(pub(crate) Vec<Handle<StandardMaterial>>);

fn mipmap(
    mut unmipped: ResMut<Unmipped>,
    materials: Res<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
    mut done: Local<bevy::platform::collections::HashSet<AssetId<Image>>>,
) {
    unmipped.0.retain(|handle| {
        let Some(material) = materials.get(handle) else {
            return true;
        };
        let textures: Vec<&Handle<Image>> = [
            &material.base_color_texture,
            &material.normal_map_texture,
            &material.metallic_roughness_texture,
            &material.occlusion_texture,
        ]
        .into_iter()
        .flatten()
        .collect();
        if textures
            .iter()
            .any(|t| !assets.is_loaded_with_dependencies(t.id()) && images.get(*t).is_none())
        {
            return true;
        }
        for texture in textures {
            if done.insert(texture.id())
                && let Some(mut image) = images.get_mut(texture)
            {
                crate::actors::model::mipmapped(&mut image);
            }
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outfit_is_worn_whole_or_by_the_piece() {
        let whole = Wears::parse("soldier_v1");
        assert_eq!(whole.0.len(), Slot::ALL.len());
        let bareheaded = Wears::parse("soldier_v1,head=0");
        assert!(!bareheaded.0.contains_key(&Slot::Head));
        assert_eq!(bareheaded.0[&Slot::Feet], "soldier_v1");
        let mixed = Wears::parse("soldier_v1,head=pilot_v2");
        assert_eq!(mixed.0[&Slot::Head], "pilot_v2");
        assert!(Wears::parse("0").0.is_empty());
        assert!(Wears::parse("").0.is_empty());
    }

    #[test]
    fn a_blended_piece_is_cut_out_and_a_solid_one_left_be() {
        let mut glass = StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..default()
        };
        cut_out(&mut glass);
        assert_eq!(glass.alpha_mode, AlphaMode::Mask(CUT));
        let mut cloth = StandardMaterial::default();
        cut_out(&mut cloth);
        assert_eq!(cloth.alpha_mode, AlphaMode::Opaque);
    }

    #[test]
    fn each_level_is_drawn_over_its_own_distance() {
        assert!(lod_range(0, 1).is_none());
        let near = lod_range(0, 3).unwrap();
        let mid = lod_range(1, 3).unwrap();
        let far = lod_range(2, 3).unwrap();
        assert_eq!(near.0.end, mid.0.start);
        assert_eq!(mid.0.end, far.0.start);
        assert_eq!(far.0.end, f32::MAX);
        assert_eq!(level_of("torso0.lod2"), Some(2));
        assert_eq!(level_of("item_sniper"), None);
    }

    #[test]
    fn a_triangle_is_left_out_only_when_all_of_it_is_covered() {
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4]);
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(vec![
                [0, 0, 0, 0],
                [0, 0, 0, 0],
                [1, 0, 0, 0],
                [0, 1, 0, 0],
            ]),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_WEIGHT,
            vec![
                [1.0f32, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.2, 0.8, 0.0, 0.0],
            ],
        );
        mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 1, 3]));
        // Joint 0 covered: the first triangle's third corner is on joint 1,
        // the second's hangs most on joint 1 too: both stay.
        let cut = without(&mesh, &[true, false]).unwrap();
        assert_eq!(cut.indices().unwrap().len(), 6);
        // Both covered: both go.
        let cut = without(&mesh, &[true, true]).unwrap();
        assert_eq!(cut.indices().unwrap().len(), 0);
    }
}
