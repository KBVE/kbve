//! Shots that fly: the rogue drones' at a ship, and a ship's turrets' at a
//! foe. Each goes straight on from where it is fired, so it is led and can
//! be dodged, and strikes the first thing of the other side in its way.
//! They are pooled: one spent is hidden and fired again.

use bevy::light::{NotShadowCaster, NotShadowReceiver};

use super::*;
use crate::combat::hostile::{Foe, Hostile, Shootable, Struck};
use crate::craft::explosion::{Explode, What};
use crate::craft::ship::{Parked, Ship};
use crate::world::anchor::{Carried, Rebased};
use crate::world::terrain::{height, waterline};

/// Metres a second a drone's shot and a turret's fly, over what fired it.
pub const DRONES: f32 = 130.0;
pub const TURRETS: f32 = 220.0;
/// Seconds one flies, how long it is drawn and how thick.
const LIFE: f32 = 2.0;
const LONG: f32 = 5.0;
const WIDE: f32 = 0.1;
/// Metres a shot passing a foe still strikes it by.
const NEAR: f32 = 0.6;
/// Of its hull, what hits cannot take a ship under: it is never shot down.
const LIMPS: f32 = 0.1;
/// Of its hull, under which the drones let it go, and over which they do
/// not.
const SPARED: f32 = 0.25;
const SOUND: f32 = 0.6;
/// Seconds unhit before a ship's hull and shield mend, and the shares of
/// them mended a second.
const CALM_FOR: f32 = 7.0;
const HULL_MENDS: f32 = 0.025;
const SHIELD_MENDS: f32 = 0.1;

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Shot>()
            .init_resource::<Quiver>()
            .add_message::<Fire>()
            .add_message::<ShipHit>()
            .add_systems(Startup, look)
            .add_systems(
                Update,
                (fire, fly, mend).chain().in_set(crate::base::Phase::React),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The rogue drones', at ships.
    Rogue,
    /// A ship's, at foes.
    Ship,
}

/// A shot to be fired from a place, going `velocity`.
#[derive(Message, Clone, Copy, Debug)]
pub struct Fire {
    pub side: Side,
    pub from: Vec3,
    pub velocity: Vec3,
    pub damage: f32,
}

/// A ship hit: its `docs/vehicledb` frame, where in its own frame (x
/// starboard, y up, z astern, from its soles), and how hard.
#[derive(Message, Clone, Copy, Debug)]
pub struct ShipHit {
    pub frame: &'static str,
    pub at: Vec3,
    pub damage: f32,
}

#[derive(Component, Clone, Copy)]
struct Shot {
    side: Side,
    from: Vec3,
    velocity: Vec3,
    damage: f32,
    left: f32,
}

impl Carried for Shot {
    fn carry(&mut self, by: &Rebased) {
        self.from.carry(by);
        self.velocity = by.way(self.velocity);
    }
}

/// On a ship hit: seconds since, and whether the drones are letting it go.
#[derive(Component, Default)]
pub struct Battered {
    quiet: f32,
    pub spared: bool,
}

/// Shots spent, by their side, and what each side's are drawn as.
#[derive(Resource, Default)]
struct Quiver([Vec<Entity>; 2]);

#[derive(Resource)]
pub(super) struct ShotLook {
    mesh: Handle<Mesh>,
    pub(super) ball: Handle<Mesh>,
    bolts: [Handle<BeamMaterial>; 2],
    pub(super) glare: Handle<BeamMaterial>,
    pub(super) line: Handle<BeamMaterial>,
    pub(super) beam: Handle<Mesh>,
}

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeamMaterial>>,
) {
    let mut lit = |colour: Vec3, hot: f32, sheath: f32, shape: Vec4| {
        materials.add(BeamMaterial {
            hot: (colour.lerp(Vec3::ONE, 0.5) * hot).extend(1.0),
            tint: (colour * sheath).extend(1.0),
            shape,
        })
    };
    let (red, blue) = (Vec3::new(1.0, 0.07, 0.03), Vec3::new(0.15, 0.75, 1.0));
    let bolt = Vec4::new(2.5, 0.8, 0.2, 0.0);
    commands.insert_resource(ShotLook {
        bolts: [lit(red, 26.0, 9.0, bolt), lit(blue, 26.0, 9.0, bolt)],
        glare: lit(red, 12.0, 4.0, Vec4::new(4.0, 1.5, 0.0, 1.0)),
        line: lit(red, 1.5, 1.5, Vec4::new(2.0, 0.5, 0.0, 0.0)),
        mesh: meshes.add(Capsule3d::new(1.0, 2.0)),
        ball: meshes.add(Sphere::new(1.0)),
        beam: meshes.add(Cylinder::new(1.0, 1.0).mesh().without_caps()),
    });
}

