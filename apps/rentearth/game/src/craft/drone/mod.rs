//! A companion drone: Kozak Interactive's Aeris (`bake/export_drone.sh`), at
//! its owner's shoulder. It leans the way it flies, and within range of its
//! target folds its gun arm down, holds a laser on it and fires in bursts;
//! ranges and bursts are the pack's attack preset (DA_AttackSkill), in metres.
//!
//! It is shielded ([`Shield`]) and foes go for it ([`Harried`]): it darts
//! clear of a blow, falls back to its owner when hurt, and mends part of the
//! way when left alone. Its health or its owner gone, it lands and goes dark.
//! The player's is recalled, repaired and sent out from its case ([`Case`]),
//! and is fitted there ([`Fitting`]): it is the `docs/vehicledb` frame of its
//! name, and the modules on it are what its shield holds.
//!
//! The player's goes for whom the player has picked only while the player's
//! weapon is out; otherwise, and with nothing picked, it is on guard and goes
//! only for a foe come near the player. `RENTEARTH_DRONE_TARGET` selects the figure nearest the
//! player for it, weapon or not,
//! `RENTEARTH_DRONE_HURT=<hp>[@<seconds>]` strikes the player's that hard, and
//! `RENTEARTH_DRONE_CASED=1` starts it in its case.
//! `RENTEARTH_DRONE_FIT=shield-emitter@dorsal,micro-cell@core:0:0` fits it.

use bevy::asset::uuid_handle;
use bevy::gltf::Gltf;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::actors::vitals::Vitals;
use crate::combat::hostile::Harried;
use crate::combat::shield::Shield;

pub mod dogfight;
mod fire;
mod fitting;
mod flight;
mod rig;
pub mod rogue;
pub mod shot;
pub(crate) use fire::*;
pub use fitting::*;
use flight::*;
use rig::*;

const MODEL: &str = "drones/aeris/aeris.glb";
/// Its rows: the case it is carried as in `docs/itemdb`, and what using the
/// case summons, in `docs/npcdb`.
pub const ITEM: &str = "aeris-drone-kit";
pub const NPC: &str = "aeris-drone";
/// Its frame in `docs/vehicledb`: its mount, its bay and what it has bare.
pub const FRAME: &str = "aeris-drone";

/// Where it hovers off the player's feet, in the player's frame: to the
/// right, up past the head, a little behind.
const SHOULDER: Vec3 = Vec3::new(1.1, 2.1, 0.6);
/// How briskly it closes on where it wants to be, and its top speed: a jog
/// is 5.6 m/s, so it keeps up and does not overshoot.
const FOLLOW: f32 = 3.0;
const TOP: f32 = 9.0;
/// Of its top speed, the pace at which a direction's lean is played in full.
const LEANED: f32 = 4.0;
/// How fast it turns to face where it means to, in radians a second.
const TURN: f32 = 4.0;
/// Clear of the ground or the sea, at the least.
const CLEAR: f32 = 0.8;
/// How wide its body is to what it flies by, and how far off that it stops.
const BODY: f32 = 0.3;
const SKIRTS: f32 = 0.05;
/// Its idle bob, metres and radians a second.
const BOB: f32 = 0.05;
const BOB_RATE: f32 = 1.7;

/// DA_AttackSkill, in metres: it senses a figure at 20 and fires from 8.
const SENSE: f32 = 20.0;
/// Metres from its owner within which a foe is a threat it goes for unasked.
const GUARD: f32 = 12.0;
/// Seconds a foe that struck it or its owner stays a threat at any distance it senses.
const GRUDGE: f32 = 10.0;
const FIRE: f32 = 8.0;
/// How far from the player it will go to close on a target.
const LEASH: f32 = 10.0;
/// Metres from its owner past which it is simply put back at the shoulder.
const LOST: f32 = 60.0;
/// A burst: 6 to 14 shots 0.08 s apart, then 0.75 to 2.5 s before the next.
const STEP: f32 = 0.08;
const STEPS: (u32, u32) = (6, 14);
const PAUSE: (f32, f32) = (0.75, 2.5);
/// How long a shot is seen as it thins away, how wide it starts, the sparks
/// at its two ends, and how bright the muzzle flashes.
const BOLT: f32 = 0.11;
/// What a shot takes off a foe: the row's laser burst.
const LASER: f32 = 4.0;
const BOLT_WIDE: f32 = 0.022;
const SPARKS: (f32, f32) = (0.05, 0.09);
const FLASH: f32 = 60_000.0;
/// The skill's colour, its lights and its shots.
const SKILL: LinearRgba = LinearRgba::rgb(1.0, 0.25, 0.0);
/// The targeting laser: its red, and how thin.
const POINTER: LinearRgba = LinearRgba::rgb(1.0, 0.02, 0.03);
const POINTER_WIDE: f32 = 0.003;

