//! Small life on the land: flocks that lift off as the eye comes near, hares
//! that bolt, butterflies over the flowers, and pollen in the sun.

use std::f32::consts::TAU;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::math::DVec2;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::flora::{Nursery, TUFTS};
use super::grow::Sprout;
use super::paint::Roll;
use super::{ISLAND, hash, home_of, laid_at};
use crate::actors::camera::{Eye, Followed};
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;
use crate::world::sky::Day;
use crate::world::terrain::{SEA, height, noise64};

/// Metres a side of a block, and to which its life is kept.
const BLOCK: f32 = 32.0;
const REACH: f32 = 75.0;
/// Metres the eye moves before the blocks are worked out again.
const MOVED: f32 = 6.0;
/// Metres within which a flock lifts and a hare bolts, and off at which the
/// hare stops.
const LIFTS: f32 = 15.0;
const BOLTS: f32 = 13.0;
const SAFE: f32 = 48.0;
/// Metres a second a hare runs, and seconds to a leap.
const RUNS: f32 = 8.5;
const LEAP: f32 = 0.36;
/// Seconds after lifting by which a flock is out of sight, as `flora.wesl`
/// has it.
const FLOWN: f32 = 12.0;
/// Of the day's light, the least butterflies and pollen are out in.
const SUNNY: f32 = 0.5;

/// What lives here, as [`meshes`] makes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Life {
    Rooks,
    Sparrows,
    Gulls,
    Butterflies,
    Hare,
    Pollen,
}

impl Life {
    pub const ALL: [Life; 6] = [
        Life::Rooks,
        Life::Sparrows,
        Life::Gulls,
        Life::Butterflies,
        Life::Hare,
        Life::Pollen,
    ];

    /// Its kind in `flora.wesl`.
    pub fn look(self) -> usize {
        match self {
            Life::Rooks | Life::Sparrows | Life::Gulls => 0,
            Life::Butterflies => 1,
            Life::Pollen => 2,
            Life::Hare => 3,
        }
    }

    pub fn mesh(self) -> Sprout {
        let mut out = Sprout::default();
        let mut roll = Roll::new(self as u32 + 61);
        let (many, wide, size, dark, light) = match self {
            Life::Rooks => (8, 5.0, 1.5, Vec3::splat(0.018), Vec3::splat(0.05)),
            Life::Sparrows => (
                14,
                3.5,
                0.85,
                Vec3::new(0.16, 0.095, 0.05),
                Vec3::new(0.34, 0.26, 0.17),
            ),
            Life::Gulls => (
                9,
                6.0,
                1.8,
                Vec3::new(0.42, 0.44, 0.46),
                Vec3::new(0.85, 0.85, 0.83),
            ),
            Life::Butterflies => {
                for k in 0..6 {
                    butterfly(&mut out, &mut roll, k);
                }
                return out;
            }
            Life::Hare => {
                hare(&mut out);
                return out;
            }
            Life::Pollen => {
                motes(&mut out, &mut roll);
                return out;
            }
        };
        for _ in 0..many {
            let (a, far) = (roll.between(0.0, TAU), roll.next().sqrt() * wide);
            let root = Vec2::new(a.cos(), a.sin()) * far;
            let size = size * roll.between(0.88, 1.12);
            bird(&mut out, root, roll.next(), size, dark, light);
        }
        out
    }
}

/// Faces of `at`'s places by threes, each lit by the way it faces or else
/// from over it.
fn faced(out: &mut Sprout, ats: &[(Vec3, Vec3, Vec4)], uv: Vec2, root: Vec2) {
    for (at, normal, colour) in ats {
        let n = out.corner(*at, normal.normalize_or(Vec3::Y), uv, root, *colour);
        out.faces.push(n);
    }
}

