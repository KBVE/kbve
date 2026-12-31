//! A ship's guns, played as an action bar: Tab picks the nearest hostile in
//! front, and 1 fires every gun that can bear on it. A gun bears when the
//! target is within its weapon's range and inside its mount's arc either side
//! of where it points; up and down it tracks further, since the ship cannot
//! tip its nose on command. A bolt flies to its target and takes its damage
//! off the target's health. What cannot be done is said in red, a moment.
//!
//! The guns are the fit's: each weapon module on a mount of the ship's
//! `docs/vehicledb` frame, with its `docs/itemdb` row's range, rate and damage.
//!
//! `RENTEARTH_TARGET_HOSTILE` selects the hostile nearest the middle of the
//! view once
//! one is up, so a shot (which ignores the keys) shows the reticle and the
//! target frame at work.

use bevy::prelude::*;
use kbve_proto::kbve::vehicle::v1::fitted::At;

use crate::actors::figure::Selected;
use crate::actors::select::Targetable;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::Hostile;
use crate::craft::ship::{Aboard, METRES_A_UNIT, Ship};
use impacts::{Effect, Landed, PULSE, Surface};

#[path = "impacts.rs"]
pub mod impacts;

/// Metres a second a bolt flies, and how long one looks for its target.
const BOLT_SPEED: f32 = 160.0;
const BOLT_LIFE: f32 = 2.0;
/// Radians past a mount's arc, either side, that still bear: a hair, so a
/// red reticle means lined up and the pilot turns the ship to make it so.
const SLACK: f32 = 0.03;
/// How far up or down a gun tracks.
const TRACK: f32 = 0.35;
/// Of that, how far down it tracks: a little less, so from above red means
/// on it rather than over it.
const TRACK_DOWN: f32 = TRACK * 0.92;
/// Seconds a refusal stays on screen.
const NOTICE: f32 = 1.6;
/// Metres off a hostile may be and still be picked by Tab.
const PICKS: f32 = 3_000.0;
/// A bolt's light, in lumens by day, and the metres it throws it.
const BOLT_LIGHT: f32 = 900_000.0;
const BOLT_REACH: f32 = 14.0;
/// The reticle's corners: how wide at their least, how many pixels a metre
/// of target is across at a metre off, and how far in from the screen's edge
/// it points from when the target is off it.
const RETICLE_LEAST: f32 = 44.0;
const RETICLE_SPREAD: f32 = 1600.0;
const EDGE_INSET: f32 = 36.0;
/// Red when the guns would fire, amber when they would not.
const BEARS: Color = Color::srgb(1.0, 0.22, 0.15);
const WAITS: Color = Color::srgb(1.0, 0.72, 0.2);

