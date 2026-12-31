//! A boss hunted for a bounty: one of npcdb's rows flagged a boss and given a
//! place (`row`). Once the bounty wants them (`people::mark`), they stand at
//! that place under a beacon; come near or shot, they raise a wall of glyphs
//! round it and fight in stages until felled, or until whoever fights them
//! falls or leaves.

use bevy::prelude::*;
use bevy_quests::Journal;

use crate::actors::figure::{Figure, yaw_of};
use crate::actors::model::{Cast, Weapon};
use crate::actors::people::mark::{Felled, Mark};
use crate::actors::people::{Npc, Player};
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Foe, Shootable, Slain, Struck, loot, rolls};
use crate::items::gear::{Clothed, Wears, WornPiece};
use crate::items::loose::Shed;
use crate::places::solid::{Body, Solids};
use crate::world::anchor::{Carried, CarryApp, Rebased};

mod bar;
mod fx;
mod matrix;
mod row;

use fx::{Brief, DANGER, GlyphMaterial, Kit, MarkMaterial, NEON};
pub use row::{Fighter, Kind};

/// Worn by one whose row does not say.
const OUTFIT: &str = "soldier_v1,weapon=sidearm_v1";
/// Of what they wear, the colour it is taken down to.
const DARK: Vec3 = Vec3::new(0.10, 0.13, 0.11);
const SHOOTABLE: Shootable = Shootable {
    centre: 1.0,
    radius: 0.45,
};
/// Metres over the feet a shot is aimed at, and looked from.
const CHEST: f32 = 1.2;
/// Metres high the wall round a fight is, and the beacon over where one is.
const WALL: f32 = 9.0;
const BEACON: (f32, f32) = (0.7, 160.0);
/// Seconds a line is held still before the burst goes down it.
const LOCKED: f32 = 0.35;
/// Seconds between bolts, and radians between those of a fan.
const BETWEEN: f32 = 0.14;
const FANNED: f32 = 0.1;
/// Metres of a bolt's middle that it strikes within.
const BOLT: f32 = 0.5;
const BOLT_SIDE: f32 = 0.26;
/// Metres either side of the ring running out that it strikes within, and
/// that a mark reaches up.
const RING: f32 = 0.45;
const UP: f32 = 2.5;
/// Seconds one is on its knees between stages, and lies once felled.
const REBOOTS: f32 = 2.4;
const LIES: f32 = 40.0;
const WATCHED: f32 = 5.0;
/// Seconds the player is down, or gone from the fight, before it is over.
const LOST: f32 = 1.5;
const GONE: f32 = 5.0;
/// Metres up or down from it that is out of the fight, and times its arena's
/// width.
const OFF_LEVEL: f32 = 8.0;
const FAR: f32 = 1.6;
/// Metres off at which they leave rather than be closed with.
const CLOSE: f32 = 4.0;
/// Shards about them, one lost at each stage.
const SHARDS: usize = 3;

pub struct BossPlugin;

impl Plugin for BossPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((fx::plugin, bar::plugin, matrix::plugin))
            .add_message::<Hurt>()
            .add_message::<Says>()
            .carry::<Boss>()
            .carry::<Bolt>()
            .add_observer(found)
            .add_systems(
                Update,
                (think, bolts, marks, rings, hurt, orbit, darken, fx::fade)
                    .chain()
                    .run_if(crate::base::state::world_runs),
            );
    }
}

/// What a boss is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    Waiting,
    Circling,
    /// Its `at`th move shown coming, and where it is aimed.
    Winding {
        at: usize,
        left: f32,
        aim: Vec3,
    },
    Firing {
        at: usize,
        gone: u32,
        next: f32,
        aim: Vec3,
    },
    /// On its knees between stages, and not to be hurt.
    Rebooting {
        left: f32,
    },
    Down {
        left: f32,
    },
}

#[derive(Component)]
pub struct Boss {
    pub fighter: Fighter,
    pub doing: Doing,
    home: Vec3,
    /// Whether the floor under its place has been found.
    set: bool,
    stage: usize,
    /// Its health when last looked at.
    health: f32,
    /// Seconds until it next does something.
    rest: f32,
    /// Which way round it circles.
    side: f32,
    /// Seconds its fight has been without the player.
    without: f32,
    last: Option<usize>,
    seed: u64,
    wall: Option<(Entity, Handle<GlyphMaterial>)>,
    beacon: Option<Entity>,
    /// The line it aims down.
    line: Option<Entity>,
}

impl Boss {
    fn new(fighter: Fighter, home: Vec3, health: f32, seed: u64) -> Self {
        Self {
            fighter,
            doing: Doing::Waiting,
            home,
            set: false,
            stage: 0,
            health,
            rest: 0.0,
            side: 1.0,
            without: 0.0,
            last: None,
            seed,
            wall: None,
            beacon: None,
            line: None,
        }
    }

    pub fn fighting(&self) -> bool {
        !matches!(self.doing, Doing::Waiting | Doing::Down { .. })
    }

    /// Whether its bar is up: through its fight, and a while after it falls.
    pub fn watched(&self) -> bool {
        self.fighting() || matches!(self.doing, Doing::Down { left } if left > LIES - WATCHED)
    }

    /// A number in `0..1`, another each time.
    fn roll(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        rolls(self.seed)()
    }
}

impl Carried for Boss {
    fn carry(&mut self, by: &Rebased) {
        self.home.carry(by);
        if let Doing::Winding { aim, .. } | Doing::Firing { aim, .. } = &mut self.doing {
            aim.carry(by);
        }
    }
}

/// One of his lines to be said: the `nth` of those his row has for `trigger`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Says {
    pub trigger: &'static str,
    pub nth: usize,
}

/// A blow the player takes, unless rolling clear of it.
#[derive(Message, Clone, Copy, Debug)]
struct Hurt {
    amount: f32,
    from: Vec3,
}

/// What of a fight goes when the fight does.
#[derive(Component, Default)]
struct Hazard;

