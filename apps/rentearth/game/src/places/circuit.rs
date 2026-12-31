//! Lamps lit by circuit: a room or a deck, lit as its owner's power and where
//! the player stands say, and faded on and off like a motion-sensor light.

use bevy::light::RectLight;
use bevy::math::Affine3A;
use bevy::prelude::*;
use kbve_proto::kbve::vehicle::v1::Hull;

use super::cast::Reach;
use super::scene::Balanced;
use crate::actors::people::Player;

pub struct CircuitPlugin;

impl Plugin for CircuitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (house, light)
                .chain()
                .before(super::city::dim)
                .before(super::cast::Keys),
        );
    }
}

/// Seconds a circuit takes to come fully on, and to go fully off.
const RISE: f32 = 0.5;
const FALL: f32 = 2.0;
/// Metres over the player's feet their place is weighed at, so the floor
/// they stand on is the deck they are on.
const FEET: f32 = 0.3;
/// How far down a lamp must face to be a ceiling lamp.
const DOWNWARD: f32 = 0.5;
/// An underpowered circuit's share of full light, before its flicker.
const STARVED: f32 = 0.55;
/// A lamp's share of its light given live once its circuit's bake is in; the
/// bake gives the rest, seen past what stands in the way.
pub const LIVE: f32 = 0.5;

/// What a powered thing's lamps can draw on.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Power {
    /// Nobody aboard and nothing running: dark.
    #[default]
    Off,
    /// Someone aboard or boarding: each circuit at its standby share.
    Standby,
    Running,
    /// Drawing more than its reactor gives: dim, and flickering.
    Underpowered,
}

struct Wired {
    id: String,
    low: Vec3,
    high: Vec3,
    standby: f32,
    opens_to: Vec<usize>,
    outward: bool,
    level: f32,
    /// Its level with its flicker: what its lamps and its bake give.
    now: f32,
}

/// On a root whose lamps are wired in circuits: each circuit's box in the
/// frame its lamps stand in.
#[derive(Component)]
pub struct Circuits {
    wired: Vec<Wired>,
    /// Its light switch.
    pub on: bool,
    /// Its lamps' frame in the world, as last seen.
    frame: Option<Affine3A>,
    /// The circuit the player was last in.
    inside: Option<usize>,
    /// Where its circuits' baked light is kept; once it is in, its lamps
    /// give only [`LIVE`].
    pub(super) baked: Option<(std::path::PathBuf, f32)>,
    pub(super) baked_in: bool,
}

impl Circuits {
    /// A vehicledb hull's circuits, each corner put in the lamps' frame by
    /// `laid`.
    pub fn of_hull(hull: &Hull, laid: impl Fn(Vec3) -> Vec3) -> Self {
        let v = |v: Option<&kbve_proto::kbve::common::v1::Vec3F>| {
            v.map_or(Vec3::ZERO, |v| Vec3::new(v.x, v.y, v.z))
        };
        let wired = hull
            .circuits
            .iter()
            .map(|c| {
                let (a, b) = (laid(v(c.low.as_ref())), laid(v(c.high.as_ref())));
                Wired {
                    id: c.id.clone(),
                    low: a.min(b),
                    high: a.max(b),
                    standby: c.standby,
                    opens_to: (c.opens_to.iter())
                        .filter_map(|to| hull.circuits.iter().position(|o| &o.id == to))
                        .collect(),
                    outward: c.outward,
                    level: 0.0,
                    now: 0.0,
                }
            })
            .collect();
        Self {
            wired,
            on: true,
            frame: None,
            inside: None,
            baked: None,
            baked_in: false,
        }
    }

    /// Its circuits' baked light, one volume each, kept in `folder` as a
    /// `scale`th of what it is.
    pub fn baked_from(mut self, folder: std::path::PathBuf, scale: f32) -> Self {
        self.baked = Some((folder, scale));
        self
    }