/// One bird at `root`, looking along z: its wings spread, and folded in the
/// shader while it stands.
fn bird(out: &mut Sprout, root: Vec2, own: f32, size: f32, dark: Vec3, light: Vec3) {
    let place =
        |x: f32, y: f32, z: f32| Vec3::new(root.x, 0.1 * size, root.y) + Vec3::new(x, y, z) * size;
    let (dark, light) = (dark.extend(own), light.extend(own));
    let (nose, tail) = (place(0.0, 0.035, 0.19), place(0.0, 0.0, -0.17));
    let ring = [
        (place(0.048, 0.0, 0.03), Vec3::X, dark),
        (place(0.0, 0.05, 0.03), Vec3::Y, dark),
        (place(-0.048, 0.0, 0.03), Vec3::NEG_X, dark),
        (place(0.0, -0.05, 0.03), Vec3::NEG_Y, light),
    ];
    for k in 0..4 {
        let (a, b) = (ring[k], ring[(k + 1) % 4]);
        faced(out, &[(nose, Vec3::Z, dark), a, b], Vec2::ZERO, root);
        faced(out, &[(tail, Vec3::NEG_Z, dark), b, a], Vec2::ZERO, root);
    }
    let fan = [(0.0, -0.1), (0.055, -0.26), (-0.055, -0.26)];
    faced(
        out,
        &fan.map(|(x, z)| (place(x, 0.005, z), Vec3::Y, dark)),
        Vec2::ZERO,
        root,
    );
    for side in [-1.0f32, 1.0] {
        let wing = [
            [(0.03, 0.09), (0.03, -0.05), (0.17, 0.1)],
            [(0.03, -0.05), (0.15, -0.06), (0.17, 0.1)],
            [(0.17, 0.1), (0.15, -0.06), (0.33, -0.03)],
        ];
        for face in wing {
            let face = face.map(|(x, z)| (place(x * side, 0.03, z), Vec3::Y, dark));
            faced(out, &face, Vec2::new(0.0, 1.0), root);
        }
    }
}

fn butterfly(out: &mut Sprout, roll: &mut Roll, k: usize) {
    let hues = [
        Vec3::new(0.9, 0.86, 0.7),
        Vec3::new(0.95, 0.5, 0.08),
        Vec3::new(0.28, 0.4, 0.85),
        Vec3::new(0.95, 0.8, 0.2),
    ];
    let hue = hues[k % hues.len()];
    let own = roll.next();
    let root = Vec2::new(roll.off(3.0), roll.off(3.0));
    let size = roll.between(0.045, 0.06);
    for side in [-1.0f32, 1.0] {
        let wing = [
            [(0.0, 0.3), (0.0, -0.1), (0.9, 0.75)],
            [(0.0, -0.1), (0.95, 0.1), (0.9, 0.75)],
            [(0.0, 0.0), (0.0, -0.4), (0.7, -0.7)],
        ];
        for face in wing {
            let face = face.map(|(x, z)| {
                let at = Vec3::new(root.x + x * side * size, 0.0, root.y + z * size);
                let hue = if x > 0.8 { hue * 0.35 } else { hue };
                (at, Vec3::Y, hue.extend(own))
            });
            faced(out, &face, Vec2::new(0.0, 1.0), root);
        }
    }
}

/// Specks, each a card whose corners ride in its uvs and whose place in
/// their box is its position.
fn motes(out: &mut Sprout, roll: &mut Roll) {
    for _ in 0..170 {
        let at = Vec3::new(roll.next(), roll.next(), roll.next());
        let colour = Vec3::new(0.95, 0.86, 0.55).extend(roll.next());
        let corner = [(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)];
        for (u, v) in corner {
            let n = out.corner(at, Vec3::Y, Vec2::new(u, v), Vec2::ZERO, colour);
            out.faces.push(n);
        }
    }
}

/// A hare sat up, looking along z.
fn hare(out: &mut Sprout) {
    let fur = Vec3::new(0.2, 0.135, 0.075);
    let pale = Vec3::new(0.5, 0.45, 0.38);
    let balls = [
        (
            Vec3::new(0.0, 0.15, -0.05),
            Vec3::new(0.095, 0.12, 0.18),
            fur,
            0.0,
        ),
        (
            Vec3::new(0.0, 0.2, 0.1),
            Vec3::new(0.075, 0.1, 0.1),
            fur,
            0.3,
        ),
        (
            Vec3::new(0.0, 0.31, 0.18),
            Vec3::new(0.055, 0.06, 0.08),
            fur,
            0.0,
        ),
        (Vec3::new(0.0, 0.17, -0.23), Vec3::splat(0.045), pale, 0.0),
        (
            Vec3::new(0.065, 0.05, -0.08),
            Vec3::new(0.04, 0.05, 0.11),
            fur,
            0.0,
        ),
        (
            Vec3::new(-0.065, 0.05, -0.08),
            Vec3::new(0.04, 0.05, 0.11),
            fur,
            0.0,
        ),
        (
            Vec3::new(0.04, 0.07, 0.15),
            Vec3::new(0.025, 0.09, 0.03),
            fur,
            0.0,
        ),
        (
            Vec3::new(-0.04, 0.07, 0.15),
            Vec3::new(0.025, 0.09, 0.03),
            fur,
            0.0,
        ),
        (
            Vec3::new(0.03, 0.43, 0.13),
            Vec3::new(0.02, 0.1, 0.03),
            fur,
            -0.35,
        ),
        (
            Vec3::new(-0.03, 0.43, 0.13),
            Vec3::new(0.02, 0.1, 0.03),
            fur,
            -0.35,
        ),
    ];
    let Ok(ball) = Sphere::new(1.0).mesh().ico(1) else {
        return;
    };
    let (Some(ways), Some(faces)) = (
        ball.attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|p| p.as_float3()),
        ball.indices(),
    ) else {
        return;
    };
    let faces: Vec<u32> = faces.iter().map(|f| f as u32).collect();
    for (at, size, colour, tip) in balls {
        let first = out.positions.len() as u32;
        let turn = Quat::from_rotation_x(tip);
        for way in ways {
            let way = Vec3::from(*way);
            let normal = turn * (way / size).normalize_or(way);
            let shade = colour.lerp(pale, (-way.y - 0.4).max(0.0));
            let place = at + turn * (way * size);
            out.corner(place, normal, Vec2::ZERO, Vec2::ZERO, shade.extend(0.0));
        }
        out.faces.extend(faces.iter().map(|f| f + first));
    }
}