#[derive(Component)]
#[require(Hazard)]
struct Bolt {
    going: Vec3,
    left: f32,
    amount: f32,
}

impl Carried for Bolt {
    fn carry(&mut self, by: &Rebased) {
        self.going = by.way(self.going);
    }
}

/// A place on the floor about to go up.
#[derive(Component)]
#[require(Hazard)]
struct Filling {
    left: f32,
    radius: f32,
    amount: f32,
}

/// A ring running out over the floor.
#[derive(Component)]
#[require(Hazard)]
struct Running {
    radius: f32,
    speed: f32,
    most: f32,
    amount: f32,
    met: bool,
}

/// The line a burst is aimed down.
#[derive(Component)]
struct Line;

/// A shard about its boss: which of them.
#[derive(Component)]
struct Shard(usize);

/// On a boss whose clothes have been taken dark.
#[derive(Component)]
struct Darkened;

/// A mark who is a boss is taken from where marks stand and put at their own
/// place.
fn found(
    marked: On<Add<Mark>>,
    mut commands: Commands,
    npcs: Query<(&Npc, &Vitals)>,
    kit: Option<Res<Kit>>,
) {
    let boss = marked.entity;
    let Ok((npc, vitals)) = npcs.get(boss) else {
        return;
    };
    let Some(fighter) = Fighter::of(&npc.0) else {
        return;
    };
    let frame = crate::places::scene::city_frame();
    let home = frame.transform_point(fighter.at);
    info!("boss: {} waits at {home:.1}", npc.0);
    let wears = Wears::parse(fighter.wears.as_deref().unwrap_or(OUTFIT));
    if let Some(cast) = &fighter.cast {
        commands.entity(boss).insert(Cast(cast.clone()));
    }
    commands
        .entity(boss)
        .remove::<Mark>()
        .insert((
            Boss::new(fighter, home, vitals.health.now, boss.to_bits()),
            wears,
            Transform::from_translation(home),
        ))
        .entry::<Figure>()
        .and_modify(move |mut figure| figure.on = Some(home.y));
    let Some(kit) = kit else {
        return;
    };
    for nth in 0..SHARDS {
        let shard = fx::cube(&mut commands, &kit, kit.hot.clone(), 0.13);
        commands.entity(shard).insert((Shard(nth), ChildOf(boss)));
    }
}

/// `yaw` round toward `wanted` the short way, at `rate` radians a second.
fn turned(yaw: f32, wanted: f32, most: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    yaw + ((wanted - yaw + PI).rem_euclid(TAU) - PI).clamp(-most, most)
}

/// The way one `off` metres from the player along `to` goes: closing or
/// backing to `keeps`, and round them besides, and how much of its run.
fn footwork(to: Vec2, keeps: f32, side: f32) -> Vec2 {
    let off = to.length();
    let Some(way) = to.try_normalize() else {
        return Vec2::ZERO;
    };
    let closing = ((off - keeps) / 3.0).clamp(-1.0, 1.0);
    let round = way.perp() * side * (1.0 - 0.6 * closing.abs());
    way * closing + round
}

/// Whether a ring `band` metres wide, gone from `was` to `now` out, has gone
/// over one `off` metres from its middle.
fn met(was: f32, now: f32, off: f32) -> bool {
    off >= was - RING && off <= now + RING
}

type Fighting = (
    Entity,
    &'static Npc,
    &'static mut Boss,
    &'static mut Transform,
    &'static mut Figure,
    &'static mut Vitals,
    &'static Struck,
    Option<&'static mut Weapon>,
    Option<&'static Body>,
);

type Fought = (&'static Transform, &'static Figure);

/// What a fight is drawn with.
#[derive(bevy::ecs::system::SystemParam)]
struct Drawing<'w> {
    kit: Res<'w, Kit>,
    glyphs: ResMut<'w, Assets<GlyphMaterial>>,
    marks: ResMut<'w, Assets<MarkMaterial>>,
}

impl Drawing<'_> {
    /// The floor's mark round `at`, as `material` draws it.
    fn floor(&mut self, at: Vec3, radius: f32, material: MarkMaterial) -> impl Bundle {
        (
            Mesh3d(self.kit.floor.clone()),
            MeshMaterial3d(self.marks.add(material)),
            fx::light(),
            Transform::from_translation(at + Vec3::Y * 0.05)
                .with_scale(Vec3::new(radius, 1.0, radius)),
        )
    }

    fn pillar(
        &mut self,
        commands: &mut Commands,
        at: Vec3,
        size: (f32, f32),
        colour: Vec3,
        now: f32,
    ) {
        fx::pillar(
            commands,
            &self.kit,
            &mut self.glyphs,
            at,
            size,
            (colour, now, 0.7),
        );
    }

    fn tube(
        &mut self,
        at: Vec3,
        (wide, high): (f32, f32),
        material: GlyphMaterial,
    ) -> (impl Bundle, Handle<GlyphMaterial>) {
        let material = self.glyphs.add(material);
        (
            (
                Mesh3d(self.kit.tube.clone()),
                MeshMaterial3d(material.clone()),
                fx::light(),
                Transform::from_translation(at + Vec3::Y * high / 2.0)
                    .with_scale(Vec3::new(wide, high, wide)),
            ),
            material,
        )
    }

    /// The wall round a fight let down.
    fn fall(
        &mut self,
        commands: &mut Commands,
        wall: Option<(Entity, Handle<GlyphMaterial>)>,
        now: f32,
    ) {
        let Some((wall, material)) = wall else {
            return;
        };
        if let Some(mut drawn) = self.glyphs.get_mut(&material) {
            *drawn = drawn.clone().gone(now, 1.0);
        }
        commands.entity(wall).try_insert(Brief(1.4));
    }
}

