//! The crew aboard the starship. The player's companion goes where they go
//! in it: walking aboard as the player does, along the ship's ways (the
//! ramp, the hold, then the passenger deck or the stairs up to the cockpit),
//! keeping with them inside, and walking back down when they leave. The
//! city's nav knows nothing of the inside of the ship. Once the player sits,
//! the companion takes the free seat aboard nearest them, and gets up when
//! they do; the ship is not launched until they are sat. On the way they
//! stand on whatever floor is under them, as any walker does.

use bevy::prelude::*;

use crate::actors::figure::Figure;
use crate::actors::people::{Ally, Player};
use crate::craft::launch::{Launch, Rig};
use crate::craft::seat::{Clear, GETS_UP, Sitting, approach, clear, seat_of, side_of};
use crate::places::scene::pieces::Placed;
use crate::places::solid::{Body, STEP, Solids};

/// The ship's ways, in its frame, on its floors: off the foot of the ramp,
/// its foot and top, the hold; from the hold to the passenger deck, and up
/// the stairs along the upper deck to the cockpit. `LINKS` joins them.
pub(crate) const WAYS: [Vec3; 13] = [
    Vec3::new(5.07, 0.84, -27.0),
    Vec3::new(5.07, 0.84, -21.0),
    Vec3::new(5.07, 3.32, -13.6),
    Vec3::new(5.07, 3.58, -6.5),
    Vec3::new(6.4, 3.62, -1.0),
    Vec3::new(6.4, 4.18, 2.6),
    Vec3::new(3.4, 3.56, -5.2),
    Vec3::new(3.4, 6.68, 2.6),
    Vec3::new(4.2, 6.68, 8.0),
    Vec3::new(3.75, 6.68, 14.5),
    Vec3::new(4.5, 6.81, 17.0),
    Vec3::new(4.6, 6.84, 20.0),
    Vec3::new(5.0, 6.83, 26.0),
];
pub(crate) const LINKS: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 4),
    (4, 5),
    (3, 6),
    (6, 7),
    (7, 8),
    (8, 9),
    (9, 10),
    (10, 11),
    (11, 12),
];
/// Where the ways start, outside, and the foot of the ramp.
pub(crate) const OUTSIDE: usize = 0;
const RAMP_FOOT: usize = 1;
/// Over this height in the ship's frame, within its footprint, one is
/// aboard: on the ramp or past it.
const ABOARD_OVER: f32 = 1.4;
/// Seconds the player must have been aboard, or off, before a companion
/// goes after them: stepping off the ramp and back is not leaving.
const BOARDS_AFTER: f32 = 0.4;
const LEAVES_AFTER: f32 = 1.5;
/// Metres a second a companion goes aboard, jogging, and at most when
/// keeping up inside; how near a point is reached; how far off the ramp a
/// companion is put at its foot rather than run all the way.
const WALK: f32 = 4.0;
const BROUGHT: f32 = 40.0;
const REACHED: f32 = 0.15;
/// How fast a companion's pace eases to what they want, a second; how fast
/// they turn walking, and standing to face the player.
const PACE: f32 = 4.0;
const TURNS: f32 = 10.0;
const LOOKS: f32 = 2.0;
/// The least pace a companion walks to close a gap with the player stood.
const STROLL: f32 = 1.1;
/// How much a floor's height counts against nearness in choosing a way
/// point: the decks lie over one another.
const STOREY: f32 = 3.0;

pub struct CrewPlugin;

impl Plugin for CrewPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SitAlly>().add_systems(
            Update,
            (asked, call, board, keep)
                .chain()
                .in_set(crate::base::Phase::Board),
        );
    }
}

/// Asks a companion aboard and sat, from outside (a story's row, say): on
/// `chair`, or the free passenger seat nearest the player's, or theirs. They
/// walk aboard as they would; `ready` says when they are sat. Sat before the
/// player is, they get up again as the player is not aboard: sit the player
/// first.
#[derive(Message, Clone, Copy, Debug)]
pub struct SitAlly {
    pub who: Entity,
    pub chair: Option<Entity>,
}

