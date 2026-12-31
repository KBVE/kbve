//! Rogue drones: npcdb's `rogue-drone`, holding station in a loose ring over
//! open ground, turning their red eye on a ship that flies within their aggro
//! range. Shot down, one falls spinning to the ground, and another comes back
//! to its place in the ring after a while.
//!
//! Drawn from simple shapes until the row has a model of its own.

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

use crate::actors::figure::Selected;
use crate::actors::select::Targetable;
use crate::actors::vitals::Vitals;
use crate::combat::weapons::impacts::{Effect, Surface};
use crate::craft::ship::Ship;
use crate::items::kinds::Item;
use crate::items::loose::Shed;
use crate::world::terrain::{SEA, height};

const ROW: &str = "rogue-drone";
/// The middle of their ring, how wide it is, and how many hold it.
const FIELD: Vec2 = Vec2::new(-70.0, 60.0);
const RING: f32 = 30.0;
const COUNT: usize = 5;
/// Metres over the ground they hold, and how far they drift from their place.
const STATION: f32 = 14.0;
const DRIFT: f32 = 4.0;
/// Seconds before a downed drone's place is held again.
const RESPAWN: f32 = 15.0;
const GRAVITY: f32 = 9.8;
/// Seconds between the puffs of smoke one trails as it falls.
const TRAILS: f32 = 0.09;
/// How fast one turns its eye onto a ship.
const TURN: f32 = 3.0;

pub struct HostilePlugin;

impl Plugin for HostilePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Empty>()
            .add_message::<Slain>()
            .add_message::<Assault>()
            .carry::<Struck>()
            .carry::<Harried>()
            .add_systems(Startup, (look, ring).chain())
            .add_systems(
                Update,
                (station, fall, refill).run_if(crate::base::state::world_runs),
            );
    }
}

/// Where the shot that last struck it was fired from.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Struck {
    pub from: Vec3,
}

impl Carried for Struck {
    fn carry(&mut self, by: &Rebased) {
        self.from.carry(by);
    }
}

impl Carried for Harried {
    fn carry(&mut self, by: &Rebased) {
        self.warned.carry(by);
        for blow in &mut self.blows {
            blow.from.carry(by);
        }
    }
}

/// On whatever the rifle can hit: where its middle is, metres over its own
/// place, and how far round that a shot passing still strikes it. A drone is
/// a point; a beast stands two metres tall.
#[derive(Component, Clone, Copy, Debug)]
#[require(Struck)]
pub struct Shootable {
    pub centre: f32,
    pub radius: f32,
}

/// On what a foe may turn on besides the player, a drone say: whether it is
/// there to be gone for, the blows foes have landed on it since it last
/// looked, and where one is being wound up from.
#[derive(Component, Debug, Default)]
pub struct Harried {
    pub open: bool,
    pub blows: Vec<Blow>,
    pub warned: Option<Vec3>,
}

#[derive(Clone, Copy, Debug)]
pub struct Blow {
    pub amount: f32,
    pub from: Vec3,
}

/// A blow landed on the player or a drone, and whose it was.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assault {
    pub by: Entity,
    pub on: Entity,
}

/// On whatever is an enemy here: what an ally fights. A tag, not a kind:
/// a beast is one where its pack is hostile and not where it is not, and
/// whoever puts a place's creatures down says which.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Foe;

/// One of npcdb's `npc_ref` killed, once, as it goes down.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct Slain {
    pub npc_ref: String,
}

#[derive(Component)]
pub struct Hostile {
    slot: usize,
    phase: f32,
    aggro: f32,
}

/// Shot down: falling, how fast, and how long since it last trailed smoke.
#[derive(Component)]
struct Downed {
    falling: f32,
    trailed: f32,
}

#[derive(Resource)]
struct Look {
    body: Handle<Mesh>,
    arm: Handle<Mesh>,
    rotor: Handle<Mesh>,
    eye: Handle<Mesh>,
    metal: Handle<StandardMaterial>,
    glare: Handle<StandardMaterial>,
}