/// What a boss's doings come out as.
#[derive(bevy::ecs::system::SystemParam)]
struct Comes<'w> {
    slain: MessageWriter<'w, Slain>,
    shed: MessageWriter<'w, Shed>,
    says: MessageWriter<'w, Says>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn think(
    mut commands: Commands,
    time: Res<Time>,
    journal: Option<Res<Journal>>,
    mut drawing: Drawing,
    mut comes: Comes,
    mut bosses: Query<Fighting, Without<Player>>,
    player: Query<Fought, (With<Player>, Without<Boss>)>,
    places: Query<&GlobalTransform>,
    hazards: Query<Entity, With<Hazard>>,
    mut lines: Query<
        (&mut Transform, &mut MeshMaterial3d<StandardMaterial>),
        (With<Line>, Without<Boss>, Without<Player>),
    >,
    solids: Solids,
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs_wrapped();
    let Ok((target, them)) = player.single() else {
        return;
    };
    let them_at = target.translation;
    let chest = them_at + Vec3::Y * CHEST;
    for (entity, npc, mut boss, mut at, mut figure, mut vitals, struck, mut weapon, body) in
        &mut bosses
    {
        let boss = &mut *boss;
        let figure = &mut *figure;
        for clock in [
            &mut figure.fired,
            &mut figure.tossed,
            &mut figure.bashed,
            &mut figure.struck,
        ] {
            *clock += dt;
        }
        let end = |commands: &mut Commands, drawing: &mut Drawing, boss: &mut Boss| {
            drawing.fall(commands, boss.wall.take(), now);
            for gone in [boss.line.take(), boss.beacon.take()].into_iter().flatten() {
                commands.entity(gone).try_despawn();
            }
            for hazard in &hazards {
                commands.entity(hazard).try_despawn();
            }
        };
        if let Doing::Down { left } = boss.doing {
            figure.fallen = figure.fallen.map(|since| since + dt);
            boss.doing = Doing::Down { left: left - dt };
            if left <= 0.0 {
                drawing.pillar(&mut commands, at.translation, (0.8, 3.0), NEON, now);
                commands.entity(entity).despawn();
            }
            continue;
        }
        // Felled counts and is no longer wanted; given up on, it is gone.
        let wanted = |journal: &Journal| {
            let db = crate::base::rows::quests();
            journal.slain(db, &npc.0).next().is_some()
        };
        if journal
            .as_ref()
            .is_some_and(|journal| journal.is_changed() && !wanted(journal))
        {
            end(&mut commands, &mut drawing, boss);
            commands.entity(entity).despawn();
            continue;
        }
        if !boss.set {
            let Some(top) = solids.top(boss.home.xz(), boss.home.y + 3.0) else {
                continue;
            };
            boss.set = true;
            boss.home.y = top;
            at.translation = boss.home;
            figure.on = Some(top);
        }
        if boss.beacon.is_none() && !boss.fighting() {
            let cells = Vec2::new(6.0, 180.0);
            let material = GlyphMaterial::wall(NEON, 2.2, cells, now, 2.0);
            let (tube, _) = drawing.tube(boss.home, BEACON, material);
            boss.beacon = Some(commands.spawn(tube).id());
        }

        let to = them_at.xz() - at.translation.xz();
        let off = to.length();
        let level = (them_at.y - at.translation.y).abs() < OFF_LEVEL;
        let down = them.fallen.is_some();

        // What it has lost since it was last looked at, less what its
        // defense turns aside.
        let lost = boss.health - vitals.health.now;
        if lost > 0.01 && vitals.health.now > 0.0 {
            let taken = match boss.doing {
                Doing::Rebooting { .. } => 0.0,
                _ => boss.fighter.taken,
            };
            vitals.health.now += lost * (1.0 - taken);
            if figure.struck > 0.8 {
                figure.strike(
                    at.translation,
                    struck.from,
                    crate::actors::figure::Force::Light,
                );
            }
        }
        boss.health = vitals.health.now;
        let share = vitals.health.share();

        if boss.doing == Doing::Waiting {
            let wanted = yaw_of(to);
            let near = level && off < boss.fighter.aggro * 2.0;
            if near {
                figure.yaw = turned(figure.yaw, wanted, 2.0 * dt);
            }
            if down || !level || (off > boss.fighter.aggro && lost <= 0.01) {
                continue;
            }
            boss.doing = Doing::Circling;
            boss.rest = 1.4;
            boss.without = 0.0;
            if let Some(beacon) = boss.beacon.take() {
                commands.entity(beacon).try_despawn();
            }
            let wide = boss.fighter.arena;
            let cells = Vec2::new((wide * 4.0).round(), WALL);
            let material = GlyphMaterial::wall(NEON, 1.5, cells, now, 1.6);
            let (tube, material) = drawing.tube(boss.home, (wide, WALL), material);
            boss.wall = Some((commands.spawn(tube).id(), material));
            commands.entity(entity).insert(Foe);
            comes.says.write(Says {
                trigger: "engage",
                nth: 0,
            });
        }

        if vitals.health.now <= 0.0 {
            end(&mut commands, &mut drawing, boss);
            *figure = Figure {
                yaw: figure.yaw,
                on: figure.on,
                ..default()
            };
            figure.strike(
                at.translation,
                struck.from,
                crate::actors::figure::Force::Hard,
            );
            figure.fallen = Some(0.0);
            boss.doing = Doing::Down { left: LIES };
            commands
                .entity(entity)
                .remove::<(Shootable, Foe)>()
                .insert(Felled);
            let beside = at.translation.xz() + to.normalize_or(Vec2::X) * 1.1;
            let floor = solids.top(beside, at.translation.y + 1.0);
            let drop = match floor.filter(|top| (top - at.translation.y).abs() < 0.6) {
                Some(top) => Vec3::new(beside.x, top, beside.y),
                None => at.translation,
            };
            for item in loot(&npc.0, rolls(entity.to_bits())) {
                comes.shed.write(Shed { item, at: drop });
            }
            comes.slain.write(Slain {
                npc_ref: npc.0.clone(),
            });
            comes.says.write(Says {
                trigger: "felled",
                nth: 0,
            });
            drawing.pillar(&mut commands, at.translation, (2.4, 14.0), NEON, now);
            info!("boss: {} is felled", npc.0);
            continue;
        }

        // The player down, or gone, it is as it was before they came.
        let gone = !level || off > boss.fighter.arena * FAR;
        boss.without = match down || gone {
            true => boss.without + dt,
            false => 0.0,
        };
        if boss.without > if down { LOST } else { GONE } {
            end(&mut commands, &mut drawing, boss);
            drawing.pillar(&mut commands, at.translation, (0.8, 4.0), NEON, now);
            vitals.health.now = vitals.health.most;
            boss.health = vitals.health.now;
            boss.doing = Doing::Waiting;
            boss.stage = 0;
            boss.last = None;
            at.translation = boss.home;
            *figure = Figure {
                yaw: figure.yaw,
                on: Some(boss.home.y),
                ..default()
            };
            if let Some(weapon) = &mut weapon {
                weapon.drawn = false;
            }
            commands.entity(entity).remove::<Foe>().insert(SHOOTABLE);
            continue;
        }
        if let Some(weapon) = &mut weapon
            && !weapon.drawn
        {
            weapon.drawn = true;
        }

        let stage = boss.fighter.stage(share);
        if stage > boss.stage {
            boss.stage = stage;
            if let Some(line) = boss.line.take() {
                commands.entity(line).try_despawn();
            }
            drawing.pillar(&mut commands, at.translation, (0.8, 4.0), NEON, now);
            drawing.pillar(&mut commands, boss.home, (1.6, 9.0), NEON, now);
            at.translation = boss.home;
            boss.doing = Doing::Rebooting { left: REBOOTS };
            commands.entity(entity).remove::<Shootable>();
            comes.says.write(Says {
                trigger: "stage",
                nth: stage - 1,
            });
            if boss.fighter.enraged(share)
                && let Some((_, material)) = &boss.wall
                && let Some(mut wall) = drawing.glyphs.get_mut(material)
            {
                wall.coloured(DANGER);
            }
        }

        let fury = match boss.fighter.enraged(share) {
            true => boss.fighter.enrage.1,
            false => 1.0,
        };
        figure.crouched = matches!(boss.doing, Doing::Rebooting { .. });
        figure.aiming = !figure.crouched;
        figure.yaw = turned(figure.yaw, yaw_of(to), 5.0 * dt);
        figure.aim = ((chest.y - at.translation.y - CHEST) / off.max(1.0)).atan();
        let mut going = Vec2::ZERO;
        let muzzle = weapon
            .as_ref()
            .filter(|weapon| weapon.in_hand())
            .map(|weapon| weapon.muzzle())
            .and_then(|(socket, end)| Some(places.get(socket).ok()?.transform_point(end)))
            .unwrap_or_else(|| held_out(&at, figure.yaw));
        'doing: {
            match boss.doing {
                Doing::Waiting | Doing::Down { .. } => {}
                Doing::Circling => {
                    going = footwork(to, boss.fighter.keeps, boss.side);
                    let pace = match off > boss.fighter.keeps + 6.0 {
                        true => boss.fighter.run,
                        false => boss.fighter.walk,
                    };
                    going *= pace;
                    boss.rest -= dt * fury;
                    if boss.rest <= 0.0 && !down {
                        let blink = boss
                            .fighter
                            .moves
                            .iter()
                            .position(|m| m.kind == Kind::Blink);
                        let hidden = solids.between(at.translation + Vec3::Y * CHEST, chest);
                        let roll = boss.roll();
                        let next = match off < CLOSE || hidden {
                            true if boss.last != blink => blink,
                            _ => boss.fighter.choose(share, boss.last, roll),
                        };
                        if let Some(next) = next {
                            begin(
                                &mut commands,
                                &mut drawing,
                                boss,
                                figure,
                                next,
                                &at,
                                them_at,
                                (now, fury),
                                &solids,
                            );
                        }
                    }
                }
                Doing::Winding {
                    at: which,
                    left,
                    aim,
                } => {
                    let left = left - dt;
                    let what = boss.fighter.moves[which].clone();
                    let aim = match what.kind == Kind::Burst && left > LOCKED {
                        true => chest,
                        false => aim,
                    };
                    boss.doing = Doing::Winding {
                        at: which,
                        left,
                        aim,
                    };
                    if let Some((mut line, mut lit)) = boss.line.and_then(|l| lines.get_mut(l).ok())
                    {
                        *line = along(muzzle, aim);
                        if left <= LOCKED && lit.0 != drawing.kit.locked {
                            lit.0 = drawing.kit.locked.clone();
                        }
                    }
                    if left > 0.0 {
                        break 'doing;
                    }
                    boss.doing = Doing::Circling;
                    boss.rest = boss.fighter.every * (0.75 + 0.5 * boss.roll());
                    match what.kind {
                        Kind::Burst => {
                            if let Some(line) = boss.line.take() {
                                commands.entity(line).try_despawn();
                            }
                            boss.doing = Doing::Firing {
                                at: which,
                                gone: 0,
                                next: 0.0,
                                aim,
                            };
                        }
                        Kind::Field => {}
                        Kind::Wave => {
                            figure.bashed = crate::actors::figure::BASH_LANDS;
                            let runs = what.radius / what.speed;
                            let ring = MarkMaterial::ring(now, runs, what.radius);
                            let floor = drawing.floor(at.translation, what.radius, ring);
                            commands.spawn((
                                floor,
                                Running {
                                    radius: 0.0,
                                    speed: what.speed,
                                    most: what.radius,
                                    amount: what.amount * fury,
                                    met: false,
                                },
                            ));
                        }
                        Kind::Blink => {
                            let place = elsewhere(boss, them_at, &solids);
                            at.translation = place;
                            figure.on = Some(place.y);
                            figure.yaw = yaw_of(them_at.xz() - place.xz());
                            drawing.pillar(&mut commands, place, (0.8, 4.0), NEON, now);
                            boss.rest = 0.5;
                        }
                    }
                }
                Doing::Firing {
                    at: which,
                    gone,
                    next,
                    aim,
                } => {
                    let what = &boss.fighter.moves[which];
                    let all = what.count + 2 * boss.stage as u32;
                    if next > 0.0 {
                        boss.doing = Doing::Firing {
                            at: which,
                            gone,
                            next: next - dt,
                            aim,
                        };
                        break 'doing;
                    }
                    if gone >= all {
                        boss.doing = Doing::Circling;
                        boss.rest = boss.fighter.every * (0.75 + 0.5 * boss.roll());
                        break 'doing;
                    }
                    // The first three down the line, the rest to either side.
                    let wide = match gone.checked_sub(what.count) {
                        None => 0.0,
                        Some(n) => (n / 2 + 1) as f32 * if n % 2 == 0 { FANNED } else { -FANNED },
                    };
                    let way = (aim - muzzle).normalize_or(Vec3::NEG_Z);
                    let way = Quat::from_rotation_y(wide) * way;
                    figure.fired = 0.0;
                    let bolt = fx::cube(
                        &mut commands,
                        &drawing.kit,
                        drawing.kit.hot.clone(),
                        BOLT_SIDE,
                    );
                    commands.entity(bolt).insert((
                        Bolt {
                            going: way * what.speed,
                            left: 2.5,
                            amount: what.amount * fury,
                        },
                        Transform::from_translation(muzzle)
                            .looking_to(way, Vec3::Y)
                            .with_scale(Vec3::splat(BOLT_SIDE)),
                    ));
                    boss.doing = Doing::Firing {
                        at: which,
                        gone: gone + 1,
                        next: BETWEEN,
                        aim,
                    };
                }
                Doing::Rebooting { left } => {
                    boss.doing = Doing::Rebooting { left: left - dt };
                    if left <= 0.0 {
                        commands.entity(entity).insert(SHOOTABLE);
                        boss.doing = Doing::Circling;
                        boss.rest = 0.6;
                        let wave = boss
                            .fighter
                            .moves
                            .iter()
                            .position(|m| m.kind == Kind::Wave && m.opens >= share);
                        if let Some(wave) = wave {
                            begin(
                                &mut commands,
                                &mut drawing,
                                boss,
                                figure,
                                wave,
                                &at,
                                them_at,
                                (now, fury),
                                &solids,
                            );
                        }
                    }
                }
            }
        }
        step(&mut at, figure, going, boss, dt, &solids, body);
    }
}

