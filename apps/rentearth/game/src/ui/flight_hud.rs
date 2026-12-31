//! A light flight HUD over any ship being flown: at the middle a fixed nose
//! mark, a horizon and its ladder that tilt and slide with the ship's bank
//! and pitch, a ring where the mouse is steering it (below the nose, it is
//! diving; above, climbing), and its climb or sink at the right. At the foot a console on the visor: speed, throttle in
//! segments, the guns' slot and power to spare, and height; the keys over it
//! for the first seconds aboard.

use bevy::prelude::*;

use crate::actors::camera::Orbit;
use crate::base::Screen;
use crate::combat::weapons::Guns;
use crate::craft::ship::{Aboard, Gauges, MouseFlight, Ship, aim_gap};
use crate::ui::language::keys::hud as said;
use crate::ui::visor::{Corner, Panels};
use crate::ui::{ACCENT, FAINT, FAINT_LIVE, INK, LIVE, SHADE, Said, over, px};

/// Screen pixels a radian of pitch or of the aim's gap moves, and how far
/// from the middle they are kept.
const PER_RADIAN: f32 = 320.0;
const REACH: f32 = 170.0;
/// Degrees of pitch the ladder's rungs stand at over and under the horizon.
const RUNGS: [i32; 4] = [-20, -10, 10, 20];
/// The keys and what each does, in rows.
const KEYS: [&[(Said, Said)]; 2] = [
    &[
        (Said::plain("W S"), Said::key(said::keys::THROTTLE)),
        (Said::plain("A D"), Said::key(said::keys::TURN)),
        (Said::key(said::keys::MOUSE), Said::key(said::keys::STEER)),
        (Said::key(said::keys::SPACE), Said::key(said::keys::CLIMB)),
        (Said::plain("Shift"), Said::key(said::keys::BOOST)),
        (Said::plain("L"), Said::key(said::keys::LAND)),
    ],
    &[
        (Said::plain("C"), Said::key(said::keys::COURSE)),
        (Said::plain("J"), Said::key(said::DRIVE)),
        (Said::plain("V"), Said::key(said::keys::ASSIST)),
        (Said::plain("F"), Said::key(said::keys::LEAVE)),
        (Said::key(said::keys::ARROWS), Said::key(said::keys::PITCH)),
        (Said::plain("Q E"), Said::key(said::keys::ROLL)),
    ],
];
/// Seconds aboard the keys are shown for.
const KEYS_FOR: f32 = 8.0;
/// The console laid out, and how far over the screen's foot it stands.
const CONSOLE: Vec2 = Vec2::new(560.0, 116.0);
const OVER_FOOT: f32 = 18.0;
const SEGMENTS: usize = 20;
const RIM: Color = Color::srgba(0.66, 0.9, 1.0, 0.22);
const UNLIT: Color = Color::srgba(0.66, 0.9, 1.0, 0.14);

pub struct FlightHudPlugin;

impl Plugin for FlightHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, console).add_systems(
            Update,
            ((build, show).chain(), read).in_set(crate::base::Phase::React),
        );
    }
}

#[derive(Component)]
struct Hud;

#[derive(Component)]
struct Horizon;

#[derive(Component)]
struct Ring;

#[derive(Component)]
struct Climb;

#[derive(Component)]
struct Assist;

#[derive(Component)]
struct Keys;

/// The console's plate, and its parts.
#[derive(Component)]
struct Console;

/// One of the console's readings.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Dial {
    Speed,
    SpeedUnit,
    Height,
    HeightUnit,
    Throttle,
}

/// The power to spare.
#[derive(Component)]
struct Powered;

#[derive(Component)]
struct Segment(usize);

/// Drawn down over the guns' slot as they wait to fire again.
#[derive(Component)]
struct Waiting;

/// A node in the middle of what holds it, `w` by `h` and off it by `at`.
fn middle(w: f32, h: f32, at: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: px(w),
        height: px(h),
        margin: UiRect {
            left: px(at.x - w / 2.0),
            top: px(at.y - h / 2.0),
            ..default()
        },
        ..default()
    }
}

/// A stroke of the HUD, shaded round so a bright sky does not take it.
fn stroke(colour: Color) -> impl Bundle {
    (
        BackgroundColor(colour),
        BoxShadow::new(SHADE, Val::ZERO, Val::ZERO, px(1.0), px(2.0)),
        Pickable::IGNORE,
    )
}

/// A reading in large figures under its name, its unit after it.
fn gauge(name: &'static str, value: impl Bundle, unit: impl Bundle) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        },
        children![
            (over("", 13.0, FAINT), Said::key(name)),
            (
                Node {
                    align_items: AlignItems::Baseline,
                    column_gap: Val::Px(5.0),
                    ..default()
                },
                children![
                    (
                        Node {
                            width: Val::Px(86.0),
                            justify_content: JustifyContent::End,
                            ..default()
                        },
                        children![value],
                    ),
                    unit,
                ],
            ),
        ],
    )
}