/// Places in the ring waiting for a drone, with the seconds left.
#[derive(Resource, Default)]
struct Empty(Vec<(usize, f32)>);

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Look {
        body: meshes.add(Sphere::new(0.45)),
        arm: meshes.add(Cuboid::new(1.5, 0.08, 0.12)),
        rotor: meshes.add(Cylinder::new(0.32, 0.03)),
        eye: meshes.add(Sphere::new(0.14)),
        metal: materials.add(StandardMaterial {
            base_color: Color::srgb(0.16, 0.17, 0.2),
            metallic: 0.6,
            perceptual_roughness: 0.4,
            ..default()
        }),
        glare: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.1, 0.05),
            emissive: LinearRgba::rgb(8.0, 0.4, 0.2),
            ..default()
        }),
    });
}

/// Where the drone holding place `slot` keeps station.
fn place(slot: usize) -> Vec3 {
    let a = slot as f32 / COUNT as f32 * std::f32::consts::TAU;
    let at = Rebased::from_home(&crate::world::planet::now())
        .ground(FIELD + Vec2::new(a.cos(), a.sin()) * RING);
    Vec3::new(at.x, height(at.x, at.y).max(SEA) + STATION, at.y)
}

fn ring(mut commands: Commands, look: Res<Look>) {
    for slot in 0..COUNT {
        spawn(&mut commands, &look, slot);
    }
}

