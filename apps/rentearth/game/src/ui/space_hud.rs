//! Out of the air, a mark over each place there is to fly to that is in
//! sight: Replica Gaia, Ochre and the station, with how far off it is and how
//! fast that closes. One off the screen, or hidden behind a planet, is left
//! to the map, but for the one a course is set for, held at the screen's
//! edge the way it lies. C sets a course for the mark nearest ahead
//! ([`Course`]).

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::base::Screen;
use crate::craft::ship::Aboard;
use crate::ui::language::keys::hud as said;
use crate::ui::{self, Said, px};
use crate::world::planet::Globe;
use crate::world::space::{Bearing, Bodies, Course, Space};

const INK: Color = ui::LIVE;
const SET: Color = ui::ACCENT;
/// Laid-out pixels from the screen's edge a mark is held at, and from its foot, over
/// the console and a mark's own figures.
const EDGE: f32 = 48.0;
const FOOT: f32 = 210.0;
/// Seconds between the figures written, and how fast the closing speed eases.
const READ_EVERY: f32 = 0.2;
const EASE: f64 = 4.0;
/// The mark's box, its dot at the middle of its top, and how much of it
/// another mark is moved off by.
const WIDE: f32 = 220.0;
const TALL: f32 = 66.0;
/// Pixels from the screen's foot the line on what C and J do stands, over the
/// console, which is drawn at one size.
const HINT_OVER: f32 = 142.0;

pub struct SpaceHudPlugin;

impl Plugin for SpaceHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (build, mark, hint)
                .chain()
                .in_set(crate::base::Phase::React),
        );
    }
}

#[derive(Component)]
struct Marks;

/// What a mark is over.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
struct Target(Bearing);

/// The line saying what C and J do, and what each does as it is.
#[derive(Component)]
struct Hint;

/// A mark's readings as they go: how far it was, how fast that closes, eased.
#[derive(Component, Default)]
struct Reading {
    was: Option<f64>,
    closing: f64,
}

#[derive(Component)]
struct Label;

#[derive(Component)]
struct Diamond;

