//! The ally fights a `Foe` near her or her leader: keeps her distance,
//! backs off, and leaps back from one upon her.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use super::{Ally, GONE_BY, ROLL_PACE, RUN, WALK, advance, eased, turned};
use crate::actors::figure::{Dodge, Figure, MAGAZINE, RELOAD, ROLL, yaw_of};
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Foe, Shootable, Struck};
use crate::combat::rifle::smoke::Smokes;
use crate::places::solid::{Body, Layer, Solids};

/// Metres from her, and from her leader, within which a foe is a threat.
const NOTICED: f32 = 24.0;
const NEAR_LEADER: f32 = 16.0;
/// Metres she keeps a threat at.
const KEPT: f32 = 10.0;
const PRESSED: f32 = 6.0;
const TOO_FAR: f32 = 17.0;
const UPON_HER: f32 = 3.4;
const LEAPS_AGAIN: f32 = 2.2;
/// Metres from her leader past which she goes back to them, threat or none.
const LEASH: f32 = 22.0;
/// Seconds between her shots, what one takes off its mark, and of her shots
/// how many land at ten metres, fewer further off.
const BETWEEN: f32 = 0.75;
const DAMAGE: f32 = 45.0;
const LANDS: f32 = 0.8;
/// Radians off her aim within which she fires.
const ON_AIM: f32 = 0.12;

/// What the ally is fighting, seconds since her last shot and since her last
/// leap, and which way round she circles.
#[derive(Component)]
pub struct Fight {
    pub target: Option<Entity>,
    shot: f32,
    leapt: f32,
    round: f32,
}

impl Default for Fight {
    fn default() -> Self {
        Self {
            target: None,
            shot: 0.0,
            leapt: LEAPS_AGAIN,
            round: 1.0,
        }
    }
}

/// How she stands to a threat `off` metres away.
fn footing(off: f32, round: f32) -> (f32, f32) {
    use std::f32::consts::PI;
    match off {
        off if off < PRESSED => (PI, RUN * 0.8),
        off if off < KEPT => (PI - 0.7 * round, WALK),
        off if off > TOO_FAR => (0.0, WALK),
        _ => (0.0, 0.0),
    }
}

/// A number from nought to one that differs seed to seed.
fn chance(seed: f32) -> f32 {
    (seed.sin() * 43_758.547).fract().abs()
}

type Fighting = (
    &'static mut Transform,
    &'static mut Figure,
    Option<&'static Body>,
    &'static mut Fight,
    &'static mut Weapon,
);

type Threat = (
    Entity,
    &'static GlobalTransform,
    &'static Shootable,
    &'static mut Vitals,
    &'static mut Struck,
);

/// What is an enemy here, which is neither the ally nor her leader.
type Foes = (With<Foe>, Without<Ally>, Without<Player>);

/// A companion free to fight: not sat, nor walking the starship's ways, nor
/// keeping with the player in it, where the ship has them.
type Crewless = (
    With<Ally>,
    Without<Player>,
    Without<crate::craft::seat::Sitting>,
    Without<crate::actors::crew::Boarding>,
    Without<crate::actors::crew::Inside>,
);