/// On a companion walking a way in the ship's frame, and what then.
#[derive(Component, Debug)]
pub struct Boarding {
    way: Vec<Vec3>,
    then: Then,
}

impl Boarding {
    /// Brought to the end of the way at once: the walk jumps a long way.
    pub fn bring(&mut self) {
        let last = self.way.pop();
        self.way.clear();
        self.way.extend(last);
    }
}

#[derive(Debug, Clone, Copy)]
enum Then {
    /// On this chair, getting in on this side of it.
    Sit(Entity, f32),
    Stay,
    Leave,
}

/// On a companion inside the ship, keeping with the player there.
#[derive(Component, Debug)]
pub struct Inside;

/// How a companion keeps company, theirs alone and made once from who they
/// are: the gaps they are easy at, how long they take to notice the player
/// setting off or stopping, the side they keep to and how far out, and
/// their own stride against the player's. Inside the band they walk their
/// own pace and the gap drifts as it will; only out of it do they close it
/// or fall back. The middle of the band wanders slowly, as attention does.
#[derive(Component, Debug, Clone)]
pub struct Manner {
    pub near: f32,
    pub far: f32,
    pub reaction: f32,
    pub side: f32,
    pub aside: f32,
    pub stride: f32,
    seed: f32,
    /// Seconds the player has stood off, or settled, unanswered.
    noticed: f32,
}