struct Laid {
    block: IVec2,
    lives: Vec<(Life, Transform)>,
}

#[derive(Resource, Default)]
struct Wild {
    shown: Shown<IVec2>,
    building: crate::base::Offloads<Laid>,
    from: Option<Vec3>,
}

impl Carried for Wild {
    fn carry(&mut self, by: &Rebased) {
        self.shown.carry(by);
        self.from = None;
        if by.shift().is_none() {
            self.building.clear();
        }
    }
}

/// On a flock: seconds since it lifted, if it has.
#[derive(Component, Default)]
struct Flock(Option<f32>);

/// On a hare: which way it runs and how far into a leap, while it does.
#[derive(Component, Default)]
struct Hare {
    bolting: Option<(f32, f32)>,
}

/// On what is out only by day.
#[derive(Component)]
struct ByDay;

#[derive(Component)]
struct Pollen;

pub struct WildPlugin;

impl Plugin for WildPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Wild>()
            .carry_resource::<Wild>()
            .add_systems(Update, (dwell, startle, bolt, by_day).chain());
    }
}

fn nearest(block: IVec2, on: Vec2) -> f32 {
    let corner = block.as_vec2() * BLOCK;
    on.distance(on.clamp(corner, corner + BLOCK))
}

#[allow(clippy::too_many_arguments)]
fn dwell(
    mut commands: Commands,
    mut wild: ResMut<Wild>,
    nursery: Option<Res<Nursery>>,
    space: Option<Res<crate::world::space::Space>>,
    globe: Res<Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut pollen: Query<&mut Visibility, With<Pollen>>,
    day: Res<Day>,
) {
    let (Some(nursery), Ok(eye)) = (nursery, eye.single()) else {
        return;
    };
    if space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    if pollen.is_empty() {
        commands.spawn((
            Pollen,
            Mesh3d(nursery.life(Life::Pollen)),
            MeshMaterial3d(nursery.looks[Life::Pollen.look()].clone()),
            NoFrustumCulling,
            NotShadowCaster,
            Visibility::Hidden,
        ));
    }
    let wild = &mut *wild;
    let done = wild.building.done();
    wild.shown.sweep(&mut commands);
    for laid in done {
        if !matches!(wild.shown.get(&laid.block), Some(None)) {
            continue;
        }
        let block = laid.block;
        let sunny = day.light() > SUNNY;
        let entity = settle(&mut commands, &nursery, &globe, laid, sunny);
        wild.shown.insert(block, entity);
    }
    let at = eye.translation();
    if wild.from.is_some_and(|from| from.distance(at) < MOVED) {
        return;
    }
    wild.from = Some(at);
    let on = globe.plane(at).as_vec2();
    let low = at.y - height(at.x, at.z).max(SEA) < TUFTS && globe.land.life > 0.0;
    let reach = if low { REACH } else { 0.0 };
    wild.shown.retain(|block, entity| {
        let kept = low && nearest(*block, on) < reach + BLOCK;
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
    let home = home_of(&globe, on.as_dvec2());
    let out =
        low && day.light() > SUNNY && !(globe.land.island && home.length() < ISLAND as f64) && {
            let (y, _, [beach, forest, _, rock, desert, tundra, _]) =
                laid_at(&globe, on.as_dvec2());
            y > SEA && beach + rock + desert + tundra < 0.4 + forest * 0.2
        };
    let seen = match out {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    };
    for mut pollen in &mut pollen {
        pollen.set_if_neq(seen);
    }
    if !low {
        wild.building.clear();
        return;
    }
    let (from, to) = (
        ((on - reach) / BLOCK).floor().as_ivec2(),
        ((on + reach) / BLOCK).floor().as_ivec2(),
    );
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            let block = IVec2::new(x, z);
            if nearest(block, on) < reach && !wild.shown.contains_key(&block) {
                let globe = *globe;
                wild.shown.insert(block, None);
                wild.building.start(move || lay(block, &globe));
            }
        }
    }
}

