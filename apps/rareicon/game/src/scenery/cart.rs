//! The carts, drawn: a model rendered at sixteen facings by
//! `dist/cart/render_cart.py` and packed as the airship is, the body a layer
//! and its wheels a second over it, rendered with the body held out, each
//! wheel cut out of it and stood as near the camera as its own hub. Each
//! stands where [`rareicon_world::transport::cart`] lays it until the
//! authority moves it, and then where its [`CartPose`] says. A wheel turns as
//! far as the cart has rolled, so one standing still shows the same spokes.

use crate::iso::Sprite;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::height::LEVEL_RISE;
use rareicon_world::structures::Storey;
use rareicon_world::transport::cart::{self, CartId, CartPose, Kind, Riding};

use crate::actor::memao::STACK;
use crate::iso::packed::{self, Layout, Packed, show};
use crate::iso::{Indexed, Nearer, Perched, SeenThrough, Turns};
use crate::scenery::dust::{Kicked, dusty};
use crate::scenery::harvest::Deed;
use crate::world::chunk::TILE_SIZE;
use crate::world::reflect::Reflected;
use crate::world::ripple::Stirred;
use crate::world::wade::Wading;

/// Facings a cart is turned to before its sheet says how many it has: a
/// wagon's is rendered at more, its ends far enough out that a sixteenth of a
/// turn jumped them tiles.
pub(crate) const FACINGS: u32 = 16;
/// Art pixels to a world pixel, as the kit draws.
const DENSITY: f32 = 2.0;
/// A wheel looks the same a spoke's turn on, and the render holds that turn
/// in its poses.
const SPOKES: f32 = 12.0;
/// Most of a wheel's poses shown a tile rolled: past it a small wheel's spokes
/// pass about a frame apiece at a walk and strobe rather than roll, so it is
/// shown turning slower; a big one turns as far as it rolls.
const POSES_A_TILE: f32 = 8.0;
/// Tiles from the ground to a kind's highest point, as rendered: where its
/// marker stands over it.
fn tall(kind: Kind) -> f32 {
    match kind {
        Kind::HandCart => 1.05,
        Kind::Wagon => 5.51,
    }
}

/// Each wheel's hub, in tiles from the axle along the shafts and to the
/// left, and half its tread across, as the model is drawn.
fn hubs(kind: Kind) -> (&'static [Vec2], f32) {
    const HAND_CART: [Vec2; 2] = [Vec2::new(0.0, 0.76), Vec2::new(0.0, -0.76)];
    const WAGON: [Vec2; 4] = [
        Vec2::new(2.865, 1.905),
        Vec2::new(2.865, -1.905),
        Vec2::new(-2.865, 1.905),
        Vec2::new(-2.865, -1.905),
    ];
    match kind {
        Kind::HandCart => (&HAND_CART, 0.12),
        Kind::Wagon => (&WAGON, 0.31),
    }
}

/// How dark a cart's shadow is in full sun, out of one: a body's
/// silhouette's.
const SHADE: f32 = 104.0 / 255.0;

pub use rareicon_world::transport::cart::is_cart;

/// A kind's body sheets, its wheels', the shadow it throws and its palette:
/// the hand cart is the pack's `Iteration4`, the wagon its `Iteration5`.
pub(crate) fn sheets(kind: Kind) -> [&'static str; 4] {
    match kind {
        Kind::HandCart => [
            "cart/hand-cart/body",
            "cart/hand-cart/wheels",
            "cart/hand-cart/shadow",
            "cart/hand-cart/palette.png",
        ],
        Kind::Wagon => [
            "cart/wagon/body",
            "cart/wagon/wheels",
            "cart/wagon/shadow",
            "cart/wagon/palette.png",
        ],
    }
}

pub struct CartPlugin;

impl Plugin for CartPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Carts>()
            .add_systems(Startup, park)
            .add_systems(
                PostUpdate,
                (follow, carry, lean, roll, turn_wheels, stand_clear, shade)
                    .chain()
                    .before(crate::iso::Placing)
                    // A cart leans to the ground under its wheels.
                    .run_if(crate::world::ground_ready),
            )
            .add_message::<Kicked>()
            .add_message::<Stirred>()
            .add_systems(
                Update,
                (seated, hide_riders, churn).in_set(crate::GameSet::Present),
            );
    }
}

/// Each cart's picture, by the id every end names it by.
#[derive(Resource, Default)]
pub struct Carts(pub HashMap<CartId, Entity>);