/// Laid again at each new scale of the screens.
fn build(
    mut commands: Commands,
    eye: Query<Entity, With<Eye>>,
    bodies: Option<Res<Bodies>>,
    roots: Query<Entity, With<Marks>>,
    mut laid: Local<Option<f32>>,
) {
    let (Ok(eye), Some(bodies)) = (eye.single(), bodies) else {
        return;
    };
    let scale = ui::scale();
    if *laid == Some(scale) {
        return;
    }
    *laid = Some(scale);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let root = commands
        .spawn((
            Marks,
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
    commands.spawn((
        Hint,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(HINT_OVER),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            column_gap: px(22.0),
            padding: UiRect::vertical(px(5.0)),
            ..default()
        },
        ui::band(ui::SHADE.with_alpha(0.6)),
        Pickable::IGNORE,
        ChildOf(root),
    ));
    for target in Bearing::all(&bodies).map(Target) {
        commands.spawn((
            target,
            Reading::default(),
            Node {
                position_type: PositionType::Absolute,
                width: px(WIDE),
                margin: UiRect::left(px(-WIDE / 2.0)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
            children![
                (
                    Diamond,
                    Node {
                        width: px(11.0),
                        height: px(11.0),
                        margin: UiRect::top(px(-5.5)),
                        border: UiRect::all(px(2.0)),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::FRAC_PI_4),
                    BackgroundColor(ui::SHADE.with_alpha(0.35)),
                    BorderColor::all(INK),
                ),
                (
                    Label,
                    ui::over("", 15.0 * scale, INK),
                    TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                ),
            ],
        ));
    }
}

/// What C and J do at the helm, said again as that changes; in the air the
/// flight keys say it, and the ground's buttons are there.
#[allow(clippy::too_many_arguments)]
fn hint(
    mut commands: Commands,
    space: Option<Res<Space>>,
    bodies: Option<Res<Bodies>>,
    (course, drive): (Option<Res<Course>>, Option<Res<crate::world::space::Drive>>),
    screen: Option<Res<State<Screen>>>,
    pilots: Query<(), (With<Player>, With<Aboard>)>,
    line: Query<(Entity, Ref<Hint>)>,
    mut said_of: Local<Option<(bool, Option<Bearing>, bool)>>,
) {
    let (Ok((line, hint)), Some(bodies)) = (line.single(), bodies) else {
        return;
    };
    let playing = screen.is_none_or(|screen| screen.get().in_game());
    let aloft = playing && !pilots.is_empty() && space.is_some_and(|space| space.at.is_some());
    let set = course.and_then(|course| course.0);
    let driven = drive.is_some_and(|drive| drive.0);
    let now = (aloft, set, driven);
    if *said_of == Some(now) && !hint.is_added() {
        return;
    }
    *said_of = Some(now);
    commands.entity(line).despawn_related::<Children>();
    let mut shown = commands.entity(line);
    shown.insert(match aloft {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    });
    if !aloft {
        return;
    }
    let scale = ui::scale();
    if let Some(bearing) = set {
        let name = named(bearing, &bodies);
        commands.spawn((ui::over(&name, 15.0 * scale, SET), ChildOf(line)));
    }
    let steers = match set {
        Some(_) => said::LET_GO,
        None => said::SET_COURSE,
    };
    let drives = match driven {
        true => said::DROP_OUT,
        false => said::DRIVE,
    };
    for (cap, does) in [("C", steers), ("J", drives)] {
        ui::key(
            &mut commands,
            line,
            (Said::plain(cap), Said::key(does)),
            scale,
        );
    }
}

/// What a mark is called.
pub(super) fn named(bearing: Bearing, bodies: &Bodies) -> String {
    match bearing {
        Bearing::Body(0) => "REPLICA GAIA".to_owned(),
        Bearing::Body(n) => bodies
            .0
            .get(n)
            .map_or(String::new(), |b| b.name.to_uppercase()),
        Bearing::Station => crate::places::station::name().to_uppercase(),
    }
}

/// Metres as a figure to read at a glance.
fn far(metres: f64) -> String {
    let km = metres / 1000.0;
    match km {
        k if k < 10.0 => format!("{:.0} M", metres.max(0.0)),
        k if k < 1_000.0 => format!("{k:.1} KM"),
        k => {
            let whole = k.round() as u64;
            let mut digits = whole.to_string();
            let mut at = digits.len();
            while at > 3 {
                at -= 3;
                digits.insert(at, ',');
            }
            format!("{digits} KM")
        }
    }
}

/// Metres a second closing (above nought) or opening.
fn closes(speed: f64) -> String {
    let (arrow, speed) = match speed >= 0.0 {
        true => ("\u{25BC}", speed),
        false => ("\u{25B2}", -speed),
    };
    match speed < 1000.0 {
        true => format!("{arrow} {speed:.0} M/S"),
        false => format!("{arrow} {:.1} KM/S", speed / 1000.0),
    }
}

/// Where on a screen `size` across a way `seen` (in the eye's own axes, -z
/// ahead) is marked: projected when ahead and on it, else held at its edge.
/// Where on the screen a mark lies, and whether it is on it rather than held
/// at its edge.
fn on_screen(
    camera: &Camera,
    eye: &GlobalTransform,
    seen: Vec3,
    size: Vec2,
) -> Option<(Vec2, bool)> {
    let (edge, foot) = (EDGE * ui::scale(), FOOT * ui::scale());
    let (low, high) = (Vec2::splat(edge), size - Vec2::new(edge, foot));
    if seen.z < 0.0
        && let Ok(at) = camera.world_to_viewport(eye, eye.translation() + eye.rotation() * seen)
        && at.cmpge(low).all()
        && at.cmple(high).all()
    {
        return Some((at, true));
    }
    let middle = (low + high) / 2.0;
    let way = Vec2::new(seen.x, -seen.y).try_normalize()?;
    let room = ((high - low) / 2.0).max(Vec2::ONE);
    let reach = (room.x / way.x.abs().max(1e-4)).min(room.y / way.y.abs().max(1e-4));
    Some((middle + way * reach, false))
}

/// Whether a body stands between `from` and a place `to`, of all but the one
/// it is on.
fn hidden(bodies: &Bodies, from: DVec3, to: DVec3, target: Bearing) -> bool {
    let (way, reach) = ((to - from).normalize_or_zero(), from.distance(to));
    bodies.0.iter().enumerate().any(|(n, body)| {
        if target == Bearing::Body(n) {
            return false;
        }
        let along = (body.centre - from).dot(way);
        along > 0.0 && along < reach && (from + way * along).distance(body.centre) < body.radius
    })
}

/// A mark's spot moved off any already taken, away from the screen's middle
/// row.
fn apart(mut spot: Vec2, taken: &[Vec2], size: Vec2) -> Vec2 {
    let (wide, tall) = (WIDE * ui::scale(), TALL * ui::scale());
    let by = match spot.y > size.y / 2.0 {
        true => -tall,
        false => tall,
    };
    while taken
        .iter()
        .any(|t| (t.x - spot.x).abs() < wide * 0.6 && (t.y - spot.y).abs() < tall)
    {
        spot.y += by;
    }
    spot
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn mark(
    time: Res<Time<Real>>,
    mut since: Local<f32>,
    space: Option<Res<Space>>,
    globe: Option<Res<Globe>>,
    bodies: Option<Res<Bodies>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    chart: Option<Res<crate::world::system_map::View>>,
    course: Option<Res<Course>>,
    flown: Query<
        &Transform,
        (
            With<crate::actors::camera::Followed>,
            With<crate::craft::ship::Ship>,
        ),
    >,
    mut root: Query<&mut Visibility, With<Marks>>,
    mut marks: Query<
        (&Target, &mut Reading, &mut Node, &mut Visibility, &Children),
        Without<Marks>,
    >,
    mut labels: Query<(&mut Text, &mut TextColor), With<Label>>,
    mut diamonds: Query<&mut BorderColor, With<Diamond>>,
) {
    let Ok(mut shown) = root.single_mut() else {
        return;
    };
    let charted = chart.is_some_and(|chart| chart.open);
    // In the air, flying, it is where the ship is over the planet.
    let aloft = space.as_ref().and_then(|s| s.at);
    let at = aloft.or_else(|| {
        let (globe, ship) = (globe.as_ref()?, flown.single().ok()?);
        Some(globe.out(ship.translation))
    });
    let (Some(at), Some(globe), Some(bodies), Ok((camera, eye)), false) =
        (at, globe, bodies, eye.single(), charted)
    else {
        shown.set_if_neq(Visibility::Hidden);
        for (_, mut reading, ..) in &mut marks {
            reading.was = None;
        }
        return;
    };
    shown.set_if_neq(Visibility::Inherited);
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let dt = time.delta_secs_f64();
    *since += time.delta_secs();
    let write = *since >= READ_EVERY;
    if write {
        *since = 0.0;
    }
    let set = course.and_then(|course| course.0);
    let mut taken: Vec<Vec2> = Vec::new();
    for (target, mut reading, mut node, mut seen, children) in &mut marks {
        let name = named(target.0, &bodies);
        let Some((centre, radius)) = target.0.lies(&bodies) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        let off = centre - at;
        let away = off.length() - radius;
        if let Some(was) = reading.was
            && dt > 0.0
        {
            let now = (was - away) / dt;
            reading.closing += (now - reading.closing) * (1.0 - (-EASE * dt).exp());
        }
        reading.was = Some(away);
        // Near enough, the station's own beacon marks it.
        let beaconed = target.0 == Bearing::Station && away < crate::places::station::SEEN_TO;
        let Some(way) = off.try_normalize().filter(|_| !beaconed) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        let steered = set == Some(target.0);
        let in_sight = aloft.is_some() && !hidden(&bodies, at, centre, target.0);
        let seen_way = eye.rotation().inverse() * globe.turned(way);
        let spot =
            on_screen(camera, eye, seen_way, size).filter(|(_, on)| steered || (*on && in_sight));
        let Some((spot, _)) = spot else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        let spot = apart(spot, &taken, size);
        taken.push(spot);
        seen.set_if_neq(Visibility::Inherited);
        let (left, top) = (Val::Px(spot.x.round()), Val::Px(spot.y.round()));
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
        if write
            && let Some(label) = children.iter().find(|c| labels.contains(*c))
            && let Ok((mut text, mut ink)) = labels.get_mut(label)
        {
            let said = format!("{name}\n{}\n{}", far(away), closes(reading.closing));
            if text.0 != said {
                text.0 = said;
            }
            let wanted = match set == Some(target.0) {
                true => SET,
                false => INK,
            };
            ink.set_if_neq(TextColor(wanted));
            for child in children {
                if let Ok(mut edge) = diamonds.get_mut(*child) {
                    edge.set_if_neq(BorderColor::all(wanted));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_keys_are_hinted_at_the_helm_alone() {
        for (screen, helm, seen) in [
            (Screen::Title, true, Visibility::Hidden),
            (Screen::Playing, false, Visibility::Hidden),
            (Screen::Playing, true, Visibility::Inherited),
        ] {
            let mut app = App::new();
            app.insert_resource(Space {
                at: Some(DVec3::ZERO),
                ball: None,
            })
            .insert_resource(Bodies(Vec::new()))
            .insert_resource(State::new(screen))
            .add_systems(Update, hint);
            let player = app.world_mut().spawn(Player).id();
            if helm {
                let aboard = Aboard::of(player);
                app.world_mut().entity_mut(player).insert(aboard);
            }
            let line = app.world_mut().spawn((Hint, Visibility::Hidden)).id();
            app.update();
            assert_eq!(*app.world().get::<Visibility>(line).unwrap(), seen);
        }
    }

    #[test]
    fn distances_read_at_a_glance() {
        assert_eq!(far(850.0), "850 M");
        assert_eq!(far(25_400.0), "25.4 KM");
        assert_eq!(far(400_000_000.0), "400,000 KM");
        assert_eq!(closes(3200.0), "\u{25BC} 3.2 KM/S");
        assert_eq!(closes(-40.0), "\u{25B2} 40 M/S");
    }

    /// Ochre behind home, seen from over home's far side, is left to the
    /// map; from over its near side it is in sight.
    #[test]
    fn a_place_behind_a_planet_is_hidden() {
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let ochre = bodies.0[1].centre;
        let home = &bodies.0[0];
        let toward = (ochre - home.centre).normalize();
        let near_side = home.centre + toward * (home.radius + 30_000.0);
        let far_side = home.centre - toward * (home.radius + 30_000.0);
        assert!(!hidden(&bodies, near_side, ochre, Bearing::Body(1)));
        assert!(hidden(&bodies, far_side, ochre, Bearing::Body(1)));
        assert!(!hidden(&bodies, far_side, home.centre, Bearing::Body(0)));
    }

    #[test]
    fn marks_in_one_spot_are_set_apart() {
        let size = Vec2::new(1920.0, 1080.0);
        let low = Vec2::new(960.0, 870.0);
        let second = apart(low, &[low], size);
        assert!(second.y < low.y - TALL + 1.0, "{second}");
        let third = apart(low, &[low, second], size);
        assert!(third.y < second.y, "{third}");
        let high = Vec2::new(960.0, 48.0);
        assert!(apart(high, &[high], size).y > high.y);
    }
}