/// A hostile that can still be picked, and a selected target with health.
type Live = (With<Hostile>, With<Targetable>);
type Aimed = (With<Selected>, With<Vitals>);

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(impacts::ImpactsPlugin)
            .init_resource::<Spent>()
            .add_systems(PostStartup, hud)
            .add_systems(
                Update,
                (
                    arm,
                    (shot_target, tab, fire).chain(),
                    fly_bolts,
                    (fade_notice, show_target, reticle),
                )
                    .chain()
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// One gun: where it sits on the ship, which way it points and how far it
/// turns, and what its weapon does.
#[derive(Clone, Debug, PartialEq)]
pub struct Gun {
    at: Vec3,
    facing: f32,
    arc: f32,
    range: f32,
    cooldown: f32,
    damage: (f32, f32),
    crit: (f32, f32),
}

#[derive(Component, Default)]
pub struct Guns {
    guns: Vec<Gun>,
    /// Seconds until they can fire again, and the longest wait, for the bar.
    ready: f32,
    cooldown: f32,
}

impl Guns {
    /// How much of their wait is left before they can fire again, nought to
    /// one.
    pub fn waiting(&self) -> f32 {
        match self.cooldown > 0.0 {
            true => (self.ready / self.cooldown).clamp(0.0, 1.0),
            false => 0.0,
        }
    }
}

/// The guns a frame's fit carries: each weapon module on one of its mounts.
pub fn guns(frame: &str, fit: &kbve_proto::kbve::vehicle::v1::Fit) -> Vec<Gun> {
    let Some(hull) = crate::craft::jets::hull(frame) else {
        return Vec::new();
    };
    let frames = crate::base::rows::vehicles();
    let Some(vehicle) = frames.vehicles.iter().find(|v| v.r#ref == frame) else {
        return Vec::new();
    };
    let items = crate::base::rows::items();
    fit.parts
        .iter()
        .filter_map(|part| {
            let Some(At::Mount(id)) = &part.at else {
                return None;
            };
            let mount = vehicle.mounts.iter().find(|m| &m.id == id)?;
            let weapon = items
                .items
                .iter()
                .find(|item| item.r#ref == part.item)?
                .weapon
                .as_ref()?;
            let at = mount
                .at
                .as_ref()
                .map_or(Vec3::ZERO, |v| Vec3::new(v.x, v.y, v.z) * hull.scale);
            let rate = weapon.attack_speed.unwrap_or(1.0).max(0.01);
            Some(Gun {
                at,
                facing: mount.facing,
                arc: mount.arc,
                range: weapon.range.unwrap_or(0.0) * METRES_A_UNIT,
                cooldown: 1.0 / rate,
                damage: (
                    weapon.min_damage.unwrap_or(0) as f32,
                    weapon.max_damage.unwrap_or(0) as f32,
                ),
                crit: (
                    weapon.crit_chance.unwrap_or(0.0),
                    weapon.crit_damage.unwrap_or(1.0),
                ),
            })
        })
        .collect()
}

impl Gun {
    /// Whether it bears on a target `local` from the ship's middle, in the
    /// ship's frame (z astern): in range, inside its arc either side, and
    /// within how far it tracks up or down.
    fn bears(&self, local: Vec3) -> Result<(), Refusal> {
        let from = local - self.at;
        if from.length() > self.range {
            return Err(Refusal::OutOfRange);
        }
        let ahead = Quat::from_rotation_y(self.facing) * Vec3::NEG_Z;
        let flat = Vec3::new(from.x, 0.0, from.z);
        let aside = ahead.angle_between(flat.normalize_or(ahead));
        let up = (from.y / from.length().max(1e-3)).asin();
        let tracks = if up < 0.0 { TRACK_DOWN } else { TRACK };
        if aside > self.arc + SLACK || up.abs() > tracks {
            return Err(Refusal::NotInFront);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    Crewed,
    NoTarget,
    OutOfRange,
    NotInFront,
    NotReady,
}

impl Refusal {
    fn say(self) -> &'static str {
        match self {
            Refusal::Crewed => "Your crew works this ship's turrets.",
            Refusal::NoTarget => "You have no target.",
            Refusal::OutOfRange => "Out of range.",
            Refusal::NotInFront => "Target needs to be in front of you.",
            Refusal::NotReady => "Ability is not ready yet.",
        }
    }
}

fn arm(mut commands: Commands, ships: Query<(Entity, &Ship), Added<Ship>>) {
    for (entity, ship) in &ships {
        let guns = guns(ship.frame, &crate::craft::ship::loadout());
        let cooldown = guns.iter().map(|g| g.cooldown).fold(0.0, f32::max);
        commands.entity(entity).insert(Guns {
            guns,
            ready: 0.0,
            cooldown,
        });
    }
}

/// The ship someone flies, and its place.
fn flown<'a>(
    pilots: &Query<&Aboard>,
    ships: &'a Query<(&GlobalTransform, &mut Guns)>,
) -> Option<(Entity, &'a GlobalTransform)> {
    let ship = pilots.iter().next()?.ship();
    let (at, _) = ships.get(ship).ok()?;
    Some((ship, at))
}

fn shot_target(
    mut commands: Commands,
    time: Res<Time>,
    mut done: Local<bool>,
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    hostiles: Query<(Entity, &GlobalTransform), Live>,
) {
    // After the shot's camera has turned to where it looks.
    if *done || !crate::base::dev::set("RENTEARTH_TARGET_HOSTILE") || time.elapsed_secs() < 2.0 {
        return;
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    let off_centre = |at: &GlobalTransform| {
        let to = at.translation() - eye.translation();
        eye.forward().angle_between(to)
    };
    let nearest = hostiles
        .iter()
        .min_by(|a, b| off_centre(a.1).total_cmp(&off_centre(b.1)));
    if let Some((entity, _)) = nearest {
        commands.entity(entity).insert(Selected);
        *done = true;
    }
}

/// Tab: the next hostile, by how far off the nose it is and then how near.
fn tab(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    pilots: Query<&Aboard>,
    ships: Query<(&GlobalTransform, &mut Guns)>,
    hostiles: Query<(Entity, &GlobalTransform), Live>,
    selected: Query<Entity, With<Selected>>,
) {
    if !keys.just_pressed(KeyCode::Tab) {
        return;
    }
    let Some((_, ship)) = flown(&pilots, &ships) else {
        return;
    };
    let nose = ship.rotation() * Vec3::NEG_Z;
    let mut order: Vec<(Entity, f32, f32)> = hostiles
        .iter()
        .map(|(entity, at)| {
            let to = at.translation() - ship.translation();
            (entity, nose.angle_between(to), to.length())
        })
        .filter(|(.., far)| *far <= PICKS)
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
    if order.is_empty() {
        return;
    }
    let now = selected.iter().next();
    let next = now
        .and_then(|now| order.iter().position(|(e, ..)| *e == now))
        .map_or(0, |at| (at + 1) % order.len());
    for entity in &selected {
        commands.entity(entity).remove::<Selected>();
    }
    commands.entity(order[next].0).insert(Selected);
}

#[derive(Component)]
struct Bolt {
    target: Entity,
    damage: f32,
    life: f32,
}

/// Bolts that have flown, hidden to be fired again.
#[derive(Resource, Default)]
struct Spent(Vec<Entity>);

/// What the last refusal said, and how long it stays.
#[derive(Component)]
struct Notice(f32);

/// 1: every gun that bears fires at the target, if any can and they are
/// ready; otherwise what stops them is said.
#[allow(clippy::too_many_arguments)]
fn fire(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    look: Res<impacts::BoltLook>,
    mut spent: ResMut<Spent>,
    mut effects: MessageWriter<Effect>,
    day: Option<Res<crate::world::sky::Day>>,
    pilots: Query<&Aboard>,
    mut ships: Query<(&GlobalTransform, &mut Guns)>,
    targets: Query<(Entity, &GlobalTransform), Aimed>,
    mut notice: Query<(&mut Text, &mut Notice)>,
    mut roll: Local<u32>,
) {
    let dt = time.delta_secs();
    for (_, mut guns) in &mut ships {
        guns.ready = (guns.ready - dt).max(0.0);
    }
    if !keys.just_pressed(KeyCode::Digit1) {
        return;
    }
    let Some(ship) = pilots.iter().next().map(Aboard::ship) else {
        return;
    };
    let Ok((at, mut guns)) = ships.get_mut(ship) else {
        return;
    };
    let mut say = |refusal: Refusal| {
        if let Ok((mut text, mut shown)) = notice.single_mut() {
            text.0 = refusal.say().to_owned();
            shown.0 = NOTICE;
        }
    };
    if guns.guns.is_empty() {
        return say(Refusal::Crewed);
    }
    let Some((target, aim)) = targets.iter().next() else {
        return say(Refusal::NoTarget);
    };
    if guns.ready > 0.0 {
        return say(Refusal::NotReady);
    }
    let local = at.affine().inverse().transform_point3(aim.translation());
    let bearing: Vec<&Gun> = guns
        .guns
        .iter()
        .filter(|g| g.bears(local).is_ok())
        .collect();
    if bearing.is_empty() {
        let why = guns
            .guns
            .iter()
            .filter_map(|g| g.bears(local).err())
            .min_by_key(|r| *r as u8)
            .unwrap_or(Refusal::NoTarget);
        return say(why);
    }
    for gun in &bearing {
        *roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let a = (*roll >> 8) as f32 / (1u32 << 24) as f32;
        *roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let b = (*roll >> 8) as f32 / (1u32 << 24) as f32;
        let mut damage = gun.damage.0 + (gun.damage.1 - gun.damage.0) * a;
        if b < gun.crit.0 {
            damage *= gun.crit.1;
        }
        let from = at.transform_point(gun.at);
        let way = (aim.translation() - from).normalize_or(at.rotation() * Vec3::NEG_Z);
        effects.write(Effect::Fired {
            at: from,
            way,
            hot: PULSE,
            size: 3.0,
        });
        let bolt = (
            Bolt {
                target,
                damage,
                life: BOLT_LIFE,
            },
            Transform::from_translation(from).with_rotation(Quat::from_rotation_arc(Vec3::Y, way)),
            Visibility::Visible,
            PointLight {
                color: Color::LinearRgba(PULSE / PULSE.green),
                intensity: BOLT_LIGHT * impacts::dimmed(day.as_deref()),
                range: BOLT_REACH,
                shadow_maps_enabled: false,
                ..default()
            },
        );
        match spent.0.pop() {
            Some(spare) => {
                commands.entity(spare).insert(bolt);
            }
            None => {
                commands.spawn((
                    bolt,
                    Mesh3d(look.mesh.clone()),
                    MeshMaterial3d(look.look.clone()),
                    bevy::light::NotShadowCaster,
                ));
            }
        }
    }
    let longest = bearing.iter().map(|g| g.cooldown).fold(0.0, f32::max);
    guns.ready = longest;
    guns.cooldown = longest;
}

/// Bolts home on their targets; one that arrives takes its damage off and
/// bursts, one whose target is gone flies on and fades.
fn fly_bolts(
    mut commands: Commands,
    time: Res<Time>,
    mut spent: ResMut<Spent>,
    mut effects: MessageWriter<Effect>,
    mut landed: MessageWriter<Landed>,
    mut bolts: Query<(Entity, &mut Bolt, &mut Transform)>,
    mut targets: Query<(&GlobalTransform, &mut Vitals)>,
) {
    let dt = time.delta_secs();
    let mut done = |commands: &mut Commands, bolt: Entity| {
        commands
            .entity(bolt)
            .remove::<Bolt>()
            .insert(Visibility::Hidden);
        spent.0.push(bolt);
    };
    for (entity, mut bolt, mut at) in &mut bolts {
        bolt.life -= dt;
        let step = BOLT_SPEED * dt;
        let Ok((aim, mut vitals)) = targets.get_mut(bolt.target) else {
            let ahead = at.rotation * Vec3::Y;
            at.translation += ahead * step;
            if bolt.life <= 0.0 {
                done(&mut commands, entity);
            }
            continue;
        };
        let to = aim.translation() - at.translation;
        if to.length() <= step + 0.5 {
            let stood = vitals.health.now > 0.0;
            vitals.health.spend(bolt.damage);
            let way = to.normalize_or(at.rotation * Vec3::Y);
            effects.write(Effect::Met {
                at: aim.translation() - way * 0.5,
                off: -way,
                on: Surface::Pulse,
                size: 1.6,
            });
            landed.write(Landed {
                at: Some(aim.translation()),
                felled: stood && vitals.health.now <= 0.0,
            });
            done(&mut commands, entity);
            continue;
        }
        let way = to.normalize();
        at.translation += way * step;
        at.rotation = Quat::from_rotation_arc(Vec3::Y, way);
        if bolt.life <= 0.0 {
            done(&mut commands, entity);
        }
    }
}

#[derive(Component)]
struct TargetFrame;
#[derive(Component)]
struct TargetName;
#[derive(Component)]
struct TargetHealth;

#[derive(Component)]
struct Reticle;
#[derive(Component)]
struct Corner;
#[derive(Component)]
struct Range;
#[derive(Component)]
struct Pointer;
#[derive(Component)]
struct PointerBar;

/// The chevron's box, in pixels.
const POINTER: f32 = 28.0;

fn hud(mut commands: Commands, eye: Query<Entity, With<crate::actors::camera::Eye>>) {
    // A shot draws the eye into an image; the window's default has no UI.
    let Ok(eye) = eye.single() else {
        return;
    };
    // Brackets round the target: four corners, each two borders of a box.
    commands
        .spawn((
            UiTargetCamera(eye),
            Reticle,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
        ))
        .with_children(|frame| {
            let side = Val::Px(14.0);
            let line = Val::Px(3.0);
            for (top, left) in [(true, true), (true, false), (false, true), (false, false)] {
                frame.spawn((
                    Corner,
                    Node {
                        position_type: PositionType::Absolute,
                        width: side,
                        height: side,
                        top: if top { Val::Px(0.0) } else { Val::Auto },
                        bottom: if top { Val::Auto } else { Val::Px(0.0) },
                        left: if left { Val::Px(0.0) } else { Val::Auto },
                        right: if left { Val::Auto } else { Val::Px(0.0) },
                        border: UiRect {
                            top: if top { line } else { Val::ZERO },
                            bottom: if top { Val::ZERO } else { line },
                            left: if left { line } else { Val::ZERO },
                            right: if left { Val::ZERO } else { line },
                        },
                        ..default()
                    },
                    BorderColor::all(BEARS),
                ));
            }
            frame.spawn((
                Range,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(BEARS),
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Percent(100.0),
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Px(4.0)),
                    ..default()
                },
                TextLayout {
                    justify: Justify::Center,
                    ..default()
                },
            ));
        });
    // Off the screen, a chevron on its edge toward the target: two bars, since
    // the HUD's font has no arrow.
    commands
        .spawn((
            UiTargetCamera(eye),
            Pointer,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(POINTER),
                height: Val::Px(POINTER),
                ..default()
            },
            UiTransform::default(),
        ))
        .with_children(|chevron| {
            for (left, turn) in [(1.0, -0.785), (11.0, 0.785)] {
                chevron.spawn((
                    PointerBar,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        top: Val::Px(11.0),
                        width: Val::Px(16.0),
                        height: Val::Px(4.0),
                        ..default()
                    },
                    BackgroundColor(BEARS),
                    UiTransform::from_rotation(Rot2::radians(turn)),
                ));
            }
        });

    let font = |px: f32| TextFont {
        font_size: FontSize::Px(px),
        ..default()
    };
    // The red line a refusal is said on.
    commands.spawn((
        UiTargetCamera(eye),
        Text::new(""),
        font(20.0),
        TextColor(Color::srgb(1.0, 0.25, 0.2)),
        Notice(0.0),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(22.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        TextLayout {
            justify: Justify::Center,
            ..default()
        },
    ));
    // The target's name over its health.
    commands
        .spawn((
            UiTargetCamera(eye),
            TargetFrame,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                top: crate::ui::px(72.0),
                left: Val::Percent(50.0),
                margin: UiRect::left(Val::Px(-110.0)),
                width: Val::Px(220.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        ))
        .with_children(|frame| {
            frame.spawn((Text::new(""), font(16.0), TargetName));
            frame
                .spawn((
                    Node {
                        height: Val::Px(10.0),
                        margin: UiRect::top(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.25, 0.05, 0.05)),
                ))
                .with_child((
                    TargetHealth,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.85, 0.15, 0.12)),
                ));
        });
}

