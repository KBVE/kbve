//! A compass across the top of the view, on foot in a helmet and flying: its
//! strip slides under a mark at the middle, so a turn lays nothing out. On it,
//! the way home to the city while flying, or to the ship left on foot.

use bevy::prelude::*;

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::base::Screen;
use crate::craft::launch::Rig;
use crate::craft::ship::{Aboard, Ship};
use crate::items::gear::{Slot, Wears};
use crate::ui::hud::Hud;
use crate::ui::language::keys::hud::{holo as words, point as said};
use crate::ui::{self, Said};
use crate::world::planet::Globe;
use crate::world::space::Space;

/// Laid-out pixels across and down, and to a degree.
const ACROSS: f32 = 380.0;
const DOWN: f32 = 24.0;
const TOP: f32 = 14.0;
const DEGREE: f32 = 2.6;
/// Degrees between ticks, and how far past a whole turn the strip runs each
/// way, so its ends are never seen.
const TICKS: i32 = 15;
const PAST: i32 = 90;
/// Metres from the city and from the ship past which each is marked, metres
/// over the land under which one on foot is down on it, and metres up or down
/// that are said.
const FAR_CITY: f32 = 600.0;
const FAR_SHIP: f32 = 60.0;
const DOWN_ON_LAND: f32 = 100.0;
const UP: f32 = 100.0;

const POINTS: [&str; 8] = [
    said::N,
    said::NE,
    said::E,
    said::SE,
    said::S,
    said::SW,
    said::W,
    said::NW,
];

pub struct CompassPlugin;

impl Plugin for CompassPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Homing>()
            .init_resource::<Facing>()
            .add_systems(
                Update,
                (build, find, turn, mark)
                    .chain()
                    .in_set(crate::base::Phase::React),
            );
    }
}

#[derive(Component)]
struct Root;

#[derive(Component)]
struct Shown;

#[derive(Component)]
struct Strip;

#[derive(Component)]
struct Degrees;

/// The yaw the compass reads.
#[derive(Resource, Default)]
struct Facing(f32);

/// What the way is marked to: its name and where it is.
#[derive(Resource, Default, PartialEq)]
struct Homing(Option<(String, Vec3)>);

/// On the strip, where [`Homing`] lies; its name and how far; and over it in
/// the view.
#[derive(Component)]
struct Pointer;

#[derive(Component)]
struct Named;

#[derive(Component)]
struct Over;

/// Laid again at each new scale of the screens.
fn build(
    mut commands: Commands,
    eye: Query<Entity, With<Eye>>,
    roots: Query<Entity, With<Root>>,
    mut laid: Local<Option<f32>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let scale = ui::scale();
    if *laid == Some(scale) {
        return;
    }
    *laid = Some(scale);
    debug!("compass: built at scale {scale}");
    for root in &roots {
        commands.entity(root).despawn();
    }
    let root = commands
        .spawn((
            Root,
            Hud,
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                top: ui::px(TOP),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let shown = commands
        .spawn((
            Shown,
            Visibility::Hidden,
            Node {
                width: ui::px(ACROSS),
                height: ui::px(DOWN + 42.0),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let clip = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: ui::px(DOWN),
                overflow: Overflow::clip(),
                ..default()
            },
            ui::band(ui::SHADE.with_alpha(0.6)),
            ChildOf(shown),
        ))
        .id();
    let strip = commands
        .spawn((
            Strip,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                ..default()
            },
            UiTransform::default(),
            ChildOf(clip),
        ))
        .id();
    for at in (-PAST..=360 + PAST).step_by(TICKS as usize) {
        let x = at as f32 * DEGREE;
        let place = |x: f32, top: f32, w: f32, h: f32| Node {
            position_type: PositionType::Absolute,
            left: ui::px(x - w / 2.0),
            top: ui::px(top),
            width: ui::px(w),
            height: ui::px(h),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        };
        if at % 45 != 0 {
            commands.spawn((
                place(x, 9.0, 1.5, 6.0),
                BackgroundColor(ui::FAINT_LIVE),
                ChildOf(strip),
            ));
            continue;
        }
        let point = (at / 45).rem_euclid(8) as usize;
        let (size, colour) = match point % 2 {
            0 => (17.0, ui::INK),
            _ => (13.0, ui::FAINT),
        };
        commands.spawn((
            place(x, 0.0, 56.0, DOWN),
            ChildOf(strip),
            children![(ui::over("", size * scale, colour), Said::key(POINTS[point]),)],
        ));
    }
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: ui::px(DOWN - 4.0),
            width: ui::px(2.0),
            height: ui::px(6.0),
            margin: UiRect::left(ui::px(-1.0)),
            ..default()
        },
        BackgroundColor(ui::ACCENT),
        ChildOf(shown),
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: ui::px(DOWN + 2.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        ChildOf(shown),
        children![(Degrees, ui::over("", 14.0 * scale, ui::LIVE))],
    ));
    commands.spawn((
        Pointer,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: ui::px(DOWN - 4.0),
            width: ui::px(8.0),
            height: ui::px(8.0),
            margin: UiRect::left(ui::px(-4.0)),
            ..default()
        },
        UiTransform::from_rotation(Rot2::FRAC_PI_4),
        BackgroundColor(ui::LIVE),
        ChildOf(shown),
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: ui::px(DOWN + 20.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        ChildOf(shown),
        children![(Named, ui::over("", 13.0 * scale, ui::INK))],
    ));
    commands.spawn((
        Root,
        Over,
        Hud,
        UiTargetCamera(eye),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: ui::px(40.0),
            margin: UiRect::new(ui::px(-20.0), Val::ZERO, ui::px(-10.0), Val::ZERO),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![ui::over("\u{25C7}", 17.0 * scale, ui::LIVE)],
    ));
}