/// A share nought to one, the same for the same seed and key.
fn unit(seed: f32, key: f32) -> f32 {
    ((seed * 12.9898 + key * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

impl Manner {
    pub fn of(seed: u64) -> Self {
        let seed = (seed % 10_007) as f32 + 0.5;
        let near = 1.3 + 0.5 * unit(seed, 1.0);
        Self {
            near,
            far: near + 1.0 + 0.8 * unit(seed, 2.0),
            reaction: 0.25 + 0.45 * unit(seed, 3.0),
            side: if unit(seed, 4.0) < 0.5 { -1.0 } else { 1.0 },
            aside: 0.4 + 0.5 * unit(seed, 5.0),
            stride: -0.08 + 0.16 * unit(seed, 6.0),
            seed,
            noticed: 0.0,
        }
    }

    /// The gap they are easiest at now, wandering about the band's middle.
    pub fn easy(&self, t: f32) -> f32 {
        let wander =
            0.5 + 0.35 * (t * 0.13 + self.seed).sin() * (t * 0.071 + self.seed * 0.3).cos();
        self.near + (self.far - self.near) * wander
    }

    /// The pace they want for a `gap` to a player going at `lead`, `going`
    /// or not, `t` seconds in.
    fn wanted(&mut self, going: bool, gap: f32, lead: f32, t: f32, dt: f32) -> f32 {
        let easy = self.easy(t);
        let answer = match going {
            // Off once the player is out of the band, or walking away past
            // where they are easy.
            false => gap > self.far || (lead > 0.4 && gap > easy),
            // Stood once the player has, anywhere short of the band's far
            // half.
            true => lead < 0.3 && gap < (easy + self.far) * 0.5,
        };
        self.noticed = match answer {
            true => self.noticed + dt,
            false => 0.0,
        };
        let noticed = self.noticed >= self.reaction;
        match (going, noticed) {
            (false, false) => return 0.0,
            (true, true) => return 0.0,
            _ => {}
        }
        let own = match gap > easy {
            true => lead.max(STROLL),
            false => lead,
        } * (1.0 + self.stride);
        let back = match gap {
            g if g > self.far => (g - self.far) * 1.2,
            g if g < self.near => -(self.near - g) * 1.5,
            _ => 0.0,
        };
        (own + back).clamp(0.0, WALK)
    }
}

/// Whether every companion is sat, so the ship may go.
pub fn ready(allies: &Query<(Has<Sitting>, Has<Boarding>), With<Ally>>) -> bool {
    allies.iter().all(|(sat, boarding)| sat && !boarding)
}

/// Whether a place in the ship's frame is aboard it.
fn aboard(local: Vec3) -> bool {
    let Some(shape) = crate::craft::starship::laid_out() else {
        return false;
    };
    let off = (local.xz() - shape.middle).abs();
    local.y > ABOARD_OVER && off.x <= shape.half.x && off.y <= shape.half.y
}

/// The way point nearest a place, its floor counting more than its plan.
fn nearest(local: Vec3) -> usize {
    (0..WAYS.len())
        .min_by(|a, b| {
            let off = |n: usize| {
                let d = WAYS[n] - local;
                d.x * d.x + d.z * d.z + (d.y * STOREY).powi(2)
            };
            off(*a).total_cmp(&off(*b))
        })
        .unwrap_or(OUTSIDE)
}

/// The way points from `from` to `to`, both included, along the links.
fn route(from: usize, to: usize) -> Vec<usize> {
    let mut came = [usize::MAX; WAYS.len()];
    came[from] = from;
    let mut open = std::collections::VecDeque::from([from]);
    while let Some(at) = open.pop_front() {
        if at == to {
            break;
        }
        for &(a, b) in &LINKS {
            let next = match (a == at, b == at) {
                (true, _) => b,
                (_, true) => a,
                _ => continue,
            };
            if came[next] == usize::MAX {
                came[next] = at;
                open.push_back(next);
            }
        }
    }
    let mut way = vec![to];
    while let Some(&last) = way.last()
        && last != from
        && came[last] != usize::MAX
    {
        way.push(came[last]);
    }
    way.reverse();
    way
}

/// The way from `local` to `to`, from the way point nearest it: aboard any,
/// off the ship the nearer of the two outside (beyond the ramp, its foot),
/// as a way point aboard may be near through a wall.
fn along(local: Vec3, to: usize) -> Vec<Vec3> {
    let from = match aboard(local) {
        true => nearest(local),
        false => [OUTSIDE, RAMP_FOOT]
            .into_iter()
            .min_by(|a, b| {
                WAYS[*a]
                    .distance_squared(local)
                    .total_cmp(&WAYS[*b].distance_squared(local))
            })
            .unwrap_or(OUTSIDE),
    };
    route(from, to).into_iter().map(|n| WAYS[n]).collect()
}

/// The way to a chair standing at `chair`, and the side of it got in on:
/// the side the way comes to it from, to stand before its seat run out.
fn to_seat(
    local: Vec3,
    placed: &Placed,
    chair: Transform,
    open: Option<&Clear>,
) -> Option<(Vec<Vec3>, f32)> {
    let last = nearest(chair.translation);
    let side = side_of(&chair, WAYS[last]);
    let stand = approach(placed, chair, side, clear(open))?;
    let mut way = along(local, last);
    way.push(stand);
    Some((way, side))
}

/// The free seat aboard nearest `near`, of `chairs` under the hull.
fn free_seat<'a>(
    chairs: impl Iterator<Item = (Entity, &'a Placed, &'a Transform, &'a ChildOf)>,
    hull: Entity,
    taken: impl Fn(Entity) -> bool,
    near: Vec3,
) -> Option<(Entity, &'a Placed, &'a Transform, &'a ChildOf)> {
    chairs
        .filter(|(e, placed, local, c)| {
            c.parent() == hull && !taken(*e) && seat_of(*e, placed, **local, 1.0).is_some()
        })
        .min_by(|a, b| {
            a.2.translation
                .distance_squared(near)
                .total_cmp(&b.2.translation.distance_squared(near))
        })
}

type Companion<'a> = (
    Entity,
    &'a Transform,
    Option<&'a mut Sitting>,
    Option<&'a Boarding>,
    Has<Inside>,
);

/// A `SitAlly` answered: the companion sent walking to the seat.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn asked(
    mut commands: Commands,
    mut asks: MessageReader<SitAlly>,
    rig: Option<Res<Rig>>,
    player: Query<&Transform, (With<Player>, Without<Ally>)>,
    allies: Query<&Transform, (With<Ally>, Without<Player>, Without<Placed>)>,
    chairs: Query<(Entity, &Placed, &Transform, &ChildOf), (Without<Ally>, Without<Player>)>,
    clears: Query<&Clear>,
    taken: Query<&Sitting>,
    ships: Query<&Transform, (Without<Ally>, Without<Placed>, Without<Player>)>,
) {
    let Some(rig) = rig else {
        asks.clear();
        return;
    };
    let Some(ship) = rig.frame(&ships) else {
        return;
    };
    let into = ship.compute_affine().inverse();
    for ask in asks.read() {
        let Ok(at) = allies.get(ask.who) else {
            continue;
        };
        let here = into.transform_point3(at.translation);
        let near = player
            .single()
            .map(|p| into.transform_point3(p.translation))
            .unwrap_or(here);
        let taken = |e: Entity| taken.iter().any(|s| s.chair == e);
        let seat = match ask.chair {
            Some(chair) => chairs.get(chair).ok().filter(|(e, ..)| !taken(*e)),
            None => free_seat(chairs.iter(), rig.hull, taken, near),
        };
        let Some((chair, placed, local, _)) = seat else {
            warn!("crew: asked aboard, and no free seat {:?}", ask.chair);
            continue;
        };
        let Some((way, side)) = to_seat(here, placed, *local, clears.get(chair).ok()) else {
            continue;
        };
        commands
            .entity(ask.who)
            .remove::<(Inside, Sitting)>()
            .insert(Boarding {
                way,
                then: Then::Sit(chair, side),
            });
    }
}

/// What each companion is to do, by where the player is.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn call(
    mut commands: Commands,
    time: Res<Time>,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    player: Query<(&Transform, Option<&Sitting>), (With<Player>, Without<Ally>)>,
    mut allies: Query<Companion, (With<Ally>, Without<Player>, Without<Placed>)>,
    chairs: Query<(Entity, &Placed, &Transform, &ChildOf), Without<Ally>>,
    clears: Query<&Clear>,
    taken: Query<&Sitting, Without<Ally>>,
    ships: Query<&Transform, (Without<Ally>, Without<Placed>, Without<Player>)>,
    mut held: Local<(bool, f32)>,
    states: Query<&crate::craft::state::ShipState>,
) {
    let (Some(rig), Ok((stood, player))) = (rig, player.single()) else {
        return;
    };
    let Some(ship) = rig.frame(&ships) else {
        return;
    };
    let into = ship.compute_affine().inverse();
    let in_ship = |chair: Entity| {
        chairs
            .get(chair)
            .is_ok_and(|(_, _, _, c)| c.parent() == rig.hull)
    };
    let sat_aboard = player.is_some_and(|s| in_ship(s.chair) && s.rising.is_none());
    let leader = into.transform_point3(stood.translation);
    // Whether the player is aboard, as a companion has taken it: changed
    // only once they have been the other way a while.
    let now = sat_aboard || aboard(leader);
    match now == held.0 {
        true => held.1 = 0.0,
        false => {
            held.1 += time.delta_secs();
            let after = if now { BOARDS_AFTER } else { LEAVES_AFTER };
            if held.1 >= after {
                *held = (now, 0.0);
            }
        }
    }
    let leader_aboard = sat_aboard || held.0;
    // Locked, nobody walks in or out by its ramp.
    let landed = !launch.moving()
        && launch.t == 0.0
        && states.get(rig.root).ok().is_none_or(|s| s.ramps_out(true));
    for (ally, at, sat, boarding, inside) in &mut allies {
        let here = into.transform_point3(at.translation);
        if let Some(mut sat) = sat {
            if !sat_aboard && sat.rising.is_none() && in_ship(sat.chair) && !launch.moving() {
                sat.rising = Some(GETS_UP);
            }
            continue;
        }
        // A walk in or out turned round when the player has.
        match boarding.map(|b| b.then) {
            Some(Then::Leave) if leader_aboard && landed => {
                info!("crew: the player is back aboard; turning back in");
                commands.entity(ally).insert(Boarding {
                    way: along(here, nearest(leader)),
                    then: Then::Stay,
                });
                continue;
            }
            Some(Then::Stay) if !leader_aboard && landed => {
                info!("crew: the player has gone off; turning back out");
                commands.entity(ally).insert(Boarding {
                    way: along(here, OUTSIDE),
                    then: Then::Leave,
                });
                continue;
            }
            _ => {}
        }
        if boarding.is_some() || !landed {
            continue;
        }
        if sat_aboard {
            let near = player
                .and_then(|s| chairs.get(s.chair).ok())
                .map(|c| c.2.translation)
                .unwrap_or(leader);
            let free = free_seat(
                chairs.iter(),
                rig.hull,
                |e| taken.iter().any(|t| t.chair == e),
                near,
            );
            if let Some((seat, placed, local, _)) = free
                && let Some((way, side)) = to_seat(here, placed, *local, clears.get(seat).ok())
            {
                info!(
                    "crew: coming aboard for the seat at {:.2}, {} points to walk",
                    local.translation,
                    way.len()
                );
                commands.entity(ally).remove::<Inside>().insert(Boarding {
                    way,
                    then: Then::Sit(seat, side),
                });
            }
            continue;
        }
        match (leader_aboard, inside, aboard(here)) {
            // Up out of a seat, already in.
            (true, false, true) => {
                commands.entity(ally).insert(Inside);
            }
            (true, false, false) => {
                info!("crew: following the player aboard");
                commands.entity(ally).insert(Boarding {
                    way: along(here, nearest(leader)),
                    then: Then::Stay,
                });
            }
            (false, true, _) | (false, false, true) => {
                info!("crew: following the player off");
                commands.entity(ally).remove::<Inside>().insert(Boarding {
                    way: along(here, OUTSIDE),
                    then: Then::Leave,
                });
            }
            _ => {}
        }
    }
}