fn fade_notice(time: Res<Time>, mut notice: Query<(&mut Notice, &mut Visibility)>) {
    if let Ok((mut shown, mut seen)) = notice.single_mut() {
        shown.0 -= time.delta_secs();
        seen.set_if_neq(match shown.0 > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

type FrameOnly = (With<TargetFrame>, Without<Notice>);

/// The selected target's name and health, while there is one.
fn show_target(
    target: Query<(&Name, &Vitals), With<Selected>>,
    mut frame: Query<&mut Visibility, FrameOnly>,
    mut name: Query<&mut Text, (With<TargetName>, Without<Notice>)>,
    mut health: Query<&mut Node, With<TargetHealth>>,
) {
    let Ok(mut seen) = frame.single_mut() else {
        return;
    };
    let Some((who, vitals)) = target.iter().next() else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    let line = format!(
        "{}  {:.0} / {:.0}",
        who.as_str(),
        vitals.health.now,
        vitals.health.most
    );
    if let Ok(mut text) = name.single_mut()
        && text.0 != line
    {
        text.0 = line;
    }
    if let Ok(mut node) = health.single_mut() {
        let width = Val::Percent(vitals.health.share() * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
}

type ReticleOnly = (With<Reticle>, Without<Pointer>);
type RangeOnly = (With<Range>, Without<Pointer>);
type PointerOnly = (With<Pointer>, Without<Reticle>, Without<Range>);
type PointerParts<'a> = (&'a mut Node, &'a mut Visibility, &'a mut UiTransform);

/// Brackets round the selected target, red when 1 would fire and amber when
/// it would not, with how far off it is; off the screen, an arrow on the
/// edge toward it.
#[allow(clippy::too_many_arguments)]
fn reticle(
    eye: Query<(&Camera, &GlobalTransform), With<crate::actors::camera::Eye>>,
    pilots: Query<&Aboard>,
    ships: Query<(&GlobalTransform, &Guns)>,
    target: Query<&GlobalTransform, Aimed>,
    mut frame: Query<(&mut Node, &mut Visibility), ReticleOnly>,
    mut corners: Query<&mut BorderColor, With<Corner>>,
    mut range: Query<(&mut Text, &mut TextColor), RangeOnly>,
    mut pointer: Query<PointerParts, PointerOnly>,
    mut bars: Query<&mut BackgroundColor, With<PointerBar>>,
) {
    let (Ok((mut node, mut seen)), Ok((mut arrow, mut shown, mut turned))) =
        (frame.single_mut(), pointer.single_mut())
    else {
        return;
    };
    // What the eye draws into, not the window: a shot draws into an image
    // of its own, and the window there is a stub.
    let (Ok((camera, from)), Some(aim)) = (eye.single(), target.iter().next()) else {
        seen.set_if_neq(Visibility::Hidden);
        shown.set_if_neq(Visibility::Hidden);
        return;
    };
    let at = aim.translation();
    let flying = pilots.iter().next().and_then(|a| ships.get(a.ship()).ok());
    let bears = flying.is_some_and(|(ship, guns)| {
        let local = ship.affine().inverse().transform_point3(at);
        guns.guns.iter().any(|g| g.bears(local).is_ok())
    });
    let color = if bears { BEARS } else { WAITS };
    let far = flying
        .map_or(from.translation(), |(ship, _)| ship.translation())
        .distance(at);
    let Some(size) = camera.logical_viewport_size() else {
        seen.set_if_neq(Visibility::Hidden);
        shown.set_if_neq(Visibility::Hidden);
        return;
    };
    let ahead = (at - from.translation()).dot(*from.forward()) > 0.0;
    let spot = camera
        .world_to_viewport(from, at)
        .ok()
        .filter(|p| ahead && p.x >= 0.0 && p.y >= 0.0 && p.x <= size.x && p.y <= size.y);
    match spot {
        Some(p) => {
            shown.set_if_neq(Visibility::Hidden);
            seen.set_if_neq(Visibility::Inherited);
            let away = from.translation().distance(at).max(1.0);
            let wide = (RETICLE_SPREAD / away).max(RETICLE_LEAST);
            let half = wide / 2.0;
            crate::ui::moved(&mut node, p.x - half, p.y - half, Some(Vec2::splat(wide)));
            for mut corner in &mut corners {
                corner.set_if_neq(BorderColor::all(color));
            }
            if let Ok((mut text, mut tone)) = range.single_mut() {
                let line = format!("{far:.0} m");
                if text.0 != line {
                    text.0 = line;
                }
                tone.set_if_neq(TextColor(color));
            }
        }
        None => {
            seen.set_if_neq(Visibility::Hidden);
            shown.set_if_neq(Visibility::Inherited);
            // Which way the target lies from the screen's middle, in the
            // eye's own frame; behind the eye it is folded to the front.
            let local = from.affine().inverse().transform_point3(at);
            let way = Vec2::new(local.x, -local.y).normalize_or(Vec2::Y);
            let middle = size / 2.0;
            let room = (middle - Vec2::splat(EDGE_INSET)) / way.abs().max(Vec2::splat(1e-3));
            let edge = middle + way * room.x.min(room.y);
            let half = POINTER / 2.0;
            crate::ui::moved(&mut arrow, edge.x - half, edge.y - half, None);
            let rotation = Rot2::radians(way.x.atan2(-way.y));
            if turned.rotation.angle_to(rotation).abs() > 1e-3 {
                turned.rotation = rotation;
            }
            for mut bar in &mut bars {
                bar.set_if_neq(BackgroundColor(color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fighter() -> Vec<Gun> {
        guns("fighter", &crate::craft::ship::loadout())
    }

    #[test]
    fn the_fighter_carries_a_pulse_cannon_under_each_wing() {
        let guns = fighter();
        assert_eq!(guns.len(), 2);
        for gun in &guns {
            assert!((gun.range - 150.0).abs() < 1e-3, "{gun:?}");
            assert!((gun.cooldown - 0.5).abs() < 1e-6);
            assert_eq!(gun.damage, (8.0, 12.0));
            assert!(gun.at.x.abs() > 2.0, "under a wing: {gun:?}");
        }
    }

    #[test]
    fn a_gun_bears_ahead_in_range_and_not_beside_or_beyond() {
        let gun = &fighter()[0];
        let ahead = Vec3::new(gun.at.x, gun.at.y, -60.0);
        assert_eq!(gun.bears(ahead), Ok(()));
        assert_eq!(
            gun.bears(Vec3::new(60.0, 0.0, -10.0)),
            Err(Refusal::NotInFront)
        );
        assert_eq!(
            gun.bears(Vec3::new(0.0, 0.0, -400.0)),
            Err(Refusal::OutOfRange)
        );
        let above = Vec3::new(gun.at.x, 12.0, -40.0);
        assert_eq!(gun.bears(above), Ok(()), "it tracks up to a drone over it");
        let steep = (TRACK_DOWN + TRACK) / 2.0;
        let out = 40.0;
        let above = Vec3::new(gun.at.x, gun.at.y + out * steep.tan(), -out);
        let below = Vec3::new(gun.at.x, gun.at.y - out * steep.tan(), -out);
        assert_eq!(gun.bears(above), Ok(()), "up it tracks the whole way");
        assert_eq!(
            gun.bears(below),
            Err(Refusal::NotInFront),
            "down a little less"
        );
        let overhead = Vec3::new(gun.at.x, 60.0, -10.0);
        assert_eq!(gun.bears(overhead), Err(Refusal::NotInFront));
    }

    /// A fighter at the origin, nose to -z, piloted, its guns from the fit,
    /// and a drone with the row's health `at`, selected; stepped a tenth of a
    /// second a frame.
    fn range(at: Vec3) -> (App, Entity) {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(100),
            ))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Spent>()
            .add_message::<Effect>()
            .add_message::<Landed>()
            .insert_resource(impacts::BoltLook {
                mesh: Handle::default(),
                look: Handle::default(),
            })
            .add_systems(Update, (fire, fly_bolts).chain());
        let guns = fighter();
        let cooldown = guns.iter().map(|g| g.cooldown).fold(0.0, f32::max);
        let ship = app
            .world_mut()
            .spawn((
                Guns {
                    guns,
                    ready: 0.0,
                    cooldown,
                },
                GlobalTransform::IDENTITY,
            ))
            .id();
        app.world_mut().spawn(Aboard::of(ship));
        let (_, vitals) = Vitals::creature("rogue-drone").unwrap();
        let drone = app
            .world_mut()
            .spawn((vitals, Selected, GlobalTransform::from_translation(at)))
            .id();
        app.update();
        (app, drone)
    }

    fn press(app: &mut App, frames: usize) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        for _ in 0..frames {
            app.update();
        }
    }

    fn health(app: &App, drone: Entity) -> f32 {
        app.world().get::<Vitals>(drone).unwrap().health.now
    }

    #[test]
    fn one_fires_both_guns_and_the_bolts_take_its_health() {
        let (mut app, drone) = range(Vec3::new(0.0, 5.0, -60.0));
        press(&mut app, 5);
        let left = health(&app, drone);
        assert!(
            left <= 60.0 - 16.0,
            "two bolts of 8 to 12 each: {left} left"
        );
        assert!(left >= 60.0 - 24.0 * 1.5, "{left} left");
    }

    #[test]
    fn a_bolt_that_has_flown_is_fired_again() {
        let (mut app, _) = range(Vec3::new(0.0, 5.0, -60.0));
        press(&mut app, 8);
        assert_eq!(app.world().resource::<Spent>().0.len(), 2);
        press(&mut app, 0);
        assert!(app.world().resource::<Spent>().0.is_empty());
        let mut bolts = app.world_mut().query::<&PointLight>();
        assert_eq!(bolts.iter(app.world()).count(), 2);
    }

    #[test]
    fn a_ship_whose_turrets_the_crew_works_says_so() {
        let (mut app, drone) = range(Vec3::new(0.0, 5.0, -60.0));
        let world = app.world_mut();
        let said = world.spawn((Text::new(""), Notice(0.0))).id();
        world
            .query::<&mut Guns>()
            .single_mut(world)
            .unwrap()
            .guns
            .clear();
        press(&mut app, 5);
        assert_eq!(health(&app, drone), 60.0);
        assert_eq!(
            app.world().get::<Text>(said).unwrap().0,
            Refusal::Crewed.say()
        );
    }

    #[test]
    fn beside_it_the_guns_do_not_fire() {
        let (mut app, drone) = range(Vec3::new(60.0, 5.0, 0.0));
        press(&mut app, 5);
        assert_eq!(health(&app, drone), 60.0);
    }

    #[test]
    fn pressed_again_before_they_are_ready_nothing_more_fires() {
        let (mut app, drone) = range(Vec3::new(0.0, 5.0, -60.0));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit1);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release_all();
        for _ in 0..5 {
            app.update();
        }
        let left = health(&app, drone);
        assert!(
            left >= 60.0 - 24.0 * 1.5,
            "one volley, not two: {left} left"
        );
    }
}
