//! A chair clicked is sat on: the player walks to stand in front of it,
//! facing out, and settles back onto the seat as they sit, the way the
//! crowd takes a bench; a step stands them back up out in front.

use bevy::prelude::*;

use crate::actors::figure::Figure;
use crate::actors::people::{Going, Player};
use crate::actors::select::{Pointed, Press, Usable};
use crate::places::scene::pieces::{Part, Placed};

/// A piece sat on, in its frame (it faces +z, and x is toward the side got
/// in on): where the sitter is, whether its seat runs out on a rail, whether
/// it is round (its frame then turned to face whoever comes to it, and once
/// they are sat swivelled round the other way), where one stands to get in
/// (before the seat where none is given) and steps to from there before
/// sitting back (straight where none is), where a pack is set down and how
/// far it is turned, and where a rifle is stood, leant in toward it.
pub(crate) struct Chair {
    name: &'static str,
    seat: Vec3,
    rail: bool,
    round: bool,
    stand: Option<Vec3>,
    front: Option<Vec3>,
    pub(crate) pack: Vec3,
    pub(crate) pack_turn: f32,
    pub(crate) rifle: Vec3,
}

/// First match wins. The Spaceship Kit's seat is 0.50 m up and 0.67 m deep:
/// sat back, the shins went through its front edge. The cantina's booth
/// bench is 2 m wide, 0.56 m up and its front 0.48 m out, its table's edge
/// 0.35 m past that: one comes in at its end along the gap, steps before
/// the seat, and sits back toward the end, the pack on the seat beside.
/// Its stools are 0.68 m up, 0.58 m across and face nowhere of their own.
const CHAIRS: [Chair; 3] = [
    Chair {
        name: "table__sm_chair",
        seat: Vec3::new(0.5, 0.055, -0.1),
        rail: false,
        round: false,
        stand: Some(Vec3::new(1.45, 0.0, 0.66)),
        front: Some(Vec3::new(0.5, 0.0, 0.66)),
        pack: Vec3::new(-0.3, 0.555, -0.22),
        pack_turn: std::f32::consts::PI,
        rifle: Vec3::new(1.1, 0.0, 0.3),
    },
    Chair {
        name: "sm_stool",
        seat: Vec3::new(0.0, 0.18, -0.05),
        rail: false,
        round: true,
        stand: None,
        front: None,
        pack: Vec3::new(0.55, 0.0, 0.0),
        pack_turn: -std::f32::consts::FRAC_PI_2,
        rifle: Vec3::new(-0.42, 0.0, 0.1),
    },
    Chair {
        name: "sm_chair",
        seat: Vec3::new(0.0, 0.0, -0.01),
        rail: true,
        round: false,
        stand: None,
        front: None,
        pack: Vec3::new(0.62, 0.0, 0.1),
        pack_turn: -std::f32::consts::FRAC_PI_2,
        rifle: Vec3::new(-0.62, 0.0, 0.1),
    },
];

pub(crate) fn chair_of(placed: &Placed) -> Option<&'static Chair> {
    CHAIRS.iter().find(|c| placed.piece.contains(c.name))
}

/// Whether a chair is sat on as it stands: it has no rail, or nothing is
/// before it.
fn open_of(chair: &Chair, open: Option<&Clear>) -> bool {
    !chair.rail || clear(open)
}

/// How a chair standing at `chair` is turned in its own frame for one
/// coming to it from `from`: a round one to face them.
fn facing(kind: &Chair, chair: &Transform, from: Vec3) -> Quat {
    let toward = chair.compute_affine().inverse().transform_point3(from);
    match kind.round && toward.xz().length() > 1e-3 {
        true => Quat::from_rotation_y(toward.x.atan2(toward.z)),
        false => Quat::IDENTITY,
    }
}

/// How far a sitter's chair is turned once they are sat: a round one the
/// other way from how they came to it.
fn swivelled(kind: &Chair, turn: Quat) -> Quat {
    match kind.round {
        true => turn * Quat::from_rotation_y(std::f32::consts::PI),
        false => turn,
    }
}

/// A sitter's chair turned for them, getting in, and once sat.
fn faced(seat: &mut Sitting, kind: &Chair, turn: Quat) {
    seat.turn = turn;
    seat.swivel = swivelled(kind, turn);
}

fn turned(chair: Transform, turn: Quat) -> Transform {
    chair.mul_transform(Transform::from_rotation(turn))
}

