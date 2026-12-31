//! Feet set on the ground they stand on. The walk is authored on the flat, so
//! each foot is carried up or down by how far the ground under it lies from
//! the ground under the figure, the body lowered to the downhill foot, and the
//! legs bent to reach: the swing keeps its lift and a planted foot its plant,
//! with no plant curves to read. A foot is set on the ground under its heel
//! and its toe, and held where it was planted while the body passes over it.
//!
//! After Decentraland's bevy-explorer foot IK (`crates/avatar/src/foot_ik.rs`,
//! Apache-2.0): its two-bone solve, its pelvis drop and its clamped tilt, with
//! the drop put on the model's root rather than subtracted from the pelvis,
//! since a hand-seeked pose is not rewritten under it every frame.

use bevy::ecs::system::ParamSet;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy::transform::helper::TransformHelper;

use crate::actors::figure::Figure;
use crate::world::terrain::height;

/// How far off its hip-to-ankle line, as a share of the thigh, a knee is
/// drawn before its own bend is trusted over the figure's forward.
const BENT: f32 = 0.08;
/// How far round toward backward, as the cosine past square, a knee drawn
/// bent is trusted less, to not at all bent straight back: a knee turned out
/// is the walk's own, and between the two the knee is swung slowly.
const BACKWARD: f32 = 1.0;
/// Lowest the body goes for a downhill foot: past it the leg reaches straight.
const MOST_DROP: f32 = 0.35;
/// Highest a foot is carried over its animated height for an uphill step.
const MOST_RAISE: f32 = 0.45;
/// Steepest a planted foot is turned to its ground.
const MOST_TILT: f32 = 25.0;
/// Height over its lowest an ankle has risen by when its foot is off the
/// ground, and so no longer turned to it.
const LIFTED: f32 = 0.06;
/// How far a planted foot may be held from where the animation draws it
/// before it lets go: a figure turned on the spot, or put somewhere new.
const MOST_SLIP: f32 = 0.15;
/// How fast a planted foot is held and let go, as a rate of closing the gap.
const LOCK_RATE: f32 = 18.0;
/// Half the width across a foot the ground is read either side of the heel.
const SOLE: f32 = 0.05;
/// How fast the body's drop follows the ground, as a rate of closing the gap.
const DROP_RATE: f32 = 5.0;
/// How far a leg is let reach toward straight, as a share of its length,
/// before the body is lowered for it.
const REACH: f32 = 0.97;
/// How fast the feet come on and off the ground, as a rate of closing the gap:
/// a swimmer's legs are not stood on the sea bed.
const ENGAGE_RATE: f32 = 6.0;
/// Height over the ground under it past which a figure is off its feet, as in
/// a jump, and its legs are left to the animation.
const AIRBORNE: f32 = 0.1;
/// How fast an ankle's lowest is let back up, as a rate of closing the gap,
/// so a roll drawn lower than any plant does not leave the feet lifted.
const LOWEST_RATE: f32 = 0.3;
/// Pelvis over the feet the mannequin's own sequences key, which every cast
/// plays unscaled: Manny's, as the technician and Lucky idling put it.
const MANNEQUIN: f32 = 0.965;
/// How far a boot's sole lies under the bare foot it is drawn over: the
/// soldier's, 1 to 1.4 cm.
const BOOT: f32 = 0.012;
/// Furthest a standing figure is raised or lowered to set its planted sole
/// on the ground, past its fit: a sequence drawn a little off its ground.
const MOST_SETTLE: f32 = 0.05;

pub struct FootPlugin;

impl Plugin for FootPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Legs>()
            .add_systems(Update, rig)
            .add_systems(PostUpdate, stand.in_set(crate::base::Phase::Bend));
    }
}

/// One leg's joints, hip to ankle.
#[derive(Clone, Copy)]
struct Leg {
    thigh: Entity,
    calf: Entity,
    foot: Entity,
    ball: Entity,
    /// The lowest its ankle has been drawn over the figure's feet.
    lowest: f32,
    /// Where on the ground it was last planted, and whether it still is.
    anchor: Vec2,
    planted: bool,
    /// How firmly it is held at its anchor, nought to one.
    lock: f32,
}

impl Carried for Legs {
    fn carry(&mut self, by: &Rebased) {
        for leg in &mut self.legs {
            leg.anchor.carry(by);
        }
    }
}

/// On a figure whose model is in: its legs, and how far its body is lowered.
#[derive(Component)]
pub(crate) struct Legs {
    root: Entity,
    pelvis: Entity,
    /// Its own pelvis over its feet as bound, where it is known, and its
    /// ankle and ball over them with a boot's sole under.
    hips: Option<f32>,
    rest: Option<Vec2>,
    legs: [Leg; 2],
    drop: f32,
    /// How far the body is lowered to its own height from the mannequin's,
    /// and then to bring its planted sole onto the ground.
    fit: f32,
    settle: f32,
    engaged: f32,
}

/// On a figure whose ground is not the terrain's: the museum's stage.
#[derive(Component)]
pub struct Unfooted;

type Unrigged = (With<Figure>, Without<Legs>, Without<Unfooted>);
type Came = Or<(Added<Name>, Added<Figure>)>;