const SHADER: Handle<Shader> = uuid_handle!("b7e15c2d-4a39-4f81-9d06-52c8e3a7f114");
/// Where on a figure it aims: the chest.
const CHEST: f32 = 1.3;
/// How fast the arm swings onto its aim, and how near the arm must be
/// unfolded before it aims or fires.
const AIM_RATE: f32 = 12.0;
const READY: f32 = 0.95;
/// Its signal lost: how fast it comes down, how far off the ground it rests,
/// and what is written over it, to those within sight of it.
const SINK: f32 = 1.6;
const RESTS: f32 = 0.15;
const LOST_LINE: &str = "Controller Signal Lost";
const DOWN_LINE: &str = "Drone Disabled";
/// In its case: health mended a second, and the share of it the drone must
/// have to be sent out.
const REPAIR: f32 = 2.0;
const FLIES: f32 = 0.5;
/// How far out its shield's shell is.
const SHELL: f32 = 0.36;
/// Under this share of its health it falls back; it goes in again at `FLIES`.
const FALLS_BACK: f32 = 0.35;
/// Unstruck this long it mends itself, this much a second, to this share.
const CALM: f32 = 6.0;
const MENDS: f32 = 1.0;
const MENDS_TO: f32 = 0.6;
/// A dart clear of a blow: how far, how long it is held, how much quicker
/// than its following it is made, and how long before it can make another.
const DART: f32 = 4.5;
const DARTS_FOR: f32 = 0.7;
const DART_PACE: f32 = 2.2;
const DARTS_EVERY: f32 = 3.0;
const LOST_SEEN: f32 = 40.0;
const LOST_WIDE: f32 = 240.0;
const LOST_INK: Color = Color::srgb(1.0, 0.62, 0.3);

pub struct DronePlugin;

impl Plugin for DronePlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry::<Drone>()
            .add_message::<crate::combat::hostile::Assault>();
        let in_case = crate::base::dev::get("RENTEARTH_DRONE_CASED").is_some_and(|v| v == "1");
        app.add_plugins(MaterialPlugin::<BeamMaterial>::default())
            .add_plugins((shot::ShotPlugin, rogue::RoguePlugin))
            .insert_resource(Case {
                out: !in_case,
                ..default()
            })
            .init_resource::<Fitting>()
            .init_resource::<Spent>()
            .add_systems(Startup, (compile, load, beam_assets))
            .add_systems(
                Update,
                (clips, follow, animate, fire, beams, fade, signal)
                    .chain()
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(
                Update,
                (pick_for_shot, hurt_for_shot, issue, cased, refit, beset)
                    .before(follow)
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(Update, keep)
            .add_systems(PostUpdate, aim.in_set(crate::base::Phase::Bend));
    }
}

impl crate::world::anchor::Carried for Drone {
    fn carry(&mut self, by: &crate::world::anchor::Rebased) {
        self.velocity = by.way(self.velocity);
        self.yaw += by.yaw();
    }
}

#[derive(Component)]
pub struct Drone {
    /// The ally it is with; the player's has none.
    ally: Option<Entity>,
    velocity: Vec3,
    yaw: f32,
    /// How far the rotors and the arm are unfolded, 0 to 1.
    deployed: f32,
    armed: f32,
    target: Option<Entity>,
    burst: Burst,
    rig: Option<Rig>,
    started: bool,
    stowed: bool,
    /// It has had an owner; without one since, its signal is lost.
    linked: bool,
    lost: bool,
    /// Its health gone.
    down: bool,
    landed: bool,
    /// Called back to its case.
    recalled: bool,
    /// Hurt, it keeps to its owner and gives up its target.
    fallen_back: bool,
    /// Seconds since a blow last landed on it.
    unstruck: f32,
    /// A dart under way: which way, and the seconds left of it.
    dart: Option<(Vec3, f32)>,
    /// Seconds before it can dart again.
    winded: f32,
    /// A foe that struck it or its owner, and the seconds it is held against them.
    grudge: Option<(Entity, f32)>,
    trace: Option<Entity>,
    sign: Option<Entity>,
}

