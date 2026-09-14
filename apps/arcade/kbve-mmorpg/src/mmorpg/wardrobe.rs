//! Dressing a character out of the pack's modular pieces.
//!
//! An outfit is not one model. It is a bare body plus a handful of separate
//! glTF files -- arms, torso, legs, feet, a helmet -- and each of those ships
//! with its own complete copy of the 65-joint skeleton and its own
//! `SkinnedMesh` pointing at it. Spawned as-is, a piece stands in its bind pose
//! next to a character that is walking away from it.
//!
//! The fix is smaller than it sounds, because every file in the pack lists the
//! same 65 joints under the same names *in the same order* -- checked across
//! all 77 models, not assumed. So a piece's skin can simply be handed the
//! body's joint entities: bevy builds each joint matrix as
//! `joint.global_transform * inverse_bindpose`, so a mesh follows whichever
//! entities its skin names, wherever it sits in the hierarchy. Its own
//! transform is not read at all -- the shader replaces the model matrix with
//! the skin matrix -- which is why a piece needs no attachment point and no
//! per-frame work once it is bound.
//!
//! The piece's own skeleton is then despawned. Nothing drives it, and at 65
//! entities per piece it is the difference between a crowd and a slideshow.
//!
//! **No Blender step.** Merging the pieces into one mesh offline would save
//! draw calls and cost the wardrobe: every combination would have to be baked
//! in advance. Rebinding keeps the pieces separate, which is what lets a
//! character change one of them.
//!
//! A dressed character wears an `OnlyHead` body rather than a `FullBody` one.
//! The outfits cover the body completely, so the full mesh would only be there
//! to poke through them.

use bevy::gltf::GltfAssetLabel;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;

use super::character::{
    Cadence, Character, CharacterAnimator, CharacterModel, Dressed, LowerBody, MODEL_DROP,
    MODEL_FACING,
};
use super::foot_ik::FootGoal;
use super::pose::Inertia;

/// Where the pack's models sit, so the tables below can name a piece rather
/// than spell a path eleven times.
const MODELS: &str = "characters/quaternius_ubc/models/";

/// The pack's name for the top of the joint tree, which is the subtree a bound
/// piece no longer needs. It is a sibling of the mesh nodes rather than their
/// parent, so dropping it leaves the mesh alone.
const JOINT_ROOT: &str = "root";

/// The full asset path of a model named the way the tables below name one.
pub fn path(name: &str) -> String {
    format!("{MODELS}{name}.glb")
}

/// A body and everything worn over it.
pub struct Outfit {
    pub name: &'static str,
    pub body: &'static str,
    pub pieces: &'static [&'static str],
}

