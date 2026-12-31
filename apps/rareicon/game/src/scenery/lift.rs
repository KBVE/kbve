//! A dock tower's lift as this end draws it: each car and its gates, sprites
//! of their own carried by the clock, and which mouth a player is near. The
//! rule they are drawn to is `rareicon_world::structures::lift`'s alone.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::structures::{self, CAR_HALF, CARS, Structure, Tower};

use crate::iso::{self, Sprite};
use crate::world::chunk::TILE_SIZE;

pub struct LiftPlugin;

impl Plugin for LiftPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, swing_gates);
    }
}

/// A lift's car: a piece of one, by the building its tower is cut as.
#[derive(Component)]
pub(crate) struct Lift(pub(crate) u32);

/// A rail of a gate across a lift's landing: its tower's car `which`, at
/// the top or on the ground; where it hangs shut, the way it slides open, and
/// how far along that way it hangs, in tiles from the car's middle.
#[derive(Component)]
pub(crate) struct Gate {
    pub(crate) which: usize,
    pub(crate) top: bool,
    home: Vec2,
    along: Vec2,
    pub(crate) at: f32,
}

/// How much of a lift's car is seen through while its tower is: blended
/// rather than dithered, as a sprite can be.
const CAR_THROUGH: f32 = 0.6;

/// The furthest back what stands in a lift's shaft is sorted, in scene
/// units: short of the tower's face, which a rider at the car's back rail
/// stands a third of a unit off.
const SHAFT_SUNK: f32 = 0.25;

/// How much nearer the camera what stands `up` tiles high in a lift's shaft
/// is sorted: back toward its foot, as what stands on the ground is, but never
/// further than [`SHAFT_SUNK`]. Sorted all the way down, a car high up went
/// behind the tower's own wall, a face drawn where it truly stands. The car
/// and the shaft's posts and beams are sunk alike, so they sort by where they
/// stand and the near posts stay in front of the car at every height.
pub(crate) fn sunk(up: f32) -> f32 {
    let back = iso::view() * Vec3::Z;
    (-up * back.y).max(-SHAFT_SUNK) + up * super::built::STACKED
}

/// Whether `piece` is of a lift's shaft, and so sunk as its car is.
pub(super) fn of_the_shaft(piece: &str) -> bool {
    matches!(piece, "post" | "beam_x" | "beam_y")
}

/// Tiles from a mouth within which it is near: its plate is up, and the
/// trees in front of it are seen through.
pub(crate) const MOUTH_NEAR: f32 = 12.0;

/// `tower`'s cars and gates, a sprite a piece so the cards stand each where
/// it rides; its height comes from where it stands, as a rider's does.
/// `piece` is a kit piece as a sprite, and whether it lies flat.
pub(super) fn raise(
    commands: &mut Commands,
    tower: &Tower,
    building: u32,
    piece: impl Fn(&str) -> Option<(Sprite, Anchor, bool)>,
) {
    let structure = tower.structure();
    cars(commands, &structure, building, &piece);
    for which in 0..CARS {
        let car = structure.car_of(which);
        for (placed, top) in structures::gate_pieces(which) {
            let Some((sprite, anchor, _)) = piece(placed.piece) else {
                continue;
            };
            let home = car + placed.at * TILE_SIZE as f32;
            // Each rail slides along its side into the corner away from the
            // other car, the bottom's two meeting at the one post.
            let along = match placed.piece == "rail_x" {
                true => Vec2::X,
                false => Vec2::Y * if which == 0 { -1.0 } else { 1.0 },
            };
            commands.spawn((
                Gate {
                    which,
                    top,
                    home,
                    along,
                    at: placed.at.dot(along),
                },
                sprite,
                anchor,
                Transform::from_translation(home.extend(0.0)),
            ));
        }
    }
}

/// `structure`'s cars, a sprite a piece, and which car each is of.
pub(crate) fn cars(
    commands: &mut Commands,
    structure: &Structure,
    building: u32,
    piece: impl Fn(&str) -> Option<(Sprite, Anchor, bool)>,
) -> Vec<(Entity, usize)> {
    let mut spawned = Vec::new();
    for which in 0..CARS {
        let car = structure.car_of(which);
        for placed in structures::car_pieces(which) {
            let Some((sprite, anchor, flat)) = piece(placed.piece) else {
                continue;
            };
            let mut one = commands.spawn((
                Lift(building),
                iso::Rides,
                sprite,
                anchor,
                Transform::from_translation((car + placed.at * TILE_SIZE as f32).extend(0.0)),
            ));
            if flat {
                one.insert(iso::Lies);
            }
            spawned.push((one.id(), which));
        }
    }
    spawned
}