/// The console at the foot: on the visor, or flat on the eye without one.
fn console(
    mut commands: Commands,
    eye: Query<Entity, With<crate::actors::camera::Eye>>,
    mut panels: Panels,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let foot = Vec2::new(0.0, OVER_FOOT);
    let holder = match panels.panel(&mut commands, Corner::Foot, CONSOLE, foot) {
        Some(slot) => commands
            .spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::End,
                    padding: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                },
                ChildOf(slot),
            ))
            .id(),
        None => commands
            .spawn((
                UiTargetCamera(eye),
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(OVER_FOOT),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .id(),
    };
    let plate = commands
        .spawn((
            Console,
            Visibility::Hidden,
            Node {
                padding: UiRect::axes(Val::Px(22.0), Val::Px(10.0)),
                column_gap: Val::Px(24.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(holder),
        ))
        .id();
    crate::ui::frame_at(
        &mut commands,
        plate,
        crate::ui::Framed::new(crate::ui::PLATE, RIM),
        1.0,
    );
    commands.spawn((
        gauge(
            said::SPEED,
            (Dial::Speed, over("0", 30.0, INK)),
            (Dial::SpeedUnit, over("M/S", 12.0, FAINT)),
        ),
        ChildOf(plate),
    ));
    let middle = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                width: Val::Px(SEGMENTS as f32 * 12.0),
                ..default()
            },
            ChildOf(plate),
        ))
        .id();
    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        children![
            (over("", 13.0, FAINT), Said::key(said::THROTTLE)),
            (Dial::Throttle, over("0%", 13.0, INK)),
        ],
        ChildOf(middle),
    ));
    let segments = commands
        .spawn((
            Node {
                column_gap: Val::Px(2.0),
                ..default()
            },
            ChildOf(middle),
        ))
        .id();
    for nth in 0..SEGMENTS {
        commands.spawn((
            Segment(nth),
            Node {
                width: Val::Px(10.0),
                height: Val::Px(12.0),
                ..default()
            },
            BackgroundColor(UNLIT),
            ChildOf(segments),
        ));
    }
    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
                children![
                    (
                        Node {
                            width: Val::Px(22.0),
                            height: Val::Px(18.0),
                            border: UiRect::all(Val::Px(1.0)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BorderColor::all(FAINT_LIVE),
                        children![
                            over("1", 12.0, INK),
                            (
                                Waiting,
                                Node {
                                    position_type: PositionType::Absolute,
                                    bottom: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(0.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.65)),
                            ),
                        ],
                    ),
                    (over("", 13.0, FAINT), Said::key(said::GUNS)),
                ],
            ),
            (
                Powered,
                over("", 13.0, FAINT),
                Said::with(said::POWER, "+0")
            ),
        ],
        ChildOf(middle),
    ));
    commands.spawn((
        gauge(
            said::ALTITUDE,
            (Dial::Height, over("0", 30.0, INK)),
            (Dial::HeightUnit, over("M", 12.0, FAINT)),
        ),
        ChildOf(plate),
    ));
}

/// A number in large figures and its unit: metres (a second) under ten
/// thousand, kilometres past it.
fn figures(metres: f32, unit: &'static str, thousand: &'static str) -> (String, &'static str) {
    match metres.abs() < 10_000.0 {
        true => (format!("{metres:.0}"), unit),
        false => (format!("{:.1}", metres / 1000.0), thousand),
    }
}

fn set(text: &mut Mut<Text>, said: impl AsRef<str>) {
    if text.0 != said.as_ref() {
        text.0 = said.as_ref().to_owned();
    }
}

/// Seconds between readings of the console's figures.
const READ_EVERY: f32 = 0.2;