/// What a character can be dressed as.
///
/// Pieces within a set are not all compatible with one another: the two
/// pauldron shapes are alternatives, as are the armoured and cloth torsos, so
/// the knight appears twice rather than wearing both. Hair is left off wherever
/// a helmet covers it.
pub const OUTFITS: &[Outfit] = &[
    Outfit {
        name: "knight",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Knight_Arms",
            "outfits/Male_Knight_Body_Armor",
            "outfits/Male_Knight_Legs_Armor",
            "outfits/Male_Knight_Feet_Armor",
            "outfits/Male_Knight_Head_Armet",
            "outfits/Male_Knight_Acc_Pauldron_Round",
            "outfits/Male_Knight_Acc_Scarf",
        ],
    },
    Outfit {
        name: "knight_horned",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Knight_Arms",
            "outfits/Male_Knight_Body_Cloth",
            "outfits/Male_Knight_Legs_Armor",
            "outfits/Male_Knight_Feet_Armor",
            "outfits/Male_Knight_Head_Horns",
            "outfits/Male_Knight_Acc_Pauldron_Spike",
        ],
    },
    Outfit {
        name: "noble",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Noble_Arms",
            "outfits/Male_Noble_Body",
            "outfits/Male_Noble_Legs",
            "outfits/Male_Noble_Feet",
            "outfits/Male_Noble_Acc_Gorget",
            "outfits/Male_Noble_Acc_Pauldron_Lion",
            "hair/Hair_SimpleParted",
        ],
    },
    Outfit {
        name: "peasant",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Peasant_Arms",
            "outfits/Male_Peasant_Body",
            "outfits/Male_Peasant_Legs",
            "outfits/Male_Peasant_Feet",
            "hair/Hair_SimpleParted",
            "hair/Hair_Beard",
        ],
    },
    Outfit {
        name: "ranger",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Ranger_Arms",
            "outfits/Male_Ranger_Body",
            "outfits/Male_Ranger_Legs",
            "outfits/Male_Ranger_Feet_Boots",
            "outfits/Male_Ranger_Head_Hood",
            "outfits/Male_Ranger_Acc_Pauldron",
        ],
    },
    Outfit {
        name: "wizard",
        body: "Regular_Male_OnlyHead",
        pieces: &[
            "outfits/Male_Wizard_Arms",
            "outfits/Male_Wizard_Body",
            "outfits/Male_Wizard_Legs",
            "outfits/Male_Wizard_Feet",
            "hair/Hair_Long",
            "hair/Hair_Beard",
        ],
    },
    Outfit {
        name: "knight_f",
        body: "Regular_Female_OnlyHead",
        pieces: &[
            "outfits/Female_Knight_Arms",
            "outfits/Female_Knight_Body_Armor",
            "outfits/Female_Knight_Legs",
            "outfits/Female_Knight_Feet",
            "outfits/Female_Knight_Head_Armet",
            "outfits/Female_Knight_Acc_Pauldrons_Round",
            "outfits/Female_Knight_Acc_Scarf",
        ],
    },
    Outfit {
        name: "noble_f",
        body: "Regular_Female_OnlyHead",
        pieces: &[
            "outfits/Female_Noble_Arms",
            "outfits/Female_Noble_Body",
            "outfits/Female_Noble_Legs",
            "outfits/Female_Noble_Feet",
            "outfits/Female_Noble_Acc_Gorget",
            "outfits/Female_Noble_Head_Crown",
            "hair/Hair_Bob",
        ],
    },
    Outfit {
        name: "peasant_f",
        body: "Regular_Female_OnlyHead",
        pieces: &[
            "outfits/Female_Peasant_Arms",
            "outfits/Female_Peasant_Body",
            "outfits/Female_Peasant_Legs",
            "outfits/Female_Peasant_Feet",
            "hair/Hair_Ponytail",
        ],
    },
    Outfit {
        name: "ranger_f",
        body: "Regular_Female_OnlyHead",
        pieces: &[
            "outfits/Female_Ranger_Arms",
            "outfits/Female_Ranger_Body",
            "outfits/Female_Ranger_Legs",
            "outfits/Female_Ranger_Feet",
            "outfits/Female_Ranger_Head_Hood",
            "outfits/Female_Ranger_Acc_Pauldrons",
        ],
    },
    Outfit {
        name: "wizard_f",
        body: "Regular_Female_OnlyHead",
        pieces: &[
            "outfits/Female_Wizard_Arms",
            "outfits/Female_Wizard_Body",
            "outfits/Female_Wizard_Legs",
            "outfits/Female_Wizard_Feet",
            "hair/Hair_Long",
        ],
    },
];

/// The outfit with that name, for anything that wants a particular one.
pub fn by_name(name: &str) -> Option<&'static Outfit> {
    OUTFITS.iter().find(|outfit| outfit.name == name)
}

/// An outfit picked by counting, so a crowd can be varied without a table of
/// its own. Wraps, so any index is an outfit.
pub fn nth(index: usize) -> &'static Outfit {
    &OUTFITS[index % OUTFITS.len()]
}

