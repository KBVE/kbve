//! The rogue drones put to fighting: each `combat::hostile` drone is given a
//! [`Mind`] and goes where that takes it, over the station it is set at. One
//! charging shows it: its eye swells and it lays a red line on its quarry.
//! Hurt, it smokes; down, it is blown apart.

use bevy::light::{NotShadowCaster, NotShadowReceiver};

use super::dogfight::{Act, HURT, Mind, Quarry, Sees, choose, next_in};
use super::shot::{Battered, DRONES, Fire, ShotLook, Side, bulk};
use super::*;
use crate::actors::select::Targetable;
use crate::combat::hostile::{Hostile, Shootable};
use crate::craft::explosion::{Explode, What};
use crate::craft::ship::{Aboard, Parked, Ship};
use crate::world::anchor::{Carried, Rebased};
use crate::world::terrain::{height, waterline};

const ROW: &str = "rogue-drone";
/// How much bigger than its shapes it is drawn, and its size to a shot.
const DRAWN: f32 = 2.0;
const WIDE: f32 = 1.8;
/// Metres from its place it fights to, and, its row saying neither, metres
/// it senses a ship at and what a shot takes.
const LEASH: f32 = 260.0;
const SENSES: f32 = 60.0;
const BITES: f32 = 5.0;
/// Of its row's attack, what one shot takes.
const SHARE: f32 = 0.4;
/// Seconds the pack stays roused after one of them is struck or turns on
/// a ship, seeing out to its leash.
const ROUSED: f32 = 8.0;
/// Metres a second past which a ship is under way.
const UNDER_WAY: f32 = 3.0;
/// Its eye, in its own frame, and how big its glare is: at rest, and charged.
const EYE: Vec3 = Vec3::new(0.0, 0.0, -0.42);
const GLARE: (f32, f32) = (0.16, 0.6);
const LINE: f32 = 0.02;
/// How fast it turns, and how far it leans into its way.
const TURNS: f32 = 7.0;
const LEANS: f32 = 0.018;
/// Seconds between its puffs of smoke, and the share of its health under
/// which it smokes.
const PUFFS: f32 = 0.1;
const SMOKES: f32 = 0.6;
const BLOWN: f32 = 3.2;

pub struct RoguePlugin;

impl Plugin for RoguePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Rogue>()
            .init_resource::<Roused>()
            .add_systems(Update, enlist.in_set(crate::base::Phase::React))
            // After `hostile::station` has put it at its place in the ring.
            .add_systems(
                PostUpdate,
                (fight, show)
                    .chain()
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(crate::base::state::world_runs),
            );
    }
}

/// On a rogue drone.
#[derive(Component)]
pub struct Rogue {
    mind: Mind,
    quarry: Option<Entity>,
    seat: usize,
    /// Its health a frame ago.
    health: f32,
    puff: f32,
    down: bool,
    glare: Entity,
    line: Entity,
}

impl Rogue {
    pub fn velocity(&self) -> Vec3 {
        self.mind.velocity
    }

    /// Whether it has turned on a ship.
    pub fn roused(&self) -> bool {
        self.mind.act != Act::Station
    }
}

impl Carried for Rogue {
    fn carry(&mut self, by: &Rebased) {
        self.mind.at.carry(by);
        self.mind.velocity = by.way(self.mind.velocity);
    }
}

/// Seconds left of the pack's being roused.
#[derive(Resource, Default)]
struct Roused(f32);