/// How near a ship must come for a drone to turn on it: its row's aggro range.
fn aggro_range() -> Option<f32> {
    crate::base::rows::npcs()
        .npcs
        .iter()
        .find(|npc| npc.r#ref == ROW)?
        .behavior
        .as_ref()?
        .aggro_range
}

fn spawn(commands: &mut Commands, look: &Look, slot: usize) {
    let Some((name, vitals)) = Vitals::creature(ROW) else {
        error!("npcdb has no {ROW} row with stats");
        return;
    };
    let aggro = aggro_range().unwrap_or(0.0);
    commands
        .spawn((
            Name::new(name),
            Hostile {
                slot,
                phase: slot as f32 * 1.7,
                aggro,
            },
            vitals,
            Targetable,
            Shootable {
                centre: 0.0,
                radius: 1.0,
            },
            Transform::from_translation(place(slot)),
            Visibility::default(),
        ))
        .with_children(|drone| {
            drone.spawn((
                Mesh3d(look.body.clone()),
                MeshMaterial3d(look.metal.clone()),
                Transform::from_scale(Vec3::new(1.0, 0.55, 1.0)),
            ));
            for turn in [0.25, -0.25] {
                drone.spawn((
                    Mesh3d(look.arm.clone()),
                    MeshMaterial3d(look.metal.clone()),
                    Transform::from_rotation(Quat::from_rotation_y(turn * std::f32::consts::PI)),
                ));
            }
            for (x, z) in [(0.53, 0.53), (-0.53, 0.53), (0.53, -0.53), (-0.53, -0.53)] {
                drone.spawn((
                    Mesh3d(look.rotor.clone()),
                    MeshMaterial3d(look.metal.clone()),
                    Transform::from_xyz(x, 0.1, z),
                ));
            }
            drone.spawn((
                Mesh3d(look.eye.clone()),
                MeshMaterial3d(look.glare.clone()),
                Transform::from_xyz(0.0, 0.0, -0.4),
            ));
        });
}

/// Drifting about its place, its eye turned on the nearest ship within its
/// aggro range; emptied of health, it drops.
fn station(
    mut commands: Commands,
    time: Res<Time>,
    mut slain: MessageWriter<Slain>,
    mut effects: MessageWriter<Effect>,
    ships: Query<&GlobalTransform, With<Ship>>,
    mut drones: Query<(Entity, &Hostile, &Vitals, &mut Transform), Without<Downed>>,
) {
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    for (entity, drone, vitals, mut at) in &mut drones {
        if vitals.health.now <= 0.0 {
            commands
                .entity(entity)
                .remove::<(Targetable, Selected)>()
                .insert(Downed {
                    falling: 0.0,
                    trailed: 0.0,
                });
            effects.write(Effect::Met {
                at: at.translation,
                off: Vec3::Y,
                on: Surface::Blast,
                size: 1.0,
            });
            slain.write(Slain {
                npc_ref: ROW.into(),
            });
            continue;
        }
        let home = place(drone.slot);
        let p = drone.phase;
        at.translation = home
            + Vec3::new(
                (t * 0.4 + p).sin() * DRIFT,
                (t * 1.3 + p).sin() * 0.6,
                (t * 0.3 + p).cos() * DRIFT,
            );
        let near = ships
            .iter()
            .map(|ship| ship.translation())
            .filter(|ship| ship.distance(at.translation) <= drone.aggro)
            .min_by(|a, b| {
                a.distance(at.translation)
                    .total_cmp(&b.distance(at.translation))
            });
        if let Some(ship) = near {
            let toward = ship - at.translation;
            let wanted = Quat::from_rotation_y((-toward.x).atan2(-toward.z));
            at.rotation = at.rotation.slerp(wanted, 1.0 - (-TURN * dt).exp());
        }
    }
}

/// The proof a bounty is dead: who it was, packed into a cube.
pub const MATRIX: &str = "datamind-matrix";

/// What a body of npcdb's `row` drops, by the row's `loot`, a matrix named
/// for `row`. `roll` gives a number in `0..1`.
pub fn loot(row: &str, roll: impl FnMut() -> f32) -> Vec<Item> {
    crate::base::rows::npcs()
        .npcs
        .iter()
        .find(|npc| npc.r#ref == row)
        .and_then(|npc| npc.loot.as_ref())
        .map_or_else(Vec::new, |table| {
            kbve_registry::loot::roll(table, roll)
                .items
                .into_iter()
                .map(|(item, count)| Item {
                    of: (item == MATRIX).then(|| row.to_owned()),
                    ..Item::many(item, count)
                })
                .collect()
        })
}

/// A roll for [`loot`] from `seed`, splitmix64's.
pub fn rolls(mut seed: u64) -> impl FnMut() -> f32 {
    move || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A downed drone falls and spins until it meets the ground, where it sheds
/// its loot, and its place in the ring waits to be held again.
fn fall(
    mut commands: Commands,
    time: Res<Time>,
    mut empty: ResMut<Empty>,
    mut shed: MessageWriter<Shed>,
    mut effects: MessageWriter<Effect>,
    mut downed: Query<(Entity, &Hostile, &mut Downed, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, drone, mut down, mut at) in &mut downed {
        down.falling += GRAVITY * dt;
        at.translation.y -= down.falling * dt;
        at.rotate_local_x(5.0 * dt);
        at.rotate_y(7.0 * dt);
        down.trailed += dt;
        if down.trailed >= TRAILS {
            down.trailed = 0.0;
            effects.write(Effect::Met {
                at: at.translation,
                off: Vec3::Y,
                on: Surface::Smoke,
                size: 1.0,
            });
        }
        let land = height(at.translation.x, at.translation.z);
        let floor = land.max(SEA);
        if at.translation.y <= floor {
            let seed = entity.to_bits() ^ time.elapsed().as_nanos() as u64;
            let ground = at.translation.with_y(floor);
            for item in loot(ROW, rolls(seed)) {
                shed.write(Shed { item, at: ground });
            }
            let sunk = land < SEA && crate::world::planet::now().land.sea;
            effects.write(Effect::Met {
                at: ground,
                off: match sunk {
                    true => Vec3::Y,
                    false => crate::world::terrain::normal(ground.x, ground.z),
                },
                on: match sunk {
                    true => Surface::Water,
                    false => Surface::Blast,
                },
                size: 2.2,
            });
            commands.entity(entity).despawn();
            empty.0.push((drone.slot, RESPAWN));
        }
    }
}

fn refill(mut commands: Commands, time: Res<Time>, mut empty: ResMut<Empty>, look: Res<Look>) {
    let dt = time.delta_secs();
    empty.0.retain_mut(|(slot, wait)| {
        *wait -= dt;
        if *wait > 0.0 {
            return true;
        }
        spawn(&mut commands, &look, *slot);
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_gives_a_drone_its_name_and_health() {
        let (name, vitals) = Vitals::creature(ROW).expect("npcdb has the rogue drone");
        assert_eq!(name, "Rogue Drone");
        assert_eq!(vitals.health.most, 60.0);
        assert_eq!(vitals.health.now, 60.0);
        assert_eq!(aggro_range(), Some(60.0));
    }

    #[test]
    fn a_drone_drops_its_rows_scrap() {
        assert_eq!(loot(ROW, || 0.0), vec![Item::many("scrap-metal", 1)]);
        assert!(loot(ROW, || 0.999).is_empty());
        let mut roll = rolls(3);
        let mut dropped = 0;
        for _ in 0..1000 {
            for item in loot(ROW, &mut roll) {
                assert_eq!(item.key, "scrap-metal");
                assert!((1..=4).contains(&item.count));
                dropped += 1;
            }
        }
        assert!((850..=950).contains(&dropped), "{dropped} of 1000");
    }

    #[test]
    fn a_bounty_always_drops_its_matrix() {
        assert_eq!(
            loot("rentearth-h0lybyte", || 0.999),
            vec![Item {
                of: Some("rentearth-h0lybyte".into()),
                ..Item::new(MATRIX)
            }]
        );
    }

    #[test]
    fn a_drone_meeting_the_ground_sheds_its_loot_there() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Empty>()
            .add_message::<Shed>()
            .add_message::<Effect>()
            .add_systems(Update, fall);
        let at = Vec3::new(5.0, height(5.0, 7.0).max(SEA) - 0.1, 7.0);
        let drone = app
            .world_mut()
            .spawn((
                Hostile {
                    slot: 2,
                    phase: 0.0,
                    aggro: 0.0,
                },
                Downed {
                    falling: 0.0,
                    trailed: 0.0,
                },
                Transform::from_translation(at),
            ))
            .id();
        app.update();
        assert!(app.world().get_entity(drone).is_err());
        assert_eq!(app.world().resource::<Empty>().0.len(), 1);
        let shed = app.world().resource::<Messages<Shed>>();
        for Shed { item, at: there } in shed.iter_current_update_messages() {
            assert_eq!(item.key, "scrap-metal");
            assert!(there.xz().distance(at.xz()) < 0.01);
        }
    }

    #[test]
    fn a_drone_emptied_of_health_is_slain_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Slain>()
            .add_message::<Effect>()
            .add_systems(Update, station);
        let (_, mut vitals) = Vitals::creature(ROW).expect("npcdb has the rogue drone");
        vitals.health.now = 0.0;
        let drone = app
            .world_mut()
            .spawn((
                Hostile {
                    slot: 0,
                    phase: 0.0,
                    aggro: 0.0,
                },
                vitals,
                Transform::default(),
            ))
            .id();
        app.update();
        app.update();
        assert!(app.world().get::<Downed>(drone).is_some());
        let slain = app.world().resource::<Messages<Slain>>();
        let mut cursor = slain.get_cursor();
        let read: Vec<_> = cursor.read(slain).cloned().collect();
        assert_eq!(
            read,
            vec![Slain {
                npc_ref: ROW.into()
            }]
        );
    }

    #[test]
    fn the_ring_stands_clear_of_the_pad() {
        for slot in 0..COUNT {
            let at = place(slot);
            let pad = crate::places::props::PAD;
            assert!(
                Vec2::new(at.x, at.z).distance(pad) > 60.0,
                "slot {slot} at {at}"
            );
        }
    }
}