/// What a character is wearing. Read by `dress` for the body and by [`equip`]
/// for everything over it, so it has to be on the entity before either runs.
#[derive(Component, Clone, Copy)]
pub struct Wardrobe(pub &'static Outfit);

/// A character whose pieces have been spawned.
#[derive(Component)]
struct Equipped;

/// A spawned piece, and the character wearing it.
#[derive(Component)]
struct Piece(Entity);

/// A piece whose skin has been pointed at the body's joints.
#[derive(Component)]
struct Bound;

/// A character wearing an outfit whose pieces have not been spawned yet.
type NotYetEquipped = (With<Dressed>, Without<Equipped>);

/// A character whose body has been spawned but whose joints are not recorded.
type JointsUnknown = (With<Character>, With<Equipped>, Without<BodyJoints>);

/// The body's joint entities, in the order every file in the pack lists them.
///
/// Taken from the body's own `SkinnedMesh` rather than walked by name: that
/// component already holds exactly the list a piece's skin has to become, in
/// exactly the right order, and copying it cannot drift from what the body is
/// actually skinned to.
#[derive(Component)]
struct BodyJoints(Vec<Entity>);

pub struct WardrobePlugin;

impl Plugin for WardrobePlugin {
    fn build(&self, app: &mut App) {
        // `MMORPG_WARDROBE=0` leaves characters in their bodies. Not a play
        // option -- a dressed character wears a head-only body, so without the
        // pieces it is a floating head. It exists to measure what the pieces
        // cost: each one is a skinned mesh of its own, and bevy writes a full
        // set of joint matrices per skin rather than per skeleton, so dressing
        // a character multiplies the skinning work by however many pieces it
        // has on.
        if std::env::var("MMORPG_WARDROBE").as_deref() == Ok("0") {
            return;
        }
        app.add_systems(Update, (equip, remember_joints, rebind).chain());
        // Before `dress`, which runs in `Update`: stripping a character and
        // re-dressing it in the same frame would have the new body spawned
        // against the old one's leftovers.
        app.add_systems(PreUpdate, rewear);
    }
}

/// Ask for a character to be dressed again, in something else.
///
/// Put this on a character and it is stripped back to a bare body on the next
/// frame, then dressed from scratch by the ordinary path. Everything a rig
/// hangs on a character is rebuilt by that path -- the skeleton wiring reads
/// the new model and writes a new [`LowerBody`], [`Cadence`] and legs -- so the
/// job here is only to take away what was there, and to take away *all* of it.
#[derive(Component)]
pub struct Rewear(pub &'static Outfit);

/// A child of a character that belongs to the outfit it is wearing.
type Worn = Or<(With<CharacterModel>, With<Piece>)>;

/// Strip a character back to nothing so it can be dressed again.
///
/// The three things attached to a dressed character are its body model and its
/// pieces, which are children, and its IK limbs, which are not: those are
/// free-floating entities naming bones inside the model. Leave them and they
/// point at bones that no longer exist the moment the model is despawned.
fn rewear(
    mut commands: Commands,
    asked: Query<(Entity, &Rewear)>,
    children: Query<&Children>,
    worn: Query<(), Worn>,
    limbs: Query<(Entity, &FootGoal)>,
) {
    for (character, wear) in &asked {
        for child in children.get(character).into_iter().flatten() {
            if worn.get(*child).is_ok() {
                commands.entity(*child).despawn();
            }
        }
        for (limb, goal) in &limbs {
            if goal.character == character {
                commands.entity(limb).despawn();
            }
        }
        commands
            .entity(character)
            .insert(Wardrobe(wear.0))
            .remove::<(
                Rewear,
                Dressed,
                Equipped,
                BodyJoints,
                LowerBody,
                Cadence,
                Inertia,
                CharacterAnimator,
            )>();
    }
}

/// Spawns a dressed character's pieces alongside its body.
///
/// Waits for `Dressed` so the body is already queued; the piece scenes load on
/// their own schedule from here and [`rebind`] picks them up whenever they
/// arrive.
fn equip(
    mut commands: Commands,
    assets: Res<AssetServer>,
    dressed: Query<(Entity, &Wardrobe), NotYetEquipped>,
) {
    for (character, wardrobe) in &dressed {
        for piece in wardrobe.0.pieces {
            commands.spawn((
                Piece(character),
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(path(piece)))),
                Transform::from_xyz(0.0, MODEL_DROP, 0.0)
                    .with_rotation(Quat::from_rotation_y(MODEL_FACING)),
                ChildOf(character),
            ));
        }
        commands.entity(character).insert(Equipped);
    }
}

/// Records the body's joints once its glTF has spawned them.
fn remember_joints(
    mut commands: Commands,
    characters: Query<Entity, JointsUnknown>,
    models: Query<(), With<CharacterModel>>,
    children: Query<&Children>,
    skins: Query<&SkinnedMesh>,
) {
    for character in &characters {
        // Descends from the body model rather than from the character, because
        // the pieces hang off the character too and their skins are the ones
        // being corrected.
        let Some(model) = children
            .get(character)
            .ok()
            .and_then(|kids| kids.iter().find(|kid| models.contains(*kid)))
        else {
            continue;
        };
        let Some(skin) = descendants(model, &children)
            .into_iter()
            .find_map(|entity| skins.get(entity).ok())
        else {
            continue;
        };
        commands
            .entity(character)
            .insert(BodyJoints(skin.joints.clone()));
    }
}