/// One step at `speed` toward `to` over the floor: across it, at the height
/// of whatever is under the feet (as `people::advance` reads it), or eased
/// toward `to`'s where there is nothing; turned toward it. Whether it is
/// there.
fn step(
    at: &mut Transform,
    figure: &mut Figure,
    to: Vec3,
    speed: f32,
    dt: f32,
    solids: &Solids,
    around: Option<Option<&Body>>,
) -> bool {
    let off = to - at.translation;
    let flat = Vec2::new(off.x, off.z);
    if flat.length() <= REACHED {
        return true;
    }
    let went = (speed * dt).min(flat.length());
    let across = flat / flat.length() * went;
    let here = at.translation;
    // Off the ways, round what stands in the way, its own body passed through.
    let xz = match around {
        Some(own) if dt > 0.0 => solids.slide(here, across / dt, dt, own),
        _ => here.xz() + across,
    };
    let share = went / flat.length();
    // Up a stair or a ramp a stride may rise as far as it goes.
    let y = solids
        .top(xz, here.y + STEP + 0.05 + went)
        .filter(|top| (top - here.y).abs() <= STEP + went)
        .unwrap_or(here.y + off.y * share);
    at.translation = Vec3::new(xz.x, y, xz.y);
    // Coming no nearer, it stands.
    let nearer = flat.length() - (Vec2::new(to.x, to.z) - xz).length();
    figure.speed = match went > 0.0 {
        true => speed * (nearer / went).clamp(0.0, 1.0),
        false => speed,
    };
    let wanted = (-flat.x).atan2(-flat.y);
    let gap = (wanted - figure.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    figure.yaw += gap * (1.0 - (-TURNS * dt).exp());
    false
}

/// A companion walks their way, the ship's frame put in the world as it
/// stands, and does what then at the end of it.
#[allow(clippy::type_complexity)]
fn board(
    mut commands: Commands,
    time: Res<Time>,
    rig: Option<Res<Rig>>,
    mut allies: Query<(Entity, &mut Transform, &mut Figure, &mut Boarding), With<Ally>>,
    chairs: Query<(&Placed, &Transform), Without<Ally>>,
    ships: Query<&Transform, (Without<Ally>, Without<Placed>)>,
    solids: Solids,
) {
    let Some(rig) = rig else {
        return;
    };
    let Some(ship) = rig.frame(&ships) else {
        return;
    };
    let dt = time.delta_secs();
    for (ally, mut at, mut figure, mut boarding) in &mut allies {
        let Some(next) = boarding.way.first().map(|p| ship.transform_point(*p)) else {
            continue;
        };
        if at.translation.distance(next) > BROUGHT {
            at.translation = next;
        }
        if !step(&mut at, &mut figure, next, WALK, dt, &solids, None) {
            continue;
        }
        boarding.way.remove(0);
        if !boarding.way.is_empty() {
            continue;
        }
        figure.speed = 0.0;
        let mut done = commands.entity(ally);
        done.remove::<Boarding>();
        match boarding.then {
            Then::Sit(seat, side) => {
                if let Ok((placed, local)) = chairs.get(seat)
                    && let Some(sitting) = seat_of(seat, placed, ship.mul_transform(*local), side)
                {
                    info!("crew: sitting at {:.2}", sitting.at);
                    done.insert(sitting);
                }
            }
            Then::Stay => {
                done.insert(Inside);
            }
            Then::Leave => {}
        }
    }
}

/// Inside, a companion keeps company with the player along the ship's
/// ways, in their own `Manner`: to the next way point toward them, else
/// toward a place off to their side, at the pace they want, eased. Stood,
/// they turn to face the player.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keep(
    mut commands: Commands,
    time: Res<Time>,
    rig: Option<Res<Rig>>,
    player: Query<&Transform, (With<Player>, Without<Ally>)>,
    mut allies: Query<
        (
            Entity,
            &mut Transform,
            &mut Figure,
            Option<&mut Manner>,
            Option<&Body>,
        ),
        (
            With<Ally>,
            With<Inside>,
            Without<Boarding>,
            Without<Sitting>,
        ),
    >,
    ships: Query<&Transform, (Without<Ally>, Without<Player>)>,
    solids: Solids,
    mut led: Local<Option<(Vec3, f32)>>,
) {
    let (Some(rig), Ok(stood)) = (rig, player.single()) else {
        return;
    };
    let Some(ship) = rig.frame(&ships) else {
        return;
    };
    let into = ship.compute_affine().inverse();
    let leader = into.transform_point3(stood.translation);
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    let ease = 1.0 - (-PACE * dt).exp();
    // The player's pace across the floor, eased.
    let lead = match *led {
        Some((was, pace)) if dt > 0.0 => {
            let now = (leader - was).xz().length() / dt;
            pace + (now.min(WALK * 2.0) - pace) * ease
        }
        _ => 0.0,
    };
    *led = Some((leader, lead));
    for (ally, mut at, mut figure, manner, own) in &mut allies {
        let Some(mut manner) = manner else {
            commands.entity(ally).insert(Manner::of(ally.to_bits()));
            continue;
        };
        let here = into.transform_point3(at.translation);
        let gap = here.distance(leader);
        let going = figure.speed > 0.05;
        let wanted = manner.wanted(going, gap, lead, t, dt);
        let pace = figure.speed + (wanted - figure.speed) * ease;
        if wanted == 0.0 && pace < 0.3 {
            figure.speed = 0.0;
            let toward = (leader - here).xz();
            if toward.length() > 0.5 {
                let facing = (-toward.x).atan2(-toward.y);
                let off = (facing - figure.yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                figure.yaw += off * (1.0 - (-LOOKS * dt).exp());
            }
            continue;
        }
        // Straight to them across the same floor in plain sight, else by the
        // ways.
        let chest = Vec3::Y * 1.2;
        let seen = (here.y - leader.y).abs() < 1.0
            && !solids.between(at.translation + chest, stood.translation + chest);
        let (mine, theirs) = (nearest(here), nearest(leader));
        let beside = seen || mine == theirs;
        let to = match beside {
            true => {
                let back = (here - leader).xz().normalize_or_zero();
                let out = Vec2::new(-back.y, back.x) * manner.side * manner.aside;
                let spot = back * manner.easy(t) + out;
                leader + Vec3::new(spot.x, 0.0, spot.y)
            }
            false => WAYS[route(mine, theirs).get(1).copied().unwrap_or(theirs)],
        };
        if step(
            &mut at,
            &mut figure,
            ship.transform_point(to),
            pace,
            dt,
            &solids,
            beside.then_some(own),
        ) {
            figure.speed = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way point reaches every other along the links, the cockpit and
    /// the passenger deck from outside by way of the hold.
    #[test]
    fn the_ways_join_up() {
        for from in 0..WAYS.len() {
            for to in 0..WAYS.len() {
                let way = route(from, to);
                assert_eq!((way[0], *way.last().unwrap()), (from, to), "{from} to {to}");
                for pair in way.windows(2) {
                    let linked = LINKS.iter().any(|&(a, b)| {
                        (a, b) == (pair[0], pair[1]) || (b, a) == (pair[0], pair[1])
                    });
                    assert!(linked, "{from} to {to}: {pair:?}");
                }
            }
        }
        assert!(route(OUTSIDE, 12).contains(&3));
        assert!(route(OUTSIDE, 5).contains(&3));
    }

    /// Companions are not all alike: their bands, reactions and sides
    /// differ one to the next.
    #[test]
    fn each_companion_keeps_company_their_own_way() {
        let many: Vec<Manner> = (0..12u64).map(|n| Manner::of(n * 7919 + 3)).collect();
        let spread = |f: fn(&Manner) -> f32| {
            let (lo, hi) = many
                .iter()
                .map(f)
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            hi - lo
        };
        assert!(spread(|m| m.near) > 0.2);
        assert!(spread(|m| m.far) > 0.3);
        assert!(spread(|m| m.reaction) > 0.15);
        assert!(many.iter().any(|m| m.side > 0.0) && many.iter().any(|m| m.side < 0.0));
    }

    /// Walking with the player inside their band, a companion goes their own
    /// pace, the player's by their stride, and nothing pulls the gap back:
    /// any gap in the band is as good as another.
    #[test]
    fn inside_the_band_the_gap_is_left_to_drift() {
        let mut m = Manner::of(42);
        let gap = (m.near + m.far) * 0.5;
        let a = m.wanted(true, m.near + 0.05, 1.5, 0.0, 0.016);
        let b = m.wanted(true, gap, 1.5, 0.0, 0.016);
        assert!((a - b).abs() < 1e-4, "{a} {b}");
        assert!((a - 1.5 * (1.0 + m.stride)).abs() < 1e-4);
        assert!(m.wanted(true, m.far + 1.0, 1.5, 0.0, 0.016) > b);
    }

    /// Stood, a companion does not set off the moment the player does, but
    /// once they have noticed.
    #[test]
    fn a_companion_answers_after_a_moment() {
        let mut m = Manner::of(7);
        let gap = m.far + 0.5;
        assert_eq!(m.wanted(false, gap, 1.0, 0.0, 0.01), 0.0);
        let mut t = 0.0;
        let mut set_off = None;
        while t < 2.0 {
            t += 0.01;
            if m.wanted(false, gap, 1.0, t, 0.01) > 0.0 {
                set_off = Some(t);
                break;
            }
        }
        let set_off = set_off.expect("sets off");
        assert!(
            (set_off - m.reaction).abs() < 0.05,
            "{set_off} {}",
            m.reaction
        );
    }

    /// A place on the upper deck is nearest a way point up there, not the
    /// passenger deck under it.
    #[test]
    fn the_decks_are_told_apart() {
        assert!(WAYS[nearest(Vec3::new(6.4, 6.7, 3.0))].y > 6.0);
        assert!(WAYS[nearest(Vec3::new(6.4, 4.2, 3.0))].y < 5.0);
    }
}