/// About where a weapon's end is, held up.
fn held_out(at: &Transform, yaw: f32) -> Vec3 {
    let turn = Quat::from_rotation_y(yaw);
    at.translation + turn * Vec3::new(0.18, 1.38, -0.65)
}

/// A line from `from` to `to`.
fn along(from: Vec3, to: Vec3) -> Transform {
    let way = (to - from).normalize_or(Vec3::NEG_Z);
    let far = from.distance(to) + 12.0;
    Transform::from_translation(from + way * far / 2.0)
        .looking_to(way, Vec3::Y)
        .with_scale(Vec3::new(0.022, 0.022, far))
}

/// A place in its arena to be next, off whoever it fights: where it waits if
/// none is found.
fn elsewhere(boss: &mut Boss, them: Vec3, solids: &Solids) -> Vec3 {
    for _ in 0..10 {
        let turn = boss.roll() * std::f32::consts::TAU;
        let out = 4.0 + boss.roll() * (boss.fighter.arena - 7.0);
        let to = boss.home.xz() + Vec2::from_angle(turn) * out;
        let off = to.distance(them.xz());
        if !(boss.fighter.keeps * 0.7..boss.fighter.keeps * 2.0).contains(&off) {
            continue;
        }
        let Some(top) = solids.top(to, boss.home.y + 1.0) else {
            continue;
        };
        let place = Vec3::new(to.x, top, to.y);
        if (top - boss.home.y).abs() < 0.6 && solids.stands(place) {
            return place;
        }
    }
    boss.home
}