#[allow(clippy::too_many_arguments)]
pub fn engage(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<crate::combat::rifle::Look>,
    smokes: Res<Smokes>,
    leader: Query<&Transform, (With<Player>, Without<Ally>)>,
    mut allies: Query<Fighting, Crewless>,
    mut threats: Query<Threat, Foes>,
    places: Query<&GlobalTransform>,
    sight: SpatialQuery,
    solids: Solids,
) {
    let dt = time.delta_secs();
    let Ok(lead) = leader.single() else {
        return;
    };
    for (mut transform, mut figure, body, mut fight, mut weapon) in &mut allies {
        fight.shot += dt;
        fight.leapt += dt;
        figure.fired += dt;
        figure.reloading = match figure.reloading {
            Some(since) if since + dt >= RELOAD => {
                figure.rounds = MAGAZINE;
                None
            }
            Some(since) => Some(since + dt),
            None => None,
        };
        if figure.rounds == 0 && figure.reloading.is_none() {
            figure.reloading = Some(0.0);
        }
        let here = transform.translation;
        let strayed = here.distance(lead.translation) > LEASH;
        let nearest = threats
            .iter()
            .filter(|(_, _, _, vitals, _)| vitals.health.now > 0.0)
            .map(|(entity, at, shootable, _, _)| {
                (entity, at.translation() + Vec3::Y * shootable.centre)
            })
            .filter(|(_, at)| {
                at.distance(here) < NOTICED || at.distance(lead.translation) < NEAR_LEADER
            })
            .min_by(|a, b| a.1.distance(here).total_cmp(&b.1.distance(here)));
        let Some((target, mark)) = nearest.filter(|_| !strayed && figure.fallen.is_none()) else {
            if fight.target.take().is_some() {
                figure.aiming = false;
                figure.aim = 0.0;
                figure.bearing = 0.0;
            }
            continue;
        };
        fight.target = Some(target);
        if !weapon.drawn {
            weapon.drawn = true;
        }
        let to = mark.xz() - here.xz();
        let off = to.length();
        if let Some(since) = figure.rolling {
            figure.speed = ROLL_PACE * (1.0 - 0.5 * since / ROLL);
            figure.rolling = (since + dt < ROLL).then_some(since + dt);
            advance(&mut transform, &mut figure, body, dt, None, &solids, false);
            continue;
        }
        figure.yaw = turned(figure.yaw, yaw_of(to / off.max(1e-3)), dt);
        figure.aiming = true;
        figure.aim = ((mark.y - here.y - 1.4) / off.max(GONE_BY)).atan();
        if off < UPON_HER && fight.leapt > LEAPS_AGAIN {
            fight.leapt = 0.0;
            fight.round = -fight.round;
            figure.dodge = Dodge::Back;
            figure.bearing = std::f32::consts::PI;
            figure.rolling = Some(0.0);
            continue;
        }
        let (bearing, wanted) = footing(off, fight.round);
        figure.bearing = bearing;
        figure.speed = eased(figure.speed, wanted, dt);
        let went = advance(&mut transform, &mut figure, body, dt, None, &solids, false);
        if wanted > 0.0 && went < 0.3 * figure.speed * dt {
            fight.round = -fight.round;
        }
        let faces = Vec2::new(-figure.yaw.sin(), -figure.yaw.cos());
        let on_aim = faces.angle_to(to).abs() < ON_AIM;
        if fight.shot < BETWEEN || !on_aim || figure.reloading.is_some() || !weapon.in_hand() {
            continue;
        }
        let (socket, muzzle) = weapon.muzzle();
        let Ok(from) = places.get(socket).map(|at| at.transform_point(muzzle)) else {
            continue;
        };
        let Ok(way) = Dir3::new(mark - from) else {
            continue;
        };
        let reach = from.distance(mark);
        let blocked = sight
            .cast_ray(
                from,
                way,
                reach,
                true,
                &SpatialQueryFilter::from_mask(Layer::Prop),
            )
            .is_some_and(|hit| hit.distance < reach - 1.0);
        if blocked || smokes.hides(from, mark) {
            continue;
        }
        fight.shot = 0.0;
        figure.fired = 0.0;
        figure.rounds -= 1;
        let lands = chance(time.elapsed_secs() * 53.1) < LANDS * (10.0 / off.max(10.0));
        let wide = Vec3::new(
            chance(time.elapsed_secs() * 7.7) - 0.5,
            chance(time.elapsed_secs() * 3.3) - 0.5,
            0.0,
        ) * 2.4;
        let to = match lands {
            true => mark,
            false => mark + wide,
        };
        crate::combat::rifle::shot(&mut commands, &look, from, to);
        if lands && let Ok((_, _, _, mut vitals, mut shot)) = threats.get_mut(target) {
            vitals.health.spend(DAMAGE);
            shot.from = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn she_holds_at_her_distance_backs_off_inside_it_and_closes_beyond_it() {
        assert_eq!(footing(13.0, 1.0), (0.0, 0.0));
        let (way, pace) = footing(8.0, 1.0);
        assert!(way.cos() < 0.0 && pace > 0.0, "not backing: {way} {pace}");
        let (way, pace) = footing(4.0, 1.0);
        assert!((way - std::f32::consts::PI).abs() < 1e-6 && pace > WALK);
        let (way, pace) = footing(20.0, 1.0);
        assert!(way == 0.0 && pace > 0.0);
    }

    #[test]
    fn she_circles_the_other_way_when_turned_about() {
        assert_ne!(footing(8.0, 1.0).0, footing(8.0, -1.0).0);
    }
}
