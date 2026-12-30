//! A cart: laid by a settlement's row where a prop names one, standing there
//! until somebody takes it by the shafts. Only a cart that has been moved has
//! a state anywhere ([`CartPose`]), as only a door shut at rest does, so the
//! world's carts cost nothing until one is pulled.
//!
//! A pulled cart is a trailer: the shafts' ends are held at the puller's
//! hands, and the axle follows, turned toward them. One rule, [`pulled`], for
//! every end that moves one.

use bevy_math::Vec2;
use kbve_proto::kbve::vehicle::v1::{Vehicle, VehicleRegistry, VehicleStat};
use once_cell::race::OnceBox;
use prost::Message;

use crate::WorldTime;
use crate::chunk::TILE_SIZE;
use crate::items::{self, ItemKey, Pack, Stack};

/// Which model, each drawn from sheets of its own.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Two wheels and a deep bed.
    HandCart,
    /// Four wheels and a covered box with a door.
    Wagon,
}

impl Kind {
    /// Its frame's ref in `docs/vehicledb`.
    pub const fn frame_ref(self) -> &'static str {
        match self {
            Kind::HandCart => "hand-cart",
            Kind::Wagon => "wagon",
        }
    }

    fn frame(self) -> &'static Frame {
        let [hand_cart, wagon] = frames();
        match self {
            Kind::HandCart => hand_cart,
            Kind::Wagon => wagon,
        }
    }

    /// Tiles from the axle to the shafts' ends, as the model is drawn.
    pub fn shafts(self) -> f32 {
        self.frame().shafts
    }

    /// Tiles from a wheel's hub to its rim, as the model is drawn: what sizes
    /// the whole of it.
    pub fn wheel(self) -> f32 {
        self.frame().wheel
    }

    /// Tiles of its bed and wheels as the model is drawn: behind the axle,
    /// ahead of it, and out to either side.
    pub fn bed(self) -> (f32, f32, f32) {
        self.frame().bed
    }

    /// What of it a body is kept out of, each a low and a high corner in
    /// tiles about the axle, `x` toward the shafts and `y` to its left, as the
    /// model is drawn. Inside [`Kind::bed`], which bounds them.
    pub fn parts(self) -> &'static [(Vec2, Vec2)] {
        &self.frame().parts
    }

    /// World units from the axle to a puller's feet: just past the shafts'
    /// ends, where the hands hold them.
    pub fn reach(self) -> f32 {
        (self.shafts() + HOLD) * TILE_SIZE as f32
    }

    /// Where what is in its bed sits, by its deed's item row's
    /// `container.keeps`.
    pub fn keeps(self) -> crate::wear::Where {
        self.frame()
            .item
            .map_or(crate::wear::Where::Open, crate::wear::Where::inside)
    }

    /// How many bodies ride in it, as its frame's seats say: none in a hand
    /// cart, whose bed is for goods.
    pub fn riders(self) -> usize {
        self.frame().riders
    }

    /// Squares in its bed, as its frame's bays say.
    pub fn squares(self) -> usize {
        self.frame().squares
    }
}

/// A cart's frame in `docs/vehicledb`, in tiles about the axle.
#[derive(Debug)]
struct Frame {
    name: String,
    shafts: f32,
    wheel: f32,
    bed: (f32, f32, f32),
    parts: Vec<(Vec2, Vec2)>,
    riders: usize,
    squares: usize,
    item: Option<ItemKey>,
}

impl Frame {
    fn of(frame: &Vehicle) -> Frame {
        let name = &frame.r#ref;
        let hull = frame
            .hull
            .as_ref()
            .unwrap_or_else(|| panic!("{name} has a hull"));
        assert_eq!(
            hull.scale, TILE_SIZE as f32,
            "{name}'s hull is measured in tiles"
        );
        let tile = |at: &kbve_proto::kbve::common::v1::Vec2F| Vec2::new(at.x, at.y);
        let deck: Vec<Vec2> = hull.deck.iter().map(tile).collect();
        let low = deck.iter().copied().fold(Vec2::ZERO, Vec2::min);
        let high = deck.iter().copied().fold(Vec2::ZERO, Vec2::max);
        let seats = frame
            .stats
            .iter()
            .find(|said| said.stat == VehicleStat::Seats as i32)
            .map_or(0.0, |said| said.value);
        Frame {
            name: frame.name.clone(),
            shafts: hull.shafts,
            wheel: hull.wheel,
            bed: (-low.x, high.x, high.y.max(-low.y)),
            parts: hull
                .blocked
                .iter()
                .filter_map(|area| Some((tile(area.low.as_ref()?), tile(area.high.as_ref()?))))
                .collect(),
            riders: seats.max(0.0) as usize,
            squares: frame
                .bays
                .iter()
                .map(|bay| (bay.width * bay.depth) as usize)
                .sum(),
            item: frame.item.as_deref().and_then(items::key_of),
        }
    }
}