/// Begins the `which`th of its moves.
#[allow(clippy::too_many_arguments)]
fn begin(
    commands: &mut Commands,
    drawing: &mut Drawing,
    boss: &mut Boss,
    figure: &mut Figure,
    which: usize,
    at: &Transform,
    them: Vec3,
    (now, fury): (f32, f32),
    solids: &Solids,
) {
    let what = boss.fighter.moves[which].clone();
    boss.last = Some(which);
    if boss.roll() < 0.4 {
        boss.side = -boss.side;
    }
    let chest = them + Vec3::Y * CHEST;
    match what.kind {
        Kind::Burst => {
            let line = commands
                .spawn((
                    Line,
                    Mesh3d(drawing.kit.cube.clone()),
                    MeshMaterial3d(drawing.kit.line.clone()),
                    fx::light(),
                    along(held_out(at, figure.yaw), chest),
                ))
                .id();
            boss.line = Some(line);
        }
        Kind::Field => {
            figure.tossed = 0.0;
            for nth in 0..what.count + 2 * boss.stage as u32 {
                let mut place = them.xz();
                if nth > 0 {
                    let turn = boss.roll() * std::f32::consts::TAU;
                    place += Vec2::from_angle(turn) * what.radius * (1.2 + 1.4 * boss.roll());
                }
                let Some(top) = solids.top(place, them.y + 1.0) else {
                    continue;
                };
                // Each a little after the last.
                let fills = what.windup + 0.18 * nth as f32;
                let disc = MarkMaterial::disc(now, fills, what.radius);
                let floor = drawing.floor(Vec3::new(place.x, top, place.y), what.radius, disc);
                commands.spawn((
                    floor,
                    Filling {
                        left: fills,
                        radius: what.radius,
                        amount: what.amount * fury,
                    },
                ));
            }
        }
        Kind::Wave => {
            let disc = MarkMaterial::disc(now, what.windup, 2.4);
            let floor = drawing.floor(at.translation, 2.4, disc);
            commands.spawn((floor, Hazard, Brief(what.windup)));
        }
        Kind::Blink => {
            drawing.pillar(commands, at.translation, (0.8, 4.0), NEON, now);
        }
    }
    boss.doing = Doing::Winding {
        at: which,
        left: what.windup,
        aim: chest,
    };
}