/// The console's readings, written only when they change.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn read(
    time: Res<Time<Real>>,
    mut since: Local<f32>,
    gauges: Res<Gauges>,
    pilots: Query<&Aboard>,
    guns: Query<&Guns>,
    mut console: Query<&mut Visibility, With<Console>>,
    mut dials: Query<(&Dial, &mut Text)>,
    mut spare: Query<&mut Said, With<Powered>>,
    mut segments: Query<(&Segment, &mut BackgroundColor)>,
    mut waiting: Query<&mut Node, With<Waiting>>,
) {
    let Ok(mut seen) = console.single_mut() else {
        return;
    };
    let Some(gauge) = gauges.0 else {
        seen.set_if_neq(Visibility::Hidden);
        *since = READ_EVERY;
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    // The figures at a few readings a second: each new one draws the visor's
    // atlas again, and in flight they change every frame.
    *since += time.delta_secs();
    if *since >= READ_EVERY {
        *since = 0.0;
        let (speed, speed_unit) = figures(gauge.speed, "M/S", "KM/S");
        let (height, height_unit) = figures(gauge.above, "M", "KM");
        for (dial, mut text) in &mut dials {
            let now = match dial {
                Dial::Speed => speed.clone(),
                Dial::SpeedUnit => speed_unit.to_owned(),
                Dial::Height => height.clone(),
                Dial::HeightUnit => height_unit.to_owned(),
                Dial::Throttle => format!("{:.0}%", gauge.throttle * 100.0),
            };
            set(&mut text, now);
        }
        for mut spare in &mut spare {
            spare.set_if_neq(Said::with(said::POWER, format!("{:+.0}", gauge.power)));
        }
    }
    let lit = lit_segments(gauge.throttle);
    let colour = if gauge.throttle < 0.0 { ACCENT } else { LIVE };
    for (Segment(nth), mut fill) in &mut segments {
        fill.set_if_neq(BackgroundColor(if *nth < lit { colour } else { UNLIT }));
    }
    let wait = pilots
        .iter()
        .find_map(|aboard| guns.get(aboard.ship()).ok())
        .map_or(0.0, Guns::waiting);
    if let Ok(mut node) = waiting.single_mut() {
        let height = Val::Percent(wait * 100.0);
        if node.height != height {
            node.height = height;
        }
    }
}

/// How many of the throttle's segments are lit, backward as forward.
fn lit_segments(throttle: f32) -> usize {
    ((throttle.abs().min(1.0) * SEGMENTS as f32).round() as usize).min(SEGMENTS)
}

/// Laid again at each new scale of the screens.
fn build(
    mut commands: Commands,
    eye: Query<Entity, With<crate::actors::camera::Eye>>,
    roots: Query<Entity, With<Hud>>,
    mut laid: Local<Option<f32>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let scale = crate::ui::scale();
    if *laid == Some(scale) {
        return;
    }
    *laid = Some(scale);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let root = commands
        .spawn((
            Hud,
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    // The nose: two short wings and a dot, fixed at the middle.
    for (x, w, h) in [(-26.0, 24.0, 2.0), (26.0, 24.0, 2.0), (0.0, 4.0, 4.0)] {
        commands.spawn((middle(w, h, Vec2::X * x), stroke(ACCENT), ChildOf(root)));
    }
    let horizon = commands
        .spawn((
            Horizon,
            middle(0.0, 0.0, Vec2::ZERO),
            UiTransform::default(),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for side in [-1.0, 1.0] {
        commands.spawn((
            middle(110.0, 1.5, Vec2::X * side * 135.0),
            stroke(LIVE),
            ChildOf(horizon),
        ));
        commands.spawn((
            middle(1.5, 7.0, Vec2::new(side * 80.0, 3.0)),
            stroke(LIVE),
            ChildOf(horizon),
        ));
        for rung in RUNGS {
            let down = -(rung as f32).to_radians() * PER_RADIAN;
            commands.spawn((
                middle(34.0, 1.5, Vec2::new(side * 97.0, down)),
                stroke(FAINT_LIVE),
                ChildOf(horizon),
            ));
            commands.spawn((
                Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..middle(30.0, 16.0, Vec2::new(side * 132.0, down))
                },
                ChildOf(horizon),
                children![over(&rung.to_string(), 12.0 * scale, FAINT_LIVE)],
            ));
        }
    }
    commands.spawn((
        Ring,
        Node {
            border: UiRect::all(px(2.0)),
            border_radius: BorderRadius::all(Val::Percent(50.0)),
            ..middle(20.0, 20.0, Vec2::ZERO)
        },
        BorderColor::all(INK),
        BoxShadow::new(
            SHADE.with_alpha(0.4),
            Val::ZERO,
            Val::ZERO,
            px(1.0),
            px(2.0),
        ),
        UiTransform::default(),
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(root),
    ));
    let side = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                margin: UiRect {
                    left: px(226.0),
                    top: px(-12.0),
                    ..default()
                },
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    commands.spawn((Climb, over("", 20.0 * scale, INK), ChildOf(side)));
    commands.spawn((
        Assist,
        over("", 14.0 * scale, ACCENT),
        Said::key(said::ASSIST_OFF),
        ChildOf(side),
    ));
    let keys = commands
        .spawn((
            Keys,
            Node {
                position_type: PositionType::Absolute,
                // Over the console.
                bottom: Val::Px(OVER_FOOT + CONSOLE.y + 24.0),
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6.0),
                padding: UiRect::vertical(px(8.0)),
                ..default()
            },
            crate::ui::band(SHADE.with_alpha(0.6)),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for row in KEYS {
        let line = commands
            .spawn((
                Node {
                    column_gap: px(18.0),
                    ..default()
                },
                ChildOf(keys),
            ))
            .id();
        for pair in row {
            crate::ui::key(&mut commands, line, pair.clone(), scale);
        }
    }
}

fn hidden(in_game: bool, mapped: bool) -> bool {
    mapped || !in_game
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    pilots: Query<&Aboard>,
    ships: Query<&Ship>,
    orbit: Res<Orbit>,
    mouse: Option<Res<MouseFlight>>,
    view: (
        Option<Res<crate::world::system_map::View>>,
        Option<Res<State<Screen>>>,
    ),
    mut hud: Query<&mut Visibility, (With<Hud>, Without<Ring>, Without<Keys>)>,
    mut horizon: Query<&mut UiTransform, (With<Horizon>, Without<Ring>)>,
    mut ring: Query<
        (&mut UiTransform, &mut Visibility),
        (With<Ring>, Without<Horizon>, Without<Hud>, Without<Keys>),
    >,
    mut climb: Query<&mut Text, With<Climb>>,
    words: Option<Res<kbve_i18n::I18n>>,
    mut assist: Query<&mut Node, With<Assist>>,
    mut keys: Query<&mut Visibility, (With<Keys>, Without<Hud>, Without<Ring>)>,
    time: Res<Time>,
    mut aboard_for: Local<f32>,
) {
    let Ok(mut seen) = hud.single_mut() else {
        return;
    };
    let (map, screen) = view;
    let in_game = screen.is_none_or(|screen| screen.get().in_game());
    if hidden(in_game, map.is_some_and(|map| map.open)) {
        seen.set_if_neq(Visibility::Hidden);
        return;
    }
    let Some(ship) = pilots.iter().find_map(|a| ships.get(a.ship()).ok()) else {
        seen.set_if_neq(Visibility::Hidden);
        *aboard_for = 0.0;
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    *aboard_for += time.delta_secs();
    if let Ok(mut keys) = keys.single_mut() {
        keys.set_if_neq(match *aboard_for < KEYS_FOR {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
    let (pitch, bank) = ship.attitude();
    let (per_radian, reach) = (PER_RADIAN * crate::ui::scale(), REACH * crate::ui::scale());
    if let Ok(mut line) = horizon.single_mut() {
        // Nose up, the horizon sinks under it; banked to port, it tilts
        // clockwise.
        let drop = (pitch * per_radian).clamp(-reach, reach);
        line.set_if_neq(UiTransform {
            translation: Val2::px(0.0, drop),
            rotation: Rot2::radians(bank),
            ..default()
        });
    }
    if let Ok((mut at, mut shown)) = ring.single_mut() {
        let steering = mouse.is_some_and(|m| m.0) && orbit.frame.is_none();
        shown.set_if_neq(match steering {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        let (off, raised) = aim_gap(ship.heading, &orbit);
        let x = (-off * per_radian).clamp(-reach, reach);
        let y = (-raised * per_radian).clamp(-reach, reach);
        at.set_if_neq(UiTransform::from_translation(Val2::px(x, y)));
    }
    if let (Ok(mut text), Some(words)) = (climb.single_mut(), words) {
        set(&mut text, climbing(ship.velocity.y, &words));
    }
    if let Ok(mut node) = assist.single_mut() {
        let display = match ship.assist {
            true => Display::None,
            false => Display::Flex,
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// A climb or a sink as it reads, metres a second.
fn climbing(rate: f32, words: &kbve_i18n::I18n) -> String {
    match rate.abs() < 0.5 {
        true => words.get(said::LEVEL).to_uppercase(),
        false if rate > 0.0 => format!("\u{25B2} {rate:.0} M/S"),
        false => format!("\u{25BC} {:.0} M/S", -rate),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_the_title_nor_the_map_has_the_hud_over_it() {
        assert!(!hidden(true, false));
        assert!(hidden(true, true));
        assert!(hidden(false, false));
    }

    #[test]
    fn the_throttle_lights_its_segments_backward_as_forward() {
        assert_eq!(lit_segments(0.0), 0);
        assert_eq!(lit_segments(0.6), 12);
        assert_eq!(lit_segments(-0.25), 5);
        assert_eq!(lit_segments(1.4), SEGMENTS);
    }

    #[test]
    fn figures_turn_to_kilometres_past_ten_thousand() {
        assert_eq!(figures(37.4, "M/S", "KM/S"), ("37".into(), "M/S"));
        assert_eq!(figures(12_345.0, "M", "KM"), ("12.3".into(), "KM"));
    }
}