/// Each [`Kind`]'s frame, read once for the process.
fn frames() -> &'static [Frame; 2] {
    static FRAMES: OnceBox<[Frame; 2]> = OnceBox::new();
    FRAMES.get_or_init(|| {
        let registry = VehicleRegistry::decode(kbve_registry::VEHICLEDB)
            .expect("the baked vehicle registry decodes");
        let frame = |kind: Kind| {
            let named = kind.frame_ref();
            registry
                .vehicles
                .iter()
                .find(|frame| frame.r#ref == named)
                .map(Frame::of)
                .unwrap_or_else(|| panic!("docs/vehicledb has no {named} frame"))
        };
        Box::new([frame(Kind::HandCart), frame(Kind::Wagon)])
    })
}

/// What a cart carries, and whose it is: nobody's until a player first puts
/// something in, and then theirs and their party's alone.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct Cargo {
    /// The player it belongs to, by the wire's id.
    pub owner: Option<u64>,
    /// Its bed's squares.
    pub goods: Pack<Stack>,
}

impl Cargo {
    /// Empty and nobody's, with as many squares as `kind`'s bed.
    pub fn empty(kind: Kind) -> Self {
        Self {
            owner: None,
            goods: Pack::of(kind.squares()),
        }
    }

    /// Whether `player`'s bodies may reach in.
    pub fn opens_for(&self, player: u64) -> bool {
        self.owner.is_none_or(|owner| owner == player)
    }
}

/// Tiles past its bed's edge a body may reach into a cart from.
const REACHES_IN: f32 = 1.5;

/// The middle of a cart's bed standing at `pose`, in world units.
pub fn bed_middle(pose: CartPose, kind: Kind) -> Vec2 {
    let (back, ahead, _) = kind.bed();
    pose.at + Vec2::from_angle(pose.heading) * (ahead - back) / 2.0 * TILE_SIZE as f32
}

/// Whether a body at `at` can reach into a cart standing at `pose`.
pub fn reaches_in(pose: CartPose, kind: Kind, at: Vec2) -> bool {
    let (back, ahead, side) = kind.bed();
    let local = (at - bed_middle(pose, kind)) / TILE_SIZE as f32;
    let along = Vec2::from_angle(pose.heading);
    let off = Vec2::new(local.dot(along).abs(), local.dot(along.perp()).abs());
    off.x <= (back + ahead) / 2.0 + REACHES_IN && off.y <= side + REACHES_IN
}

/// Tiles past the shafts' ends a puller stands.
const HOLD: f32 = 0.3;

/// Tiles from a cart's shafts' ends a body may take hold of them from: a
/// little past the prompt's reach, for a body that moved while it asked.
pub const TAKES_HOLD_WITHIN: f32 = 2.5;

/// The pieces a settlement's row lays a cart by, which it is, and the way
/// each points its shafts. A wagon's door is on its left: `wagon_w` turns it
/// to the camera.
pub const PIECES: [(&str, Kind, Vec2); 5] = [
    ("cart_x", Kind::HandCart, Vec2::X),
    ("cart_y", Kind::HandCart, Vec2::Y),
    ("wagon_x", Kind::Wagon, Vec2::X),
    ("wagon_w", Kind::Wagon, Vec2::NEG_X),
    ("wagon_y", Kind::Wagon, Vec2::Y),
];

/// Whether a prop's piece is a cart's.
pub fn is_cart(piece: &str) -> bool {
    PIECES.iter().any(|(name, ..)| *name == piece)
}

/// A cart by its index in [`laid`]: what names it on every end.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CartId(pub u16);

/// A cart as its row lays it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    /// Which model.
    pub kind: Kind,
    /// Its axle, in world units.
    pub at: Vec2,
    /// Radians from east its shafts point.
    pub heading: f32,
}

impl Laid {
    /// Where it stands at rest.
    pub fn pose(&self, cart: CartId) -> CartPose {
        CartPose {
            cart,
            at: self.at,
            heading: self.heading,
            held_by: None,
        }
    }
}