/// The legs of every figure whose model has come in, found once by name:
/// looked for only on a frame some named part came in.
#[allow(clippy::too_many_arguments)]
fn rig(
    mut commands: Commands,
    figures: Query<Entity, Unrigged>,
    children: Query<&Children>,
    names: Query<&Name>,
    came: Query<(), Came>,
    mut dropped: RemovedComponents<Legs>,
    parents: Query<&ChildOf>,
    skins: Query<&SkinnedMesh>,
    binds: Option<Res<Assets<SkinnedMeshInverseBindposes>>>,
) {
    const BONES: [&str; 8] = [
        "thigh_l", "calf_l", "foot_l", "ball_l", "thigh_r", "calf_r", "foot_r", "ball_r",
    ];
    if came.is_empty() && dropped.read().count() == 0 {
        return;
    }
    for figure in &figures {
        let mut found = [None; 8];
        for part in children.iter_descendants(figure) {
            if let Ok(name) = names.get(part)
                && let Some(nth) = BONES.iter().position(|bone| *bone == name.as_str())
            {
                found[nth] = Some(part);
            }
        }
        let leg = |first: usize| {
            Some(Leg {
                thigh: found[first]?,
                calf: found[first + 1]?,
                foot: found[first + 2]?,
                ball: found[first + 3]?,
                lowest: f32::INFINITY,
                anchor: Vec2::ZERO,
                planted: false,
                lock: 0.0,
            })
        };
        let (Some(left), Some(right)) = (leg(0), leg(4)) else {
            continue;
        };
        let Ok(pelvis) = parents.get(left.thigh).map(ChildOf::parent) else {
            continue;
        };
        let bound = |joint: Entity| {
            children.iter_descendants(figure).find_map(|part| {
                let skin = skins.get(part).ok()?;
                let at = skin.joints.iter().position(|j| *j == joint)?;
                let bound = binds.as_ref()?.get(&skin.inverse_bindposes)?.get(at)?;
                Some(bound.inverse().w_axis.y)
            })
        };
        let hips = bound(pelvis);
        let rest = bound(left.foot)
            .zip(bound(left.ball))
            .map(|(ankle, ball)| Vec2::new(ankle, ball) + BOOT);
        let mut root = left.thigh;
        while let Ok(parent) = parents.get(root) {
            if parent.parent() == figure {
                break;
            }
            root = parent.parent();
        }
        commands.entity(figure).insert(Legs {
            root,
            pelvis,
            hips,
            rest,
            legs: [left, right],
            drop: 0.0,
            fit: 0.0,
            settle: 0.0,
            engaged: 0.0,
        });
    }
}

/// A leg as drawn this frame, in world space.
struct Drawn {
    hip: GlobalTransform,
    knee: GlobalTransform,
    ankle: GlobalTransform,
    ball: Vec3,
    /// The thigh's parent's turn, to bring a turn of the thigh back to local.
    above: Quat,
}

fn stand(
    time: Res<Time>,
    mut figures: Query<(Entity, &Figure, &mut Legs)>,
    parents: Query<&ChildOf>,
    afloat: Query<&crate::actors::model::Afloat>,
    solids: Option<crate::places::solid::Solids>,
    mut joints: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    let dt = time.delta_secs();
    for (entity, figure, mut legs) in &mut figures {
        // Where it is this frame: its global one is last frame's, the
        // figure having moved since, and its feet were set a step behind.
        let Ok(at) = joints.p0().compute_global_transform(entity) else {
            continue;
        };
        let stood = standing(figure, at.translation());
        let wanted = match stood {
            true => 1.0,
            false => 0.0,
        };
        legs.engaged += (wanted - legs.engaged) * (1.0 - (-ENGAGE_RATE * dt).exp());
        let feet_at = at.translation().y;
        let fit = {
            let helper = joints.p0();
            let over = |e| {
                helper
                    .compute_global_transform(e)
                    .map(|g| g.translation().y)
            };
            match (legs.hips, over(legs.pelvis), over(legs.root)) {
                (Some(hips), Ok(pelvis), Ok(root)) => fitted(hips, pelvis - root) * legs.engaged,
                _ => 0.0,
            }
        };
        let drawn = legs.legs.map(|leg| {
            let helper = joints.p0();
            let global = |e| helper.compute_global_transform(e).ok();
            let above = parents
                .get(leg.thigh)
                .ok()
                .and_then(|p| global(p.parent()))
                .map_or(Quat::IDENTITY, |g| g.rotation());
            Some(Drawn {
                hip: global(leg.thigh)?,
                knee: global(leg.calf)?,
                ankle: global(leg.foot)?,
                ball: global(leg.ball)?.translation(),
                above,
            })
        });
        let [Some(left), Some(right)] = drawn else {
            continue;
        };
        let drawn = [left, right];
        // Drawn with last frame's drop, fit and settle on the root; with those
        // off and this frame's fit on, the legs are as the animation stands
        // this cast.
        let unsettled = Vec3::Y * (legs.drop + legs.fit + legs.settle - fit);
        legs.fit = fit;
        // How far each ankle is carried for the ground under it, and how far
        // over its lowest it is drawn, which says whether it is planted.
        let mut carried = [0.0; 2];
        let mut lifted = [0.0; 2];
        let mut held = [Vec2::ZERO; 2];
        let mut up = [Vec3::Y; 2];
        let mut clear = [0.0; 2];
        let engaged = legs.engaged;
        let rest = legs.rest.unwrap_or_default();
        for (i, leg) in drawn.iter().enumerate() {
            let ankle = leg.ankle.translation() + unsettled;
            let joint = &mut legs.legs[i];
            let over = ankle.y - feet_at;
            clear[i] = (over - rest.x).min(leg.ball.y + unsettled.y - feet_at - rest.y);
            joint.lowest = learned(joint.lowest, over, stood, dt);
            lifted[i] = over - joint.lowest;
            let down = stood && lifted[i] < LIFTED / 2.0;
            held[i] = hold(joint, ankle.xz(), down, dt) * engaged;
            let footing = footing(ankle.xz() + held[i], leg.ball.xz() + held[i], |at| {
                under_foot(figure, at, feet_at, solids.as_ref())
            });
            up[i] = footing.up;
            carried[i] = (footing.under - feet_at).clamp(-MOST_DROP, MOST_RAISE) * engaged;
        }
        let touching = (0..2)
            .filter(|i| planted(lifted[*i]) > 0.5)
            .map(|i| clear[i])
            .reduce(f32::min);
        let settle = match (legs.rest.is_some() && stood && settles(figure), touching) {
            (true, Some(clear)) => Some(clear.clamp(-MOST_SETTLE, MOST_SETTLE)),
            (true, None) => None,
            (false, _) => Some(0.0),
        };
        if let Some(settle) = settle {
            legs.settle += (settle - legs.settle) * (1.0 - (-DROP_RATE * dt).exp());
        }
        let settle = legs.settle;
        let was = unsettled - Vec3::Y * settle;
        let wanted = drawn
            .iter()
            .enumerate()
            .map(|(i, leg)| {
                let hip = leg.hip.translation() + was;
                let knee = leg.knee.translation() + was;
                let ankle = leg.ankle.translation() + was;
                let target = ankle + Vec3::new(held[i].x, carried[i], held[i].y);
                // A foot coming up off the ground has its toe to reach with,
                // and does not pull the body down after it: walking uphill
                // the trailing leg, straight at toe-off, sank the body every
                // stride.
                lowered(hip, knee, ankle, target) * planted(lifted[i])
            })
            .fold(0.0, f32::max)
            .min(MOST_DROP);
        legs.drop += (wanted - legs.drop) * (1.0 - (-DROP_RATE * dt).exp());
        let drop = legs.drop;
        let mut transforms = joints.p1();
        if let Ok(mut root) = transforms.get_mut(legs.root) {
            let float = afloat.get(legs.root).map_or(0.0, |a| a.0);
            root.translation.y = float - drop - fit - settle;
        }
        if legs.engaged < 1e-3 {
            continue;
        }
        let down = Vec3::Y * drop - was;
        let forward = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
        for (i, leg) in drawn.iter().enumerate() {
            let hip = leg.hip.translation() - down;
            let knee = leg.knee.translation() - down;
            let ankle = leg.ankle.translation() - down;
            let target = ankle + Vec3::new(held[i].x, carried[i] + drop, held[i].y);
            let (swing_hip, swing_knee) = two_bone(hip, knee, ankle, target, forward);
            let hip_turn = swing_hip * leg.hip.rotation();
            let knee_turn = swing_knee * swing_hip * leg.knee.rotation();
            let planted = planted(lifted[i]);
            let tilt = Quat::IDENTITY.slerp(tilted(up[i]), planted * legs.engaged);
            let foot_turn = tilt * leg.ankle.rotation();
            let joint = legs.legs[i];
            if let Ok(mut thigh) = transforms.get_mut(joint.thigh) {
                thigh.rotation = leg.above.inverse() * hip_turn;
            }
            if let Ok(mut calf) = transforms.get_mut(joint.calf) {
                calf.rotation = hip_turn.inverse() * knee_turn;
            }
            if let Ok(mut foot) = transforms.get_mut(joint.foot) {
                foot.rotation = knee_turn.inverse() * foot_turn;
            }
        }
    }
}