/// How far off a chair may be clicked, how far ahead of the seat one stands
/// to sit and gets up to (clear of its frame), how fast one settles between
/// the two, and seconds getting up.
const REACH: f32 = 3.0;
/// How far off a chair may be clicked to be walked to, how near its front
/// one must come to sit, and seconds coming no nearer before giving up.
const WALKS: f32 = 25.0;
const ARRIVED: f32 = 0.3;
const STALLS: f32 = 1.5;
pub(crate) const OUT: f32 = 0.75;
const SETTLES: f32 = 3.0;
pub(crate) const GETS_UP: f32 = 1.5;
/// How far a chair's seat slides back along its rail while someone gets in
/// or out (to the rail's end, clear of the console before it), how far it
/// swivels toward them, how fast, a share a second, and seconds a sitter
/// takes to sit down on it, turned out, before it carries them in.
const SLIDE: f32 = 0.52;
const SWIVEL: f32 = 1.25;
const SLIDES: f32 = 3.0;
const LOWERS: f32 = 0.9;
/// How fast a round seat swivels, a share a second, and how near the step
/// before a seat one comes before sitting back from it.
const SWIVELS: f32 = 2.5;
const ARRIVES: f32 = 0.08;
/// How far before a seat, and at what heights over its floor, something
/// standing keeps it on its rail.
const LOOKS: f32 = 1.0;
const LOOKS_AT: [f32; 2] = [0.45, 0.8];
const STEPS: [KeyCode; 9] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
];

/// The player standing, free to sit.
type Standing<'a> = (Entity, &'a mut Transform, &'a mut Figure);
type Free = (
    With<Player>,
    Without<Sitting>,
    Without<crate::craft::ship::Aboard>,
);

pub struct SeatPlugin;

impl Plugin for SeatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SitPlayer>()
            .add_observer(usable)
            .add_systems(
                Update,
                (rail, look, choose, arrive, asked, company, slide, hold)
                    .chain()
                    .in_set(crate::base::Phase::Sit),
            );
    }
}

/// On the ally going to sit by her leader sat: the chair, the side she
/// gets in on, how it is turned for her, where she stands to sit, and
/// seconds she has been on her way.
#[derive(Component, Debug)]
pub struct Joining {
    chair: Entity,
    side: f32,
    turn: Quat,
    pub stand: Vec3,
    since: f32,
}

/// Metres off her leader's chair the ally takes one, how near where she
/// stands to sit she comes, and seconds on her way before she sits from
/// where she has got to, or gives up.
const KEEPS_BY: f32 = 6.0;
const JOINS: f32 = 0.35;
const JOINS_AFTER: f32 = 6.0;
const GIVES_UP: f32 = 15.0;

/// The ally sits when her leader does, off the starship, on the free chair
/// nearest theirs, and gets up when they do.
#[allow(clippy::type_complexity)]
fn company(
    mut commands: Commands,
    time: Res<Time>,
    rig: Option<Res<crate::craft::launch::Rig>>,
    leader: Query<&Sitting, (With<Player>, Without<crate::actors::people::Ally>)>,
    mut allies: Query<
        (
            Entity,
            &mut Transform,
            &mut Figure,
            Option<&mut Sitting>,
            Option<&mut Joining>,
        ),
        (With<crate::actors::people::Ally>, Without<Player>),
    >,
    chairs: Query<(Entity, &Placed, &GlobalTransform, Option<&Clear>, &ChildOf)>,
    taken: Query<&Sitting, Without<crate::actors::people::Ally>>,
) {
    let aboard = |chair: Entity| {
        rig.as_ref().is_some_and(|rig| {
            chairs
                .get(chair)
                .is_ok_and(|(.., parent)| parent.parent() == rig.hull)
        })
    };
    let lead = leader
        .single()
        .ok()
        .filter(|s| s.rising.is_none() && !aboard(s.chair));
    for (ally, mut at, mut figure, sitting, joining) in &mut allies {
        if let Some(mut sat) = sitting {
            if lead.is_none() && sat.rising.is_none() && !aboard(sat.chair) {
                sat.rising = Some(GETS_UP);
            }
            continue;
        }
        let Some(lead) = lead else {
            if joining.is_some() {
                commands.entity(ally).remove::<Joining>();
            }
            continue;
        };
        let free = |chair: Entity| chair != lead.chair && taken.iter().all(|s| s.chair != chair);
        let Some(mut joining) = joining else {
            let Ok((_, _, by, _, _)) = chairs.get(lead.chair) else {
                continue;
            };
            let by = by.translation();
            let found = chairs
                .iter()
                .filter(|(chair, _, there, _, _)| {
                    free(*chair) && !aboard(*chair) && there.translation().distance(by) < KEEPS_BY
                })
                .filter_map(|(chair, placed, there, open, _)| {
                    let kind = chair_of(placed)?;
                    let there = there.compute_transform();
                    let turn = facing(kind, &there, at.translation);
                    let there = turned(there, turn);
                    let side = side_of(&there, at.translation);
                    let stand = approach(placed, there, side, open_of(kind, open))?;
                    Some((chair, side, turn, stand, there.translation.distance(by)))
                })
                .min_by(|a, b| a.4.total_cmp(&b.4));
            if let Some((chair, side, turn, stand, _)) = found {
                commands.entity(ally).insert(Joining {
                    chair,
                    side,
                    turn,
                    stand,
                    since: 0.0,
                });
            }
            continue;
        };
        joining.since += time.delta_secs();
        let near = at.translation.xz().distance(joining.stand.xz());
        if !free(joining.chair) || joining.since > GIVES_UP {
            commands.entity(ally).remove::<Joining>();
            continue;
        }
        if near > JOINS && !(joining.since > JOINS_AFTER && near < REACH) {
            continue;
        }
        let Ok((chair, placed, there, open, _)) = chairs.get(joining.chair) else {
            continue;
        };
        let Some(kind) = chair_of(placed) else {
            continue;
        };
        let there = turned(there.compute_transform(), joining.turn);
        let Some(mut seat) = seat_of(chair, placed, there, joining.side) else {
            continue;
        };
        faced(&mut seat, kind, joining.turn);
        if let Some(stand) = approach(placed, there, joining.side, open_of(kind, open)) {
            at.translation = stand;
        }
        figure.speed = 0.0;
        figure.seated = false;
        commands.entity(ally).remove::<Joining>().insert(seat);
    }
}