/// Every cart the world's settlements lay, settlement by settlement in ref
/// order: what a [`CartId`] indexes.
pub fn laid() -> &'static [Laid] {
    static LAID: OnceBox<Vec<Laid>> = OnceBox::new();
    LAID.get_or_init(|| {
        Box::new(
            crate::settlement::settlements()
                .iter()
                .flat_map(|settlement| &settlement.props)
                .filter_map(|prop| {
                    let (_, kind, along) = PIECES.iter().find(|(name, ..)| *name == prop.piece)?;
                    Some(Laid {
                        kind: *kind,
                        at: prop.at * TILE_SIZE as f32,
                        heading: along.to_angle(),
                    })
                })
                .collect(),
        )
    })
}

/// Names for every cart in [`laid`], by the same walk: a [`CartId`] is a place in
/// that list, which one cart added to a row moves for every cart after it.
fn names() -> &'static [String] {
    static NAMES: OnceBox<Vec<String>> = OnceBox::new();
    NAMES.get_or_init(|| {
        Box::new(
            crate::settlement::settlements()
                .iter()
                .flat_map(|settlement| {
                    settlement
                        .props
                        .iter()
                        .filter(|prop| PIECES.iter().any(|(name, ..)| *name == prop.piece))
                        .map(|prop| {
                            format!(
                                "{}:{}:{},{}",
                                settlement.id.0, prop.piece, prop.at.x, prop.at.y
                            )
                        })
                })
                .collect(),
        )
    })
}

/// What `cart` is called to a body, by its frame's name.
pub fn named_as(cart: CartId) -> &'static str {
    laid()
        .get(usize::from(cart.0))
        .map_or("Cart", |laid| laid.kind.frame().name.as_str())
}

/// What `cart` is kept as past the process.
pub fn name(cart: CartId) -> Option<String> {
    names().get(usize::from(cart.0)).cloned()
}

/// The cart with this name in this run's rows.
pub fn named(name: &str) -> Option<CartId> {
    names()
        .iter()
        .position(|held| held == name)
        .map(|at| CartId(at as u16))
}

/// Where a cart is pulled to by hands at `hands`: the shafts' ends held there
/// and the axle `reach` behind them, turned toward them. A puller walking
/// into the shafts pushes the cart back the way it points.
pub fn pulled(pose: CartPose, hands: Vec2, reach: f32) -> CartPose {
    let toward = hands - pose.at;
    let heading = match toward.length_squared() > f32::EPSILON {
        true => toward.to_angle(),
        false => pose.heading,
    };
    CartPose {
        at: hands - Vec2::from_angle(heading) * reach,
        heading,
        ..pose
    }
}

/// The points of a cart standing at `pose` that stand on the ground, in world
/// units: its bed's corners, its wheels and the middles of its ends. Not the
/// shafts, which the puller stands among.
pub fn footprint(pose: CartPose, kind: Kind) -> [Vec2; 8] {
    let (back, ahead, side) = kind.bed();
    let along = Vec2::from_angle(pose.heading) * TILE_SIZE as f32;
    let across = along.perp();
    [
        (-back, -side),
        (-back, side),
        (ahead, -side),
        (ahead, side),
        (0.0, -side),
        (0.0, side),
        (-back, 0.0),
        (ahead, 0.0),
    ]
    .map(|(a, b)| pose.at + along * a + across * b)
}

/// Where every cart stands: as laid, but where `moved` says for one taken up.
pub fn standing<'a>(moved: impl IntoIterator<Item = &'a CartPose>) -> Vec<(CartPose, Kind)> {
    let moved: Vec<&CartPose> = moved.into_iter().collect();
    standing_by(|id| moved.iter().find(|pose| pose.cart == id).map(|pose| **pose)).collect()
}

/// [`standing`], each cart's pose asked of `moved` as it comes.
pub fn standing_by(
    moved: impl Fn(CartId) -> Option<CartPose>,
) -> impl Iterator<Item = (CartPose, Kind)> {
    laid().iter().enumerate().map(move |(n, laid)| {
        let id = CartId(n as u16);
        (moved(id).unwrap_or_else(|| laid.pose(id)), laid.kind)
    })
}