/// Whether a figure's planted sole is set on the ground: not while it
/// rolls, slides, sits or lies, when its feet are not what it stands on.
fn settles(figure: &Figure) -> bool {
    figure.rolling.is_none()
        && figure.sliding.is_none()
        && !figure.seated
        && figure.fallen.is_none()
        && figure.getting_up.is_none()
        && figure.gripped.is_none()
        && figure.thrown.is_none()
}

/// The lowest an ankle drawn `over` the feet has been while `stood`, let
/// back up toward it at [`LOWEST_RATE`].
fn learned(lowest: f32, over: f32, stood: bool, dt: f32) -> f32 {
    match (stood, lowest.is_finite()) {
        (false, _) => lowest,
        (true, false) => over,
        (true, true) => over.min(lowest + (over - lowest) * (1.0 - (-LOWEST_RATE * dt).exp())),
    }
}

/// How far a cast with its pelvis bound `hips` over its feet is lowered from
/// a mannequin's pose with the pelvis `drawn` over them, to its own height.
fn fitted(hips: f32, drawn: f32) -> f32 {
    drawn * (1.0 - hips / MANNEQUIN)
}

/// How far a foot drawn at `drawn` on the ground is moved to stay where it
/// was planted: anchored as it comes down, held while it is `down`, and let
/// go once lifted or once the animation has drawn it [`MOST_SLIP`] away. The
/// walk's stride is paced to the figure's speed, but not to the ground's
/// rise, nor to a turn, and a planted foot slid under the body.
fn hold(leg: &mut Leg, drawn: Vec2, down: bool, dt: f32) -> Vec2 {
    if down && !leg.planted {
        leg.anchor = drawn;
    }
    leg.planted = down;
    let wanted = match down && leg.anchor.distance(drawn) < MOST_SLIP {
        true => 1.0,
        false => 0.0,
    };
    leg.lock += (wanted - leg.lock) * (1.0 - (-LOCK_RATE * dt).exp());
    (leg.anchor - drawn) * leg.lock
}

/// The ground a foot stands on, read under its heel and its toe.
#[derive(Debug)]
struct Footing {
    /// The height its heel is set to.
    under: f32,
    /// Up from the sole as it lies on the ground.
    up: Vec3,
}

/// A foot from `heel` to `toe` on `ground`. On a slope it lies along the
/// ground under both. Across a break steeper than its tilt can follow it lies
/// on the end that holds it: lifted until a toe in a rise clears it, or on its
/// heel while its toe hangs over a drop, at most [`MOST_TILT`] either way.
fn footing(heel: Vec2, toe: Vec2, ground: impl Fn(Vec2) -> f32) -> Footing {
    let at_heel = ground(heel);
    let Some(along) = (toe - heel).try_normalize() else {
        return Footing {
            under: at_heel,
            up: Vec3::Y,
        };
    };
    let length = heel.distance(toe);
    let most = MOST_TILT.to_radians().tan();
    let pitch = (ground(toe) - at_heel) / length;
    let under = match pitch > most {
        true => ground(toe) - length * most,
        false => at_heel,
    };
    let pitch = pitch.clamp(-most, most);
    let across = along.perp();
    let roll = (ground(heel + across * SOLE) - ground(heel - across * SOLE)) / (2.0 * SOLE);
    let forward = Vec3::new(along.x, pitch, along.y);
    let side = Vec3::new(across.x, roll, across.y);
    let up = side.cross(forward).normalize_or(Vec3::Y);
    Footing {
        under,
        up: if up.y < 0.0 { -up } else { up },
    }
}

/// How much a foot drawn `lifted` over its lowest is on the ground, one when
/// planted to nought once off it.
fn planted(lifted: f32) -> f32 {
    1.0 - (lifted / LIFTED).clamp(0.0, 1.0)
}