    /// Each circuit's id and box, in the lamps' frame.
    pub fn boxes(&self) -> impl Iterator<Item = (&str, Vec3, Vec3)> {
        (self.wired.iter()).map(|w| (w.id.as_str(), w.low, w.high))
    }

    /// Each circuit's share of its light now.
    pub fn now(&self) -> impl Iterator<Item = f32> + '_ {
        self.wired.iter().map(|w| w.now)
    }

    /// Its lamps' frame in the world, as last seen.
    pub fn frame(&self) -> Option<Affine3A> {
        self.frame
    }

    /// The circuit whose box holds `at`, in the lamps' frame.
    pub fn holding(&self, at: Vec3) -> Option<usize> {
        (self.wired.iter()).position(|w| at.cmpge(w.low).all() && at.cmple(w.high).all())
    }

    /// Whether a point in the world is within `by` metres of any circuit's
    /// box: aboard, or boarding.
    pub fn near(&self, world: Vec3, by: f32) -> bool {
        let Some(frame) = self.frame else {
            return false;
        };
        let at = frame.inverse().transform_point3(world);
        (self.wired.iter()).any(|w| at.clamp(w.low, w.high).distance(at) <= by)
    }

    fn floor(&self) -> Option<f32> {
        self.wired.iter().map(|w| w.low.y).reduce(f32::min)
    }
}

/// On a lamp wired to a root's circuit.
#[derive(Component)]
pub struct Housed {
    root: Entity,
    circuit: usize,
}

/// The share of its light a wired lamp gives now.
#[derive(Component, Clone, Copy)]
pub struct Level(pub f32);

/// A new lamp under a root with circuits is wired to the one whose box holds
/// it, and, casting no shadow, kept from lighting below the lowest floor.
#[allow(clippy::type_complexity)]
fn house(
    mut commands: Commands,
    roots: Query<&Circuits>,
    parents: Query<&ChildOf>,
    mut rects: Query<(Entity, &Transform, &mut RectLight), Added<Balanced>>,
    mut points: Query<(Entity, &Transform, &mut PointLight), Added<Balanced>>,
) {
    let wire = |commands: &mut Commands, lamp: Entity, at: &Transform, range: &mut f32| {
        let Some((root, circuits)) = parents
            .iter_ancestors(lamp)
            .find_map(|up| roots.get(up).ok().map(|c| (up, c)))
        else {
            return false;
        };
        if let Some(floor) = circuits.floor() {
            *range = range.min((at.translation.y - floor).max(0.1));
        }
        match circuits.holding(at.translation) {
            Some(circuit) => {
                commands
                    .entity(lamp)
                    .insert((Housed { root, circuit }, Level(0.0)));
            }
            None => warn!("circuit: a lamp at {:.1} is on none", at.translation),
        }
        true
    };
    for (lamp, at, mut light) in &mut rects {
        let whole = light.range;
        if wire(&mut commands, lamp, at, &mut light.range) && at.forward().y < -DOWNWARD {
            commands.entity(lamp).insert(Reach(whole));
        }
    }
    for (lamp, at, mut light) in &mut points {
        wire(&mut commands, lamp, at, &mut light.range);
    }
}