/// Gone `going` metres a second over the floor, within its arena, facing as
/// it faces; turned about when something is in its way.
fn step(
    at: &mut Mut<Transform>,
    figure: &mut Figure,
    going: Vec2,
    boss: &mut Boss,
    dt: f32,
    solids: &Solids,
    body: Option<&Body>,
) {
    let mut going = going;
    let out = at.translation.xz() - boss.home.xz();
    let edge = boss.fighter.arena - 3.0;
    if out.length() > edge && going.dot(out) > 0.0 {
        going = -out.normalize() * going.length();
    }
    let wanted = going.length();
    figure.speed += (wanted - figure.speed) * (1.0 - (-8.0 * dt).exp());
    if wanted < 0.05 || dt <= 0.0 {
        if figure.speed < 0.05 {
            figure.speed = 0.0;
        }
        return;
    }
    let off = yaw_of(going) - figure.yaw;
    figure.bearing = off.sin().atan2(off.cos());
    let way = going.normalize() * figure.speed;
    let to = solids.slide(at.translation, way, dt, body);
    let floor = solids.top(to, at.translation.y + 0.6);
    let went = to.distance(at.translation.xz());
    match floor.filter(|top| (top - at.translation.y).abs() < 0.6) {
        Some(top) if went > 0.2 * figure.speed * dt => {
            at.translation = Vec3::new(to.x, top, to.y);
            figure.on = Some(top);
        }
        _ if figure.speed > 1.0 => {
            boss.side = -boss.side;
            figure.speed = 0.0;
        }
        _ => {}
    }
}

/// The nearest a point going from `from` to `to` comes to `at`.
fn nearest(from: Vec3, to: Vec3, at: Vec3) -> Vec3 {
    let way = to - from;
    let share = match way.length_squared() > 1e-8 {
        true => ((at - from).dot(way) / way.length_squared()).clamp(0.0, 1.0),
        false => 0.0,
    };
    from + way * share
}

/// Whether a bolt gone from `from` to `to` struck one stood at `feet`.
fn struck_by(from: Vec3, to: Vec3, feet: Vec3) -> bool {
    let by = nearest(from, to, feet + Vec3::Y * CHEST);
    by.xz().distance(feet.xz()) < BOLT && (feet.y..feet.y + 1.9).contains(&by.y)
}

fn bolts(
    mut commands: Commands,
    time: Res<Time>,
    mut bolts: Query<(Entity, &mut Bolt, &mut Transform), Without<Player>>,
    player: Query<&Transform, With<Player>>,
    solids: Solids,
    mut hurts: MessageWriter<Hurt>,
) {
    let dt = time.delta_secs();
    let Ok(feet) = player.single().map(|at| at.translation) else {
        return;
    };
    for (entity, mut bolt, mut at) in &mut bolts {
        let from = at.translation;
        let to = from + bolt.going * dt;
        bolt.left -= dt;
        let hit = struck_by(from, to, feet);
        if hit {
            hurts.write(Hurt {
                amount: bolt.amount,
                from: from - bolt.going,
            });
        }
        if hit || bolt.left <= 0.0 || solids.between(from, to) {
            commands.entity(entity).despawn();
            continue;
        }
        at.translation = to;
        at.rotate_local_z(9.0 * dt);
    }
}

fn marks(
    mut commands: Commands,
    time: Res<Time>,
    mut drawing: Drawing,
    mut filling: Query<(Entity, &mut Filling, &Transform), Without<Player>>,
    player: Query<&Transform, With<Player>>,
    mut hurts: MessageWriter<Hurt>,
) {
    let Ok(feet) = player.single().map(|at| at.translation) else {
        return;
    };
    for (entity, mut mark, at) in &mut filling {
        mark.left -= time.delta_secs();
        if mark.left > 0.0 {
            continue;
        }
        let middle = at.translation;
        let over = feet.y - middle.y;
        if feet.xz().distance(middle.xz()) < mark.radius && (-1.0..UP).contains(&over) {
            hurts.write(Hurt {
                amount: mark.amount,
                from: middle,
            });
        }
        let now = time.elapsed_secs_wrapped();
        drawing.pillar(&mut commands, middle, (mark.radius, 4.5), DANGER, now);
        commands.entity(entity).despawn();
    }
}

fn rings(
    mut commands: Commands,
    time: Res<Time>,
    mut running: Query<(Entity, &mut Running, &Transform), Without<Player>>,
    player: Query<(&Transform, &Figure), With<Player>>,
    mut hurts: MessageWriter<Hurt>,
) {
    let Ok((them, figure)) = player.single() else {
        return;
    };
    for (entity, mut ring, at) in &mut running {
        let was = ring.radius;
        ring.radius += ring.speed * time.delta_secs();
        let feet = them.translation;
        let off = feet.xz().distance(at.translation.xz());
        let level = (feet.y - at.translation.y).abs() < UP;
        let clear = figure.aloft.is_some() || figure.rolling.is_some();
        if !ring.met && level && !clear && off <= ring.most && met(was, ring.radius, off) {
            ring.met = true;
            hurts.write(Hurt {
                amount: ring.amount,
                from: at.translation,
            });
        }
        if ring.radius >= ring.most {
            commands.entity(entity).despawn();
        }
    }
}

fn hurt(
    mut hurts: MessageReader<Hurt>,
    mut player: Query<(&Transform, &mut Vitals, &mut Figure), With<Player>>,
) {
    let Ok((at, mut vitals, mut figure)) = player.single_mut() else {
        hurts.clear();
        return;
    };
    for blow in hurts.read() {
        if figure.rolling.is_some() || figure.fallen.is_some() {
            continue;
        }
        let force = crate::actors::figure::Force::of(blow.amount, vitals.health.now);
        vitals.health.spend(blow.amount);
        let felled = vitals.health.now <= 0.0;
        figure.strike(at.translation, blow.from, force);
        if felled {
            figure.fallen = Some(0.0);
        }
    }
}