fn fire(
    mut commands: Commands,
    look: Option<Res<ShotLook>>,
    mut quiver: ResMut<Quiver>,
    mut asked: MessageReader<Fire>,
) {
    let Some(look) = look else {
        return;
    };
    for shot in asked.read() {
        let flies = (
            Shot {
                side: shot.side,
                from: shot.from,
                velocity: shot.velocity,
                damage: shot.damage,
                left: LIFE,
            },
            Transform {
                translation: shot.from,
                rotation: Quat::from_rotation_arc(Vec3::Y, shot.velocity.normalize_or(Vec3::Y)),
                scale: Vec3::new(WIDE, LONG / 4.0, WIDE),
            },
            Visibility::Inherited,
        );
        match quiver.0[shot.side as usize].pop() {
            Some(spent) => {
                commands.entity(spent).insert(flies);
            }
            None => {
                commands.spawn((
                    flies,
                    Mesh3d(look.mesh.clone()),
                    MeshMaterial3d(look.bolts[shot.side as usize].clone()),
                    NotShadowCaster,
                    NotShadowReceiver,
                ));
            }
        }
    }
}

/// A ship's bulk in its own frame, as an ellipsoid: its middle and half.
pub fn bulk(frame: &str) -> (Vec3, Vec3) {
    match frame {
        crate::craft::aboard::FRAME => (Vec3::new(0.0, 5.5, 0.0), Vec3::new(13.0, 6.0, 26.0)),
        _ => (Vec3::new(0.0, 0.8, 0.0), Vec3::new(4.5, 1.8, 5.5)),
    }
}

/// How far along from `from` to `to`, nought to one, they first come within
/// one of the origin.
fn meets(from: Vec3, to: Vec3) -> Option<f32> {
    let way = to - from;
    if from.length_squared() <= 1.0 {
        return Some(0.0);
    }
    let a = way.length_squared();
    let b = from.dot(way);
    let under = b * b - a * (from.length_squared() - 1.0);
    if a < 1e-9 || under < 0.0 {
        return None;
    }
    let t = (-b - under.sqrt()) / a;
    (0.0..=1.0).contains(&t).then_some(t)
}

/// Whom a ship's shot strikes.
type Enemy = (Or<(With<Foe>, With<Hostile>)>, Without<Drone>);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut quiver: ResMut<Quiver>,
    mut explode: MessageWriter<Explode>,
    mut hits: MessageWriter<ShipHit>,
    mut shots: Query<(Entity, &mut Shot, &mut Transform, &mut Visibility)>,
    mut ships: Query<
        (Entity, &mut Ship, &Transform, Option<&mut Battered>),
        (Without<Shot>, Without<Parked>),
    >,
    mut foes: Query<
        (
            &GlobalTransform,
            &mut Vitals,
            Option<&mut Struck>,
            Option<&Shootable>,
        ),
        Enemy,
    >,
) {
    let dt = time.delta_secs();
    for (entity, mut shot, mut at, mut seen) in &mut shots {
        if shot.left <= 0.0 {
            continue;
        }
        shot.left -= dt;
        let was = at.translation;
        let now = was + shot.velocity * dt;
        at.translation = now;
        let mut struck: Option<Vec3> = None;
        match shot.side {
            Side::Rogue => {
                for (hit, mut ship, place, battered) in &mut ships {
                    let (middle, half) = bulk(ship.frame);
                    let into = place.compute_affine().inverse();
                    let local = |p: Vec3| into.transform_point3(p);
                    // Where the ship was when the shot was, so a fast one is not
                    // missed between frames.
                    let then = was + ship.velocity * dt;
                    let (a, b) = ((local(then) - middle) / half, (local(now) - middle) / half);
                    let Some(t) = meets(a, b) else {
                        continue;
                    };
                    struck = Some(then.lerp(now, t));
                    hurt(&mut ship, shot.damage);
                    let spared = ship.hull.share() < SPARED;
                    match battered {
                        Some(mut battered) => {
                            battered.quiet = 0.0;
                            battered.spared |= spared;
                        }
                        None => {
                            commands.entity(hit).insert(Battered { quiet: 0.0, spared });
                        }
                    }
                    hits.write(ShipHit {
                        frame: ship.frame,
                        at: a.lerp(b, t) * half + middle,
                        damage: shot.damage,
                    });
                    break;
                }
            }
            Side::Ship => {
                for (place, mut vitals, from, size) in &mut foes {
                    if vitals.health.now <= 0.0 {
                        continue;
                    }
                    let (centre, radius) = size.map_or((0.0, 1.0), |s| (s.centre, s.radius));
                    let middle = place.translation() + Vec3::Y * centre;
                    let reach = radius + NEAR;
                    let Some(t) = meets((was - middle) / reach, (now - middle) / reach) else {
                        continue;
                    };
                    struck = Some(was.lerp(now, t));
                    vitals.health.spend(shot.damage);
                    if let Some(mut from) = from {
                        from.from = shot.from;
                    }
                    break;
                }
            }
        }
        if struck.is_none() && now.y < height(now.x, now.z).max(waterline()) {
            struck = Some(was);
        }
        if let Some(at) = struck {
            explode.write(Explode {
                at,
                velocity: Vec3::ZERO,
                size: 0.7,
                what: What::Hit,
            });
        }
        if struck.is_some() || shot.left <= 0.0 {
            shot.left = 0.0;
            *seen = Visibility::Hidden;
            quiver.0[shot.side as usize].push(entity);
        }
    }
}