/// What its row says of it: how far it senses, and what a shot takes.
fn bite() -> (f32, f32) {
    let row = crate::base::rows::npcs()
        .npcs
        .iter()
        .find(|npc| npc.r#ref == ROW);
    let senses = row
        .and_then(|npc| npc.behavior.as_ref()?.aggro_range)
        .unwrap_or(SENSES);
    let attack = row
        .and_then(|npc| npc.stats.as_ref())
        .map_or(BITES, |stats| stats.attack as f32);
    (senses, attack * SHARE)
}

#[allow(clippy::type_complexity)]
fn enlist(
    mut commands: Commands,
    look: Option<Res<ShotLook>>,
    fresh: Query<(Entity, &Transform, &Vitals), (With<Hostile>, Without<Rogue>)>,
    rogues: Query<&Rogue>,
) {
    let Some(look) = look else {
        return;
    };
    let mut taken: Vec<usize> = match fresh.is_empty() {
        true => return,
        false => rogues.iter().map(|rogue| rogue.seat).collect(),
    };
    for (entity, at, vitals) in &fresh {
        let seat = (0..).find(|seat| !taken.contains(seat)).unwrap_or_default();
        taken.push(seat);
        let lit = |mesh: &Handle<Mesh>, material: &Handle<BeamMaterial>| {
            (
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
            )
        };
        let glare = commands
            .spawn((
                lit(&look.ball, &look.glare),
                Transform::from_translation(EYE),
                ChildOf(entity),
            ))
            .id();
        let line = commands
            .spawn((lit(&look.beam, &look.line), Transform::default()))
            .id();
        commands.entity(entity).insert((
            Rogue {
                mind: Mind::new(at.translation, seat),
                quarry: None,
                seat,
                health: vitals.health.now,
                puff: 0.0,
                down: false,
                glare,
                line,
            },
            Shootable {
                centre: 0.0,
                radius: WIDE,
            },
            at.with_scale(Vec3::splat(DRAWN)),
        ));
    }
}

/// The push on one at `at` from the others too near it.
fn crowd(at: Vec3, others: impl Iterator<Item = Vec3>) -> Vec3 {
    const ROOM: f32 = 9.0;
    const PUSH: f32 = 14.0;
    others
        .map(|other| {
            let off = at - other;
            let far = off.length();
            match far > 1e-3 && far < ROOM {
                true => off / far * PUSH * (1.0 - far / ROOM),
                false => Vec3::ZERO,
            }
        })
        .sum()
}

/// Which way it is turned: to `nose`, leaned into how it is pushed.
fn leaned(nose: Vec3, push: Vec3) -> Quat {
    let up = (Vec3::Y + push.with_y(0.0) * LEANS).normalize_or(Vec3::Y);
    Transform::default().looking_to(nose, up).rotation
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn fight(
    time: Res<Time>,
    mut roused: ResMut<Roused>,
    mut row: Local<Option<(f32, f32)>>,
    mut places: Local<Vec<(Entity, Vec3)>>,
    mut fire: MessageWriter<Fire>,
    mut explode: MessageWriter<Explode>,
    pilots: Query<&Aboard>,
    ships: Query<(Entity, &Ship, &Transform, Option<&Battered>), (Without<Parked>, Without<Rogue>)>,
    mut rogues: Query<(
        Entity,
        &mut Rogue,
        &Vitals,
        &mut Transform,
        &mut Visibility,
        Has<Targetable>,
    )>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let (senses, damage) = *row.get_or_insert_with(bite);
    roused.0 = (roused.0 - dt).max(0.0);
    places.clear();
    for (entity, mut rogue, vitals, _, mut seen, standing) in &mut rogues {
        let lost = rogue.health - vitals.health.now;
        rogue.health = vitals.health.now;
        if !standing {
            if !rogue.down {
                rogue.down = true;
                *seen = Visibility::Hidden;
                explode.write(Explode {
                    at: rogue.mind.at,
                    velocity: rogue.mind.velocity,
                    size: BLOWN,
                    what: What::Blast,
                });
            }
            continue;
        }
        if lost > 0.0 {
            roused.0 = ROUSED;
            rogue.mind.struck(vitals.health.share());
        }
        places.push((entity, rogue.mind.at));
    }
    let next = next_in(
        rogues
            .iter()
            .filter(|(_, rogue, ..)| !rogue.down)
            .map(|(entity, rogue, ..)| (entity, rogue.mind.act, rogue.mind.clock)),
    );
    let flown = || {
        ships.iter().filter(|(entity, ship, _, battered)| {
            let spared = battered.is_some_and(|b| b.spared);
            let under_way = ship.speed() > UNDER_WAY;
            !spared && (under_way || pilots.iter().any(|a| a.ship() == *entity))
        })
    };
    let sensed = match roused.0 > 0.0 {
        true => LEASH,
        false => senses,
    };
    for (entity, mut rogue, vitals, mut at, _, _) in &mut rogues {
        if rogue.down {
            continue;
        }
        let home = at.translation;
        let here = rogue.mind.at;
        rogue.quarry = choose(
            here,
            home,
            rogue.quarry,
            flown().map(|(entity, _, at, _)| (entity, at.translation)),
            (sensed, LEASH),
        );
        let quarry =
            rogue
                .quarry
                .and_then(|quarry| ships.get(quarry).ok())
                .map(|(_, ship, at, _)| {
                    let (middle, half) = bulk(ship.frame);
                    Quarry {
                        at: at.transform_point(middle),
                        velocity: ship.velocity,
                        ahead: (at.rotation * Vec3::NEG_Z)
                            .with_y(0.0)
                            .normalize_or(Vec3::NEG_Z),
                        radius: half.x,
                    }
                });
        if quarry.is_some() && rogue.mind.act == Act::Station {
            roused.0 = ROUSED;
        }
        let sees = Sees {
            quarry,
            home,
            floor: height(here.x, here.z).max(waterline()),
            turn: next == Some(entity),
            crowd: crowd(
                here,
                places
                    .iter()
                    .filter(|(other, _)| *other != entity)
                    .map(|(_, at)| *at),
            ),
        };
        let was = rogue.mind.velocity;
        let aim = rogue.mind.think(&sees, DRONES, dt);
        let nose = match (quarry, rogue.mind.act) {
            (_, Act::Break) | (None, _) if rogue.mind.velocity.length() > 3.0 => {
                rogue.mind.velocity
            }
            (Some(quarry), _) => quarry.at - rogue.mind.at,
            (None, _) => at.rotation * Vec3::NEG_Z,
        };
        let push = (rogue.mind.velocity - was) / dt;
        let turned = leaned(nose.normalize_or(Vec3::NEG_Z), push);
        let eye = at
            .with_translation(rogue.mind.at)
            .transform_point(EYE * 1.5);
        at.translation = rogue.mind.at;
        at.rotation = at.rotation.slerp(turned, 1.0 - (-TURNS * dt).exp());
        if let Some(aim) = aim {
            fire.write(Fire {
                side: Side::Rogue,
                from: eye,
                velocity: (aim - eye).normalize_or(Vec3::NEG_Z) * DRONES,
                damage,
            });
        }
        rogue.puff -= dt;
        let share = vitals.health.share();
        if share < SMOKES && rogue.puff <= 0.0 {
            rogue.puff = match share < HURT {
                true => PUFFS,
                false => PUFFS * 2.5,
            };
            explode.write(Explode {
                at: rogue.mind.at,
                velocity: Vec3::ZERO,
                size: 1.1,
                what: What::Smoke,
            });
        }
    }
}

/// Each one's eye glares as it is charged, and its line is laid on its
/// quarry while it charges.
#[allow(clippy::type_complexity)]
fn show(
    mut commands: Commands,
    time: Res<Time>,
    rogues: Query<(&Rogue, &Transform)>,
    ships: Query<(&Ship, &Transform), Without<Rogue>>,
    mut parts: Query<(&mut Transform, &mut Visibility), (Without<Rogue>, Without<Ship>)>,
    mut lines: Local<Vec<(Entity, bool)>>,
) {
    for (_, kept) in lines.iter_mut() {
        *kept = false;
    }
    for (rogue, at) in &rogues {
        match lines.iter_mut().find(|(line, _)| *line == rogue.line) {
            Some((_, kept)) => *kept = true,
            None => lines.push((rogue.line, true)),
        }
        let charged = rogue.mind.charged();
        if let Ok((mut glare, mut seen)) = parts.get_mut(rogue.glare) {
            seen.set_if_neq(match rogue.roused() && !rogue.down {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            });
            let beat = 1.0 + 0.2 * charged * (time.elapsed_secs() * 30.0).sin();
            let size = Vec3::splat(GLARE.0.lerp(GLARE.1, charged) * beat);
            if glare.scale != size {
                glare.scale = size;
            }
        }
        let Ok((mut line, mut seen)) = parts.get_mut(rogue.line) else {
            continue;
        };
        let marked = rogue
            .quarry
            .filter(|_| rogue.mind.act == Act::Wind && !rogue.down)
            .and_then(|quarry| ships.get(quarry).ok());
        match marked {
            Some((ship, quarry)) => {
                let to = quarry.transform_point(bulk(ship.frame).0);
                *line = stretched(at.transform_point(EYE), to, LINE * (0.3 + charged));
                seen.set_if_neq(Visibility::Inherited);
            }
            None => {
                seen.set_if_neq(Visibility::Hidden);
            }
        }
    }
    lines.retain(|(line, kept)| {
        if !kept {
            commands.entity(*line).try_despawn();
        }
        *kept
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::hostile::{Slain, Struck};
    use std::time::Duration;

    /// A fighter over the ring flying `velocity` with someone in it, and five
    /// drones fighting it, their shots landing; a sixtieth of a second a frame.
    fn app(velocity: Vec3) -> (App, Entity, Vec<Entity>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_micros(16_667),
            ))
            .init_resource::<Roused>()
            .add_message::<Fire>()
            .add_message::<Slain>()
            .add_message::<Explode>()
            .add_systems(
                Update,
                move |time: Res<Time>, mut ships: Query<(&mut Ship, &mut Transform)>| {
                    for (mut ship, mut at) in &mut ships {
                        ship.velocity = velocity;
                        at.translation += velocity * time.delta_secs();
                    }
                },
            )
            .add_systems(PostUpdate, fight);
        let up = 400.0;
        let ship = Ship::new("fighter", crate::craft::ship::flight().unwrap());
        let ship = app
            .world_mut()
            .spawn((ship, Transform::from_xyz(0.0, up, 0.0)))
            .id();
        app.world_mut().spawn(Aboard::of(ship));
        let drones = (0..5)
            .map(|seat| {
                let (_, vitals) = Vitals::creature(ROW).unwrap();
                let a = seat as f32 / 5.0 * std::f32::consts::TAU;
                let at = Vec3::new(a.cos() * 30.0, up, a.sin() * 30.0);
                app.world_mut()
                    .spawn((
                        Rogue {
                            mind: Mind::new(at, seat),
                            quarry: None,
                            seat,
                            health: vitals.health.now,
                            puff: 0.0,
                            down: false,
                            glare: Entity::PLACEHOLDER,
                            line: Entity::PLACEHOLDER,
                        },
                        vitals,
                        Targetable,
                        Struck::default(),
                        Transform::from_translation(at),
                        Visibility::default(),
                    ))
                    .id()
            })
            .collect();
        (app, ship, drones)
    }

    /// The shots fired over `seconds`, all of them.
    fn shots(app: &mut App, seconds: f32) -> usize {
        let mut cursor = app.world().resource::<Messages<Fire>>().get_cursor();
        let mut fired = 0;
        for _ in 0..(seconds * 60.0) as usize {
            app.update();
            fired += cursor
                .read(app.world().resource::<Messages<Fire>>())
                .count();
        }
        fired
    }

    /// A new player who sits still and takes every shot has the time to down
    /// the ring one drone after another, even as nothing is dodged.
    #[test]
    fn a_new_player_outlasts_the_first_half_minute_taking_every_shot() {
        let (mut app, ship, _) = app(Vec3::ZERO);
        let fired = shots(&mut app, 30.0);
        let hull = app.world().get::<Ship>(ship).unwrap().hull.most;
        let (_, damage) = bite();
        assert!(fired > 12, "they fight: {fired}");
        assert!(
            (fired as f32) * damage < hull,
            "{fired} shots of {damage} on a hull of {hull}"
        );
    }

    #[test]
    fn one_turned_on_a_ship_the_others_join_it() {
        let (mut app, ship, drones) = app(Vec3::ZERO);
        // Near the first only: 55 m out past it, the far side of the ring off.
        app.world_mut()
            .get_mut::<Transform>(ship)
            .unwrap()
            .translation = Vec3::new(85.0, 400.0, 0.0);
        for _ in 0..4 {
            app.update();
        }
        for drone in &drones {
            assert!(app.world().get::<Rogue>(*drone).unwrap().roused());
        }
    }

    #[test]
    fn a_ship_parked_or_empty_or_let_go_is_left_alone() {
        for case in 0..3 {
            let (mut app, ship, drones) = app(Vec3::ZERO);
            match case {
                0 => {
                    app.world_mut().entity_mut(ship).insert(Parked);
                }
                1 => {
                    let mut pilots = app.world_mut().query_filtered::<Entity, With<Aboard>>();
                    let pilot = pilots.single(app.world()).unwrap();
                    app.world_mut().despawn(pilot);
                }
                _ => {
                    let mut let_go = Battered::default();
                    let_go.spared = true;
                    app.world_mut().entity_mut(ship).insert(let_go);
                }
            }
            assert_eq!(shots(&mut app, 8.0), 0, "case {case}");
            assert!(!app.world().get::<Rogue>(drones[0]).unwrap().roused());
        }
    }

    #[test]
    fn down_it_is_blown_up_once_and_unseen() {
        let (mut app, _, drones) = app(Vec3::ZERO);
        app.update();
        app.world_mut().entity_mut(drones[0]).remove::<Targetable>();
        let mut cursor = app.world().resource::<Messages<Explode>>().get_cursor();
        let mut blasts = 0;
        for _ in 0..5 {
            app.update();
            let said = app.world().resource::<Messages<Explode>>();
            blasts += cursor.read(said).filter(|e| e.what == What::Blast).count();
        }
        assert_eq!(blasts, 1);
        assert_eq!(
            app.world().get::<Visibility>(drones[0]),
            Some(&Visibility::Hidden)
        );
    }
}