/// How far round from dead ahead, in degrees, a thing `off` lies with `yaw`
/// faced: to the right above nought.
fn aside(yaw: f32, off: Vec3) -> f32 {
    (degrees((-off.x).atan2(-off.z)) - degrees(yaw) + 180.0).rem_euclid(360.0) - 180.0
}

/// How far off a thing is, and that it is well up or down.
fn away(off: Vec3) -> String {
    let far = crate::craft::scanner::far(f64::from(off.length()));
    match off.y {
        y if y > UP => format!("\u{25B2} {far}"),
        y if y < -UP => format!("\u{25BC} {far}"),
        _ => far,
    }
}

/// Flying over home, the city; on foot down on the land, the ship.
#[allow(clippy::too_many_arguments)]
fn find(
    screen: Res<State<Screen>>,
    menu: Option<Res<kbve_i18n::I18n>>,
    (space, globe): (Option<Res<Space>>, Option<Res<Globe>>),
    grounds: Option<Res<crate::places::solid::Grounds>>,
    rig: Option<Res<Rig>>,
    player: Query<(&Transform, Option<&Aboard>), With<Player>>,
    ships: Query<&Transform, With<Ship>>,
    mut homing: ResMut<Homing>,
) {
    let found = || {
        let (globe, (player, aboard)) = (globe?, player.single().ok()?);
        if *screen.get() != Screen::Playing || space.is_some_and(|space| space.at.is_some()) {
            return None;
        }
        if let Some(aboard) = aboard {
            let city = crate::places::scene::city_frame().translation.y;
            let deck = grounds?.0.get(1)?.center();
            let at = Vec3::new(deck.x, city, deck.y);
            let from = ships.get(aboard.ship()).ok()?.translation;
            return (globe.body == 0 && from.distance(at) > FAR_CITY)
                .then(|| (crate::places::scene::city_name().to_owned(), at));
        }
        let at = ships.get(rig?.root).ok()?.translation;
        let here = player.translation;
        let land = crate::world::terrain::height(here.x, here.z);
        (here.y - land < DOWN_ON_LAND && here.distance(at) > FAR_SHIP).then(|| {
            (
                menu.map_or_else(String::new, |menu| menu.get(words::SHIP).to_owned()),
                at,
            )
        })
    };
    homing.set_if_neq(Homing(found()));
}

/// [`Homing`]'s marks, on the compass and in the view.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn mark(
    homing: Res<Homing>,
    shown: Query<&Visibility, (With<Shown>, Without<Pointer>, Without<Over>)>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    player: Query<&Transform, With<Player>>,
    mut pointer: Query<(&mut Visibility, &mut UiTransform), (With<Pointer>, Without<Over>)>,
    mut over: Query<(&mut Visibility, &mut Node), (With<Over>, Without<Pointer>)>,
    mut named: Query<&mut Text, With<Named>>,
    strip: Res<Facing>,
) {
    let (Ok((mut dot, mut at)), Ok((mut over, mut node)), Ok(mut named)) =
        (pointer.single_mut(), over.single_mut(), named.single_mut())
    else {
        return;
    };
    let compass = shown
        .single()
        .is_ok_and(|shown| *shown != Visibility::Hidden);
    let seen = (homing.0.as_ref().filter(|_| compass)).zip(eye.single().ok());
    let Some(((name, to), (camera, eye))) = seen else {
        dot.set_if_neq(Visibility::Hidden);
        over.set_if_neq(Visibility::Hidden);
        if !named.0.is_empty() {
            named.0.clear();
        }
        return;
    };
    dot.set_if_neq(Visibility::Inherited);
    let held = ACROSS / 2.0;
    let x = (aside(strip.0, *to - eye.translation()) * DEGREE).clamp(-held, held);
    at.set_if_neq(UiTransform {
        translation: Val2::px((x * ui::scale()).round(), 0.0),
        rotation: Rot2::FRAC_PI_4,
        ..default()
    });
    let from = player
        .single()
        .map_or(eye.translation(), |at| at.translation);
    let said = format!("{name}  {}", away(*to - from));
    if named.0 != said {
        named.0 = said;
    }
    match camera.world_to_viewport(eye, *to) {
        Ok(on) => {
            over.set_if_neq(Visibility::Inherited);
            ui::moved(&mut node, on.x, on.y, None);
        }
        Err(_) => {
            over.set_if_neq(Visibility::Hidden);
        }
    }
}