/// What a hit takes: the shield first, then the hull, never the last of it.
fn hurt(ship: &mut Ship, damage: f32) {
    let through = (damage - ship.shield.now).max(0.0);
    ship.shield.spend(damage);
    let least = (ship.hull.most * LIMPS).min(ship.hull.now);
    ship.hull.now = (ship.hull.now - through).max(least);
}

/// Left alone, a ship's hull and shield come back.
fn mend(time: Res<Time>, mut ships: Query<(&mut Ship, &mut Battered)>) {
    let dt = time.delta_secs();
    for (mut ship, mut battered) in &mut ships {
        battered.quiet += dt;
        let whole = ship.hull.now >= ship.hull.most && ship.shield.now >= ship.shield.most;
        if battered.quiet < CALM_FOR || whole {
            continue;
        }
        let (hull, shield) = (ship.hull.most, ship.shield.most);
        ship.hull.now = (ship.hull.now + hull * HULL_MENDS * dt).min(hull);
        ship.shield.now = (ship.shield.now + shield * SHIELD_MENDS * dt).min(shield);
        if ship.hull.share() >= SOUND {
            battered.spared = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn fighter() -> Ship {
        Ship::new("fighter", crate::craft::ship::flight().unwrap())
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(20),
            ))
            .init_resource::<Quiver>()
            .insert_resource(ShotLook {
                mesh: default(),
                ball: default(),
                beam: default(),
                bolts: default(),
                glare: default(),
                line: default(),
            })
            .add_message::<Fire>()
            .add_message::<ShipHit>()
            .add_message::<Explode>()
            .add_systems(Update, (fire, fly, mend).chain());
        app.update();
        app
    }

    fn shoot(app: &mut App, side: Side, from: Vec3, velocity: Vec3) {
        app.world_mut().write_message(Fire {
            side,
            from,
            velocity,
            damage: 5.0,
        });
        for _ in 0..60 {
            app.update();
        }
    }

    #[test]
    fn a_drones_shot_takes_hull_off_the_ship_it_meets_and_wears_where_it_hit() {
        let mut app = app();
        let up = Vec3::Y * 800.0;
        let ship = app
            .world_mut()
            .spawn((fighter(), Transform::from_translation(up)))
            .id();
        shoot(
            &mut app,
            Side::Rogue,
            up + Vec3::X * 60.0,
            Vec3::X * -DRONES,
        );
        let hull = app.world().get::<Ship>(ship).unwrap().hull;
        assert_eq!(hull.now, hull.most - 5.0);
        let hits = app.world().resource::<Messages<ShipHit>>();
        let mut read = hits.get_cursor();
        // Read late, it may have been let go; that it was said is in the hull.
        for hit in read.read(hits) {
            assert!(hit.at.x > 0.0, "on its starboard side: {:?}", hit.at);
        }
        shoot(
            &mut app,
            Side::Rogue,
            up + Vec3::new(60.0, 12.0, 0.0),
            Vec3::X * -DRONES,
        );
        assert_eq!(app.world().get::<Ship>(ship).unwrap().hull.now, hull.now);
    }

    #[test]
    fn a_fast_ship_is_not_shot_through_between_frames_nor_a_drone_by_its_own() {
        let mut app = app();
        let up = Vec3::Y * 800.0;
        let (_, vitals) = Vitals::creature("rogue-drone").unwrap();
        let foe = app
            .world_mut()
            .spawn((Foe, vitals, GlobalTransform::from_translation(up)))
            .id();
        shoot(
            &mut app,
            Side::Rogue,
            up + Vec3::X * 40.0,
            Vec3::X * -DRONES,
        );
        assert_eq!(app.world().get::<Vitals>(foe).unwrap().health.now, 60.0);
        shoot(&mut app, Side::Ship, up + Vec3::X * 40.0, Vec3::X * -900.0);
        assert_eq!(app.world().get::<Vitals>(foe).unwrap().health.now, 55.0);
    }

    #[test]
    fn spent_shots_are_fired_again() {
        let mut app = app();
        for _ in 0..4 {
            shoot(&mut app, Side::Rogue, Vec3::Y * 900.0, Vec3::X * 10.0);
            for _ in 0..60 {
                app.update();
            }
        }
        let mut shots = app.world_mut().query::<&Shot>();
        assert_eq!(shots.iter(app.world()).count(), 1);
    }

    #[test]
    fn no_hit_is_the_last_and_left_alone_it_mends() {
        let mut ship = fighter();
        for _ in 0..500 {
            hurt(&mut ship, 5.0);
        }
        assert_eq!(ship.hull.now, ship.hull.most * LIMPS);
        let mut app = app();
        let held = app
            .world_mut()
            .spawn((
                ship,
                Transform::default(),
                Battered {
                    quiet: 0.0,
                    spared: true,
                },
            ))
            .id();
        for _ in 0..((CALM_FOR + 1.0 / HULL_MENDS) / 0.02) as usize {
            app.update();
        }
        let world = app.world();
        assert!(world.get::<Ship>(held).unwrap().hull.share() > 0.99);
        assert!(!world.get::<Battered>(held).unwrap().spared);
    }
}