/// `at`, a body's feet `feet` wide, pushed out of the [`Kind::parts`] of any
/// cart in `carts` it stands in, to the nearest point clear of all of them: a
/// cart is solid to walk into, as a stone is. Not its shafts, which its
/// puller stands among.
pub fn clear_of_carts(
    at: Vec2,
    feet: f32,
    carts: impl IntoIterator<Item = (CartPose, Kind)>,
) -> Vec2 {
    let tile = TILE_SIZE as f32;
    let mut out = at;
    for (pose, kind) in carts {
        let (back, ahead, side) = kind.bed();
        let reach = (back.max(ahead).hypot(side)) * tile + feet;
        if pose.at.distance_squared(out) > reach * reach {
            continue;
        }
        let along = Vec2::from_angle(pose.heading);
        let off = out - pose.at;
        let here = Vec2::new(off.dot(along), off.dot(along.perp()));
        let grown = kind
            .parts()
            .iter()
            .map(|(low, high)| (*low * tile - feet, *high * tile + feet));
        let inside = |p: Vec2| {
            grown
                .clone()
                .any(|(low, high)| p.cmpgt(low).all() && p.cmplt(high).all())
        };
        if !inside(here) {
            continue;
        }
        // The whole bed's edge last, as clear of every part whatever they
        // close in between them.
        let bed = (
            Vec2::new(-back, -side) * tile - feet,
            Vec2::new(ahead, side) * tile + feet,
        );
        let clear = grown
            .clone()
            .filter(|(low, high)| here.cmpgt(*low).all() && here.cmplt(*high).all())
            .chain(std::iter::once(bed))
            .flat_map(|(low, high)| {
                [
                    Vec2::new(low.x, here.y),
                    Vec2::new(high.x, here.y),
                    Vec2::new(here.x, low.y),
                    Vec2::new(here.x, high.y),
                ]
            })
            .filter(|to| !inside(*to))
            .min_by(|a, b| {
                a.distance_squared(here)
                    .total_cmp(&b.distance_squared(here))
            });
        let Some(to) = clear else {
            continue;
        };
        out = pose.at + along * to.x + along.perp() * to.y;
    }
    out
}

/// World units round a point of a cart that must be clear: a wheel's tread.
const TREAD: f32 = 2.0;

/// Whether a point of a cart is somewhere no body could stand: rock, a wall
/// or anything built, a tree or a stone, and at `now` a drawbridge's raised
/// leaf. A lift's shaft is solid to it whether its car is down or not, and a
/// pier is, though a body walks it.
pub fn solid(at: Vec2, now: Option<WorldTime>) -> bool {
    let tile = (at / TILE_SIZE as f32).floor().as_ivec2();
    !crate::height::walkable(tile)
        || crate::settlement::footway(tile)
        || crate::structures::clear_of_structures(at, TREAD, None).distance_squared(at) > 0.01
        || now.is_some_and(|_| crate::bridge::clear(at, TREAD, now).distance_squared(at) > 0.01)
        || crate::props::clear_of_props(at, TREAD, &()).distance_squared(at) > 0.01
}

/// How many of a cart's points stand somewhere solid.
fn stuck(pose: CartPose, kind: Kind, solid: &impl Fn(Vec2) -> bool) -> usize {
    footprint(pose, kind)
        .into_iter()
        .filter(|at| solid(*at))
        .count()
}

/// Where a cart at `pose` is pulled to by hands at `hands`, kept out of
/// whatever is solid: pulled whole where it fits, else along one axis or only
/// turned, as a cart drags along a wall, else left where it stands. A move
/// that puts no more of it in anything solid than it was already counts as
/// fitting, so one laid against a wall can still be pulled off it.
pub fn step(pose: CartPose, hands: Vec2, kind: Kind, solid: impl Fn(Vec2) -> bool) -> CartPose {
    let wanted = pulled(pose, hands, kind.reach());
    let was = stuck(pose, kind, &solid);
    let tries = [
        wanted,
        CartPose {
            at: Vec2::new(wanted.at.x, pose.at.y),
            ..wanted
        },
        CartPose {
            at: Vec2::new(pose.at.x, wanted.at.y),
            ..wanted
        },
        CartPose {
            at: pose.at,
            ..wanted
        },
    ];
    tries
        .into_iter()
        .find(|tried| stuck(*tried, kind, &solid) <= was)
        .unwrap_or(pose)
}

/// World units the hands may be from the shafts' ends before a cart held fast
/// slips from them.
pub const SLIPS_AT: f32 = TAKES_HOLD_WITHIN * TILE_SIZE as f32;

/// Where a body takes hold of a cart's shafts from, as it stands at `pose`.
pub fn shafts_end(pose: CartPose, kind: Kind) -> Vec2 {
    pose.at + Vec2::from_angle(pose.heading) * kind.reach()
}

/// Of each world unit a puller walks, how much of the slack between where
/// they took hold and the shafts' ends is taken up. A body may take hold from
/// beside any of a cart; snatched to its hands on the spot, the cart lurched
/// sideways, and taken up by a fraction a step, a wagon taken from its side
/// swung its whole length round in the first stride.
pub const SLACK_TAKEN_UP: f32 = 0.6;

/// How far a body taking hold at `at` stands off the shafts' ends of a cart
/// at `pose`: the slack [`pulled`] is held out by until it is walked up.
pub fn slack(pose: CartPose, kind: Kind, at: Vec2) -> Vec2 {
    at - shafts_end(pose, kind)
}