/// What lives in a block, each where it is from the block's corner.
fn lay(block: IVec2, globe: &Globe) -> Laid {
    let corner = block.as_dvec2() * BLOCK as f64;
    let mut lives = Vec::new();
    let middle = home_of(globe, corner + BLOCK as f64 / 2.0);
    let climate = super::climate(globe, corner + BLOCK as f64 / 2.0);
    if climate.life > 0.2 && !(globe.land.island && middle.length() < ISLAND as f64) {
        for salt in 0..3 {
            let off = DVec2::new(
                hash(block.x, block.y, 60 + salt) as f64,
                hash(block.x, block.y, 70 + salt) as f64,
            ) * BLOCK as f64;
            let on = corner + off;
            let (y, up, cover) = laid_at(globe, on);
            if y < SEA + 0.6 || up.y < 0.85 {
                continue;
            }
            let [beach, forest, _, rock, desert, tundra, marsh] = cover;
            let meadow = (1.0 - cover.iter().sum::<f32>()).max(0.0);
            let roll = hash(block.x, block.y, 80 + salt);
            let other = hash(block.x, block.y, 90 + salt) < 0.5;
            let flowers = noise64(on.x * 0.045 + 3.0, on.y * 0.045 - 8.0) > 0.55;
            let life = match salt {
                0 if roll < beach * 0.2 => Life::Gulls,
                0 if roll < (meadow + marsh) * 0.17 + forest * 0.1 => match other {
                    true => Life::Rooks,
                    false => Life::Sparrows,
                },
                1 if roll < meadow * 0.08 + forest * 0.05 => Life::Hare,
                2 if roll < meadow * if flowers { 0.8 } else { 0.25 } => Life::Butterflies,
                _ => continue,
            };
            if rock + desert + tundra > 0.6 {
                continue;
            }
            let turn = Quat::from_rotation_y(hash(block.x, block.y, 95 + salt) * TAU);
            let lean = match life {
                Life::Butterflies => Quat::IDENTITY,
                _ => Quat::from_rotation_arc(Vec3::Y, up),
            };
            let at = Vec3::new(off.x as f32, y, off.y as f32);
            lives.push((
                life,
                Transform::from_translation(at).with_rotation(lean * turn),
            ));
        }
    }
    Laid { block, lives }
}

fn settle(
    commands: &mut Commands,
    nursery: &Nursery,
    globe: &Globe,
    laid: Laid,
    sunny: bool,
) -> Option<Entity> {
    if laid.lives.is_empty() {
        return None;
    }
    let corner = globe.from_plane(laid.block.as_dvec2() * BLOCK as f64);
    let entity = commands
        .spawn((
            Transform::from_xyz(corner.x, 0.0, corner.y),
            Visibility::default(),
        ))
        .with_children(|patch| {
            for (life, at) in laid.lives {
                let mut one = patch.spawn((
                    Mesh3d(nursery.life(life)),
                    MeshMaterial3d(nursery.looks[life.look()].clone()),
                    at,
                    MeshTag::new(0),
                ));
                match life {
                    Life::Hare => {
                        one.insert(Hare::default());
                    }
                    Life::Butterflies => {
                        let seen = match sunny {
                            true => Visibility::Inherited,
                            false => Visibility::Hidden,
                        };
                        one.insert((ByDay, NoFrustumCulling, NotShadowCaster, seen));
                    }
                    _ => {
                        one.insert((Flock::default(), NoFrustumCulling, NotShadowCaster));
                    }
                }
            }
        })
        .id();
    Some(entity)
}