#[derive(Component)]
pub struct Cart {
    pub id: CartId,
    pub kind: Kind,
    /// Where its shafts point, on the ground.
    pub heading: Vec2,
    /// The player whose hands are on its shafts, as the authority says.
    pub held_by: Option<u64>,
    /// Whether those hands are this end's player's: `net::cart` says, since
    /// only the wire knows who that is.
    pub mine: bool,
    /// Whether this end's player rides in it.
    pub ridden: bool,
    /// Where the authority last said it stands, once it has been moved.
    told: Option<CartPose>,
    /// What is left of the slack this end's hands took hold with, and where
    /// they were: the server's rule, run ahead of it for this end's own cart.
    slack: Option<(Vec2, Vec2)>,
    /// How fast it swings on the screen as it leans, in radians a second.
    swing: f32,
    /// Art pixels it is thumped up or down by a wheel taking a tread, and
    /// which tread of a flight each wheel is on.
    jolt: f32,
    treads: [Option<i32>; 4],
    /// Tiles rolled, forward positive.
    pub(crate) rolled: f32,
    /// How far it had rolled when its wheels last kicked up dust, and when
    /// they last cut the water.
    dusted: f32,
    stirred: f32,
    was: Vec2,
    facing: usize,
    /// How many facings its sheet has.
    pub(crate) facings: u32,
    body: Packed,
}

/// One of a cart's wheels: its part of the wheels' sheet, stood as near the
/// camera as its hub. All four on one card at the axle, a wagon's far wheels
/// were drawn over whatever stood between them and the axle, and its near
/// ones under it.
#[derive(Component)]
struct Wheel {
    sheet: Packed,
    hub: Vec2,
}

/// What a cart throws on the ground under the sun, rendered with it at each
/// facing and laid on the ground as a body's pool is.
#[derive(Component)]
struct Shadow(Packed);

fn park(mut commands: Commands, assets: Res<AssetServer>, mut carts: ResMut<Carts>) {
    for (n, laid) in cart::laid().iter().enumerate() {
        let id = CartId(n as u16);
        let heading = Vec2::from_angle(laid.heading);
        let drawn = spawn(&mut commands, &assets, id, laid.kind, laid.at, heading);
        carts.0.insert(id, drawn);
    }
}