/// Every lift's gates slid open as its car arrives at their landing and
/// shut before it leaves, as `structures::mouth` lets a body by: each rail
/// slides into the corner post and is gone once past it.
fn swing_gates(mut gates: Query<(&Gate, &mut Transform, &mut Visibility)>) {
    let now = iso::now();
    for (gate, mut placed, mut shown) in &mut gates {
        let open = structures::gate_open(now, gate.which, gate.top);
        let slid = open * 2.0 * CAR_HALF;
        shown.set_if_neq(match past_the_post(gate.at, slid) {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
        let to = gate.home + gate.along * slid * TILE_SIZE as f32;
        if placed.translation.truncate() != to {
            placed.translation = to.extend(placed.translation.z);
        }
    }
}

/// Whether a rail hung `at` tiles along its side and slid `slid` further has
/// its far end past the corner post: by its middle, it slid half a tile out
/// beyond the post before it went.
fn past_the_post(at: f32, slid: f32) -> bool {
    at + 0.5 + slid > CAR_HALF + 1e-3
}

/// Each car seen through as far as its tower is, once `built::show` has
/// eased it.
pub(super) fn fade_cars(kit: Res<super::built::Kit>, mut cars: Query<(&Lift, &mut Sprite)>) {
    for (lift, mut sprite) in &mut cars {
        let alpha = 1.0 - kit.faded(lift.0) * CAR_THROUGH;
        if sprite.color.alpha() != alpha {
            sprite.color.set_alpha(alpha);
        }
    }
}

/// The house of the tower whose car a body at `world` rides, and the storey
/// whose walls the car's floor is among: `None` on the ground or with the car
/// down.
pub(crate) fn riding(world: Vec2, now: rareicon_world::WorldTime) -> Option<(u32, u8)> {
    let floor = structures::shaft_floor(world, now).filter(|floor| *floor > 0.0)?;
    let tower = structures::all().find(|tower| {
        let (low, high) = tower.shafts();
        world.cmpge(low).all() && world.cmplt(high).all()
    })?;
    let house = structures::inside(tower.stands)?;
    let band = ((floor / rareicon_world::sizing::STOREY).ceil() as u8).saturating_sub(1);
    Some((u32::from(house), band))
}

/// Where car `which`'s mouth is waited at: a tile out from the side it is
/// boarded by, on the ground or, `top`, on the deck.
pub(crate) fn spot(tower: &Structure, which: usize, top: bool) -> Vec2 {
    let sides = structures::sides(which);
    let side = if top { sides.top } else { sides.mouth };
    tower.car_of(which) + side.out().as_vec2() * (CAR_HALF + 1.0) * TILE_SIZE as f32
}

/// The tower and car whose mouth, at the top or on the ground, is nearest
/// `at`, if one is within [`MOUTH_NEAR`].
pub(crate) fn nearest_mouth(at: Vec2, top: bool) -> Option<(Structure, usize)> {
    structures::all()
        .flat_map(|tower| (0..CARS).map(move |which| (tower, which)))
        .map(|(tower, which)| (spot(&tower, which, top).distance_squared(at), tower, which))
        .filter(|(far, ..)| *far <= (MOUTH_NEAR * TILE_SIZE as f32).powi(2))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, tower, which)| (tower, which))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shut, every section of a gate is up; slid, each goes as its far end
    /// reaches the corner post, and none is drawn beyond it.
    #[test]
    fn a_rail_is_gone_once_its_far_end_passes_the_post() {
        for at in [-1.0, 0.0, 1.0] {
            assert!(!past_the_post(at, 0.0), "shut, the rail at {at} is gone");
            let reaches = CAR_HALF - 0.5 - at;
            assert!(
                !past_the_post(at, reaches),
                "at {at} it went before the post"
            );
            assert!(past_the_post(at, reaches + 0.01), "at {at} it slid on past");
        }
        assert!(
            past_the_post(-1.0, 2.0 * CAR_HALF),
            "open, a rail is still up"
        );
    }

    /// A mouth is waited at just where the walk rule boards it, and its
    /// plate and the trees seen through round it pick the same car.
    #[test]
    fn the_nearest_mouth_is_the_one_a_body_boards_by() {
        let tower = structures::all().next().expect("a tower");
        for which in 0..CARS {
            assert_eq!(spot(&tower, which, false), tower.boarding_of(which));
            let (near, car) = nearest_mouth(tower.boarding_of(which), false).expect("near");
            assert_eq!((near, car), (tower, which));
        }
    }
}