/// What of the model the drone moves itself, found once it is in.
struct Rig {
    player: Entity,
    arm: Entity,
    arm_rest: Quat,
    muzzle: Entity,
    laser: Entity,
    /// The lights' material, which Unreal's companion lights at runtime.
    led: Option<Handle<StandardMaterial>>,
}

#[derive(Default)]
struct Burst {
    /// Shots left in the burst under way.
    left: u32,
    /// Seconds to the next shot, or to the next burst when none are left.
    wait: f32,
    count: u32,
}

#[derive(Resource)]
struct Loading(Handle<Gltf>);

#[derive(Resource)]
struct Clips {
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    /// Forward, then each 45 degrees turning to the right: forward right,
    /// right, backward right, backward, backward left, left, forward left.
    leans: [AnimationNodeIndex; 8],
    deploy: (AnimationNodeIndex, f32),
    arm: (AnimationNodeIndex, f32),
}

/// Light added over the scene (`beam.wesl`): a core, a sheath round it, and
/// in `shape` how tight each is, the ripple's depth and whether it is a spark.
#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct BeamMaterial {
    #[uniform(0)]
    hot: Vec4,
    #[uniform(1)]
    tint: Vec4,
    #[uniform(2)]
    shape: Vec4,
}

impl Material for BeamMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("../beam.wesl"),
            "rentearth/beam.wesl".to_owned(),
        ),
    );
}

#[derive(Resource)]
pub(crate) struct BeamAssets {
    mesh: Handle<Mesh>,
    ball: Handle<Mesh>,
    bolt: Handle<BeamMaterial>,
    spark: Handle<BeamMaterial>,
    trace: Handle<BeamMaterial>,
}

/// The targeting laser, from the drone's laser to its target.
#[derive(Component)]
struct Trace(Entity);

/// The line over a drone come down, and whether it says it is disabled.
#[derive(Component)]
struct Sign(Entity, bool);

/// The player's drone does as its case says, and is repaired in it.
fn cased(time: Res<Time>, mut case: ResMut<Case>, mut drones: Query<(&mut Drone, &mut Vitals)>) {
    for (mut drone, mut vitals) in &mut drones {
        if drone.ally.is_some() {
            continue;
        }
        drone.recalled = !case.out;
        let inside = drone.recalled && drone.deployed <= 0.0;
        if inside && vitals.health.now < vitals.health.most {
            let mended = vitals.health.now + REPAIR * time.delta_secs();
            vitals.health.now = mended.min(vitals.health.most);
        }
        case.set_if_neq(Case {
            out: case.out,
            health: Some(vitals.health),
            inside,
        });
    }
}

/// What foes have done to it: their blows on its shield and then its health,
/// a dart clear of the next when it has one in it, falling back when it is
/// hurt, and mending when it has been left alone.
fn beset(
    time: Res<Time>,
    mut drones: Query<(
        &mut Drone,
        &mut Harried,
        &mut Vitals,
        Option<&mut Shield>,
        &Transform,
    )>,
) {
    let dt = time.delta_secs();
    for (mut drone, mut harried, mut vitals, mut shield, at) in &mut drones {
        drone.unstruck += dt;
        for blow in std::mem::take(&mut harried.blows) {
            let from = blow.from - at.translation;
            let through = match shield.as_mut() {
                Some(shield) => shield.take(blow.amount, from),
                None => blow.amount,
            };
            if through > 0.0 {
                vitals.health.spend(through);
            }
            drone.unstruck = 0.0;
        }
        drone.winded = (drone.winded - dt).max(0.0);
        if let Some(from) = harried.warned.take()
            && drone.winded <= 0.0
        {
            drone.dart = Some((dart(at.translation, from, drone.yaw), DARTS_FOR));
            drone.winded = DARTS_EVERY;
        }
        let share = vitals.health.share();
        if share < FALLS_BACK {
            drone.fallen_back = true;
        } else if share >= FLIES {
            drone.fallen_back = false;
        }
        let away = drone.stowed || drone.recalled || drone.lost || drone.down;
        harried.open = drone.linked && !away && !drone.fallen_back;
        if drone.down
            && let Some(shield) = shield.as_mut()
            && shield.pool.now > 0.0
        {
            shield.fail();
        }
        // One with no case to be mended in gets itself up again.
        let mends = !drone.down || drone.ally.is_some();
        let most = vitals.health.most * MENDS_TO;
        if mends && drone.unstruck >= CALM && vitals.health.now < most {
            vitals.health.now = (vitals.health.now + MENDS * dt).min(most);
        }
    }
}