/// Points each piece's skin at the body's joints and drops the piece's own.
fn rebind(
    mut commands: Commands,
    pieces: Query<(Entity, &Piece), Without<Bound>>,
    bodies: Query<&BodyJoints>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut skins: Query<&mut SkinnedMesh>,
) {
    for (piece, worn_by) in &pieces {
        let Ok(body) = bodies.get(worn_by.0) else {
            continue;
        };

        let nodes = descendants(piece, &children);
        let skinned: Vec<Entity> = nodes
            .iter()
            .copied()
            .filter(|entity| skins.contains(*entity))
            .collect();
        // Empty means the scene has not spawned yet rather than that this piece
        // has no skin: an unskinned piece would be a bug in the pack, and this
        // system runs again next frame either way.
        if skinned.is_empty() {
            continue;
        }

        for entity in skinned {
            let Ok(mut skin) = skins.get_mut(entity) else {
                continue;
            };
            if skin.joints.len() != body.0.len() {
                warn!(
                    "outfit piece skins {} joints against a {}-joint body; left unbound",
                    skin.joints.len(),
                    body.0.len()
                );
                continue;
            }
            skin.joints.clone_from(&body.0);
        }

        for entity in nodes {
            if names
                .get(entity)
                .is_ok_and(|name| name.as_str() == JOINT_ROOT)
            {
                commands.entity(entity).despawn();
            }
        }
        commands.entity(piece).insert(Bound);
    }
}

/// Every entity under `root`, `root` included.
fn descendants(root: Entity, children: &Query<&Children>) -> Vec<Entity> {
    let mut found = vec![root];
    let mut next = 0;
    while next < found.len() {
        if let Ok(kids) = children.get(found[next]) {
            found.extend(kids.iter());
        }
        next += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outfit_is_named_once() {
        let mut names: Vec<&str> = OUTFITS.iter().map(|outfit| outfit.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "two outfits share a name");
    }

    #[test]
    fn a_dressed_character_wears_a_head_only_body() {
        // The outfits cover the body, so a full one would only poke through
        // them. Catching this here is cheaper than noticing it on screen.
        for outfit in OUTFITS {
            assert!(
                outfit.body.ends_with("OnlyHead"),
                "{} wears {}, which is a whole body",
                outfit.name,
                outfit.body
            );
        }
    }

    #[test]
    fn nobody_wears_two_of_the_same_slot() {
        // Both pauldron shapes, or both torsos, is the mistake the table is
        // easiest to make: the pieces are listed next to each other and either
        // one alone is right.
        for outfit in OUTFITS {
            for exclusive in [["Body_Armor", "Body_Cloth"], ["Head_Armet", "Head_Horns"]] {
                let worn = exclusive
                    .iter()
                    .filter(|part| outfit.pieces.iter().any(|piece| piece.contains(**part)))
                    .count();
                assert!(worn <= 1, "{} wears both {exclusive:?}", outfit.name);
            }
        }
    }

    #[test]
    fn pieces_match_the_body_they_are_cut_for() {
        // A female torso on a male body is not a small mismatch; the meshes are
        // shaped differently even though the skeleton is shared.
        for outfit in OUTFITS {
            let sex = if outfit.body.contains("Female") {
                "Female"
            } else {
                "Male"
            };
            for piece in outfit.pieces {
                if let Some(name) = piece.strip_prefix("outfits/") {
                    assert!(
                        name.starts_with(sex),
                        "{} is a {sex} body wearing {name}",
                        outfit.name
                    );
                }
            }
        }
    }

    #[test]
    fn counting_past_the_end_wraps_rather_than_panics() {
        assert_eq!(nth(OUTFITS.len()).name, OUTFITS[0].name);
    }

    #[test]
    fn a_named_outfit_is_the_one_asked_for() {
        assert_eq!(by_name("wizard").map(|o| o.name), Some("wizard"));
        assert!(by_name("blacksmith").is_none());
    }
}