/// The way a heading or a yaw about up points, in degrees round from north
/// (-z) by east.
fn degrees(yaw: f32) -> f32 {
    (-yaw.to_degrees()).rem_euclid(360.0)
}

/// As it is read, in whole degrees.
fn read(degrees: f32) -> String {
    format!("{:03}", degrees.round() as i32 % 360)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn turn(
    screen: Res<State<Screen>>,
    map: Option<Res<crate::world::map::MapView>>,
    chart: Option<Res<crate::world::system_map::View>>,
    player: Query<(Option<&Wears>, Option<&Aboard>), With<Player>>,
    ships: Query<&Ship>,
    eye: Query<&GlobalTransform, With<Eye>>,
    (homing, mut facing): (Res<Homing>, ResMut<Facing>),
    mut shown: Query<&mut Visibility, With<Shown>>,
    mut strip: Query<&mut UiTransform, With<Strip>>,
    mut figure: Query<&mut Text, With<Degrees>>,
) {
    let (Ok(mut shown), Ok(eye)) = (shown.single_mut(), eye.single()) else {
        return;
    };
    let (worn, aboard) = player.iter().next().unwrap_or((None, None));
    let ship = aboard.and_then(|aboard| ships.get(aboard.ship()).ok());
    let helmeted = worn.is_some_and(|worn| worn.0.contains_key(&Slot::Head));
    let charted = map.is_some_and(|map| map.open) || chart.is_some_and(|chart| chart.open);
    if *screen.get() != Screen::Playing
        || charted
        || !(helmeted || ship.is_some() || homing.0.is_some())
    {
        if shown.set_if_neq(Visibility::Hidden) {
            debug!(
                "compass: hidden (screen {:?}, charted {charted}, helmeted {helmeted}, aboard {}, homing {})",
                screen.get(),
                ship.is_some(),
                homing.0.is_some()
            );
        }
        return;
    }
    if shown.set_if_neq(Visibility::Inherited) {
        debug!("compass: shown");
    }
    let yaw = match ship {
        Some(ship) => ship.heading,
        None => {
            let ahead = eye.forward();
            (-ahead.x).atan2(-ahead.z)
        }
    };
    facing.0 = yaw;
    let at = degrees(yaw);
    if let Ok(mut strip) = strip.single_mut() {
        let x = (-at * DEGREE * ui::scale()).round();
        strip.set_if_neq(UiTransform::from_translation(Val2::px(x, 0.0)));
    }
    if let Ok(mut figure) = figure.single_mut() {
        let now = read(at);
        if figure.0 != now {
            figure.0 = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_course_reads_whole_degrees_never_minus_nought() {
        let course = |yaw: f32| read(degrees(yaw));
        assert_eq!(course(0.0), "000");
        assert_eq!(course(0.001), "000");
        assert_eq!(course(-std::f32::consts::FRAC_PI_2), "090");
        assert_eq!(course(std::f32::consts::FRAC_PI_2), "270");
    }

    #[test]
    fn what_is_marked_lies_to_the_side_it_is_on_the_short_way_round() {
        let round = |yaw: f32, off: Vec3| aside(yaw.to_radians(), off).round();
        assert_eq!(round(0.0, Vec3::NEG_Z), 0.0);
        assert_eq!(round(0.0, Vec3::X), 90.0);
        assert_eq!(round(0.0, Vec3::NEG_X), -90.0);
        // Faced a little west of south, what is due south is a little left.
        assert_eq!(round(170.0, Vec3::Z), -10.0);
    }

    #[test]
    fn what_is_marked_says_that_it_is_overhead() {
        assert_eq!(away(Vec3::new(200.0, 3_500.0, 0.0)), "\u{25B2} 3.5 km");
        assert_eq!(away(Vec3::new(120.0, 10.0, 0.0)), "120 m");
    }

    const _: () = assert!(
        PAST as f32 * DEGREE > ACROSS / 2.0,
        "the strip's ends are never seen"
    );
}