/// Each circuit faded toward what its power and the player's place ask, and
/// its lamps set to it.
fn light(
    time: Res<Time>,
    player: Query<&GlobalTransform, With<Player>>,
    mut roots: Query<(&mut Circuits, &Power)>,
    mut lamps: Query<(
        &Housed,
        &Transform,
        &GlobalTransform,
        &mut Level,
        &mut Visibility,
    )>,
) {
    for (housed, local, global, ..) in &lamps {
        if let Ok((mut circuits, _)) = roots.get_mut(housed.root) {
            circuits.frame = Some(global.affine() * local.compute_affine().inverse());
        }
    }
    let player = player.single().ok().map(|p| p.translation());
    let dt = time.delta_secs();
    for (mut circuits, power) in &mut roots {
        let Some(frame) = circuits.frame else {
            continue;
        };
        let inside = player
            .map(|p| frame.inverse().transform_point3(p + Vec3::Y * FEET))
            .and_then(|at| circuits.holding(at));
        if inside != circuits.inside {
            circuits.inside = inside;
            let id = inside.map_or("none", |n| circuits.wired[n].id.as_str());
            info!("circuit: the player is in {id}, power {power:?}");
        }
        let on = circuits.on;
        let opened: Vec<usize> =
            inside.map_or_else(Vec::new, |n| circuits.wired[n].opens_to.clone());
        for (n, wired) in circuits.wired.iter_mut().enumerate() {
            let present = match inside {
                Some(at) => at == n || opened.contains(&n),
                None => wired.outward,
            };
            let share = match power {
                Power::Off => 0.0,
                Power::Standby => wired.standby,
                Power::Running => 1.0,
                Power::Underpowered => STARVED,
            };
            let target = if on && present { share } else { 0.0 };
            wired.level = match target > wired.level {
                true => (wired.level + dt / RISE).min(target),
                false => (wired.level - dt / FALL).max(target),
            };
            wired.now = match power {
                Power::Underpowered => wired.level * flicker(time.elapsed_secs(), n),
                _ => wired.level,
            };
        }
    }
    for (housed, _, _, mut level, mut shown) in &mut lamps {
        let Ok((circuits, _)) = roots.get(housed.root) else {
            continue;
        };
        let now = circuits.wired[housed.circuit].now;
        level.0 = match circuits.baked_in {
            true => now * LIVE,
            false => now,
        };
        shown.set_if_neq(match now > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

/// A starved circuit's light: a slow waver, now and then a dip.
fn flicker(t: f32, circuit: usize) -> f32 {
    let beat = (t * 9.0).floor() + circuit as f32 * 17.0;
    let roll = ((beat * 12.9898).sin() * 43_758.547).fract().abs();
    match roll < 0.08 {
        true => 0.25,
        false => 0.9 + 0.1 * (t * 3.0 + circuit as f32).sin(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::common::v1::Vec3F;
    use kbve_proto::kbve::vehicle::v1::Circuit;

    fn circuit(id: &str, low: [f32; 3], high: [f32; 3], to: &[&str]) -> Circuit {
        let v = |[x, y, z]: [f32; 3]| Some(Vec3F { x, y, z });
        Circuit {
            id: id.into(),
            low: v(low),
            high: v(high),
            standby: 0.3,
            opens_to: to.iter().map(|s| s.to_string()).collect(),
            outward: false,
        }
    }

    /// Turned half round, as a hull's frame is from the lamps', a box's
    /// corners swap and its rooms still hold what they did.
    #[test]
    fn a_hull_box_holds_its_lamps_turned_half_round() {
        let hull = Hull {
            circuits: vec![
                circuit("hold", [-2.0, 0.0, 4.0], [2.0, 3.0, 8.0], &["deck"]),
                circuit("deck", [-2.0, 0.0, -4.0], [2.0, 3.0, 4.0], &[]),
            ],
            ..Default::default()
        };
        let wired = Circuits::of_hull(&hull, |at| Vec3::new(10.0 - at.x, 1.0 + at.y, 20.0 - at.z));
        assert_eq!(wired.holding(Vec3::new(10.0, 2.0, 14.0)), Some(0));
        assert_eq!(wired.holding(Vec3::new(10.0, 2.0, 20.0)), Some(1));
        assert_eq!(wired.holding(Vec3::new(10.0, 5.0, 20.0)), None);
        assert_eq!(wired.wired[0].opens_to, [1]);
        assert_eq!(wired.floor(), Some(1.0));
    }

    #[test]
    fn a_starved_circuit_wavers_and_dips_but_never_goes_dark() {
        let all: Vec<f32> = (0..2000).map(|n| flicker(n as f32 * 0.01, 2)).collect();
        assert!(all.iter().all(|&f| (0.2..=1.0).contains(&f)));
        assert!(all.iter().any(|&f| f < 0.3));
    }
}