/// Asks the player be sat, from outside a click (a story's row, say): on
/// `chair`, or on the nearest free chair of the starship's, or of any where
/// there is none. They are put at its front and sit from there.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct SitPlayer {
    pub chair: Option<Entity>,
}

/// On a figure sitting, or getting in or up: the chair, where its seat has
/// them and the way it faces, the side of the chair they get in on (its +x,
/// one, or -x), how far they are with it, and seconds left getting up.
#[derive(Component, Debug, Clone, Copy)]
pub struct Sitting {
    pub chair: Entity,
    pub at: Vec3,
    pub yaw: f32,
    pub side: f32,
    pub rising: Option<f32>,
    /// How far the sitter still is from where they are going, eased away.
    /// They are put there and this off it each frame, so a chair borne at
    /// speed bears them: eased after it, they trailed a flown ship by twenty
    /// metres and sat out in the air beside it.
    pub off: Vec3,
    /// How the chair is turned in its own frame for them, and how once
    /// they are sat.
    pub turn: Quat,
    pub swivel: Quat,
    phase: Phase,
    /// Where they were last going.
    to_seat: Option<Leg>,
}

/// Where a sitter is going: where they stand to get in, the step before the
/// seat, or the seat.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Leg {
    Stand,
    Front,
    Seat,
}

/// Getting in: standing before the seat as it turns out to them, then
/// sitting down on it there, then sat, borne back in with it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Turning,
    Lowering(f32),
    Sat,
}