/// `slack` once its puller has walked `walked` world units: shorter by the
/// same amount each step, so the shafts' ends come round to their hands at a
/// pace, and all of it while they stand.
pub fn taken_up(slack: Vec2, walked: f32) -> Vec2 {
    let left = slack.length() - walked * SLACK_TAKEN_UP;
    slack.normalize_or_zero() * left.max(0.0)
}

/// The point of a cart at `pose` nearest `at`: on its footprint from its tail
/// to its shafts' ends and out to its wheels, where a body beside any of it
/// takes hold from. Held to the shafts' ends alone, a wagon could not be taken
/// from beside its box; to its middle alone, not from beside a wheel.
pub fn nearest_along(pose: CartPose, kind: Kind, at: Vec2) -> Vec2 {
    let tile = TILE_SIZE as f32;
    let (back, _, side) = kind.bed();
    let ahead = Vec2::from_angle(pose.heading);
    let tail = pose.at - ahead * back * tile;
    let span = shafts_end(pose, kind) - tail;
    let along = ((at - tail).dot(span) / span.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
    let middle = tail + span * along;
    let across = (at - middle)
        .dot(ahead.perp())
        .clamp(-side * tile, side * tile);
    middle + ahead.perp() * across
}

/// The cart nearest `at` along its length, within reach of it.
pub fn within_hold(at: Vec2, poses: impl IntoIterator<Item = CartPose>) -> Option<CartId> {
    let reach = TAKES_HOLD_WITHIN * TILE_SIZE as f32;
    poses
        .into_iter()
        .filter_map(|pose| {
            let kind = laid().get(usize::from(pose.cart.0))?.kind;
            let off = nearest_along(pose, kind, at).distance(at);
            (off <= reach).then_some((pose.cart, off))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(cart, _)| cart)
}

/// A body riding in a cart, and in which seat: the authority's, on the body,
/// which every end then carries in its seat by [`seat`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Riding {
    /// The cart.
    pub cart: CartId,
    /// Which of its seats, as [`seat`] lays them.
    pub seat: u8,
}

/// Tiles from a cart's axle to its first row of seats, back toward its tail,
/// and between one row and the next.
const SEATS_BACK: f32 = 0.5;
/// Tiles either side of its middle a seat is.
const SEATS_ACROSS: f32 = 0.45;

/// Where the `seat`th rider of a cart standing at `pose` sits, in world
/// units: two abreast across its box, from its middle back.
pub fn seat(pose: CartPose, seat: u8) -> Vec2 {
    let row = f32::from(seat / 2);
    let across = match seat % 2 {
        0 => SEATS_ACROSS,
        _ => -SEATS_ACROSS,
    };
    let along = Vec2::from_angle(pose.heading);
    pose.at
        + (along * -(SEATS_BACK + row * SEATS_BACK * 2.0) + along.perp() * across)
            * TILE_SIZE as f32
}

/// Tiles out from a cart's side a rider getting out is put down.
const ALIGHTS: f32 = 0.6;

/// Where a rider getting out of a cart standing at `pose` is put down: by
/// its door, on its left, then along that side, then the other, its tail
/// and its front; the first of them `open` says a body could stand on.
pub fn alighting(pose: CartPose, kind: Kind, open: impl Fn(Vec2) -> bool) -> Option<Vec2> {
    let (back, ahead, side) = kind.bed();
    let out = side + ALIGHTS;
    let along = Vec2::from_angle(pose.heading);
    [
        (0.0, out),
        (-1.0, out),
        (1.0, out),
        (-2.0, out),
        (0.0, -out),
        (-1.0, -out),
        (1.0, -out),
        (-back - ALIGHTS, 0.0),
        (ahead + ALIGHTS, out),
    ]
    .into_iter()
    .map(|(a, c)| pose.at + (along * a + along.perp() * c) * TILE_SIZE as f32)
    .find(|at| open(*at))
}

/// Where a cart stands now: the authority's, on an entity of its own every
/// end follows, spawned the first time the cart is taken up. A cart without
/// one stands where it was laid.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CartPose {
    /// Which cart.
    pub cart: CartId,
    /// Its axle, in world units.
    pub at: Vec2,
    /// Radians from east its shafts point.
    pub heading: f32,
    /// The player whose body has it by the shafts, by the wire's id, while
    /// one does: what tells a client its own hands are on it.
    pub held_by: Option<u64>,
}

/// The cart a body has by the shafts: the authority's, on the body.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hitched(pub CartId);