/// The shards go round their boss, as many as it has stages left.
fn orbit(
    time: Res<Time>,
    bosses: Query<&Boss>,
    mut shards: Query<(&Shard, &ChildOf, &mut Transform, &mut Visibility), Without<Boss>>,
) {
    let t = time.elapsed_secs_wrapped();
    for (shard, of, mut at, mut shown) in &mut shards {
        let Ok(boss) = bosses.get(of.parent()) else {
            continue;
        };
        let lit = shard.0 + boss.stage < SHARDS && !matches!(boss.doing, Doing::Down { .. });
        shown.set_if_neq(match lit {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if !lit {
            continue;
        }
        let quick = if boss.fighting() { 1.7 } else { 0.7 };
        let turn = t * quick + shard.0 as f32 * std::f32::consts::TAU / SHARDS as f32;
        at.translation = Vec3::new(
            turn.cos() * 0.75,
            1.45 + 0.18 * (t * 1.3 + shard.0 as f32 * 2.1).sin(),
            turn.sin() * 0.75,
        );
        at.rotation = Quat::from_rotation_y(t * 2.0) * Quat::from_rotation_x(t * 1.3);
    }
}

type Undarkened = (With<Boss>, With<Clothed>, Without<Darkened>);

/// What a boss wears is taken down to near black, once it is all on.
fn darken(
    mut commands: Commands,
    bosses: Query<Entity, Undarkened>,
    pieces: Query<(Entity, &WornPiece)>,
    children: Query<&Children>,
    mut drawn: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
) {
    for boss in &bosses {
        let mut made = bevy::platform::collections::HashMap::new();
        for (piece, worn) in &pieces {
            if worn.figure != boss {
                continue;
            }
            for part in children.iter_descendants(piece) {
                let Ok(mut material) = drawn.get_mut(part) else {
                    continue;
                };
                let dark = made.entry(material.0.id()).or_insert_with(|| {
                    let mut dark = standard.get(&material.0).cloned().unwrap_or_default();
                    let was = dark.base_color.to_linear().to_vec3();
                    dark.base_color = Color::LinearRgba(LinearRgba::from_vec3(was * DARK));
                    dark.perceptual_roughness *= 0.7;
                    standard.add(dark)
                });
                material.0 = dark.clone();
            }
        }
        if !made.is_empty() {
            commands.entity(boss).insert(Darkened);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_closes_backs_and_circles_about_its_distance() {
        let ahead = Vec2::Y;
        assert!(footwork(ahead * 20.0, 9.0, 1.0).dot(ahead) > 0.9);
        assert!(footwork(ahead * 3.0, 9.0, 1.0).dot(ahead) < -0.9);
        let round = footwork(ahead * 9.0, 9.0, 1.0);
        assert!(round.dot(ahead).abs() < 0.01 && round.length() > 0.9);
        assert!(round.dot(footwork(ahead * 9.0, 9.0, -1.0)) < 0.0);
        assert_eq!(footwork(Vec2::ZERO, 9.0, 1.0), Vec2::ZERO);
    }

    #[test]
    fn a_ring_meets_only_who_it_has_come_to() {
        assert!(!met(0.0, 1.0, 6.0));
        assert!(met(5.8, 6.2, 6.0));
        assert!(!met(8.0, 8.4, 6.0));
    }

    #[test]
    fn a_bolt_strikes_who_it_goes_through_and_not_who_has_stepped_aside() {
        let (from, to) = (Vec3::new(0.0, 1.2, 0.0), Vec3::new(0.0, 1.2, -2.0));
        assert!(struck_by(from, to, Vec3::new(0.2, 0.0, -1.0)));
        assert!(!struck_by(from, to, Vec3::new(0.9, 0.0, -1.0)));
        assert!(!struck_by(from, to, Vec3::new(0.0, 0.0, -4.0)));
        assert!(!struck_by(from, to, Vec3::new(0.0, 2.0, -1.0)), "jumped");
    }

    #[test]
    fn a_blow_is_rolled_clear_of_and_fells_one_it_empties() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Hurt>()
            .add_systems(Update, hurt);
        let player = app
            .world_mut()
            .spawn((
                Player,
                Vitals::adventurer(),
                Figure {
                    rolling: Some(0.2),
                    ..default()
                },
            ))
            .id();
        let blow = |app: &mut App| {
            app.world_mut().write_message(Hurt {
                amount: 30.0,
                from: Vec3::X,
            });
            app.update();
            app.world().get::<Vitals>(player).unwrap().health.now
        };
        let whole = Vitals::adventurer().health.most;
        assert_eq!(blow(&mut app), whole);
        app.world_mut().get_mut::<Figure>(player).unwrap().rolling = None;
        assert_eq!(blow(&mut app), whole - 30.0);
        assert_eq!(blow(&mut app), 0.0);
        let figure = app.world().get::<Figure>(player).unwrap();
        assert!(figure.fallen.is_some());
    }

    #[test]
    fn a_mark_who_is_a_boss_is_taken_to_their_own_place() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_observer(found);
        let mut mark = |row: &str| {
            app.world_mut()
                .spawn((
                    Mark,
                    Npc(row.into()),
                    Vitals::adventurer(),
                    Figure::default(),
                    Transform::from_xyz(1.0, 2.0, 3.0),
                ))
                .id()
        };
        let (him, other) = (mark("rentearth-h0lybyte"), mark("cyber-brute"));
        app.update();
        let world = app.world();
        assert!(world.get::<Mark>(him).is_none() && world.get::<Boss>(him).is_some());
        let at = world.get::<Transform>(him).unwrap().translation;
        let place = world.get::<Boss>(him).unwrap().fighter.at;
        let frame = crate::places::scene::city_frame();
        assert!(at.distance(frame.transform_point(place)) < 0.01);
        assert!(world.get::<Mark>(other).is_some() && world.get::<Boss>(other).is_none());
    }

    /// A fight on a bare floor, the player stood `off` metres from the boss.
    fn fight(off: f32) -> (App, Entity, Entity) {
        use avian3d::prelude::*;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(1.0 / 60.0),
        ))
        .init_asset::<StandardMaterial>()
        .init_asset::<GlyphMaterial>()
        .init_asset::<MarkMaterial>()
        .add_message::<Hurt>()
        .add_message::<Says>()
        .add_message::<Slain>()
        .add_message::<Shed>()
        .add_observer(found)
        .add_systems(Startup, fx::kit)
        .add_systems(Update, (think, bolts, marks, rings, hurt).chain());
        app.finish();
        app.cleanup();
        let place = Fighter::of("rentearth-h0lybyte").unwrap().at;
        let home = crate::places::scene::city_frame().transform_point(place);
        app.world_mut().spawn((
            Transform::from_translation(home - Vec3::Y * 0.5),
            crate::places::solid::prop(Collider::cuboid(120.0, 1.0, 120.0)),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player,
                Vitals::adventurer(),
                Figure::default(),
                Transform::from_translation(home + Vec3::X * off),
            ))
            .id();
        for _ in 0..5 {
            app.update();
        }
        let row = "rentearth-h0lybyte";
        let vitals = Vitals::creature(row).unwrap().1;
        let boss = app
            .world_mut()
            .spawn((
                Mark,
                Npc(row.into()),
                vitals,
                SHOOTABLE,
                Struck::default(),
                Figure::default(),
                Transform::default(),
            ))
            .id();
        app.update();
        (app, boss, player)
    }

    fn run(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            app.update();
        }
    }

    fn set_health(app: &mut App, entity: Entity, share: f32) {
        let mut vitals = app.world_mut().get_mut::<Vitals>(entity).unwrap();
        vitals.health.now = vitals.health.most * share;
    }

    #[test]
    fn he_waits_for_one_far_off_and_fights_one_near() {
        let (mut app, boss, _) = fight(60.0);
        run(&mut app, 3.0);
        assert!(!app.world().get::<Boss>(boss).unwrap().fighting());
        assert!(app.world().get::<Foe>(boss).is_none());

        let (mut app, boss, player) = fight(10.0);
        run(&mut app, 1.0);
        let world = app.world();
        assert!(world.get::<Boss>(boss).unwrap().fighting());
        assert!(world.get::<Foe>(boss).is_some());
        // One who stands still under all he does is worn down.
        run(&mut app, 20.0);
        let whole = Vitals::adventurer().health.most;
        let left = app.world().get::<Vitals>(player).unwrap().health.now;
        assert!(left < whole, "nothing struck in twenty seconds");
    }

    #[test]
    fn his_defense_turns_some_aside_and_nothing_hurts_him_between_stages() {
        let (mut app, boss, _) = fight(10.0);
        run(&mut app, 0.5);
        set_health(&mut app, boss, 0.9);
        app.update();
        let share = |app: &App| app.world().get::<Vitals>(boss).unwrap().health.share();
        let first = share(&app);
        assert!(first > 0.91 && first < 0.95, "{first}");
        set_health(&mut app, boss, 0.5);
        app.update();
        assert!(matches!(
            app.world().get::<Boss>(boss).unwrap().doing,
            Doing::Rebooting { .. }
        ));
        assert!(app.world().get::<Shootable>(boss).is_none());
        let kept = share(&app);
        set_health(&mut app, boss, 0.2);
        app.update();
        assert!((share(&app) - kept).abs() < 0.01);
        run(&mut app, REBOOTS + 0.2);
        assert!(app.world().get::<Shootable>(boss).is_some());
    }

    #[test]
    fn felled_he_is_slain_once_and_leaves_his_matrix() {
        let (mut app, boss, _) = fight(10.0);
        run(&mut app, 0.5);
        set_health(&mut app, boss, 0.0);
        let (mut slain, mut shed) = (Vec::new(), Vec::new());
        for _ in 0..120 {
            app.update();
            let world = app.world_mut();
            slain.extend(world.resource_mut::<Messages<Slain>>().drain());
            shed.extend(world.resource_mut::<Messages<Shed>>().drain());
        }
        assert_eq!(slain.len(), 1);
        assert_eq!(slain[0].npc_ref, "rentearth-h0lybyte");
        let keys: Vec<_> = shed.iter().map(|shed| shed.item.key.as_str()).collect();
        assert_eq!(keys, ["datamind-matrix"]);
        assert_eq!(shed[0].item.of.as_deref(), Some("rentearth-h0lybyte"));
        let world = app.world_mut();
        assert!(world.get::<Felled>(boss).is_some());
        assert!(world.get::<Shootable>(boss).is_none() && world.get::<Foe>(boss).is_none());
        let hazards = world.query::<&Hazard>().iter(world).count();
        assert_eq!(hazards, 0);
        run(&mut app, LIES);
        assert!(app.world().get_entity(boss).is_err(), "he lies for ever");
    }

    #[test]
    fn left_he_is_whole_again_at_his_place() {
        let (mut app, boss, player) = fight(10.0);
        run(&mut app, 0.5);
        set_health(&mut app, boss, 0.8);
        run(&mut app, 2.0);
        let mut at = app.world_mut().get_mut::<Transform>(player).unwrap();
        at.translation.x += 50.0;
        run(&mut app, GONE + 1.0);
        let world = app.world();
        let him = world.get::<Boss>(boss).unwrap();
        assert!(!him.fighting());
        assert!(world.get::<Transform>(boss).unwrap().translation == him.home);
        assert_eq!(world.get::<Vitals>(boss).unwrap().health.share(), 1.0);
        assert!(world.get::<Foe>(boss).is_none());
    }
}