/// Where a wild thing hears someone: the eye, and who it follows.
fn heard(
    eye: &Query<&GlobalTransform, With<Eye>>,
    walker: &Query<&GlobalTransform, With<Followed>>,
    at: Vec3,
) -> Option<(Vec3, f32)> {
    eye.iter()
        .chain(walker)
        .map(|who| (who.translation(), who.translation().distance(at)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// A lifted flock's tag: sixteenths of a second it lifted at, and 256ths of
/// a turn it flies toward.
fn lifted(now: f32, heading: f32) -> u32 {
    let began = (now * 16.0).ceil() as u32 & 0xffff;
    let turn = (heading.rem_euclid(TAU) / TAU * 256.0) as u32 & 255;
    1 << 24 | turn << 16 | began
}

fn startle(
    time: Res<Time>,
    eye: Query<&GlobalTransform, With<Eye>>,
    walker: Query<&GlobalTransform, With<Followed>>,
    mut flocks: Query<(&GlobalTransform, &mut Flock, &mut MeshTag, &mut Visibility)>,
) {
    for (at, mut flock, mut tag, mut seen) in &mut flocks {
        let at = at.translation();
        match flock.bypass_change_detection().0.as_mut() {
            None => {
                let Some((who, _)) = heard(&eye, &walker, at).filter(|(_, off)| *off < LIFTS)
                else {
                    continue;
                };
                let away = at - who;
                *tag = MeshTag::new(lifted(time.elapsed_secs_wrapped(), away.x.atan2(away.z)));
                flock.0 = Some(0.0);
            }
            Some(since) => {
                *since += time.delta_secs();
                if *since > FLOWN {
                    seen.set_if_neq(Visibility::Hidden);
                }
            }
        }
    }
}

fn bolt(
    time: Res<Time>,
    eye: Query<&GlobalTransform, With<Eye>>,
    walker: Query<&GlobalTransform, With<Followed>>,
    mut hares: Query<(&GlobalTransform, &mut Transform, &mut Hare)>,
) {
    let dt = time.delta_secs();
    for (seen, mut at, mut hare) in &mut hares {
        let on = seen.translation();
        let Some((who, off)) = heard(&eye, &walker, on) else {
            continue;
        };
        let Some((mut heading, mut leap)) = hare.bolting else {
            if off < BOLTS {
                let away = on - who;
                hare.bolting = Some((away.x.atan2(away.z), 0.0));
            }
            continue;
        };
        leap += dt / LEAP;
        let ground = on.y - at.translation.y;
        if off > SAFE && leap.fract() < dt / LEAP {
            at.translation.y = height(on.x, on.z) - ground;
            hare.bolting = None;
            continue;
        }
        // Turned back toward away from who it fled, as it jinks.
        let away = (on.x - who.x).atan2(on.z - who.z) + (leap * 0.55).sin() * 0.7;
        let turn = (away - heading + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        heading += turn.clamp(-4.0 * dt, 4.0 * dt);
        let mut step = Vec3::new(heading.sin(), 0.0, heading.cos()) * RUNS * dt;
        let ahead = height(on.x + step.x * 20.0, on.z + step.z * 20.0);
        if ahead < SEA + 0.3 {
            heading += 6.0 * dt;
            step = Vec3::ZERO;
        }
        let t = leap.fract();
        let hop = 0.3 * 4.0 * t * (1.0 - t);
        at.translation += step;
        at.translation.y = height(on.x + step.x, on.z + step.z) - ground + hop;
        at.rotation =
            Quat::from_rotation_y(heading) * Quat::from_rotation_x(0.35 * (2.0 * t - 1.0) + 0.1);
        hare.bolting = Some((heading, leap));
    }
}

fn by_day(
    day: Res<Day>,
    mut was: Local<Option<bool>>,
    mut lives: Query<&mut Visibility, With<ByDay>>,
) {
    let sunny = day.light() > SUNNY;
    if was.replace(sunny) == Some(sunny) {
        return;
    }
    for mut seen in &mut lives {
        seen.set_if_neq(match sunny {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_life_is_cheap_and_whole() {
        for life in Life::ALL {
            let made = life.mesh();
            let n = made.positions.len() as u32;
            assert!(n > 0 && made.faces.iter().all(|f| *f < n), "{life:?}");
            assert!(made.faces.len() / 3 <= 850, "{life:?}");
        }
    }

    #[test]
    fn the_continent_is_lived_on_and_the_island_is_not() {
        let globe = Globe::starter();
        let count = |from: IVec2| {
            (0..1600)
                .map(|k| lay(from + IVec2::new(k % 40, k / 40), &globe).lives.len())
                .sum::<usize>()
        };
        assert!(count(IVec2::new(-200, -30)) > 40);
        assert_eq!(lay(IVec2::ZERO, &globe).lives.len(), 0);
    }

    #[test]
    fn a_flocks_tag_is_never_one_at_rest() {
        assert_ne!(lifted(0.0, 0.0), 0);
        assert_eq!(lifted(3599.99, -0.1) >> 16 & 255, 251);
    }
}