/// What is left of the slack a body took hold with, and where it stood when
/// last pulled: the authority's, beside [`Hitched`].
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slack {
    /// From the shafts' ends to the hands, in world units.
    pub off: Vec2,
    /// Where the body stood, in world units.
    pub was: Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row can lay a wagon by its axle alone, and a wagon is eight tiles
    /// long: Long Field's stood half inside its mill.
    #[test]
    fn no_cart_is_laid_into_a_house() {
        let tile = TILE_SIZE as f32;
        let houses: Vec<_> = crate::structures::houses().collect();
        let mut into = Vec::new();
        for (n, laid) in laid().iter().enumerate() {
            let pose = laid.pose(CartId(n as u16));
            for point in footprint(pose, laid.kind) {
                let at = (point / tile).floor().as_ivec2();
                for house in &houses {
                    let low = house.corner - bevy_math::IVec2::ONE;
                    let high = house.corner + house.plan.size();
                    if at.cmpge(low).all() && at.cmple(high).all() {
                        into.push((
                            n,
                            laid.kind,
                            (laid.at / tile).floor().as_ivec2(),
                            house.corner,
                        ));
                    }
                }
            }
        }
        into.dedup();
        assert!(
            into.is_empty(),
            "carts laid into houses (cart, kind, axle tile, house corner): {into:?}"
        );
    }

    const REACH: f32 = 48.0;

    fn at(x: f32, y: f32, heading: f32) -> CartPose {
        CartPose {
            cart: CartId(0),
            at: Vec2::new(x, y),
            heading,
            held_by: None,
        }
    }

    #[test]
    fn a_hand_cart_holds_three_rows_and_a_wagon_six() {
        assert_eq!(Kind::HandCart.squares(), 18);
        assert_eq!(Kind::Wagon.squares(), 36);
        assert_eq!(Cargo::empty(Kind::Wagon).goods.slots.len(), 36);
    }

    #[test]
    fn a_cart_is_anyones_until_someone_loads_it() {
        let mut cargo = Cargo::empty(Kind::HandCart);
        assert!(cargo.opens_for(7) && cargo.opens_for(8));
        cargo.owner = Some(7);
        assert!(cargo.opens_for(7) && !cargo.opens_for(8));
    }

    #[test]
    fn a_body_reaches_in_beside_the_bed_but_not_from_across_the_square() {
        let pose = at(0.0, 0.0, 0.0);
        let middle = bed_middle(pose, Kind::HandCart);
        let tile = TILE_SIZE as f32;
        assert!(reaches_in(pose, Kind::HandCart, middle + Vec2::Y * tile));
        assert!(!reaches_in(
            pose,
            Kind::HandCart,
            middle + Vec2::Y * 4.0 * tile
        ));
        assert!(!reaches_in(
            pose,
            Kind::HandCart,
            middle - Vec2::X * 4.0 * tile
        ));
    }

    #[test]
    fn the_shafts_end_where_the_hands_are() {
        let moved = pulled(at(0.0, 0.0, 0.0), Vec2::new(60.0, 10.0), REACH);
        let held = moved.at + Vec2::from_angle(moved.heading) * REACH;
        assert!(held.distance(Vec2::new(60.0, 10.0)) < 1e-3);
    }

    #[test]
    fn each_frame_is_the_model_as_drawn() {
        assert_eq!(Kind::HandCart.shafts(), 1.82);
        assert_eq!(Kind::Wagon.shafts(), 7.37);
        assert_eq!(Kind::HandCart.wheel(), 0.46);
        assert_eq!(Kind::Wagon.wheel(), 1.17);
        assert_eq!(Kind::HandCart.bed(), (1.15, 0.7, 0.7));
        assert_eq!(Kind::Wagon.bed(), (4.05, 4.05, 2.21));
        assert_eq!(
            Kind::HandCart.parts(),
            [(Vec2::new(-1.15, -0.7), Vec2::new(0.7, 0.7))]
        );
        assert_eq!(
            Kind::Wagon.parts(),
            [
                (Vec2::new(-3.0, -1.42), Vec2::new(3.05, 1.45)),
                (Vec2::new(1.69, 1.6), Vec2::new(4.04, 2.21)),
                (Vec2::new(1.69, -2.21), Vec2::new(4.04, -1.6)),
                (Vec2::new(-4.04, 1.6), Vec2::new(-1.69, 2.21)),
                (Vec2::new(-4.04, -2.21), Vec2::new(-1.69, -1.6)),
            ]
        );
        assert_eq!(Kind::HandCart.keeps(), crate::wear::Where::Open);
    }

    #[test]
    fn a_cart_pulled_round_a_corner_turns_toward_its_puller() {
        let mut pose = at(0.0, 0.0, 0.0);
        let mut hands = Vec2::new(REACH, 0.0);
        for _ in 0..200 {
            hands += Vec2::Y;
            pose = pulled(pose, hands, REACH);
        }
        assert!((pose.heading - std::f32::consts::FRAC_PI_2).abs() < 0.1);
    }

    #[test]
    fn a_puller_walking_into_the_shafts_pushes_it_back_the_way_it_points() {
        let pose = pulled(at(0.0, 0.0, 0.0), Vec2::new(REACH - 10.0, 0.0), REACH);
        assert_eq!(pose.heading, 0.0);
        assert!((pose.at.x + 10.0).abs() < 1e-3);
    }

    #[test]
    fn taking_hold_off_the_shafts_moves_nothing_until_the_puller_walks() {
        let kind = Kind::HandCart;
        let pose = at(0.0, 0.0, 0.0);
        let hands = shafts_end(pose, kind) + Vec2::new(-10.0, 20.0);
        let off = slack(pose, kind, hands);
        let held = pulled(pose, hands - taken_up(off, 0.0), kind.reach());
        assert!(
            held.at.distance(pose.at) < 1e-3,
            "it moved to {:?}",
            held.at
        );
        assert!((held.heading - pose.heading).abs() < 1e-4);

        let walked = taken_up(off, 6.0 * TILE_SIZE as f32);
        assert!(
            walked.length() < 0.5,
            "{walked:?} of slack left after six tiles, over half a pixel"
        );
    }

    #[test]
    fn a_cart_pulled_into_a_wall_drags_along_it_instead() {
        let kind = Kind::HandCart;
        // A wall along x = 0: nothing west of it.
        let wall = |at: Vec2| at.x < 0.0;
        let pose = at(40.0, 0.0, std::f32::consts::PI);
        let hands = shafts_end(pose, kind) + Vec2::new(-60.0, 30.0);
        let moved = step(pose, hands, kind, wall);
        assert!(
            footprint(moved, kind).iter().all(|point| !wall(*point)),
            "it went into the wall at {:?}",
            moved.at
        );
        assert!(moved.at.y > pose.at.y, "it did not drag along the wall");
    }

    #[test]
    fn a_cart_laid_against_a_wall_can_still_be_pulled_off_it() {
        let kind = Kind::HandCart;
        let wall = |at: Vec2| at.x < 0.0;
        // Its back corners already in the wall.
        let pose = at(10.0, 0.0, 0.0);
        let hands = shafts_end(pose, kind) + Vec2::new(20.0, 0.0);
        let moved = step(pose, hands, kind, wall);
        assert!(moved.at.x > pose.at.x, "it stayed stuck at {:?}", moved.at);
    }

    #[test]
    fn hands_on_the_axle_leave_it_pointing_as_it_was() {
        let pose = pulled(at(0.0, 0.0, 1.0), Vec2::ZERO, REACH);
        assert_eq!(pose.heading, 1.0);
    }

    #[test]
    fn every_laid_cart_is_one_of_the_pieces() {
        assert!(is_cart("cart_x") && is_cart("wagon_y") && !is_cart("well"));
        for cart in laid() {
            assert!(cart.at.is_finite());
        }
    }

    #[test]
    fn a_wagon_is_taken_from_beside_its_box_and_not_from_across_the_road() {
        let wagon = at(0.0, 0.0, 0.0);
        let tile = TILE_SIZE as f32;
        let beside = Vec2::new(0.0, (Kind::Wagon.bed().2 + 0.8) * tile);
        let near = nearest_along(wagon, Kind::Wagon, beside);
        let edge = Vec2::new(0.0, Kind::Wagon.bed().2 * tile);
        assert!(near.distance(edge) < 0.01, "measured from {near}");
        assert!(near.distance(beside) <= TAKES_HOLD_WITHIN * tile);
        let behind = Vec2::new(-(Kind::Wagon.bed().0 + 4.0) * tile, 0.0);
        assert!(
            nearest_along(wagon, Kind::Wagon, behind).distance(behind) > TAKES_HOLD_WITHIN * tile
        );
    }

    #[test]
    fn a_body_walked_into_a_cart_is_stood_beside_it() {
        let tile = TILE_SIZE as f32;
        let carts = [(at(0.0, 0.0, 0.0), Kind::Wagon)];
        let inside = Vec2::new(0.5 * tile, 1.0 * tile);
        let out = clear_of_carts(inside, 3.0, carts);
        let wall = Kind::Wagon.parts()[0].1.y * tile;
        assert!(
            out.y >= wall + 3.0 - 0.01 && out.y < Kind::Wagon.bed().2 * tile,
            "left at {out}"
        );
        assert_eq!(out.x, inside.x, "it was not stood straight out");
        let clear = Vec2::new(0.0, 4.0 * tile);
        assert_eq!(clear_of_carts(clear, 3.0, carts), clear);
        let shafts = Vec2::new(Kind::Wagon.reach(), 0.0);
        assert_eq!(
            clear_of_carts(shafts, 3.0, carts),
            shafts,
            "its puller is shoved off the shafts"
        );
    }

    #[test]
    fn a_body_stands_close_beside_a_wagons_box_between_its_wheels() {
        let tile = TILE_SIZE as f32;
        let feet = 3.5;
        for heading in [0.0, 0.7, 2.0, -2.6] {
            let pose = at(40.0, -20.0, heading);
            let carts = [(pose, Kind::Wagon)];
            let along = Vec2::from_angle(heading);
            let world = |x: f32, y: f32| pose.at + along * x * tile + along.perp() * y * tile;
            let beside = world(0.0, 1.45 + 0.4);
            assert!(
                clear_of_carts(beside, feet, carts).distance(beside) < 1e-3,
                "shoved off the side of its box at heading {heading}"
            );
            let in_a_wheel = world(2.9, 1.9);
            let out = clear_of_carts(in_a_wheel, feet, carts);
            assert!(out.distance(in_a_wheel) > 1.0, "let stand in a wheel");
            assert!(
                clear_of_carts(out, feet, carts).distance(out) < 1e-3,
                "left in another part"
            );
            let in_the_box = world(-1.0, 0.2);
            let out = clear_of_carts(in_the_box, feet, carts);
            assert!(
                clear_of_carts(out, feet, carts).distance(out) < 1e-3,
                "left in the wagon"
            );
            let behind = world(-3.6, 0.0);
            assert!(
                clear_of_carts(behind, feet, carts).distance(behind) < 1e-3,
                "kept off the open ground between its back wheels"
            );
        }
    }

    #[test]
    fn a_wagon_seats_two_and_a_hand_cart_nobody() {
        assert_eq!(Kind::Wagon.riders(), 2);
        assert_eq!(Kind::HandCart.riders(), 0);
    }

    #[test]
    fn a_rider_sits_in_the_box_and_goes_where_it_is_pulled() {
        let tile = TILE_SIZE as f32;
        for heading in [0.0, 1.3, -2.2] {
            let pose = at(100.0, 50.0, heading);
            let seats = [seat(pose, 0), seat(pose, 1)];
            assert!(seats[0].distance(seats[1]) > 0.5 * tile, "both on one seat");
            for sat in seats {
                assert!(
                    clear_of_carts(sat, 0.0, [(pose, Kind::Wagon)]) != sat,
                    "a seat outside the box at {heading}"
                );
            }
            let moved = CartPose {
                at: pose.at + Vec2::new(40.0, -12.0),
                ..pose
            };
            assert!((seat(moved, 1) - seat(pose, 1) - Vec2::new(40.0, -12.0)).length() < 1e-3);
        }
    }

    #[test]
    fn a_rider_gets_out_beside_the_door_or_wherever_is_open() {
        let pose = at(0.0, 0.0, 0.0);
        let door = alighting(pose, Kind::Wagon, |_| true).unwrap();
        assert!(door.y > 0.0, "not put down on its door's side: {door}");
        let feet = 3.5;
        assert_eq!(clear_of_carts(door, feet, [(pose, Kind::Wagon)]), door);
        let walled = alighting(pose, Kind::Wagon, |at| at.y < 0.0).unwrap();
        assert!(walled.y < 0.0, "put down in the wall at {walled}");
        assert_eq!(alighting(pose, Kind::Wagon, |_| false), None);
    }

    #[test]
    fn every_part_of_a_cart_is_inside_its_bed() {
        for kind in [Kind::HandCart, Kind::Wagon] {
            let (back, ahead, side) = kind.bed();
            for (low, high) in kind.parts() {
                assert!(low.x >= -back && high.x <= ahead && low.y >= -side && high.y <= side);
            }
        }
    }

    #[test]
    fn slack_taken_from_a_wagons_side_comes_up_no_faster_than_its_puller_walks() {
        let tile = TILE_SIZE as f32;
        let off = Vec2::new(0.0, 8.0 * tile);
        let mut left = off;
        for _ in 0..16 {
            let next = taken_up(left, tile);
            assert!(left.length() - next.length() <= tile + 1e-3);
            left = next;
        }
        assert_eq!(left, Vec2::ZERO, "slack left after sixteen tiles");
    }
}