/// Whether a figure at `at` stands on the ground, for its feet to be set on
/// it. Off it, the ground under each foot read as a slope down as deep as the
/// figure was high: the body was pulled down and the legs stretched for it.
/// A seated figure's feet reached for the deck and folded it over its seat.
fn standing(figure: &Figure, at: Vec3) -> bool {
    !figure.swimming
        && !figure.seated
        && figure.climb.is_none()
        && at.y - ground_of(figure, at.xz()) < AIRBORNE
}

/// The ground under one point of a foot: the terrain, or a prop's top there
/// no higher than a step over the feet. Read once under the figure and
/// taken as level, a foot on a rock's rounded shoulder hung in the air and
/// its other sank, and one stepping off onto the grass stayed up on the
/// rock. Without the props to ask, as in a test with no physics, the level
/// top it stands on.
fn under_foot(
    figure: &Figure,
    at: Vec2,
    feet: f32,
    solids: Option<&crate::places::solid::Solids>,
) -> f32 {
    let Some(solids) = solids else {
        return ground_of(figure, at);
    };
    let terrain = height(at.x, at.y);
    solids
        .top(at, feet + crate::places::solid::STEP + 0.05)
        .map_or(terrain, |top| top.max(terrain))
}

/// The ground under `at` for a figure: the top of the prop it stands on, read
/// as level, else the terrain. Read from the terrain alone, a figure on a
/// rock was off the ground to its feet, and they hung to the animation.
fn ground_of(figure: &Figure, at: Vec2) -> f32 {
    figure.on.unwrap_or_else(|| height(at.x, at.y))
}

/// How far the body must come down for the leg `hip`, `knee`, `ankle` to reach
/// `target` short of straight. Lowered to the downhill foot outright, a figure
/// walking up a hill crouched the whole way, its leading leg folded high, and
/// bobbed with every change of foot; now only as far as the trailing leg
/// cannot reach, no further than the animation already reaches.
fn lowered(hip: Vec3, knee: Vec3, ankle: Vec3, target: Vec3) -> f32 {
    let most = (REACH * (hip.distance(knee) + knee.distance(ankle))).max(hip.distance(ankle));
    let across = (target - hip).xz().length();
    let below = hip.y - target.y;
    match across < most {
        true => (below - (most * most - across * across).sqrt()).max(0.0),
        false => below.max(0.0),
    }
}

/// The turns of the hip and then the knee that bring the ankle of the leg
/// `hip`, `knee`, `ankle` to `target`. The leg is turned to aim at it and then
/// bent or straightened by only as much as its reach changed, so a leg with
/// nothing to reach is left as the animation draws it. Placed afresh, a knee
/// the walk turns a little out was pulled to `forward` each time the leg came
/// near straight, and the thigh snapped to the side at every step.
///
/// The extra bend goes the way the knee is drawn bent. A leg drawn near
/// straight has no such way, and one drawn a hair past straight has one
/// pointing back: at a jog's full stride the knee bent backward and the thigh
/// snapped. There it goes `forward` instead, eased between.
fn two_bone(hip: Vec3, knee: Vec3, ankle: Vec3, target: Vec3, forward: Vec3) -> (Quat, Quat) {
    let upper = hip.distance(knee);
    let lower = knee.distance(ankle);
    let to = target - hip;
    let Some(dir) = to.try_normalize() else {
        return (Quat::IDENTITY, Quat::IDENTITY);
    };
    let span = |reach: f32| {
        reach
            .min(upper + lower - 1e-3)
            .max((upper - lower).abs() + 1e-3)
    };
    let opened = |reach: f32| {
        ((upper * upper + reach * reach - lower * lower) / (2.0 * upper * reach))
            .clamp(-1.0, 1.0)
            .acos()
    };
    let aim = arc(ankle - hip, to);
    let bent = aim * (knee - hip);
    let ahead = (forward - dir * forward.dot(dir))
        .try_normalize()
        .unwrap_or(Vec3::Y.cross(dir).normalize_or(Vec3::X));
    let drawn = bent - dir * bent.dot(dir);
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let trusted = ease(drawn.length() / (BENT * upper))
        * ease((drawn.normalize_or_zero().dot(ahead) + BACKWARD) / BACKWARD);
    let pole = match drawn.try_normalize() {
        Some(own) => Quat::IDENTITY.slerp(Quat::from_rotation_arc(ahead, own), trusted) * ahead,
        None => ahead,
    };
    let more = opened(span(to.length())) - opened(span(hip.distance(ankle)));
    let bend = Quat::from_axis_angle(dir.cross(pole).normalize_or(Vec3::X), more);
    let swing_hip = bend * aim;
    let new_knee = hip + swing_hip * (knee - hip);
    let swung = hip + swing_hip * (ankle - hip);
    let swing_knee = arc(swung - new_knee, hip + dir * span(to.length()) - new_knee);
    (swing_hip, swing_knee)
}

fn arc(from: Vec3, to: Vec3) -> Quat {
    match (from.try_normalize(), to.try_normalize()) {
        (Some(from), Some(to)) => Quat::from_rotation_arc(from, to),
        _ => Quat::IDENTITY,
    }
}

