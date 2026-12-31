//! What a hand does at a table or a bar: a glass or bottle clicked is taken
//! up in the right hand and set down again on any surface clicked; a click
//! on the bar's counter with empty hands has a drink poured there; and a
//! click on a table has the rifle on one's back laid on it, out of reach of
//! X until it is clicked and taken back up.

use avian3d::prelude::{
    Collider, CollisionLayers, LayerMask, RigidBody, SpatialQuery, SpatialQueryFilter,
};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::world_serialization::WorldAssetRoot;

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::model::{Joints, Weapon};
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press, Usable};
use crate::items::cooking::{Galley, Holding};
use crate::items::gear::{Slot, StillPacks, WornPiece};
use crate::places::scene::pieces::{Part, Placed, Role};
use crate::places::scene::surface::{RestsOn, SET, Surface};
use crate::places::solid::Layer;

/// Metres over a glass's or bottle's foot its middle is, and how far off
/// the cursor's ray it may be and still be picked.
const HELD_MIDDLE: f32 = 0.1;
const AIMS: f32 = 0.15;
/// Metres off the player a thing may be taken up or set down.
pub const REACH: f32 = 2.5;
/// The bar's counter, where a drink is poured, and the glass poured.
const COUNTER: &str = "bar__sm_bar_02";
const GLASS: &str = "bottle__sm_glass_01";
/// Where a glass or bottle is held in the right hand's frame: its bone
/// runs back from the fingers along +x, the thumb's side is +z, the palm
/// -y. Upright along the thumb, its foot under the fist.
const GRIP: Vec3 = Vec3::new(-0.04, -0.05, -0.07);
/// A thing set down: its collider, so it can be clicked again, a little
/// over its foot.
const SET_SIZE: Vec3 = Vec3::new(0.09, 0.2, 0.09);
/// The rifle laid on its side, its length across the player's way: the
/// slung rifle's thin side down, its middle over the spot.
const RIFLE_LIE: Vec3 = Vec3::new(0.0989, 1.294, -0.226);
const RIFLE_SIZE: Vec3 = Vec3::new(1.2, 0.12, 0.3);
/// Metres over and under a click a surface's top is looked for, and how
/// near another thing on it must stand to lend its height.
const LOOK_OVER: f32 = 0.5;
const LOOK_DOWN: f32 = 1.0;
const ALONGSIDE: f32 = 1.5;
pub(crate) const RIFLE_PIECE: &str = "laid_rifle";
pub(crate) const POURED: &str = "a drink poured";

pub struct TabletopPlugin;

impl Plugin for TabletopPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(usable).add_systems(
            Update,
            (click, grip).chain().in_set(crate::base::Phase::React),
        );
    }
}

/// On the player with a glass or bottle in hand: which, and whether it has
/// been hung in the hand yet.
#[derive(Component, Debug)]
pub struct Carrying {
    pub piece: Entity,
    hung: bool,
}

/// On the player whose rifle lies on a table: the rifle laid there.
#[derive(Component, Debug)]
pub struct RifleLaid(pub Entity);

/// The collider given a thing set down, so it is clicked again.
#[derive(Component)]
struct SetCollider;

fn usable(add: On<Add<Placed>>, placed: Query<&Placed>, mut commands: Commands) {
    let Ok(placed) = placed.get(add.entity) else {
        return;
    };
    let name = if placed.piece.starts_with(SET[0]) {
        match placed.piece.contains("glass") {
            true => "Glass",
            false => "Bottle",
        }
    } else if placed.piece == COUNTER {
        "Bar"
    } else if placed.piece.starts_with("table__sm_table")
        || placed.piece.starts_with("table__sm_round_table")
    {
        "Table"
    } else if placed.piece == RIFLE_PIECE {
        "Rifle"
    } else {
        return;
    };
    commands.entity(add.entity).insert(Usable(name.into()));
}

/// What a click on something at a table or bar does.
enum Act {
    TakeUp(Entity),
    SetDown(Entity),
    Pour(Entity),
    LayRifle(Entity),
    TakeRifle(Entity),
}