/// Cart `id`, of `kind`, at `at` in world pixels, its shafts along `heading`.
pub(crate) fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    id: CartId,
    kind: Kind,
    at: Vec2,
    heading: Vec2,
) -> Entity {
    let [body, wheels, shadow, palette] = sheets(kind);
    let palette = Indexed(assets.load(palette));
    let mut parts: Vec<Entity> = hubs(kind)
        .0
        .iter()
        .map(|hub| {
            commands
                .spawn((
                    Wheel {
                        sheet: Packed::new(assets, wheels),
                        hub: *hub,
                    },
                    Sprite::default(),
                    palette.clone(),
                    Anchor::BOTTOM_CENTER,
                    // At the body's foot, a layer in front of it where they
                    // stand as near. What of a wheel the body hides was cut
                    // out when the wheels were rendered.
                    Transform::from_xyz(0.0, 0.0, STACK),
                    Turns,
                    Nearer::default(),
                    SeenThrough(false),
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    let shadow = commands
        .spawn((
            Shadow(Packed::new(assets, shadow)),
            // Laid at the axle over the ground's own stones, as a figure's
            // contact pool is: drawn as a floor, the cobbles covered it.
            crate::actor::shadow::Pool,
            crate::iso::cards::OverTheBlades,
            Sprite {
                color: Color::WHITE.with_alpha(SHADE),
                ..default()
            },
            palette.clone(),
            Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, -STACK),
            // Flat on the ground it hides nobody, and dithered away round
            // a body standing by, a cart beside the spawn threw none.
            SeenThrough(false),
            Visibility::Hidden,
        ))
        .id();
    parts.push(shadow);
    commands
        .spawn((
            Cart {
                id,
                kind,
                heading,
                held_by: None,
                mine: false,
                ridden: false,
                told: None,
                slack: None,
                swing: 0.0,
                jolt: 0.0,
                treads: [None; 4],
                rolled: 0.0,
                dusted: 0.0,
                stirred: 0.0,
                was: at,
                facing: packed::facing(heading, FACINGS),
                facings: FACINGS,
                body: Packed::new(assets, body),
            },
            Sprite::default(),
            palette,
            Anchor::BOTTOM_CENTER,
            Transform::from_translation(at.extend(0.0)),
            Turns,
            Perched::default(),
            Nearer::default(),
            SeenThrough(false),
            Visibility::Hidden,
            Reflected,
            Wading::touching(0.0),
        ))
        .add_children(&parts)
        .id()
}

/// Each cart the authority has moved: where it says, which [`carry`] goes to.
fn follow(
    poses: Query<&CartPose, Changed<CartPose>>,
    carts: Res<Carts>,
    mut drawn: Query<&mut Cart>,
) {
    for pose in &poses {
        let Some(Ok(mut cart)) = carts.0.get(&pose.cart).map(|e| drawn.get_mut(*e)) else {
            continue;
        };
        cart.told = Some(*pose);
        cart.held_by = pose.held_by;
    }
}

/// Seconds for a cart someone else pulls to close most of the way to where
/// the authority last put it: it moves between its updates rather than in
/// steps of them.
const GLIDE: f32 = 0.06;

/// World units this end's own cart may stray from the authority's before it
/// is drawn back: the authority runs a round trip behind, so a cart pulled
/// briskly is always some way back there, and only a disagreement about a
/// wall should pull it.
const STRAYS: f32 = 1.5 * TILE_SIZE as f32;

/// Seconds to close most of a stray once it is drawn back.
const DRAWN_BACK: f32 = 0.12;

/// Where each moved cart is drawn: this end's own pulled ahead of the
/// authority by the same rule from this end's own hands, everyone else's
/// eased toward what the authority last said.
fn carry(
    time: Res<Time>,
    me: Query<&Transform, (With<crate::actor::player::Player>, Without<Cart>)>,
    mut carts: Query<(&mut Cart, &mut Transform)>,
) {
    let delta = time.delta_secs();
    let hands = me.single().ok().map(|at| at.translation.truncate());
    for (mut cart, mut at) in &mut carts {
        let Some(told) = cart.told else {
            continue;
        };
        let shown = CartPose {
            at: at.translation.truncate(),
            heading: cart.heading.to_angle(),
            ..told
        };
        let next = match (cart.mine, hands) {
            (true, Some(hands)) => {
                let (off, was) = cart
                    .slack
                    .unwrap_or_else(|| (cart::slack(shown, cart.kind, hands), hands));
                let off = cart::taken_up(off, hands.distance(was));
                cart.slack = Some((off, hands));
                let now = crate::iso::now();
                let ahead = cart::step(shown, hands - off, cart.kind, |at| {
                    cart::solid(at, Some(now))
                });
                match ahead.at.distance(told.at) > STRAYS {
                    true => ease(ahead, told, delta, DRAWN_BACK),
                    false => ahead,
                }
            }
            _ => {
                cart.slack = None;
                ease(shown, told, delta, GLIDE)
            }
        };
        if at.translation.truncate() != next.at {
            at.translation = next.at.extend(at.translation.z);
        }
        let heading = Vec2::from_angle(next.heading);
        if cart.heading != heading {
            cart.heading = heading;
        }
    }
}

/// `from` moved toward `to` by what `delta` seconds close of a gap that falls
/// to a third every `rate`, the heading the short way round.
fn ease(from: CartPose, to: CartPose, delta: f32, rate: f32) -> CartPose {
    let kept = (-delta / rate).exp();
    let turn = (to.heading - from.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    CartPose {
        at: to.at + (from.at - to.at) * kept,
        heading: from.heading + turn * (1.0 - kept),
        ..to
    }
}

/// A cart's shafts, as the focus offers them: taken hold of where nobody's
/// hands are on them, let go where this end's are, and nothing otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Shafts {
    #[cfg_attr(
        not(feature = "net"),
        allow(dead_code, reason = "asked of the server by `net::cart`")
    )]
    pub cart: CartId,
    pub name: &'static str,
    pub offer: Option<Deed>,
    /// Getting in where it seats anyone, or out where this end's player sits.
    pub ride: Option<Deed>,
    /// The point of it nearest whoever asked, where it is reached.
    pub near: Vec2,
    /// How high it stands, in world pixels: its marker is over that.
    pub top: f32,
}

impl Cart {
    /// Its shafts, standing with its axle at `at`: the middle of its bed,
    /// where it is marked, and what they offer, reached from the point of it
    /// nearest a body at `near`, anywhere along it as the server measures.
    pub fn shafts(&self, at: Vec2, near: Vec2) -> (Vec2, Shafts) {
        let offer = match (self.held_by, self.mine, self.ridden) {
            (_, _, true) => None,
            (None, ..) => Some(Deed::Hitch),
            (Some(_), true, _) => Some(Deed::LetGo),
            (Some(_), false, _) => None,
        };
        let ride = match (self.ridden, self.mine) {
            (true, _) => Some(Deed::Alight),
            (false, false) if self.kind.riders() > 0 => Some(Deed::Board),
            (false, _) => None,
        };
        let name = match self.kind {
            Kind::HandCart => "Hand cart",
            Kind::Wagon => "Wagon",
        };
        let pose = CartPose {
            cart: self.id,
            at,
            heading: self.heading.to_angle(),
            held_by: self.held_by,
        };
        let (back, ahead, _) = self.kind.bed();
        let middle = at + self.heading * (ahead - back) / 2.0 * TILE_SIZE as f32;
        (
            middle,
            Shafts {
                cart: self.id,
                name,
                offer,
                ride,
                near: cart::nearest_along(pose, self.kind, near),
                top: tall(self.kind) * TILE_SIZE as f32,
            },
        )
    }
}

/// Which cart, if any, this end's player rides in.
fn seated(
    me: Query<Option<&Riding>, With<crate::actor::player::Player>>,
    mut carts: Query<&mut Cart>,
) {
    let riding = me.iter().flatten().next().map(|riding| riding.cart);
    for mut cart in &mut carts {
        let ridden = riding == Some(cart.id);
        if cart.ridden != ridden {
            cart.ridden = ridden;
        }
    }
}

/// A body riding in a cart is out of sight in its box, as a trooper is in
/// its warship's hold.
fn hide_riders(
    mut riders: Query<&mut Visibility, With<Riding>>,
    mut out: RemovedComponents<Riding>,
    mut shown: Query<&mut Visibility, Without<Riding>>,
) {
    for mut visibility in &mut riders {
        visibility.set_if_neq(Visibility::Hidden);
    }
    for body in out.read() {
        if let Ok(mut visibility) = shown.get_mut(body) {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// Most a cart leans up or down a slope on the screen, in radians: its
/// sheets hold it only level, so past a little it reads as tipped over.
const LEAN_MOST: f32 = 0.35;

/// How briskly a cart swings to the ground's lean, a second, and how little
/// of each swing it keeps: short of dead, so it rocks once onto a slope and
/// settles there rather than gliding round to it.
const SWINGS: f32 = 16.0;
const DAMPED: f32 = 0.55;

/// Longest step a swing is worked in, in seconds: a long frame worked whole
/// flung it past where it was going.
const SWING_STEP: f32 = 1.0 / 120.0;

/// Its axles' ends along its shafts, in tiles from its middle one: a hand
/// cart's one axle is both.
fn axles(kind: Kind) -> (f32, f32) {
    let along = hubs(kind).0.iter().map(|hub| hub.x);
    let back = along.clone().fold(f32::INFINITY, f32::min);
    (back, along.fold(f32::NEG_INFINITY, f32::max))
}

/// Where a kind touches the ground, in tiles from its axle along its
/// shafts and to their left: each wheel, and a one-axled cart's shafts'
/// ends besides, which it tips onto.
fn contacts(kind: Kind) -> Vec<Vec2> {
    let mut touching = hubs(kind).0.to_vec();
    let (back, ahead) = axles(kind);
    if ahead - back <= f32::EPSILON {
        touching.push(Vec2::new(kind.shafts(), 0.0));
    }
    touching
}

/// The turn on the screen about its axle that best lays each of a cart's
/// points where it is drawn level onto where the ground has it, both from
/// the axle: pitched up a flight, rolled across one, or both at a slant.
fn fitted(points: impl IntoIterator<Item = (Vec2, Vec2)>) -> f32 {
    let (across, along) = points
        .into_iter()
        .fold((0.0, 0.0), |(c, d), (level, stood)| {
            (c + level.perp_dot(stood), d + level.dot(stood))
        });
    across.atan2(along)
}

fn tile_of(world: Vec2) -> IVec2 {
    (world / TILE_SIZE as f32).floor().as_ivec2()
}

fn on_screen(at: Vec3) -> Vec2 {
    (crate::iso::view().inverse() * at).truncate()
}

/// Where a cart's point `on`, in tiles along its shafts and to their left,
/// is drawn level on the screen from its axle, and where it is in the world.
fn placed(axle: Vec2, heading: Vec2, on: Vec2) -> (Vec2, Vec2) {
    let world = axle + (heading * on.x + heading.perp() * on.y) * TILE_SIZE as f32;
    let level = |at: Vec2| crate::iso::scene(at / TILE_SIZE as f32, 0.0);
    (on_screen(level(world) - level(axle)), world)
}

/// How far a cart of `kind` at `axle` heading `heading` leans on the screen
/// as it touches the ground there, and how many tiles its bed rides above
/// the ground under its axle on its wheels.
fn leaning(kind: Kind, axle: Vec2, heading: Vec2) -> (f32, f32) {
    // A plinth's cart asked the unworked world under the hall for its
    // plateaus, and was held on the frame while they were worked out.
    if crate::museum::floor().is_some() {
        return (0.0, 0.0);
    }
    let stood = |world: Vec2| crate::iso::standing_on(world, Storey::GROUND);
    let under = stood(axle);
    let ground = |on: Vec2| {
        let (level, world) = placed(axle, heading, on);
        rareicon_world::height::walkable(tile_of(world)).then(|| (level, stood(world) - under))
    };
    let held: Vec<f32> = hubs(kind)
        .0
        .iter()
        .filter_map(|hub| ground(*hub))
        .map(|(_, up)| up.y)
        .collect();
    let lift = match held.len() {
        0 => 0.0,
        n => held.iter().sum::<f32>() / n as f32,
    };
    let raised = on_screen(Vec3::Y * lift);
    let wanted = fitted(
        contacts(kind)
            .into_iter()
            .filter_map(ground)
            .map(|(level, up)| (level, on_screen(up) - raised)),
    );
    (wanted.clamp(-LEAN_MOST, LEAN_MOST), lift)
}

/// Which of a flight's treads a height in tiles is on.
fn tread_of(height: f32) -> i32 {
    (height * crate::world::stairs::STEPS / LEVEL_RISE as f32).floor() as i32
}

/// Art pixels a wheel thumps up or down a tread by, the seconds it takes to
/// come back off it, and how hard the thump rocks the cart, in radians a
/// second.
const JOLT: f32 = 1.5;
const JOLT_FADES: f32 = 0.06;
const KICK: f32 = 1.2;

/// Each cart and its wheels turned on the screen as best lays where it
/// touches onto the ground under it, as if pitched and rolled on it: its
/// sheets are rendered only level. Not by a point over a face, where a
/// shaft's end over the drop is no slope. Its bed is raised onto its
/// wheels, and not left on the ground under its middle: over a crest a
/// wagon sank into the hill, and in a dip hung over it. A flight is walked
/// as a ramp but drawn as treads, and a wheel thumps over each.
fn lean(
    time: Res<Time>,
    looking: Query<&crate::actor::camera::CameraAnchor>,
    mut carts: Query<(&mut Cart, &mut Transform, &mut Perched)>,
) {
    if rareicon_world::drainage::built().is_none() {
        return;
    }
    let rise = crate::iso::PITCH.to_radians().cos() * crate::iso::K;
    let delta = time.delta_secs();
    let looking = looking.iter().next().map(|anchor| anchor.0);
    let far = crate::iso::cards::FAR * crate::iso::cards::FAR;
    for (mut cart, mut at, mut perched) in &mut carts {
        let axle = at.translation.truncate();
        // Undealt that far off, and asking the ground under one held the cover.
        if looking.is_some_and(|looking| looking.distance_squared(axle) > far) {
            continue;
        }
        let (wanted, lift) = leaning(cart.kind, axle, cart.heading);
        let mut kick = 0.0;
        for (n, hub) in hubs(cart.kind).0.iter().enumerate() {
            let (level, world) = placed(axle, cart.heading, *hub);
            let on = crate::museum::floor()
                .is_none()
                .then(|| rareicon_world::flight_at(tile_of(world)))
                .flatten()
                .map(|_| tread_of(crate::iso::standing_on(world, Storey::GROUND).y));
            let Some(was) = cart.treads.get(n).copied() else {
                continue;
            };
            if let (Some(from), Some(to)) = (was, on)
                && from != to
            {
                let up = (to - from).signum() as f32;
                cart.jolt = up * JOLT;
                kick += KICK * (level.x * up).signum();
            }
            if was != on {
                cart.treads[n] = on;
            }
        }
        cart.jolt *= (-delta / JOLT_FADES).exp();
        if cart.jolt.abs() < 0.05 {
            cart.jolt = 0.0;
        }
        perched.set_if_neq(Perched {
            up: (lift * rise + cart.jolt).round(),
            nearer: 0.0,
        });
        let (was, swing) = swung(
            at.rotation.to_euler(EulerRot::ZYX).0,
            cart.swing + kick,
            wanted,
            delta,
        );
        if cart.swing != swing {
            cart.swing = swing;
        }
        let turn = Quat::from_rotation_z(was);
        if at.rotation != turn {
            at.rotation = turn;
        }
    }
}

/// A lean `was`, swinging at `swing`, swung `delta` seconds on toward
/// `wanted`, and how fast it swings then: still once it is close and slow.
fn swung(mut was: f32, mut swing: f32, wanted: f32, delta: f32) -> (f32, f32) {
    let steps = (delta / SWING_STEP).ceil().clamp(1.0, 12.0);
    let step = delta / steps;
    for _ in 0..steps as u32 {
        swing += (SWINGS * SWINGS * (wanted - was) - 2.0 * DAMPED * SWINGS * swing) * step;
        was += swing * step;
    }
    match (wanted - was).abs() < 1e-3 && swing.abs() < 1e-2 {
        true => (wanted, 0.0),
        false => (was, swing),
    }
}

/// Tiles a wheel rolls between the puffs it kicks off dry earth, and
/// between the arcs it cuts through a pond: a puff a turn and a half of a
/// hand cart's wheel, an arc about a wader's stride.
const DUSTS_EVERY: f32 = 0.7;
const STIRS_EVERY: f32 = 0.55;

/// Each wheel rolling on dry earth kicks up dust behind it, and each in a
/// pond cuts an arc through it. Not on a deck, which is neither.
fn churn(
    mut carts: Query<(&mut Cart, &Transform, &InheritedVisibility)>,
    mut kicked: MessageWriter<Kicked>,
    mut stirred: MessageWriter<Stirred>,
) {
    for (mut cart, at, seen) in &mut carts {
        let (dust, stir) = (cart.rolled - cart.dusted, cart.rolled - cart.stirred);
        let (dusts, stirs) = (dust.abs() >= DUSTS_EVERY, stir.abs() >= STIRS_EVERY);
        if !seen.get() || !(dusts || stirs) {
            continue;
        }
        let axle = at.translation.truncate();
        let (along, across) = (cart.heading, cart.heading.perp());
        for hub in hubs(cart.kind).0 {
            let wheel = axle + (along * hub.x + across * hub.y) * TILE_SIZE as f32;
            if rareicon_world::bridge::on_deck(wheel) {
                continue;
            }
            if dusts && dusty(wheel) {
                kicked.write(Kicked {
                    at: wheel,
                    heading: along * dust.signum(),
                });
            }
            if stirs && crate::world::wade::depth_at(wheel) > 0.0 {
                stirred.write(Stirred {
                    at: wheel,
                    heading: along * stir.signum(),
                });
            }
        }
        if dusts {
            cart.dusted = cart.rolled;
        }
        if stirs {
            cart.stirred = cart.rolled;
        }
    }
}

/// How far each cart has rolled since it was last drawn: forward along its
/// shafts, or back.
fn roll(
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    mut carts: Query<(
        &mut Cart,
        &Transform,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    for (mut cart, at, mut sprite, mut anchor, mut shown) in &mut carts {
        let here = at.translation.truncate();
        let moved = here - cart.was;
        if moved != Vec2::ZERO {
            let ahead = cart.heading.dot(moved).signum();
            cart.rolled += ahead * moved.length() / TILE_SIZE as f32;
            cart.was = here;
        }
        let facings = cart.body.facings(&layouts).unwrap_or(FACINGS);
        let facing = packed::facing_held(cart.heading, facings, cart.facing);
        if cart.facing != facing {
            cart.facing = facing;
        }
        if cart.facings != facings {
            cart.facings = facings;
        }
        // Rendered with the axle's ground at the middle of the cell, not its
        // foot as the airship is.
        let Some(cell) = cart.body.cell(&layouts) else {
            continue;
        };
        let lift = -(cell as f32) / 2.0;
        let Some((sheet, rect, raised)) = cart.body.cut(&assets, &layouts, facing, |_| 0, lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        shown.set_if_neq(Visibility::Inherited);
    }
}

fn turn_wheels(
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    carts: Query<&Cart>,
    mut wheels: Query<(
        &mut Wheel,
        &ChildOf,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    for (mut wheel, parent, mut sprite, mut anchor, mut shown) in &mut wheels {
        let Ok(cart) = carts.get(parent.parent()) else {
            continue;
        };
        let spun = |layout: &Layout| spin(cart.rolled, cart.kind.wheel(), layout.poses.len());
        let Some(cell) = wheel.sheet.cell(&layouts) else {
            continue;
        };
        let lift = -(cell as f32) / 2.0;
        let part = drawn_in(cart.kind, wheel.hub, cart.facing, cart.facings, cell);
        let Some((sheet, rect, raised)) =
            wheel
                .sheet
                .cut_within(&assets, &layouts, cart.facing, spun, lift, part)
        else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// The render's own frame at `facing` of `facings`: along a cart's shafts and
/// to its left, turned under a camera looking down [`crate::iso::squash`]'s
/// pitch toward the north-west, and that camera's right and up.
fn frame(facing: usize, facings: u32) -> [Vec3; 4] {
    let turn = -std::f32::consts::FRAC_PI_4
        - facing as f32 * std::f32::consts::TAU / facings.max(1) as f32;
    let (sin, cos) = turn.sin_cos();
    let down = crate::iso::squash();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    [
        Vec3::new(cos, sin, 0.0),
        Vec3::new(-sin, cos, 0.0),
        Vec3::new(half, half, 0.0),
        Vec3::new(-half * down, half * down, (1.0 - down * down).sqrt()),
    ]
}

/// Art pixels of ink round a rim.
const INK: f32 = 2.0;

/// The box of a `cell` wide render that wheel `hub` of a `kind` is drawn in
/// at `facing`, in art pixels from its top left: its rim's, out to either
/// side of its tread, and its ink round that.
fn drawn_in(kind: Kind, hub: Vec2, facing: usize, facings: u32, cell: u32) -> [i32; 4] {
    let [along, left, right, up] = frame(facing, facings);
    let (radius, tread) = (kind.wheel(), hubs(kind).1);
    let middle = along * hub.x + left * hub.y + Vec3::Z * radius;
    let tile = TILE_SIZE as f32 * DENSITY;
    let half = |on: Vec3| {
        (radius * along.dot(on).hypot(Vec3::Z.dot(on)) + tread * left.dot(on).abs()) * tile + INK
    };
    let at = Vec2::new(middle.dot(right), -middle.dot(up)) * tile + cell as f32 / 2.0;
    let size = Vec2::new(half(right), half(up));
    let low = (at - size).floor();
    let high = (at + size).ceil();
    [
        low.x as i32,
        low.y as i32,
        (high.x - low.x) as i32,
        (high.y - low.y) as i32,
    ]
}

/// World units down the screen from its axle the ground under wheel `hub`
/// is drawn at `facing`.
fn hub_down(hub: Vec2, facing: usize, facings: u32) -> f32 {
    let [along, left, _, up] = frame(facing, facings);
    -(along * hub.x + left * hub.y).dot(up) * TILE_SIZE as f32
}

/// Scene units nearer the camera than its axle the ground under wheel `hub`
/// is drawn at `facing`: as far as it stands down the screen, foreshortened.
fn hub_nearer(hub: Vec2, facing: usize, facings: u32) -> f32 {
    let pitch = crate::iso::squash();
    hub_down(hub, facing, facings) / crate::iso::K * (1.0 - pitch * pitch).sqrt() / pitch
}

/// World units from its foot down to a sprite's lowest row.
fn bottom(sprite: &Sprite, anchor: &Anchor) -> f32 {
    let height = sprite.custom_size.map_or(0.0, |size| size.y);
    -(anchor.0.y + 0.5) * height
}

/// Body and wheels each drawn nearer by enough to lift its lowest row out of
/// the ground, as a figure that overhangs its feet is: the terrain cut them
/// off flat. Each wheel from the ground under its own hub, a near one never
/// behind the body it was cut against.
fn stand_clear(
    carts: Query<(Entity, &Cart, &Sprite, &Anchor, &Children)>,
    wheels: Query<(&Wheel, &Sprite, &Anchor)>,
    mut drawn: Query<&mut Nearer>,
) {
    for (entity, cart, sprite, anchor, children) in &carts {
        let body = crate::iso::cards::clear_of_the_ground(bottom(sprite, anchor));
        let stood = children.iter().filter_map(|child| {
            let (wheel, sprite, anchor) = wheels.get(child).ok()?;
            let down = hub_down(wheel.hub, cart.facing, cart.facings);
            let own = hub_nearer(wheel.hub, cart.facing, cart.facings)
                + crate::iso::cards::clear_of_the_ground(bottom(sprite, anchor) + down);
            Some((child, if down > 0.0 { own.max(body) } else { own }))
        });
        for (part, near) in std::iter::once((entity, body)).chain(stood) {
            if let Ok(mut at) = drawn.get_mut(part)
                && at.0 != near
            {
                at.0 = near;
            }
        }
    }
}

/// Each cart's shadow for the facing it shows, as dark as the sky makes a
/// body's.
fn shade(
    clock: Res<crate::world::daylight::TimeOfDay>,
    assets: Res<AssetServer>,
    layouts: Res<Assets<Layout>>,
    carts: Query<&Cart>,
    mut shadows: Query<(
        &mut Shadow,
        &ChildOf,
        &mut Sprite,
        &mut Anchor,
        &mut Visibility,
    )>,
) {
    let sun = crate::world::daylight::sun_stepped(clock.clock);
    let ink = crate::actor::shadow::occlusion(crate::actor::shadow::shade(sun)).alpha() * SHADE;
    for (mut shadow, parent, mut sprite, mut anchor, mut shown) in &mut shadows {
        let Ok(cart) = carts.get(parent.parent()) else {
            continue;
        };
        if sprite.color.alpha() != ink {
            sprite.color.set_alpha(ink);
        }
        let Some(cell) = shadow.0.cell(&layouts) else {
            continue;
        };
        let lift = -(cell as f32) / 2.0;
        let Some((sheet, rect, raised)) = shadow.0.cut(&assets, &layouts, cart.facing, |_| 0, lift)
        else {
            continue;
        };
        show(&mut sprite, &mut anchor, sheet, rect, raised, DENSITY);
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// The pose a wheel `wheel` tiles round shows `rolled` tiles on, of `poses`
/// across a spoke's turn.
fn spin(rolled: f32, wheel: f32, poses: usize) -> usize {
    let spoke = std::f32::consts::TAU / SPOKES;
    let a_tile = poses as f32 / wheel / spoke;
    let turned = rolled * a_tile.min(POSES_A_TILE);
    (turned.floor() as i64).rem_euclid(poses.max(1) as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cart's points turned on the screen by some angle are fitted back by
    /// that angle, whichever way, however many points.
    #[test]
    fn the_fit_finds_the_turn_its_points_were_given() {
        let points = [
            Vec2::new(3.0, 1.0),
            Vec2::new(-2.0, 0.5),
            Vec2::new(0.4, -1.2),
        ];
        for turned in [-0.3_f32, -0.05, 0.0, 0.12, 0.34] {
            let turn = Vec2::from_angle(turned);
            let fit = fitted(points.iter().map(|at| (*at, turn.rotate(*at))));
            assert!((fit - turned).abs() < 1e-5, "{fit} for {turned}");
        }
    }

    /// A flight's six treads to its level, and a hand cart tips onto its
    /// shafts as a wagon on its four wheels does not.
    #[test]
    fn a_flight_has_its_treads_and_a_cart_its_rests() {
        let rise = LEVEL_RISE as f32;
        assert_eq!(tread_of(0.0), 0);
        assert_eq!(
            tread_of(rise - 1e-3),
            crate::world::stairs::STEPS as i32 - 1
        );
        assert_eq!(tread_of(rise), crate::world::stairs::STEPS as i32);
        assert_eq!(contacts(Kind::HandCart).len(), 3);
        assert_eq!(contacts(Kind::Wagon).len(), 4);
    }

    /// Up a flight a hand cart pitches, and one stood across it rolls: a
    /// cart that only read the ground ahead of it stood level across one.
    #[test]
    fn a_hand_cart_leans_up_a_flight_and_across_it() {
        let tile = TILE_SIZE as f32;
        let (foot, stair) = (0..300)
            .flat_map(|r: i32| {
                (-r..=r)
                    .flat_map(move |y| (-r..=r).map(move |x| IVec2::new(x, y)))
                    .filter(move |t| t.x.abs().max(t.y.abs()) == r)
            })
            .find_map(|t| {
                rareicon_world::stair_at(t)
                    .filter(|stair| stair.across == 1 && stair.down == 1)
                    .map(|stair| (t, stair))
            })
            .expect("a flight near the middle");
        let up = -stair.descent.down().as_vec2();
        let axle = (foot.as_vec2() + Vec2::splat(0.5)) * tile;
        let (climbing, _) = leaning(Kind::HandCart, axle, up);
        let (descending, _) = leaning(Kind::HandCart, axle, -up);
        let (across, _) = leaning(Kind::HandCart, axle, up.perp());
        assert!(climbing.abs() > 0.05, "level up the flight: {climbing}");
        assert!(
            descending.abs() > 0.05,
            "level down the flight: {descending}"
        );
        assert!(across.abs() > 0.02, "level across the flight: {across}");
    }

    /// Onto a slope a cart rocks a little past its lean and settles on it,
    /// at every frame rate, a long frame no wilder than a short one.
    #[test]
    fn a_lean_rocks_once_and_settles() {
        let wanted = LEAN_MOST;
        for hz in [30.0, 60.0, 120.0, 240.0, 10.0] {
            let (mut was, mut swing, mut most) = (0.0, 0.0, 0.0_f32);
            for _ in 0..(2.0 * hz) as usize {
                (was, swing) = swung(was, swing, wanted, 1.0 / hz);
                most = most.max(was);
            }
            assert_eq!((was, swing), (wanted, 0.0), "settled at {hz}Hz");
            assert!(most > wanted, "rocked past at {hz}Hz");
            assert!(most < wanted * 1.2, "{most} rocked too far at {hz}Hz");
        }
    }

    #[test]
    fn a_glide_turns_the_short_way_and_arrives() {
        let from = CartPose {
            cart: CartId(0),
            at: Vec2::ZERO,
            heading: 3.0,
            held_by: None,
        };
        let to = CartPose {
            at: Vec2::new(30.0, 0.0),
            heading: -3.0,
            ..from
        };
        let step = ease(from, to, 0.016, GLIDE);
        assert!(
            step.heading > 3.0,
            "it turned the long way, to {}",
            step.heading
        );
        let mut at = from;
        for _ in 0..60 {
            at = ease(at, to, 0.016, GLIDE);
        }
        assert!(
            at.at.distance(to.at) < 0.1,
            "a second on it is at {:?}",
            at.at
        );
    }

    #[test]
    fn a_wheel_standing_still_shows_its_first_pose() {
        assert_eq!(spin(0.0, Kind::HandCart.wheel(), 4), 0);
    }

    #[test]
    fn a_spoke_rolled_round_comes_back_to_the_same_pose() {
        let spoke = 4.0 / POSES_A_TILE;
        let wheel = Kind::HandCart.wheel();
        assert_eq!(spin(spoke * 0.3, wheel, 4), 1);
        assert_eq!(spin(spoke * 1.3, wheel, 4), 1);
        assert_eq!(spin(-spoke * 0.3, wheel, 4), 2);
    }

    #[test]
    fn a_wagons_wheel_turns_as_far_as_it_rolls() {
        let wheel = Kind::Wagon.wheel();
        let spoke = wheel * std::f32::consts::TAU / SPOKES;
        assert_eq!(spin(spoke * 0.3, wheel, 4), 1);
        assert_eq!(spin(spoke * 1.3, wheel, 4), 1);
    }

    #[test]
    fn a_wagons_near_wheels_stand_nearer_than_its_far_ones_at_every_facing() {
        for facing in 0..32 {
            let mut near: Vec<f32> = hubs(Kind::Wagon)
                .0
                .iter()
                .map(|hub| hub_nearer(*hub, facing, 32))
                .collect();
            near.sort_by(f32::total_cmp);
            assert!(near[0] < 0.0 && near[3] > 0.0, "facing {facing}: {near:?}");
            let sum: f32 = near.iter().sum();
            assert!(sum.abs() < 1e-3, "the axle is not between them at {facing}");
        }
        // Shafts toward the camera: the front wheels are the near ones.
        assert!(hub_nearer(Vec2::new(2.865, 1.905), 0, 32) > 0.0);
        assert!(hub_nearer(Vec2::new(-2.865, 1.905), 0, 32) < 0.0);
    }

    #[test]
    fn a_wheel_is_cut_round_its_hub_and_no_wider_than_it_is_round() {
        let cell = 672;
        for facing in 0..32 {
            for hub in hubs(Kind::Wagon).0 {
                let [x, y, w, h] = drawn_in(Kind::Wagon, *hub, facing, 32, cell);
                assert!(x >= 0 && y >= 0 && x + w <= cell as i32 && y + h <= cell as i32);
                let across = (Kind::Wagon.wheel() * 2.0 + 0.62) * 32.0 + 2.0 * INK + 2.0;
                assert!(
                    w as f32 <= across && h as f32 <= across,
                    "{w}x{h} at {facing}"
                );
            }
        }
    }

    #[test]
    fn every_kind_has_its_sheets() {
        for kind in [Kind::HandCart, Kind::Wagon] {
            let [body, wheels, shadow, palette] = sheets(kind);
            assert!(
                [body, wheels, shadow]
                    .iter()
                    .all(|sheet| sheet.starts_with("cart/"))
            );
            assert!(palette.ends_with(".png"));
        }
    }
}