/// Up turned to `ground`, no further than [`MOST_TILT`]: the least turn, so
/// the foot keeps its heading.
fn tilted(ground: Vec3) -> Quat {
    let full = Quat::from_rotation_arc(Vec3::Y, ground);
    let angle = full.angle_between(Quat::IDENTITY);
    let most = MOST_TILT.to_radians();
    match angle > most {
        true => Quat::IDENTITY.slerp(full, most / angle),
        false => full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIP: Vec3 = Vec3::new(0.0, 0.9, 0.0);
    const KNEE: Vec3 = Vec3::new(0.0, 0.5, 0.05);
    const ANKLE: Vec3 = Vec3::new(0.0, 0.1, 0.0);

    fn reached(target: Vec3) -> (Vec3, Vec3) {
        reached_from(KNEE, target)
    }

    fn reached_from(at: Vec3, target: Vec3) -> (Vec3, Vec3) {
        let (h, k) = two_bone(HIP, at, ANKLE, target, Vec3::Z);
        let knee = HIP + h * (at - HIP);
        let ankle = knee + k * h * (ANKLE - at);
        (knee, ankle)
    }

    #[test]
    fn an_ankle_is_brought_to_a_raised_target() {
        let target = ANKLE + Vec3::Y * 0.2;
        let (_, ankle) = reached(target);
        assert!(ankle.distance(target) < 1e-4, "{ankle} short of {target}");
    }

    #[test]
    fn the_bones_keep_their_lengths() {
        let (knee, ankle) = reached(ANKLE + Vec3::new(0.05, 0.3, 0.1));
        assert!((HIP.distance(knee) - HIP.distance(KNEE)).abs() < 1e-4);
        assert!((knee.distance(ankle) - KNEE.distance(ANKLE)).abs() < 1e-4);
    }

    #[test]
    fn a_raised_foot_bends_the_knee_the_way_it_was_bent() {
        let (knee, _) = reached(ANKLE + Vec3::Y * 0.3);
        assert!(knee.z > KNEE.z, "the knee went back: {knee}");
    }

    #[test]
    fn a_target_out_of_reach_leaves_the_leg_straight_toward_it() {
        let target = Vec3::new(0.0, -2.0, 0.0);
        let (knee, ankle) = reached(target);
        let toward = (target - HIP).normalize();
        assert!((ankle - HIP).normalize().dot(toward) > 0.9999);
        assert!((knee - HIP).normalize().dot(toward) > 0.99);
    }

    #[test]
    fn a_knee_drawn_past_straight_bends_forward() {
        let back = Vec3::new(0.0, 0.5, -0.005);
        let (knee, _) = reached_from(back, ANKLE + Vec3::Y * 0.3);
        assert!(knee.z > 0.05, "the knee bent backward: {knee}");
    }

    #[test]
    fn the_knee_moves_little_as_its_drawn_bend_crosses_straight() {
        let target = ANKLE + Vec3::Y * 0.2;
        let (a, _) = reached_from(Vec3::new(0.0, 0.5, 0.002), target);
        let (b, _) = reached_from(Vec3::new(0.0, 0.5, -0.002), target);
        assert!(a.distance(b) < 0.01, "{a} to {b}");
    }

    fn leg() -> Leg {
        Leg {
            thigh: Entity::PLACEHOLDER,
            calf: Entity::PLACEHOLDER,
            foot: Entity::PLACEHOLDER,
            ball: Entity::PLACEHOLDER,
            lowest: 0.0,
            anchor: Vec2::ZERO,
            planted: false,
            lock: 0.0,
        }
    }

    #[test]
    fn a_planted_foot_stays_where_it_came_down() {
        let mut foot = leg();
        hold(&mut foot, Vec2::ZERO, true, 1.0);
        let held = hold(&mut foot, Vec2::new(0.05, 0.0), true, 1.0);
        assert!((Vec2::new(0.05, 0.0) + held).length() < 1e-4, "{held}");
    }

    #[test]
    fn a_lifted_foot_is_let_go() {
        let mut foot = leg();
        hold(&mut foot, Vec2::ZERO, true, 1.0);
        let held = hold(&mut foot, Vec2::new(0.05, 0.0), false, 1.0);
        assert!(held.length() < 1e-4, "{held}");
    }

    #[test]
    fn a_foot_drawn_too_far_from_its_plant_is_let_go() {
        let mut foot = leg();
        hold(&mut foot, Vec2::ZERO, true, 1.0);
        let held = hold(&mut foot, Vec2::new(MOST_SLIP * 2.0, 0.0), true, 1.0);
        assert!(held.length() < 1e-4, "{held}");
    }

    #[test]
    fn a_foot_on_a_slope_lies_along_it() {
        let slope = |at: Vec2| at.x * 0.2;
        let foot = footing(Vec2::ZERO, Vec2::new(0.15, 0.0), slope);
        assert!(foot.under.abs() < 1e-5);
        let want = Vec3::new(-0.2, 1.0, 0.0).normalize();
        assert!(foot.up.dot(want) > 0.9999, "{:?}", foot.up);
    }

    #[test]
    fn a_toe_against_a_rise_lifts_the_foot_clear() {
        let step = |at: Vec2| if at.x > 0.1 { 0.3 } else { 0.0 };
        let toe = Vec2::new(0.15, 0.0);
        let foot = footing(Vec2::ZERO, toe, step);
        let toe_at = foot.under + 0.15 * MOST_TILT.to_radians().tan();
        assert!((toe_at - 0.3).abs() < 1e-4, "toe at {toe_at}");
    }

    #[test]
    fn a_toe_over_a_drop_leaves_the_foot_on_its_heel() {
        let ledge = |at: Vec2| if at.x > 0.1 { -1.0 } else { 0.0 };
        let foot = footing(Vec2::ZERO, Vec2::new(0.15, 0.0), ledge);
        assert_eq!(foot.under, 0.0);
        let tilt = foot.up.angle_between(Vec3::Y).to_degrees();
        assert!(tilt <= MOST_TILT + 1e-3, "{tilt}");
    }

    #[test]
    fn a_foot_in_reach_does_not_lower_the_body() {
        assert_eq!(lowered(HIP, KNEE, ANKLE, ANKLE), 0.0);
        assert_eq!(lowered(HIP, KNEE, ANKLE, ANKLE + Vec3::Y * 0.2), 0.0);
    }

    #[test]
    fn a_foot_out_of_reach_lowers_the_body_just_enough() {
        let target = ANKLE - Vec3::Y * 0.3;
        let drop = lowered(HIP, KNEE, ANKLE, target);
        let most = (REACH * (HIP.distance(KNEE) + KNEE.distance(ANKLE))).max(HIP.distance(ANKLE));
        assert!(drop > 0.0);
        assert!(((HIP - Vec3::Y * drop).distance(target) - most).abs() < 1e-4);
    }

    #[test]
    fn a_leg_with_nothing_to_reach_is_left_as_drawn() {
        let out = Vec3::new(0.06, 0.5, 0.02);
        let (h, k) = two_bone(HIP, out, ANKLE, ANKLE, Vec3::Z);
        assert!(h.angle_between(Quat::IDENTITY) < 1e-3, "hip turned {h}");
        assert!(k.angle_between(Quat::IDENTITY) < 1e-3, "knee turned {k}");
    }

    #[test]
    fn a_knee_turned_out_stays_out_as_the_foot_rises() {
        let out = Vec3::new(0.06, 0.5, 0.02);
        let (knee, ankle) = reached_from(out, ANKLE + Vec3::Y * 0.15);
        assert!(knee.x > 0.04, "the knee was pulled in: {knee}");
        assert!(ankle.distance(ANKLE + Vec3::Y * 0.15) < 1e-3, "{ankle}");
    }

    // -- the whole of it, on a rig built by hand: a figure's two legs under a
    // pelvis under the model's root, as the export lays them.

    use std::time::Duration;

    /// Hip, knee, ankle and toe down a leg, from the pelvis, in metres: bent a
    /// little forward at the knee, the ankle [`ANKLE_UP`] over the feet.
    const PELVIS_UP: f32 = 0.95;
    const THIGH: Vec3 = Vec3::new(0.0, -0.43, 0.03);
    const SHIN: Vec3 = Vec3::new(0.0, -0.43, -0.03);
    const TOE: Vec3 = Vec3::new(0.0, -0.07, 0.12);
    const ANKLE_UP: f32 = PELVIS_UP + THIGH.y + SHIN.y;

    /// The animation's part: every joint drawn afresh each frame, as a clip
    /// keys it, so what the feet turned last frame is not turned again.
    fn pose(mut joints: Query<&mut Transform, With<Name>>) {
        for mut joint in &mut joints {
            joint.rotation = Quat::IDENTITY;
        }
    }

    struct Rig {
        app: App,
        figure: Entity,
        root: Entity,
        feet: [Entity; 2],
        thighs: [Entity; 2],
    }

    fn rig_at(at: Vec2, figure: Figure) -> Rig {
        rig_raised(at, figure, 0.0)
    }

    fn rig_raised(at: Vec2, figure: Figure, raised: f32) -> Rig {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .add_systems(Update, (pose, super::rig, stand).chain());
        let world = app.world_mut();
        let ground = height(at.x, at.y) + raised;
        let body = world
            .spawn((figure, Transform::from_xyz(at.x, ground, at.y)))
            .id();
        let root = world.spawn((Transform::default(), ChildOf(body))).id();
        let pelvis = world
            .spawn((
                Name::new("pelvis"),
                Transform::from_xyz(0.0, PELVIS_UP, 0.0),
                ChildOf(root),
            ))
            .id();
        let mut leg = |side: &str, x: f32| {
            let joint = |world: &mut World, name: String, at: Vec3, parent| {
                world
                    .spawn((
                        Name::new(name),
                        Transform::from_translation(at),
                        ChildOf(parent),
                    ))
                    .id()
            };
            let thigh = joint(world, format!("thigh_{side}"), Vec3::X * x, pelvis);
            let calf = joint(world, format!("calf_{side}"), THIGH, thigh);
            let foot = joint(world, format!("foot_{side}"), SHIN, calf);
            joint(world, format!("ball_{side}"), TOE, foot);
            (thigh, foot)
        };
        let (thigh_l, foot_l) = leg("l", 0.1);
        let (thigh_r, foot_r) = leg("r", -0.1);
        Rig {
            app,
            figure: body,
            root,
            feet: [foot_l, foot_r],
            thighs: [thigh_l, thigh_r],
        }
    }

    impl Rig {
        /// A second of frames, each a sixtieth.
        fn settle(&mut self) {
            for _ in 0..60 {
                self.app
                    .world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_secs_f32(1.0 / 60.0));
                self.app.update();
            }
        }

        fn global(&mut self, e: Entity) -> GlobalTransform {
            let mut state =
                bevy::ecs::system::SystemState::<TransformHelper>::new(self.app.world_mut());
            state
                .get(self.app.world())
                .unwrap()
                .compute_global_transform(e)
                .unwrap()
        }

        fn ankles(&mut self) -> [Vec3; 2] {
            let feet = self.feet;
            feet.map(|f| self.global(f).translation())
        }

        fn local(&self, e: Entity) -> Transform {
            *self.app.world().get::<Transform>(e).unwrap()
        }
    }

    /// The slope the first shots stood on: 18 degrees, rising to the east,
    /// across the feet of a figure facing north.
    const SLOPE: Vec2 = Vec2::new(-20.0, 0.0);

    #[test]
    fn a_figure_on_a_slope_stands_each_ankle_over_its_own_ground() {
        let mut rig = rig_at(SLOPE, Figure::default());
        rig.settle();
        for ankle in rig.ankles() {
            let over = ankle.y - height(ankle.x, ankle.z);
            assert!(
                (over - ANKLE_UP).abs() < 0.01,
                "ankle {over} over its ground"
            );
        }
    }

    #[test]
    fn a_figure_on_a_slope_is_lowered_no_further_than_the_legs_need() {
        let mut rig = rig_at(SLOPE, Figure::default());
        rig.settle();
        let drop = -rig.local(rig.root).translation.y;
        assert!((0.0..=MOST_DROP).contains(&drop), "dropped {drop}");
        let reach = THIGH.length() + SHIN.length();
        let hips = rig.thighs;
        for (hip, ankle) in hips
            .map(|h| rig.global(h).translation())
            .into_iter()
            .zip(rig.ankles())
        {
            assert!(hip.distance(ankle) <= reach + 1e-3, "overreached");
        }
    }

    #[test]
    fn a_swimming_figure_keeps_its_legs_as_drawn() {
        let mut rig = rig_at(
            SLOPE,
            Figure {
                swimming: true,
                ..default()
            },
        );
        rig.settle();
        assert_eq!(rig.local(rig.root).translation, Vec3::ZERO);
        for thigh in rig.thighs {
            assert_eq!(rig.local(thigh).rotation, Quat::IDENTITY);
        }
    }

    #[test]
    fn a_seated_figure_keeps_its_legs_as_drawn() {
        let mut rig = rig_at(
            SLOPE,
            Figure {
                seated: true,
                ..default()
            },
        );
        rig.settle();
        assert_eq!(rig.local(rig.root).translation, Vec3::ZERO);
        for thigh in rig.thighs {
            assert_eq!(rig.local(thigh).rotation, Quat::IDENTITY);
        }
    }

    #[test]
    fn a_figure_off_the_ground_keeps_its_legs_as_drawn() {
        let mut rig = rig_raised(SLOPE, Figure::default(), 0.5);
        rig.settle();
        assert_eq!(rig.local(rig.root).translation, Vec3::ZERO);
        for thigh in rig.thighs {
            assert_eq!(rig.local(thigh).rotation, Quat::IDENTITY);
        }
    }

    #[test]
    fn a_figure_landing_comes_onto_its_feet_without_a_jump() {
        let mut rig = rig_raised(SLOPE, Figure::default(), 0.5);
        rig.settle();
        let ground = height(SLOPE.x, SLOPE.y);
        rig.app
            .world_mut()
            .get_mut::<Transform>(rig.figure)
            .unwrap()
            .translation
            .y = ground;
        let mut last = rig.ankles();
        let mut worst: f32 = 0.0;
        for _ in 0..60 {
            rig.app
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(1.0 / 60.0));
            rig.app.update();
            let now = rig.ankles();
            for (a, b) in last.iter().zip(&now) {
                worst = worst.max(a.distance(*b));
            }
            last = now;
        }
        assert!(worst < 0.03, "an ankle jumped {worst} in a frame");
    }

    #[test]
    fn a_foot_coming_up_lets_go_of_the_ground_by_degrees() {
        assert_eq!(planted(0.0), 1.0);
        assert_eq!(planted(-0.01), 1.0);
        assert!((planted(LIFTED / 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(planted(LIFTED), 0.0);
        assert_eq!(planted(1.0), 0.0);
    }

    #[test]
    fn a_figure_on_a_rock_stands_on_its_top() {
        let on = Figure {
            on: Some(12.0),
            ..default()
        };
        assert!(standing(&on, Vec3::new(SLOPE.x, 12.0, SLOPE.y)));
        assert_eq!(ground_of(&on, SLOPE), 12.0);
    }

    #[test]
    fn a_climbing_figure_is_not_stood_on_its_feet() {
        let climbing = Figure {
            climb: Some(crate::places::solid::Climb {
                from: Vec3::ZERO,
                to: Vec3::Y,
                reach: crate::places::solid::Reach::Climb1m,
                since: 0.2,
            }),
            ..default()
        };
        let at = Vec3::new(SLOPE.x, height(SLOPE.x, SLOPE.y), SLOPE.y);
        assert!(!standing(&climbing, at));
    }

    #[test]
    fn standing_is_off_in_the_water_and_in_the_air() {
        let at = Vec3::new(SLOPE.x, height(SLOPE.x, SLOPE.y), SLOPE.y);
        assert!(standing(&Figure::default(), at));
        assert!(!standing(&Figure::default(), at + Vec3::Y * 0.5));
        let swimmer = Figure {
            swimming: true,
            ..default()
        };
        assert!(!standing(&swimmer, at));
    }

    #[test]
    fn a_cast_is_fitted_to_its_own_height() {
        assert_eq!(fitted(MANNEQUIN, 0.93), 0.0);
        let technician = fitted(0.916, 0.934);
        assert!((0.04..0.055).contains(&technician), "{technician}");
        assert!(fitted(0.992, 0.934) < -0.02);
    }

    /// A rig stood on a level deck, its legs as `known` has them.
    fn rig_on_a_deck(figure: Figure, known: impl FnOnce(&mut Legs)) -> (Rig, f32) {
        let ground = height(SLOPE.x, SLOPE.y) + 3.0;
        let mut rig = rig_raised(
            SLOPE,
            Figure {
                on: Some(ground),
                ..figure
            },
            3.0,
        );
        rig.app.update();
        known(
            &mut rig
                .app
                .world_mut()
                .get_mut::<Legs>(rig.figure)
                .expect("rigged"),
        );
        rig.settle();
        (rig, ground)
    }

    #[test]
    fn a_short_cast_stands_on_the_ground_rather_than_over_it() {
        let hips = MANNEQUIN * 0.95;
        let (mut rig, ground) = rig_on_a_deck(Figure::default(), |legs| legs.hips = Some(hips));
        let fit = PELVIS_UP * (1.0 - hips / MANNEQUIN);
        let root = rig.local(rig.root).translation.y;
        assert!((root + fit).abs() < 1e-3, "root at {root}, not {}", -fit);
        for ankle in rig.ankles() {
            let over = ankle.y - ground;
            assert!((over - (ANKLE_UP - fit)).abs() < 1e-3, "ankle {over} over");
        }
    }

    #[test]
    fn a_sole_drawn_over_the_ground_is_set_down_on_it() {
        let rest = Vec2::new(ANKLE_UP, ANKLE_UP + TOE.y) - 0.03;
        let (mut rig, ground) = rig_on_a_deck(Figure::default(), |legs| legs.rest = Some(rest));
        let root = rig.local(rig.root).translation.y;
        assert!((root + 0.03).abs() < 1e-3, "root at {root}");
        for ankle in rig.ankles() {
            assert!(
                (ankle.y - ground - rest.x).abs() < 1e-3,
                "ankle {}",
                ankle.y
            );
        }
    }

    #[test]
    fn a_sole_is_not_set_down_from_a_roll() {
        let rolling = Figure {
            rolling: Some(0.1),
            ..default()
        };
        let rest = Vec2::new(ANKLE_UP, ANKLE_UP + TOE.y) - 0.03;
        let (rig, _) = rig_on_a_deck(rolling, |legs| legs.rest = Some(rest));
        assert!(rig.local(rig.root).translation.y.abs() < 1e-3);
    }

    #[test]
    fn an_ankle_drawn_low_off_its_feet_is_not_learned() {
        assert_eq!(learned(0.1, -0.5, false, 1.0 / 60.0), 0.1);
        assert_eq!(learned(f32::INFINITY, 0.1, true, 1.0 / 60.0), 0.1);
        assert_eq!(learned(0.1, 0.05, true, 1.0 / 60.0), 0.05);
    }

    #[test]
    fn an_ankle_once_drawn_low_is_let_back_up_over_seconds() {
        let mut lowest = 0.03;
        for _ in 0..60 {
            lowest = learned(lowest, 0.1, true, 1.0 / 60.0);
        }
        assert!(lowest > 0.03 && lowest < 0.06, "after a second {lowest}");
        for _ in 0..600 {
            lowest = learned(lowest, 0.1, true, 1.0 / 60.0);
        }
        assert!((lowest - 0.1).abs() < 0.005, "after ten {lowest}");
    }

    // -- no snaps: the solve answers a small change with a small change.

    #[test]
    fn the_knee_never_jumps_as_the_drawn_bend_sweeps_through_straight() {
        // Continuous, not merely small: the knee moves no more than a set
        // multiple of what the drawn knee moves, however finely it is swept.
        let target = ANKLE + Vec3::Y * 0.2;
        let step = 0.0002;
        for side in [0.0, 0.03, -0.03] {
            let mut last = None;
            for i in -200..=200 {
                let at = Vec3::new(side, 0.5, i as f32 * step);
                let (knee, _) = reached_from(at, target);
                if let Some(last) = last {
                    let moved = knee.distance(last);
                    assert!(moved < 15.0 * step, "side {side}, at {i}: moved {moved}");
                }
                last = Some(knee);
            }
        }
    }

    #[test]
    fn the_knee_never_jumps_as_the_target_sweeps_up_and_aside() {
        let mut last = None;
        for i in 0..=60 {
            let t = i as f32 / 60.0;
            let target = ANKLE + Vec3::new(0.1 * t, 0.3 * t, 0.05 * t);
            let (knee, _) = reached(target);
            if let Some(last) = last {
                assert!(knee.distance(last) < 0.02, "jumped at {t}");
            }
            last = Some(knee);
        }
    }

    #[test]
    fn a_target_at_the_hip_leaves_the_leg_alone() {
        let (h, k) = two_bone(HIP, KNEE, ANKLE, HIP, Vec3::Z);
        assert_eq!((h, k), (Quat::IDENTITY, Quat::IDENTITY));
    }

    #[test]
    fn a_target_too_close_folds_the_leg_no_further_than_it_goes() {
        let (knee, ankle) = reached(HIP - Vec3::Y * 0.001);
        assert!((HIP.distance(knee) - HIP.distance(KNEE)).abs() < 1e-3);
        assert!(ankle.is_finite() && knee.is_finite());
    }

    // -- the foot's hold.

    #[test]
    fn a_hold_is_taken_up_over_frames_not_at_once() {
        let mut foot = leg();
        hold(&mut foot, Vec2::ZERO, true, 1.0 / 60.0);
        let held = hold(&mut foot, Vec2::new(0.05, 0.0), true, 1.0 / 60.0);
        assert!(held.length() > 0.0 && held.length() < 0.05, "{held}");
    }

    #[test]
    fn a_foot_planted_again_is_held_where_it_came_down_this_time() {
        let mut foot = leg();
        hold(&mut foot, Vec2::ZERO, true, 1.0);
        hold(&mut foot, Vec2::new(0.6, 0.0), false, 1.0);
        hold(&mut foot, Vec2::new(0.7, 0.0), true, 1.0);
        let held = hold(&mut foot, Vec2::new(0.75, 0.0), true, 1.0);
        assert!((Vec2::new(0.75, 0.0) + held - Vec2::new(0.7, 0.0)).length() < 1e-4);
    }

    // -- the ground under a foot.

    #[test]
    fn a_foot_on_the_flat_lies_flat() {
        let foot = footing(Vec2::ZERO, Vec2::new(0.0, 0.15), |_| 2.0);
        assert_eq!(foot.under, 2.0);
        assert!(foot.up.dot(Vec3::Y) > 0.9999);
    }

    #[test]
    fn a_foot_across_a_slope_rolls_with_it() {
        let side = |at: Vec2| at.x * 0.3;
        let foot = footing(Vec2::ZERO, Vec2::new(0.0, 0.15), side);
        assert!(foot.up.x < -0.2, "{:?}", foot.up);
        assert!(foot.up.z.abs() < 1e-4);
    }

    #[test]
    fn a_foot_with_no_length_stands_level_on_its_heel() {
        let foot = footing(Vec2::ONE, Vec2::ONE, |at| at.x);
        assert_eq!((foot.under, foot.up), (1.0, Vec3::Y));
    }

    #[test]
    fn a_foot_always_has_up_upward() {
        for (x, z) in [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (0.7, -0.7),
        ] {
            let foot = footing(Vec2::ZERO, Vec2::new(x, z) * 0.15, |at| {
                at.x * 0.4 - at.y * 0.2
            });
            assert!(foot.up.y > 0.0, "facing {x},{z}: {:?}", foot.up);
        }
    }

    #[test]
    fn tilt_on_the_flat_is_none() {
        assert!(tilted(Vec3::Y).angle_between(Quat::IDENTITY) < 1e-6);
    }

    #[test]
    fn tilt_does_not_turn_the_foot_about_up() {
        let ground = Vec3::new(0.3, 1.0, 0.2).normalize();
        let heading = tilted(ground) * Vec3::Z;
        let turned = heading.xz().normalize().angle_to(Vec2::Y).abs();
        assert!(turned < 0.05, "turned {turned} rad off its heading");
    }

    #[test]
    fn tilt_is_held_to_its_most() {
        let steep = Vec3::new(1.0, 0.3, 0.0).normalize();
        let angle = tilted(steep).angle_between(Quat::IDENTITY).to_degrees();
        assert!((angle - MOST_TILT).abs() < 0.01, "{angle}");
        let gentle = Vec3::new(0.1, 1.0, 0.0).normalize();
        assert!(tilted(gentle).angle_between(Quat::IDENTITY) < MOST_TILT.to_radians());
    }
}