/// Which way it darts clear of a blow from `from`: away and to one side,
/// the side its nose is already on, and up.
fn dart(at: Vec3, from: Vec3, yaw: f32) -> Vec3 {
    let away = (at - from).with_y(0.0).normalize_or(Vec3::X);
    let side = Vec3::new(-away.z, 0.0, away.x);
    let nose = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    let side = if side.dot(nose) < 0.0 { -side } else { side };
    (away + side * 0.8 + Vec3::Y * 0.3).normalize()
}

/// `RENTEARTH_DRONE_HURT=<hp>[@<seconds>]`: the player's struck that hard
/// from its right, once, three seconds in or when it says.
fn hurt_for_shot(
    time: Res<Time>,
    mut blow: Local<Option<Option<(f32, f32)>>>,
    mut drones: Query<(&Drone, &Transform, &mut Harried)>,
) {
    let Some((hurt, at)) = *blow.get_or_insert_with(|| {
        let set = crate::base::dev::get("RENTEARTH_DRONE_HURT")?;
        let (hp, at) = set.split_once('@').unwrap_or((set, "3"));
        Some((hp.parse().ok()?, at.parse().ok()?))
    }) else {
        return;
    };
    if time.elapsed_secs() < at {
        return;
    }
    *blow = Some(None);
    for (drone, place, mut harried) in &mut drones {
        if drone.ally.is_none() {
            harried.blows.push(crate::combat::hostile::Blow {
                amount: hurt,
                from: place.translation + place.rotation * Vec3::new(2.0, 0.3, -1.0),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actors::figure::{Figure, Selected};
    use crate::actors::people::Player;
    use crate::combat::hostile::Foe;
    use crate::world::terrain::{height, waterline};
    use kbve_proto::kbve::vehicle::v1::{Fitted, VehicleStat, fitted::At};
    use kbve_registry::fit::Misfit;

    #[test]
    fn the_drone_case_in_the_pack_summons_the_drone_in_the_field() {
        use kbve_proto::kbve::item::v1::UseEffectType;
        use kbve_proto::kbve::npc::v1::NpcTypeFlag;

        let items = crate::base::rows::items();
        let case = items
            .items
            .iter()
            .find(|item| item.r#ref == ITEM)
            .expect("an itemdb row for the drone's case");
        let summons: Vec<_> = case
            .use_effects
            .iter()
            .filter(|effect| effect.r#type == UseEffectType::Summon as i32)
            .filter_map(|effect| effect.summon_ref.as_deref())
            .collect();
        assert_eq!(summons, [NPC]);

        let npcs = crate::base::rows::npcs();
        let drone = npcs
            .npcs
            .iter()
            .find(|npc| npc.r#ref == NPC)
            .expect("an npcdb row for the drone");
        for flag in [NpcTypeFlag::Companion, NpcTypeFlag::Summon] {
            assert_ne!(drone.type_flags & flag as i32, 0, "{flag:?}");
        }
        assert!(
            drone
                .spatial
                .as_ref()
                .is_some_and(|s| s.can_fly == Some(true))
        );
    }

    fn held(ally: Option<Entity>, at: Vec3) -> (Drone, Transform, Visibility) {
        (
            Drone {
                ally,
                velocity: Vec3::ZERO,
                yaw: 0.0,
                deployed: 1.0,
                armed: 0.0,
                target: None,
                burst: Burst::default(),
                rig: None,
                started: false,
                stowed: false,
                linked: false,
                lost: false,
                down: false,
                landed: false,
                recalled: false,
                fallen_back: false,
                unstruck: CALM,
                dart: None,
                winded: 0.0,
                grudge: None,
                trace: None,
                sign: None,
            },
            Transform::from_translation(at),
            Visibility::default(),
        )
    }

    /// What the frame's shield holds with nothing fitted.
    const BARE: f32 = 20.0;

    fn on(item: &str) -> Fitted {
        Fitted {
            item: item.into(),
            at: Some(At::Mount("dorsal".into())),
            turned: false,
            wear: 0.0,
        }
    }

    fn in_core(item: &str, x: u32, y: u32) -> Fitted {
        Fitted {
            item: item.into(),
            at: Some(At::Cell(kbve_proto::kbve::vehicle::v1::BayCell {
                bay: "core".into(),
                x,
                y,
            })),
            turned: false,
            wear: 0.0,
        }
    }

    #[test]
    fn its_frame_is_its_creature_and_its_parts_are_its_shield() {
        let mut fitting = Fitting::default();
        let frame = fitting.frame().expect("vehicledb has the drone's frame");
        let hull = frame
            .stats
            .iter()
            .find(|stat| stat.stat == VehicleStat::Hull as i32)
            .map(|stat| stat.value);
        let (_, vitals) = Vitals::creature(NPC).expect("npcdb has the drone");
        assert_eq!(hull, Some(vitals.health.most));
        assert_eq!(fitting.shield(), BARE);

        fitting
            .fit(on("shield-emitter"))
            .expect("a bare drone feeds one");
        assert_eq!(fitting.shield(), 40.0);
        assert_eq!(fitting.power(), (2.0, 2.0));
        assert!(matches!(
            fitting.fit(in_core("shield-capacitor", 0, 0)),
            Err(Misfit::Underpowered { .. })
        ));
        assert_eq!(fitting.shield(), 40.0, "refused, it is as it was");
    }

    #[test]
    fn a_second_coil_wants_a_cell_and_the_cell_stays_while_it_is_needed() {
        let mut fitting = Fitting::default();
        assert!(matches!(
            fitting.fit(on("shield-emitter-mk2")),
            Err(Misfit::Underpowered { .. })
        ));
        fitting.fit(in_core("micro-cell", 0, 0)).unwrap();
        fitting.fit(on("shield-emitter-mk2")).unwrap();
        fitting.fit(in_core("shield-capacitor", 1, 0)).unwrap();
        assert_eq!(fitting.shield(), BARE + 45.0 + 10.0);
        assert!(matches!(
            fitting.fit(in_core("shield-capacitor", 1, 0)),
            Err(Misfit::Overlaps { .. })
        ));

        let cell = fitting.holds(&in_core("", 0, 0).at.unwrap()).unwrap();
        assert!(matches!(
            fitting.take(cell),
            Err(Misfit::Underpowered { .. })
        ));
        let coil = fitting.holds(&on("").at.unwrap()).unwrap();
        assert_eq!(fitting.take(coil).unwrap(), "shield-emitter-mk2");
        assert_eq!(fitting.shield(), BARE + 10.0);
    }

    #[test]
    fn what_is_fitted_is_kept_with_the_fleet_and_back_the_next_run() {
        use crate::craft::aboard::Ships;
        let run = |ships: Ships| {
            let mut app = App::new();
            app.insert_resource(ships)
                .init_resource::<Fitting>()
                .add_systems(Update, keep);
            app.update();
            app
        };
        let mut app = run(Ships::of(default()));
        assert!(app.world().resource::<Fitting>().parts().is_empty());
        let mut fitting = app.world_mut().resource_mut::<Fitting>();
        fitting.fit(on("shield-emitter")).unwrap();
        app.update();
        let ships = app.world_mut().remove_resource::<Ships>().unwrap();
        let mut app = run(ships);
        let fitted = app.world().resource::<Fitting>();
        assert_eq!(fitted.parts(), [on("shield-emitter")]);
        assert!(fitted.shield() > 0.0);
        app.world_mut().resource_mut::<Fitting>().take(0).unwrap();
        app.update();
        let ships = app.world().resource::<Ships>();
        assert!(ships.fit_of(FRAME).is_some_and(|fit| fit.parts.is_empty()));
    }

    #[test]
    fn fitted_its_shield_grows_and_keeps_its_share() {
        let mut app = App::new();
        app.init_resource::<Fitting>().add_systems(Update, refit);
        let player = app
            .world_mut()
            .spawn((held(None, SHOULDER), Shield::new(1.0, SHELL)))
            .id();
        let ally = app
            .world_mut()
            .spawn((
                held(Some(Entity::PLACEHOLDER), SHOULDER),
                Shield::new(1.0, SHELL),
            ))
            .id();
        app.update();
        let holds = |app: &App, drone: Entity| app.world().get::<Shield>(drone).unwrap().pool;
        assert_eq!(holds(&app, player).now, BARE);
        app.world_mut()
            .resource_mut::<Fitting>()
            .fit(on("shield-emitter"))
            .unwrap();
        app.update();
        assert_eq!(
            (holds(&app, player).now, holds(&app, player).most),
            (40.0, 40.0)
        );
        assert_eq!(holds(&app, ally).most, BARE, "an ally's is as it came");
    }

    /// A drone with its shield and health at the player's shoulder, `beset`
    /// and `follow` run a tenth of a second a frame.
    fn fought() -> (App, Entity) {
        let mut app = flown();
        app.add_systems(Update, beset.before(follow));
        app.world_mut()
            .spawn((Player, Transform::default(), Figure::default()));
        let (_, vitals) = Vitals::creature(NPC).expect("npcdb has the drone");
        let drone = app
            .world_mut()
            .spawn((
                held(None, SHOULDER),
                vitals,
                Shield::new(BARE, SHELL),
                Harried::default(),
            ))
            .id();
        // `follow` finds its owner, then `beset` has it out to be gone for.
        app.update();
        app.update();
        (app, drone)
    }

    fn struck(app: &mut App, drone: Entity, amount: f32) {
        app.world_mut()
            .get_mut::<Harried>(drone)
            .unwrap()
            .blows
            .push(crate::combat::hostile::Blow {
                amount,
                from: Vec3::new(2.0, 0.0, 0.0),
            });
        app.update();
    }

    #[test]
    fn a_blow_is_on_its_shield_first_and_hurt_it_falls_back_out_of_reach() {
        let (mut app, drone) = fought();
        assert!(app.world().get::<Harried>(drone).unwrap().open);
        let whole = sound(&app, drone);
        struck(&mut app, drone, BARE - 1.0);
        assert_eq!(sound(&app, drone), whole, "its shield took it");

        struck(&mut app, drone, 1.0 + whole * (1.0 - FALLS_BACK) + 1.0);
        let flying = app.world().get::<Drone>(drone).unwrap();
        assert!(flying.fallen_back && !flying.down);
        assert!(!app.world().get::<Harried>(drone).unwrap().open);
    }

    #[test]
    fn left_alone_it_mends_part_of_the_way_and_goes_in_again() {
        let (mut app, drone) = fought();
        let whole = sound(&app, drone);
        struck(&mut app, drone, BARE + whole - 1.0);
        assert_eq!(sound(&app, drone), 1.0);
        for _ in 0..((CALM + whole / MENDS) / 0.1) as usize + 20 {
            app.update();
        }
        assert!((sound(&app, drone) - whole * MENDS_TO).abs() < 1e-3);
        assert!(!app.world().get::<Drone>(drone).unwrap().fallen_back);
        assert!(app.world().get::<Harried>(drone).unwrap().open);
    }

    #[test]
    fn warned_of_a_blow_it_darts_out_of_its_reach_and_not_twice_running() {
        let (mut app, drone) = fought();
        let from = Vec3::new(2.0, 0.0, 0.0);
        let off = |app: &App| {
            app.world()
                .get::<Transform>(drone)
                .unwrap()
                .translation
                .xz()
                .distance(from.xz())
        };
        let before = off(&app);
        app.world_mut().get_mut::<Harried>(drone).unwrap().warned = Some(from);
        for _ in 0..5 {
            app.update();
        }
        assert!(off(&app) > before + 2.0, "{} from {before}", off(&app));
        app.world_mut().get_mut::<Harried>(drone).unwrap().warned = Some(from);
        app.update();
        let winded = app.world().get::<Drone>(drone).unwrap().winded;
        assert!(
            winded < DARTS_EVERY - 0.4,
            "a second dart so soon: {winded}"
        );
    }

    fn sound(app: &App, drone: Entity) -> f32 {
        app.world().get::<Vitals>(drone).unwrap().health.now
    }

    #[test]
    fn recalled_it_is_mended_in_its_case_and_goes_out_only_half_sound() {
        let mut app = flown();
        app.insert_resource(Case {
            out: true,
            ..default()
        })
        .add_systems(Update, cased.before(follow));
        app.world_mut()
            .spawn((Player, Transform::default(), Figure::default()));
        let (_, mut vitals) = Vitals::creature(NPC).expect("npcdb has the drone");
        vitals.health.spend(vitals.health.most);
        let drone = app.world_mut().spawn((held(None, SHOULDER), vitals)).id();
        for _ in 0..600 {
            app.update();
        }
        let flying = app.world().get::<Drone>(drone).unwrap();
        assert!(flying.down && flying.landed, "its health gone, it is down");
        assert_eq!(sound(&app, drone), 0.0, "and is not mended where it lies");

        app.world_mut().resource_mut::<Case>().toggle();
        // Its rotors are folded by `animate`, which needs the model.
        app.world_mut().get_mut::<Drone>(drone).unwrap().deployed = 0.0;
        app.update();
        app.update();
        let case = *app.world().resource::<Case>();
        assert!(case.inside && !case.flies());
        assert_eq!(
            app.world().get::<Visibility>(drone),
            Some(&Visibility::Hidden)
        );
        app.world_mut().resource_mut::<Case>().toggle();
        assert!(!app.world().resource::<Case>().out, "too broken to go out");

        for _ in 0..((vitals.health.most * FLIES / REPAIR / 0.1) as usize + 5) {
            app.update();
        }
        app.world_mut().resource_mut::<Case>().toggle();
        assert!(app.world().resource::<Case>().out);
        app.update();
        assert!(sound(&app, drone) >= vitals.health.most * FLIES);
    }

    #[test]
    fn a_spent_shot_is_laid_again_not_spawned_anew() {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(50),
            ))
            .init_resource::<Spent>()
            .add_systems(Update, fade);
        let beam = BeamAssets {
            mesh: default(),
            ball: default(),
            bolt: default(),
            spark: default(),
            trace: default(),
        };
        let parts = |app: &mut App| {
            let mut parts = app.world_mut().query_filtered::<Entity, With<Pooled>>();
            parts.iter(app.world()).count()
        };
        let shoot = |app: &mut App| {
            bolt(
                &mut app.world_mut().commands(),
                &beam,
                Vec3::ZERO,
                Vec3::X * 5.0,
                1.0,
            );
            app.world_mut().flush();
        };
        shoot(&mut app);
        assert_eq!(parts(&mut app), 4);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(
            app.world()
                .resource::<Spent>()
                .0
                .iter()
                .map(Vec::len)
                .sum::<usize>(),
            4
        );
        shoot(&mut app);
        assert_eq!(parts(&mut app), 4);
        let mut shown = app.world_mut().query::<(&Pooled, &Visibility)>();
        assert!(
            shown
                .iter(app.world())
                .all(|(_, seen)| *seen == Visibility::Inherited)
        );
    }

    fn flown() -> App {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(100),
            ))
            .add_message::<crate::combat::hostile::Assault>()
            .add_systems(Update, follow);
        app
    }

    #[test]
    fn its_owner_gone_it_lands_where_it_is_and_says_so() {
        let mut app = flown();
        let ally = app
            .world_mut()
            .spawn((Transform::default(), Figure::default()))
            .id();
        let drone = app.world_mut().spawn(held(Some(ally), SHOULDER)).id();
        for _ in 0..5 {
            app.update();
        }
        assert!(!app.world().get::<Drone>(drone).unwrap().lost);

        app.world_mut().despawn(ally);
        for _ in 0..600 {
            app.update();
        }
        let flying = app.world().get::<Drone>(drone).unwrap();
        assert!(flying.lost && flying.landed);
        let at = app.world().get::<Transform>(drone).unwrap().translation;
        let ground = height(at.x, at.z).max(waterline());
        assert!((at.y - ground - RESTS).abs() < 1e-3, "{at:?} over {ground}");
    }

    #[test]
    fn the_players_goes_for_the_picked_with_the_weapon_out_and_for_foes_on_guard() {
        let mut app = flown();
        app.init_resource::<crate::actors::people::Sighting>();
        app.world_mut()
            .spawn((Player, Transform::default(), Figure::default()));
        let picked = app
            .world_mut()
            .spawn((Selected, GlobalTransform::from_xyz(3.0, 0.0, 0.0)))
            .id();
        let drone = app.world_mut().spawn(held(None, SHOULDER)).id();
        app.update();
        assert_eq!(app.world().get::<Drone>(drone).unwrap().target, None);
        app.world_mut()
            .resource_mut::<crate::actors::people::Sighting>()
            .armed = true;
        app.update();
        assert_eq!(
            app.world().get::<Drone>(drone).unwrap().target,
            Some(picked)
        );
        app.world_mut()
            .resource_mut::<crate::actors::people::Sighting>()
            .armed = false;
        app.update();
        assert_eq!(app.world().get::<Drone>(drone).unwrap().target, None);
        let foe = app
            .world_mut()
            .spawn((Foe, GlobalTransform::from_xyz(-5.0, 0.0, 0.0)))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Drone>(drone).unwrap().target,
            Some(foe),
            "on guard, it goes for a foe come near"
        );
        app.world_mut()
            .entity_mut(foe)
            .insert(GlobalTransform::from_xyz(-15.0, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().get::<Drone>(drone).unwrap().target, None);
    }

    #[test]
    fn on_guard_it_goes_for_a_foe_that_struck_past_where_it_would_look() {
        use crate::combat::hostile::Assault;
        let mut app = flown();
        app.init_resource::<crate::actors::people::Sighting>();
        let player = app
            .world_mut()
            .spawn((Player, Transform::default(), Figure::default()))
            .id();
        let drone = app.world_mut().spawn(held(None, SHOULDER)).id();
        let far = GlobalTransform::from_xyz(GUARD + 4.0, 0.0, 0.0);
        let foe = app.world_mut().spawn((Foe, far)).id();
        let other = app.world_mut().spawn((Foe, far)).id();
        let target = |app: &App| app.world().get::<Drone>(drone).unwrap().target;
        app.update();
        assert_eq!(target(&app), None);
        app.world_mut().write_message(Assault {
            by: foe,
            on: player,
        });
        app.update();
        assert_eq!(target(&app), Some(foe), "it struck the player");
        app.world_mut().write_message(Assault {
            by: other,
            on: drone,
        });
        app.update();
        assert_eq!(target(&app), Some(other), "it struck the drone");
        for _ in 0..(GRUDGE * 10.0) as usize + 2 {
            app.update();
        }
        assert_eq!(target(&app), None, "held against it only a while");
    }

    #[test]
    fn armed_it_leaves_a_picked_ally_or_drone_alone() {
        use crate::actors::people::Ally;
        let mut app = flown();
        app.insert_resource(crate::actors::people::Sighting {
            armed: true,
            ..default()
        });
        app.world_mut()
            .spawn((Player, Transform::default(), Figure::default()));
        let drone = app.world_mut().spawn(held(None, SHOULDER)).id();
        let ally = app
            .world_mut()
            .spawn((Ally, Selected, GlobalTransform::from_xyz(3.0, 0.0, 0.0)))
            .id();
        app.update();
        assert_eq!(app.world().get::<Drone>(drone).unwrap().target, None);
        app.world_mut().entity_mut(ally).remove::<Selected>();
        let (other, at, seen) = held(None, Vec3::new(3.0, 0.0, 0.0));
        app.world_mut()
            .spawn((other, at, seen, Selected, GlobalTransform::from(at)));
        app.update();
        assert_eq!(app.world().get::<Drone>(drone).unwrap().target, None);
    }

    #[test]
    fn before_it_has_an_owner_it_waits_where_it_is() {
        let mut app = flown();
        let at = Vec3::new(0.0, 500.0, 0.0);
        let drone = app.world_mut().spawn(held(None, at)).id();
        for _ in 0..20 {
            app.update();
        }
        assert!(!app.world().get::<Drone>(drone).unwrap().lost);
        assert_eq!(app.world().get::<Transform>(drone).unwrap().translation, at);
    }

    #[test]
    fn still_it_idles() {
        let (idle, leaned) = leans(Vec3::ZERO);
        assert_eq!(idle, 1.0);
        assert!(leaned.iter().all(|w| *w == 0.0));
    }

    #[test]
    fn flat_out_ahead_it_leans_forward_only() {
        let (idle, leaned) = leans(Vec3::new(0.0, 0.0, -LEANED * 2.0));
        assert!(idle.abs() < 1e-5);
        assert!((leaned[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn between_two_leans_it_shares_them() {
        // 67.5 degrees right of ahead: half forward right, half right.
        let (_, between) =
            leans(Quat::from_rotation_y(-std::f32::consts::PI * 3.0 / 8.0) * Vec3::NEG_Z * LEANED);
        assert!(
            (between[1] - 0.5).abs() < 1e-3 && (between[2] - 0.5).abs() < 1e-3,
            "{between:?}"
        );
    }

    #[test]
    fn the_weights_sum_to_one() {
        for i in 0..32 {
            let turn = Quat::from_rotation_y(i as f32 * 0.37);
            let (idle, leaned) = leans(turn * Vec3::NEG_Z * (i as f32 * 0.2));
            let total: f32 = idle + leaned.iter().sum::<f32>();
            assert!((total - 1.0).abs() < 1e-4, "{i}: {total}");
        }
    }

    #[test]
    fn it_turns_the_short_way_round() {
        let next = turned(3.0, -3.0, 0.1);
        assert!(next > 3.0, "{next}");
    }

    #[test]
    fn it_closes_only_to_firing_range_and_never_past_its_leash() {
        let owner = Vec3::ZERO;
        let shoulder = Vec3::new(1.0, 2.0, 0.0);
        assert_eq!(
            closing(owner, shoulder, Vec3::new(0.0, 0.0, -4.0)),
            shoulder
        );
        let far = closing(owner, shoulder, Vec3::new(0.0, 0.0, -100.0));
        assert!((far.xz().length() - LEASH).abs() < 1e-4);
        assert_eq!(far.y, shoulder.y);
    }

    #[test]
    fn mixed_numbers_stay_in_range() {
        for step in 0..1000 {
            let n = mix(7, step);
            assert!((0.0..1.0).contains(&n));
        }
    }
}