/// What clicking `piece` with hands as they are would do, if anything.
fn act_of(
    piece: Entity,
    placed: &Placed,
    surface: bool,
    carrying: bool,
    hands_free: bool,
    rifle: Option<bool>,
) -> Option<Act> {
    if placed.piece == RIFLE_PIECE {
        return (rifle == Some(true)).then_some(Act::TakeRifle(piece));
    }
    if SET.iter().any(|set| placed.piece.starts_with(set)) {
        return (hands_free && !carrying).then_some(Act::TakeUp(piece));
    }
    if !surface {
        return None;
    }
    if carrying {
        return Some(Act::SetDown(piece));
    }
    if !hands_free {
        return None;
    }
    if placed.piece == COUNTER {
        return Some(Act::Pour(piece));
    }
    (rifle == Some(false)).then_some(Act::LayRifle(piece))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn click(
    mut commands: Commands,
    press: Res<Press>,
    pointed: Res<Pointed>,
    spatial: SpatialQuery,
    mut galley: ResMut<Galley>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut still: Local<StillPacks>,
    mut player: Query<
        (
            Entity,
            &GlobalTransform,
            &Figure,
            Option<&Carrying>,
            Option<&RifleLaid>,
            Option<&mut Weapon>,
            Has<Holding>,
        ),
        With<Player>,
    >,
    placed: Query<(
        &Placed,
        Has<Surface>,
        &GlobalTransform,
        &Transform,
        &ChildOf,
    )>,
    resting: Query<(&RestsOn, &ChildOf)>,
    up: Query<&ChildOf>,
    (parts, set, worn, glasses, scenes): (
        Query<(Entity, &Part)>,
        Query<(Entity, &ChildOf), With<SetCollider>>,
        Query<&WornPiece>,
        Query<(&Placed, &Children)>,
        Query<&WorldAssetRoot>,
    ),
    (window, eye, items): (
        Query<&Window, With<PrimaryWindow>>,
        Query<(&Camera, &GlobalTransform), With<Eye>>,
        Query<(Entity, &Placed, &GlobalTransform), With<RestsOn>>,
    ),
) {
    if !press.clicked {
        return;
    }
    let Ok((who, me, figure, carrying, laid, mut weapon, pan)) = player.single_mut() else {
        return;
    };
    let hands_free = !pan && !figure.seated;
    // With hands free, the glass or bottle in reach nearest the cursor's
    // ray, whatever the ray struck first: a counter's hulls stand proud of
    // what is on it, and the back bar's shelves stand behind it.
    let aimed = (hands_free && carrying.is_none())
        .then(|| {
            let (camera, from) = eye.single().ok()?;
            let cursor = crate::actors::select::cursor(window.single().ok()?)?;
            let ray = camera.viewport_to_world(from, cursor).ok()?;
            items
                .iter()
                .filter(|(_, p, _)| SET.iter().any(|set| p.piece.starts_with(set)))
                .filter(|(_, _, at)| at.translation().distance(me.translation()) <= REACH)
                .filter_map(|(e, _, at)| {
                    let middle = at.translation() + Vec3::Y * HELD_MIDDLE;
                    let along = (middle - ray.origin).dot(*ray.direction);
                    let off = (ray.origin + *ray.direction * along).distance(middle);
                    (along > 0.0 && off < AIMS).then_some((e, off))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(e, _)| e)
        })
        .flatten();
    let prop = pointed.0;
    // The piece clicked: the collider's own, or the thing it was given to.
    let piece = aimed.or_else(|| {
        let hit = prop?.piece;
        std::iter::once(hit)
            .chain(up.get(hit).map(ChildOf::parent))
            .find(|e| placed.contains(*e))
    });
    let Some((piece, (what, surface, there, _, _))) =
        piece.and_then(|e| Some((e, placed.get(e).ok()?)))
    else {
        return;
    };
    let rifle = weapon
        .as_ref()
        .map(|_| laid.is_some())
        .filter(|_| !figure.seated);
    let Some(act) = act_of(piece, what, surface, carrying.is_some(), hands_free, rifle) else {
        return;
    };
    let near = |at: Vec3| at.distance(me.translation()) <= REACH;
    // The top under the click on a surface, at the height what already
    // stands on it stands: its hulls may stand proud of its drawn top.
    let clicked_at = prop.map(|p| p.at);
    let top_of = |surface: Entity| -> Option<Vec3> {
        let filter = SpatialQueryFilter::from_mask(Layer::Prop);
        let over = clicked_at? + Vec3::Y * LOOK_OVER;
        let hit = spatial.cast_ray(over, Dir3::NEG_Y, LOOK_DOWN + LOOK_OVER, true, &filter)?;
        let at = over - Vec3::Y * hit.distance;
        let (_, _, held, _, _) = placed.get(surface).ok()?;
        let back = held.affine().inverse();
        let spot = back.transform_point3(at);
        let height = resting
            .iter()
            .filter(|(rest, _)| rest.on == surface)
            .map(|(rest, _)| rest.spot)
            .filter(|s| s.xz().distance(spot.xz()) < ALONGSIDE)
            .min_by(|a, b| {
                a.xz()
                    .distance(spot.xz())
                    .total_cmp(&b.xz().distance(spot.xz()))
            })
            .map_or(spot.y, |s| s.y);
        Some(spot.with_y(height))
    };
    // A thing put on a surface at `spot` in its frame, upright, turned as
    // the surface is, solid to clicks.
    let lay =
        |commands: &mut Commands, thing: Entity, on: Entity, spot: Vec3, turn: Quat, size: Vec3| {
            let Ok((_, _, _, held, parent)) = placed.get(on) else {
                return;
            };
            commands.entity(thing).insert((
                Transform {
                    translation: held.transform_point(spot),
                    rotation: held.rotation * turn,
                    scale: Vec3::ONE,
                },
                ChildOf(parent.parent()),
                RestsOn { on, spot },
                RigidBody::Static,
            ));
            commands.entity(thing).with_children(|c| {
                c.spawn((
                    SetCollider,
                    Collider::cuboid(size.x, size.y, size.z),
                    CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                    Transform::from_translation(Vec3::Y * size.y / 2.0),
                ));
            });
        };
    match act {
        Act::TakeUp(thing) => {
            if !near(there.translation()) {
                galley.say("Too far to reach.", true);
                return;
            }
            for (part, of) in &parts {
                if of.0 == thing {
                    commands.entity(part).despawn();
                }
            }
            for (collider, of) in &set {
                if of.parent() == thing {
                    commands.entity(collider).despawn();
                }
            }
            commands
                .entity(thing)
                .remove::<(RestsOn, RigidBody)>()
                .insert(Visibility::Hidden);
            if let Some(weapon) = weapon.as_mut() {
                weapon.drawn = false;
            }
            commands.entity(who).insert(Carrying {
                piece: thing,
                hung: false,
            });
            galley.say(format!("Picked up the {}.", called(&what.piece)), false);
        }
        Act::SetDown(on) => {
            let (Some(carried), Some(spot)) = (carrying, top_of(on)) else {
                return;
            };
            if !clicked_at.is_some_and(near) {
                galley.say("Too far to reach.", true);
                return;
            }
            lay(
                &mut commands,
                carried.piece,
                on,
                spot,
                Quat::IDENTITY,
                SET_SIZE,
            );
            commands.entity(carried.piece).insert(Visibility::Inherited);
            commands.entity(who).remove::<Carrying>();
            galley.say("Set it down.", false);
        }
        Act::Pour(on) => {
            let Some(spot) = top_of(on).filter(|_| clicked_at.is_some_and(near)) else {
                galley.say("Too far to reach.", true);
                return;
            };
            // Drawn as a glass already on the station is.
            let Some(scene) = glasses
                .iter()
                .filter(|(p, _)| p.piece == GLASS)
                .find_map(|(_, kids)| kids.iter().find_map(|k| scenes.get(k).ok()))
                .map(|s| s.0.clone())
            else {
                return;
            };
            let poured = commands
                .spawn((
                    Name::new(POURED),
                    Placed {
                        piece: GLASS.into(),
                        role: Role::City,
                    },
                    Visibility::Inherited,
                ))
                .with_children(|c| {
                    c.spawn((WorldAssetRoot(scene), Transform::IDENTITY));
                })
                .id();
            lay(&mut commands, poured, on, spot, Quat::IDENTITY, SET_SIZE);
            galley.say("A drink is poured.", false);
        }
        Act::LayRifle(on) => {
            let Some(spot) = top_of(on).filter(|_| clicked_at.is_some_and(near)) else {
                galley.say("Too far to reach.", true);
                return;
            };
            let Some(path) = worn
                .iter()
                .find(|p| p.figure == who && p.slot == Slot::Weapon)
                .map(|p| p.path.clone())
            else {
                return;
            };
            let Some(parts) = still.get(&path, 1, &assets, &mut meshes) else {
                return;
            };
            let Ok((_, _, held, _, _)) = placed.get(on) else {
                return;
            };
            let across = held.rotation().inverse()
                * Quat::from_rotation_y(figure.yaw + std::f32::consts::FRAC_PI_2);
            let rifle = commands
                .spawn((
                    Name::new("rifle laid"),
                    Placed {
                        piece: RIFLE_PIECE.into(),
                        role: Role::City,
                    },
                    Visibility::Inherited,
                ))
                .with_children(|c| {
                    let lie = Transform::from_rotation(Quat::from_rotation_z(
                        std::f32::consts::FRAC_PI_2,
                    )) * Transform::from_translation(-RIFLE_LIE);
                    for mesh in parts {
                        c.spawn((
                            Mesh3d(mesh),
                            MeshMaterial3d::<StandardMaterial>(
                                assets.load(format!("{path}#Material0/std")),
                            ),
                            lie,
                        ));
                    }
                })
                .id();
            lay(&mut commands, rifle, on, spot, across, RIFLE_SIZE);
            if let Some(weapon) = weapon.as_mut() {
                weapon.drawn = false;
            }
            commands.entity(who).insert(RifleLaid(rifle));
            galley.say("Laid the rifle on the table.", false);
        }
        Act::TakeRifle(rifle) => {
            if !near(there.translation()) {
                galley.say("Too far to reach.", true);
                return;
            }
            commands.entity(rifle).despawn();
            commands.entity(who).remove::<RifleLaid>();
            galley.say("Took the rifle back up.", false);
        }
    }
}

/// What a set piece is called, as said.
fn called(piece: &str) -> &'static str {
    match piece.contains("glass") {
        true => "glass",
        false => "bottle",
    }
}

/// A glass or bottle taken up is hung under the right hand's bone, upright
/// along the thumb.
fn grip(
    mut commands: Commands,
    models: Query<(&Joints, &ChildOf)>,
    seen: Query<&GlobalTransform>,
    mut carriers: Query<(Entity, &mut Carrying)>,
) {
    for (who, mut carrying) in &mut carriers {
        if carrying.hung {
            continue;
        }
        let Some(hand) = models
            .iter()
            .find(|(_, of)| of.parent() == who)
            .and_then(|(Joints(body), _)| body.get("hand_r").copied())
        else {
            continue;
        };
        let Ok(scale) = seen.get(hand).map(|g| g.compute_transform().scale.x.abs()) else {
            continue;
        };
        if scale < 1e-6 {
            continue;
        }
        commands.entity(carrying.piece).insert((
            Transform {
                translation: GRIP / scale,
                rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                scale: Vec3::splat(1.0 / scale),
            },
            ChildOf(hand),
            Visibility::Inherited,
        ));
        carrying.hung = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(piece: &str) -> Placed {
        Placed {
            piece: piece.into(),
            role: Role::City,
        }
    }

    /// Each click does the one thing the hands allow: a glass is taken up
    /// only into empty hands, set down only on a surface, a drink is poured
    /// only at the counter, and the rifle laid only on a table.
    #[test]
    fn a_click_does_what_the_hands_allow() {
        let e = Entity::PLACEHOLDER;
        let glass = placed(GLASS);
        let table = placed("table__sm_round_table");
        let counter = placed(COUNTER);
        let rifle = placed(RIFLE_PIECE);
        let is = |act: Option<Act>, want: fn(&Act) -> bool| act.as_ref().is_some_and(want);
        assert!(is(
            act_of(e, &glass, false, false, true, Some(false)),
            |a| matches!(a, Act::TakeUp(_))
        ));
        assert!(act_of(e, &glass, false, true, true, Some(false)).is_none());
        assert!(act_of(e, &glass, false, false, false, Some(false)).is_none());
        assert!(is(
            act_of(e, &table, true, true, true, Some(false)),
            |a| matches!(a, Act::SetDown(_))
        ));
        assert!(is(
            act_of(e, &counter, true, true, true, None),
            |a| matches!(a, Act::SetDown(_))
        ));
        assert!(is(
            act_of(e, &counter, true, false, true, Some(false)),
            |a| matches!(a, Act::Pour(_))
        ));
        assert!(is(
            act_of(e, &table, true, false, true, Some(false)),
            |a| matches!(a, Act::LayRifle(_))
        ));
        assert!(act_of(e, &table, true, false, true, None).is_none());
        assert!(act_of(e, &table, true, false, true, Some(true)).is_none());
        assert!(is(
            act_of(e, &rifle, false, false, true, Some(true)),
            |a| matches!(a, Act::TakeRifle(_))
        ));
        assert!(
            act_of(
                e,
                &placed("wall__sm_window"),
                false,
                false,
                true,
                Some(false)
            )
            .is_none()
        );
    }
}