impl Sitting {
    fn ahead(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn front(&self) -> Vec3 {
        self.at + self.ahead() * OUT
    }

    /// Whether the seat is out for them: getting in or up.
    fn out(&self) -> bool {
        self.rising.is_some() || self.phase != Phase::Sat
    }

    /// Whether they are down in the seat.
    pub fn sat(&self) -> bool {
        self.phase == Phase::Sat && self.rising.is_none()
    }
}

/// The player on its way to sit on a chair: the side it gets in on, and how
/// near it has come and for how long no nearer.
#[derive(Component, Debug)]
struct Bound {
    chair: Entity,
    side: f32,
    turn: Quat,
    nearest: f32,
    stalled: f32,
}

fn usable(add: On<Add<Placed>>, placed: Query<&Placed>, mut commands: Commands) {
    if let Ok(placed) = placed.get(add.entity)
        && chair_of(placed).is_some()
    {
        let name = crate::places::scene::hover::title(&placed.piece);
        commands.entity(add.entity).insert(Usable(name));
    }
}

/// The seat's pose on its rail run all the way out, turned to `side`; a
/// chair with nothing before it is sat on as it stands.
fn out_pose(side: f32, clear: bool) -> Transform {
    match clear {
        true => Transform::IDENTITY,
        false => Transform::from_translation(Vec3::NEG_Z * SLIDE)
            .with_rotation(Quat::from_rotation_y(side * SWIVEL)),
    }
}

/// On a chair once its parts are solid: whether nothing stands before its
/// seat.
#[derive(Component, Debug, Clone, Copy)]
pub struct Clear(pub bool);

/// Whether a chair is `Clear`, as far as is known: unlooked, it runs out.
pub(crate) fn clear(chair: Option<&Clear>) -> bool {
    chair.is_some_and(|c| c.0)
}

/// What stands before each chair near the player, looked once.
#[allow(clippy::type_complexity)]
fn look(
    mut commands: Commands,
    spatial: avian3d::prelude::SpatialQuery,
    player: Query<&Transform, With<Player>>,
    chairs: Query<(Entity, &Placed, &GlobalTransform), (With<Slide>, Without<Clear>)>,
    parts: Query<&Part>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let props = avian3d::prelude::SpatialQueryFilter::from_mask(crate::places::solid::Layer::Prop);
    for (chair, placed, at) in &chairs {
        let at = at.compute_transform();
        let Some(seat) = seat_of(chair, placed, at, 1.0) else {
            continue;
        };
        if seat.at.distance(player.translation) > WALKS {
            continue;
        }
        let own = |e: Entity| parts.get(e).is_ok_and(|p| p.0 == chair);
        let (Ok(up), Ok(ahead)) = (Dir3::new(at.rotation * Vec3::Y), Dir3::new(seat.ahead()))
        else {
            continue;
        };
        // Its own parts not yet solid, nothing else would be found either.
        if spatial
            .cast_ray_predicate(seat.at + up * 1.5, -up, 2.0, true, &props, &own)
            .is_none()
        {
            continue;
        }
        let blocked = LOOKS_AT.iter().any(|h| {
            spatial
                .cast_ray_predicate(seat.at + up * *h, ahead, LOOKS, true, &props, &|e| !own(e))
                .is_some()
        });
        commands.entity(chair).insert(Clear(!blocked));
    }
}

/// The side of a chair standing at `chair` that a place is on.
pub(crate) fn side_of(chair: &Transform, place: Vec3) -> f32 {
    let local = chair.compute_affine().inverse().transform_point3(place);
    if local.x < 0.0 { -1.0 } else { 1.0 }
}

/// Where one stands to sit on a chair standing at `chair`, getting in on
/// `side`: where it says, or before its seat run out and turned to them.
pub(crate) fn approach(placed: &Placed, chair: Transform, side: f32, clear: bool) -> Option<Vec3> {
    if let Some(stand) = chair_of(placed)?.stand {
        return Some(chair.transform_point(stand * Vec3::new(side, 1.0, 1.0)));
    }
    seat_of(
        Entity::PLACEHOLDER,
        placed,
        chair.mul_transform(out_pose(side, clear)),
        side,
    )
    .map(|s| s.front())
}

/// On a chair: how far its seat is slid back and swivelled, nought to one,
/// to which side, and the seat's pose on its rail, in the chair's frame.
#[derive(Component, Debug, Default)]
pub struct Slide {
    share: f32,
    side: f32,
    pose: Transform,
}

/// A chair's seat slides back along its rail (`bake/chair_rails.py` split
/// the two), swivelling toward whoever gets in or out, and comes forward
/// and straight once they are sat or gone. The rail stays where it is.
#[allow(clippy::type_complexity)]
fn slide(
    time: Res<Time>,
    sitters: Query<(&Sitting, &Transform)>,
    mut chairs: Query<(Entity, &mut Slide, Option<&Clear>)>,
    children: Query<&Children>,
    mut seats: Query<(&Name, &mut Transform), Without<Sitting>>,
) {
    let ease = 1.0 - (-SLIDES * time.delta_secs()).exp();
    for (chair, mut slid, open) in &mut chairs {
        let getting = sitters.iter().find(|(s, _)| s.chair == chair && s.out());
        // Turned toward the side they come from, as they start to.
        if let Some((seat, _)) = getting
            && slid.share < 0.05
        {
            slid.side = seat.side;
        }
        let wanted = if getting.is_some() { 1.0 } else { 0.0 };
        let share = slid.share + (wanted - slid.share) * ease;
        let share = if clear(open) || (share - wanted).abs() < 1e-3 {
            wanted
        } else {
            share
        };
        if share == slid.share && share == 0.0 {
            continue;
        }
        slid.share = share;
        // Eased in and out along the rail; turned most as it comes back.
        let along = share * share * (3.0 - 2.0 * share);
        let out = out_pose(slid.side, clear(open));
        slid.pose = Transform::from_translation(out.translation * along)
            .with_rotation(Quat::IDENTITY.slerp(out.rotation, along));
        for node in children.iter_descendants(chair) {
            if let Ok((name, mut at)) = seats.get_mut(node)
                && name.as_str() == "seat"
                && *at != slid.pose
            {
                *at = slid.pose;
            }
        }
    }
}

/// A chair's rail, once, as it is placed: of the city's thousands of
/// placements, only its chairs are looked at each frame.
fn rail(mut commands: Commands, placed: Query<(Entity, &Placed), Added<Placed>>) {
    for (chair, placed) in &placed {
        if chair_of(placed).is_some_and(|c| c.rail) {
            commands.entity(chair).insert(Slide {
                side: 1.0,
                ..default()
            });
        }
    }
}

/// Where on a placed chair one sits, if it is one.
pub(crate) fn seat_of(chair: Entity, placed: &Placed, at: Transform, side: f32) -> Option<Sitting> {
    let offset = chair_of(placed)?.seat * Vec3::new(side, 1.0, 1.0);
    let ahead = at.rotation * Vec3::Z * at.scale.z.signum();
    Some(Sitting {
        chair,
        at: at.translation + at.rotation * (offset * at.scale.abs()),
        yaw: (-ahead.x).atan2(-ahead.z),
        side,
        rising: None,
        off: Vec3::ZERO,
        turn: Quat::IDENTITY,
        swivel: Quat::IDENTITY,
        phase: Phase::Turning,
        to_seat: None,
    })
}

/// A chair's seat, with the chair and where it stands.
fn seated<'a>(
    chair: Entity,
    placed: &'a Placed,
    at: &GlobalTransform,
    open: Option<&Clear>,
    from: Vec3,
) -> Option<((&'a Placed, Transform, bool), Sitting)> {
    let kind = chair_of(placed)?;
    let at = at.compute_transform();
    let turn = facing(kind, &at, from);
    let at = turned(at, turn);
    let mut seat = seat_of(chair, placed, at, 1.0)?;
    faced(&mut seat, kind, turn);
    Some(((placed, at, open_of(kind, open)), seat))
}

/// The player put before `chair`'s seat to sit, on the side they stand.
fn sit(
    commands: &mut Commands,
    player: Entity,
    at: &mut Transform,
    figure: &mut Figure,
    (placed, chair, open): (&Placed, Transform, bool),
    mut seat: Sitting,
) {
    let side = side_of(&chair, at.translation);
    if let Some(sided) = seat_of(seat.chair, placed, chair, side) {
        seat = Sitting {
            turn: seat.turn,
            swivel: seat.swivel,
            ..sided
        };
    }
    if let Some(stand) = approach(placed, chair, side, open) {
        at.translation = stand;
    }
    figure.speed = 0.0;
    figure.seated = false;
    commands.entity(player).insert(seat);
}

#[allow(clippy::too_many_arguments)]
fn choose(
    mut commands: Commands,
    press: Res<Press>,
    pointed: Res<Pointed>,
    chairs: Query<(Entity, &Placed, &GlobalTransform, Option<&Clear>)>,
    player: Query<Standing, Free>,
) {
    let (Some(piece), Ok((who, stood, _))) = (pointed.clicked(&press), player.single()) else {
        return;
    };
    let Some((placed, chair, seat, open)) =
        chairs
            .get(piece)
            .ok()
            .and_then(|(chair, placed, at, open)| {
                let kind = chair_of(placed)?;
                let at = at.compute_transform();
                let turn = facing(kind, &at, stood.translation);
                let at = turned(at, turn);
                let side = side_of(&at, stood.translation);
                let mut seat = seat_of(chair, placed, at, side)?;
                faced(&mut seat, kind, turn);
                Some((placed, at, seat, open_of(kind, open)))
            })
    else {
        return;
    };
    if seat.at.distance(stood.translation) > WALKS {
        return;
    }
    let side = seat.side;
    let Some(stand) = approach(placed, chair, side, open) else {
        return;
    };
    commands.entity(who).insert((
        Going(stand),
        Bound {
            chair: seat.chair,
            side,
            turn: seat.turn,
            nearest: f32::MAX,
            stalled: 0.0,
        },
    ));
}

/// The player walking to a chair sits on it once before it, or close and
/// coming no nearer; a step, or the chair taken, calls it off.
#[allow(clippy::type_complexity)]
fn arrive(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    chairs: Query<(&Placed, &GlobalTransform, Option<&Clear>)>,
    taken: Query<&Sitting>,
    mut player: Query<(Entity, &mut Transform, &mut Figure, &mut Going, &mut Bound), Free>,
) {
    let Ok((who, mut stood, mut figure, mut going, mut bound)) = player.single_mut() else {
        return;
    };
    let found = chairs.get(bound.chair).ok().and_then(|(placed, at, open)| {
        let kind = chair_of(placed)?;
        let at = turned(at.compute_transform(), bound.turn);
        let mut seat = seat_of(bound.chair, placed, at, bound.side)?;
        faced(&mut seat, kind, bound.turn);
        Some((placed, at, seat, open_of(kind, open)))
    });
    let Some((placed, chair, seat, open)) =
        found.filter(|_| !keys.any_pressed(STEPS) && taken.iter().all(|s| s.chair != bound.chair))
    else {
        commands.entity(who).remove::<(Going, Bound)>();
        return;
    };
    if let Some(stand) = approach(placed, chair, bound.side, open) {
        going.0 = stand;
    }
    let off = going.0.xz().distance(stood.translation.xz());
    if off < bound.nearest - 0.05 {
        bound.nearest = off;
        bound.stalled = 0.0;
    } else {
        bound.stalled += time.delta_secs();
    }
    let stuck = bound.stalled > STALLS;
    if off <= ARRIVED || (stuck && seat.at.distance(stood.translation) <= REACH) {
        commands.entity(who).remove::<(Going, Bound)>();
        sit(
            &mut commands,
            who,
            &mut stood,
            &mut figure,
            (placed, chair, open),
            seat,
        );
    } else if stuck {
        commands.entity(who).remove::<(Going, Bound)>();
    }
}

/// A `SitPlayer` answered, if the player is free to sit and the chair is.
#[allow(clippy::too_many_arguments)]
fn asked(
    mut commands: Commands,
    mut asks: MessageReader<SitPlayer>,
    rig: Option<Res<crate::craft::launch::Rig>>,
    chairs: Query<(Entity, &Placed, &GlobalTransform, &ChildOf, Option<&Clear>)>,
    taken: Query<&Sitting>,
    mut player: Query<Standing, Free>,
) {
    for ask in asks.read() {
        let Ok((who, mut stood, mut figure)) = player.single_mut() else {
            continue;
        };
        let free = |e: Entity| taken.iter().all(|s| s.chair != e);
        let ship = |parent: &ChildOf| rig.as_ref().is_some_and(|r| parent.parent() == r.hull);
        let seat = match ask.chair {
            Some(chair) => chairs.get(chair).ok().filter(|_| free(chair)).and_then(
                |(e, placed, at, _, open)| seated(e, placed, at, open, stood.translation),
            ),
            None => {
                let any_ship = chairs.iter().any(|(e, _, _, p, _)| ship(p) && free(e));
                chairs
                    .iter()
                    .filter(|(e, _, _, p, _)| free(*e) && (!any_ship || ship(p)))
                    .filter_map(|(e, placed, at, _, open)| {
                        seated(e, placed, at, open, stood.translation)
                    })
                    .min_by(|a, b| {
                        a.1.at
                            .distance_squared(stood.translation)
                            .total_cmp(&b.1.at.distance_squared(stood.translation))
                    })
            }
        };
        match seat {
            Some((chair, seat)) => sit(&mut commands, who, &mut stood, &mut figure, chair, seat),
            None => warn!("seat: asked to sit, and no free chair {:?}", ask.chair),
        }
    }
}

/// Sat, a figure settles back onto the seat, wherever the chair is borne;
/// getting up, out in front of it, and free once up. The player rises on a
/// step, but not while the ship they sit in is closing up or opening; flown,
/// only on F, leaving the helm to the ship.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hold(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    launch: Option<Res<crate::craft::launch::Launch>>,
    chairs: Query<
        (
            &Placed,
            &Transform,
            Option<&ChildOf>,
            Option<&Slide>,
            Option<&Clear>,
        ),
        Without<Sitting>,
    >,
    bearers: Query<(&Transform, Option<&ChildOf>), (Without<Sitting>, Without<Placed>)>,
    mut sitters: Query<
        (
            Entity,
            &mut Transform,
            &mut Figure,
            &mut Sitting,
            Has<Player>,
            Has<crate::craft::ship::Aboard>,
        ),
        Without<Placed>,
    >,
) {
    let dt = time.delta_secs();
    let moving = launch.is_some_and(|l| l.moving());
    // Up the chain of what bears the chair, as each was just moved.
    let borne = |mut at: Transform, mut by: Option<Entity>| {
        while let Some(parent) = by {
            let Ok((up, next)) = bearers.get(parent) else {
                break;
            };
            at = up.mul_transform(at);
            by = next.map(ChildOf::parent);
        }
        at
    };
    for (who, mut at, mut figure, mut seat, player, flying) in &mut sitters {
        let held = moving || flying;
        // Where the seat is this frame, and where it is run all the way out,
        // off what bears the chair as it was just moved: its drawn place is a
        // frame behind, and a flown ship left its sitter.
        let Ok((placed, local, bearer, slid, open)) = chairs.get(seat.chair) else {
            continue;
        };
        let bearer = bearer.map(ChildOf::parent);
        let Some(kind) = chair_of(placed) else {
            continue;
        };
        let open = open_of(kind, open);
        let local = turned(*local, seat.turn);
        let pose = slid.map_or(Transform::IDENTITY, |s| s.pose);
        let (Some(now), Some(out), Some(stand)) = (
            seat_of(
                seat.chair,
                placed,
                borne(local.mul_transform(pose), bearer),
                seat.side,
            ),
            seat_of(
                seat.chair,
                placed,
                borne(local.mul_transform(out_pose(seat.side, open)), bearer),
                seat.side,
            ),
            approach(placed, borne(local, bearer), seat.side, open),
        ) else {
            continue;
        };
        (seat.at, seat.yaw) = (now.at, now.yaw);
        let front = kind
            .front
            .map(|f| borne(local, bearer).transform_point(f * Vec3::new(seat.side, 1.0, 1.0)));
        // A round seat swivels round once they are sat, and back before
        // they get up or while they get down.
        let faced = swivelled(kind, seat.swivel);
        let wanted = match seat.sat() {
            true => seat.swivel,
            false => faced,
        };
        seat.turn = seat.turn.slerp(wanted, 1.0 - (-SWIVELS * dt).exp());
        let turned_back = seat.turn.angle_between(faced) < 0.05;
        let ready = slid.is_none_or(|s| s.share >= 0.97);
        let leaves = match flying {
            true => !moving && keys.just_pressed(KeyCode::KeyF),
            false => !held && keys.any_just_pressed(STEPS),
        };
        if player && seat.sat() && leaves {
            seat.rising = Some(GETS_UP);
        }
        // Where they go (the stand, the step before the seat, the seat), and
        // the way they face.
        let (place, leg, yaw) = match (seat.rising, seat.phase) {
            // Up: once the seat is out and turned back, they step before it,
            // then to where they stand, and are free.
            (Some(_), _) if !(ready && turned_back) => (now.at, Leg::Seat, now.yaw),
            (Some(left), _) if left - dt <= 0.0 => {
                at.translation = stand;
                figure.seated = false;
                commands.entity(who).remove::<Sitting>();
                continue;
            }
            (Some(left), _) => {
                seat.rising = Some(left - dt);
                match front {
                    Some(front) if left > GETS_UP / 2.0 => (front, Leg::Front, now.yaw),
                    _ => (stand, Leg::Stand, out.yaw),
                }
            }
            // In: they wait before the seat as it turns out to them, or step
            // before it, sit on it there, and are borne in with it.
            (None, Phase::Turning) => {
                let (there, leg, yaw) = match front {
                    Some(front) => (front, Leg::Front, now.yaw),
                    None => (stand, Leg::Stand, out.yaw),
                };
                let arrived =
                    front.is_none() || (seat.to_seat == Some(leg) && seat.off.length() < ARRIVES);
                if ready && arrived {
                    seat.phase = Phase::Lowering(0.0);
                }
                (there, leg, yaw)
            }
            (None, Phase::Lowering(t)) => {
                seat.phase = match t + dt >= LOWERS {
                    true => Phase::Sat,
                    false => Phase::Lowering(t + dt),
                };
                (now.at, Leg::Seat, now.yaw)
            }
            (None, Phase::Sat) => (now.at, Leg::Seat, now.yaw),
        };
        // Going somewhere new, they set off from where they stand.
        if seat.to_seat != Some(leg) {
            seat.off = at.translation - place;
            seat.to_seat = Some(leg);
        }
        seat.off *= (-SETTLES * dt).exp();
        at.translation = place + seat.off;
        figure.speed = 0.0;
        figure.yaw = yaw;
        figure.seated = leg == Leg::Seat;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::scene::pieces::Role;

    fn sat_on(chair: Entity) -> Sitting {
        Sitting {
            chair,
            at: Vec3::ZERO,
            yaw: 0.0,
            side: 1.0,
            rising: None,
            off: Vec3::ZERO,
            turn: Quat::IDENTITY,
            swivel: Quat::IDENTITY,
            phase: Phase::Sat,
            to_seat: None,
        }
    }

    #[test]
    fn a_player_sat_gets_their_stamina_back() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_systems(Update, crate::actors::people::rest);
        let mut vitals = crate::actors::vitals::Vitals::adventurer();
        vitals.stamina.spend(vitals.stamina.most);
        let player = app
            .world_mut()
            .spawn((Player, vitals, sat_on(Entity::PLACEHOLDER)))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        app.update();
        let stamina = app
            .world()
            .get::<crate::actors::vitals::Vitals>(player)
            .unwrap()
            .stamina;
        assert!(stamina.now > 0.0, "{stamina:?}");
    }

    #[test]
    fn a_player_sat_while_stunned_does_not_stay_stunned() {
        let mut app = App::new();
        app.add_systems(Update, crate::actors::people::steady);
        let mut figure = Figure::default();
        figure.stun(4.0);
        let player = (app.world_mut())
            .spawn((Player, figure, sat_on(Entity::PLACEHOLDER)))
            .id();
        app.update();
        assert_eq!(app.world().get::<Figure>(player).unwrap().stunned, None);
    }

    /// Asked to sit, from outside a click, the player is put before the
    /// nearest free chair's seat, run out to them, to sit once it is.
    #[test]
    fn a_player_asked_to_sit_takes_the_nearest_free_chair() {
        let mut app = App::new();
        app.add_message::<SitPlayer>().add_systems(Update, asked);
        let chair = |app: &mut App, x: f32| {
            let at = Transform::from_xyz(x, 0.0, 0.0);
            let bearer = app.world_mut().spawn(Transform::IDENTITY).id();
            app.world_mut()
                .spawn((
                    Placed {
                        piece: "cockpit__sm_chair".into(),
                        role: Role::City,
                    },
                    at,
                    GlobalTransform::from(at),
                    ChildOf(bearer),
                ))
                .id()
        };
        let near = chair(&mut app, 2.0);
        chair(&mut app, 9.0);
        let player = app
            .world_mut()
            .spawn((Player, Figure::default(), Transform::IDENTITY))
            .id();
        app.world_mut().write_message(SitPlayer { chair: None });
        app.update();
        let sat = app.world().get::<Sitting>(player).expect("sat");
        assert_eq!(sat.chair, near);
        // Stood before the seat, not yet down: it turns out to them first.
        assert!(!app.world().get::<Figure>(player).unwrap().seated);
        assert!(!sat.sat());
        let at = app.world().get::<Transform>(player).unwrap().translation;
        let stand = sat.at + out_pose(sat.side, false).translation;
        assert!(at.distance(stand) < OUT + 0.1, "{at} vs {stand}");
    }

    /// Run out, the seat is at the rail's end and turned to the side one
    /// gets in on, so one stands clear of what is before the chair.
    #[test]
    fn the_seat_runs_out_and_turns_to_the_side_got_in_on() {
        let placed = Placed {
            piece: "cockpit__sm_chair".into(),
            role: Role::City,
        };
        let chair = Transform::IDENTITY;
        for side in [1.0, -1.0] {
            let stand = approach(&placed, chair, side, false).expect("a chair");
            // Back along the rail and out to that side.
            assert!(stand.z < OUT - SLIDE + 0.05, "{stand}");
            assert!(stand.x * side > 0.5, "{side}: {stand}");
            assert_eq!(side_of(&chair, stand), side);
        }
    }

    /// With nothing before it, a chair is sat on as it stands: one stands
    /// straight out in front of it, from either side.
    #[test]
    fn a_clear_chair_is_not_run_out() {
        let placed = Placed {
            piece: "cockpit__sm_chair".into(),
            role: Role::City,
        };
        let chair = Transform::IDENTITY;
        for side in [1.0, -1.0] {
            let stand = approach(&placed, chair, side, true).expect("a chair");
            assert!(
                stand.x.abs() < 0.01 && (stand.z - OUT).abs() < 0.05,
                "{side}: {stand}"
            );
        }
        assert_eq!(out_pose(1.0, true), Transform::IDENTITY);
    }

    /// A stool faces nowhere of its own: one sits back onto it facing the
    /// way they came, standing before it, and it swivels them round the
    /// other way once they are sat.
    #[test]
    fn a_stool_is_sat_on_from_before_it_and_swivelled_round() {
        let placed = Placed {
            piece: "table__sm_stool_01".into(),
            role: Role::City,
        };
        let kind = chair_of(&placed).expect("a stool");
        let stool = Transform::from_xyz(4.0, 0.0, 1.0).with_rotation(Quat::from_rotation_y(0.7));
        for from in [Vec3::new(4.0, 0.0, 3.0), Vec3::new(1.0, 0.0, 1.0)] {
            let turn = facing(kind, &stool, from);
            let at = turned(stool, turn);
            let seat = seat_of(Entity::PLACEHOLDER, &placed, at, 1.0).expect("a stool");
            let toward = (from - stool.translation).normalize();
            assert!(seat.ahead().dot(toward) > 0.99, "{from}: {}", seat.ahead());
            let stand = approach(&placed, at, 1.0, true).expect("a stool");
            assert!(
                stand.distance(from) < from.distance(stool.translation),
                "{from}: {stand}"
            );
            let round = turned(stool, swivelled(kind, turn));
            let sat = seat_of(Entity::PLACEHOLDER, &placed, round, 1.0).expect("a stool");
            assert!(sat.ahead().dot(toward) < -0.99, "{from}: {}", sat.ahead());
        }
    }

    fn bench_front(side: f32) -> Vec3 {
        CHAIRS[0].front.expect("a step before the seat") * Vec3::new(side, 1.0, 1.0)
    }

    /// A booth bench, its table close before it, is got into from the end
    /// one comes from and sat toward it, back from the table's edge, and
    /// the pack goes on the seat beside.
    #[test]
    fn a_booth_bench_is_slid_into_from_its_end() {
        let placed = Placed {
            piece: "table__sm_chair".into(),
            role: Role::City,
        };
        let chair = Transform::IDENTITY;
        for side in [1.0, -1.0] {
            let stand = approach(&placed, chair, side, false).expect("a bench");
            assert!(stand.x * side > 1.2, "{side}: {stand}");
            let front = bench_front(side);
            assert!((stand.z - front.z).abs() < 1e-4, "along the gap: {stand}");
            assert!(front.z > 0.48 + 0.15, "clear of the bench: {front}");
            let seat = seat_of(Entity::PLACEHOLDER, &placed, chair, side).expect("a bench");
            assert!(
                seat.at.x * side > 0.3 && seat.at.z < -0.05,
                "{side}: {}",
                seat.at
            );
            let bench = chair_of(&placed).expect("a bench");
            assert!(!bench.rail);
            assert!(bench.pack.x < 0.0 && bench.pack.y > 0.5);
        }
    }
}
