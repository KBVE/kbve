//! The vitals in one corner, the hour and place in the other. Nodes are
//! written only on change: each write is a layout.

use bevy::prelude::*;
use kbve_i18n::I18n;

use crate::actors::camera::{Eye, Followed};
use crate::actors::people::Player;
use crate::actors::vitals::{Pool, Vitals};
use crate::craft::ship::{Aboard, Ship};
use crate::ui::language::keys::hud as said;
use crate::ui::settings::Settings;
use crate::ui::{self, FAINT, INK, LIVE, Said, WARN};
use crate::world::planet::Globe;
use crate::world::sky::Day;
use crate::world::space::{Bearing, Bodies};

const EDGE: f32 = 16.0;
/// A visor panel's size laid out, and how far in from its corner its plate
/// stands, room for the plate's rim.
const VITALS_LAID: Vec2 = Vec2::new(320.0, 136.0);
const PLACE_LAID: Vec2 = Vec2::new(380.0, 180.0);
const INSET: f32 = 4.0;
const WIDE: f32 = 264.0;
/// How thick the first row's bar is and the others', and its notches.
const THICK: f32 = 9.0;
const THIN: f32 = 4.0;
const NOTCHES: usize = 10;
const CLOCK: f32 = 34.0;
const TEXT: f32 = 14.0;
/// Seconds between readings of the frame's time: every frame, it flickered
/// too fast to read.
const READ_EVERY: f32 = 0.15;
/// How fast a bar's shown number closes on the pool, of the gap per second.
const ROLLS: f32 = 8.0;
/// Points a second a bar's number moves at least, so a small gap ends.
const ROLLS_AT_LEAST: f32 = 6.0;
/// Seconds what was lost stays marked on its bar, and of the bar a second it
/// then goes.
const MARKED: f32 = 0.45;
const FADES: f32 = 0.6;
/// The share of the first row under which it warns.
const LOW: f32 = 0.25;

const RIM: Color = Color::srgba(0.66, 0.9, 1.0, 0.22);
const TRACK: Color = Color::srgba(0.66, 0.9, 1.0, 0.14);
const NOTCH: Color = Color::srgba(0.01, 0.02, 0.03, 0.9);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        // After `Startup` has spawned the eye.
        app.add_systems(PostStartup, spawn)
            .add_systems(Update, (bars, clock, spot, readings, frame, place));
    }
}

/// A plate of the HUD, which a story scene puts away while it plays.
#[derive(Component)]
pub struct Hud;

/// Parts of the nth row: its bar's fill, what was just lost of it, its
/// name, its number and what that is out of.
#[derive(Component)]
struct Fill(usize);

#[derive(Component)]
struct Lost(usize);

#[derive(Component)]
struct Name(usize);

#[derive(Component)]
struct Figure(usize);

#[derive(Component)]
struct Most(usize);

/// A row, put away when it reads nothing.
#[derive(Component)]
struct Line(usize);

/// The plate the hour is on.
#[derive(Component)]
struct Hour;

#[derive(Component)]
struct Clock;

#[derive(Component)]
struct Spot;

#[derive(Component)]
struct Place;

#[derive(Component)]
struct Frame;

fn plate(node: Node) -> impl Bundle {
    (
        Hud,
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(Val::Px(18.0), Val::Px(10.0)),
            row_gap: Val::Px(8.0),
            flex_direction: FlexDirection::Column,
            ..node
        },
    )
}

/// A part of a bar, from its start and as high as it is.
fn length(colour: Color) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            width: Val::Percent(0.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(colour),
    )
}

/// The nth row under `root`: its name and number over its bar, the first
/// the largest.
fn row(commands: &mut Commands, root: Entity, n: usize) {
    let first = n == 0;
    let line = commands
        .spawn((
            Line(n),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                row_gap: Val::Px(if first { 2.0 } else { 3.0 }),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    if first {
        commands.entity(line).insert(Node {
            flex_direction: FlexDirection::Column,
            width: Val::Px(WIDE),
            row_gap: Val::Px(2.0),
            ..default()
        });
    }
    let (name, figure) = if first { (16.0, 30.0) } else { (13.0, 14.0) };
    let head = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Baseline,
                ..default()
            },
            ChildOf(line),
        ))
        .id();
    commands.spawn((Name(n), ui::over("", name, FAINT), ChildOf(head)));
    let numbers = commands
        .spawn((
            Node {
                align_items: AlignItems::Baseline,
                column_gap: Val::Px(5.0),
                ..default()
            },
            ChildOf(head),
        ))
        .id();
    commands.spawn((Figure(n), ui::over("", figure, INK), ChildOf(numbers)));
    if first {
        commands.spawn((Most(n), ui::over("", TEXT, FAINT), ChildOf(numbers)));
    }
    let track = commands
        .spawn((
            Node {
                height: Val::Px(if first { THICK } else { THIN }),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(TRACK),
            ChildOf(line),
        ))
        .id();
    commands.spawn((Lost(n), length(WARN), ChildOf(track)));
    commands.spawn((Fill(n), length(INK), ChildOf(track)));
    if first {
        for notch in 1..NOTCHES {
            commands.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(100.0 * notch as f32 / NOTCHES as f32),
                    width: Val::Px(2.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(NOTCH),
                ChildOf(track),
            ));
        }
    }
}

fn spawn(
    mut commands: Commands,
    eye: Query<Entity, With<Eye>>,
    mut panels: crate::ui::visor::Panels,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let mut on = |corner, laid, node: Node| {
        let inset = Vec2::splat(EDGE - INSET);
        let slot = panels.panel(&mut commands, corner, laid, inset);
        let room = Val::Px(if slot.is_some() { INSET } else { EDGE });
        let mut node = Node { top: room, ..node };
        match corner {
            crate::ui::visor::Corner::TopLeft => node.left = room,
            _ => node.right = room,
        }
        let mut piece = commands.spawn(plate(node));
        match slot {
            Some(slot) => piece.insert(ChildOf(slot)),
            // A shot draws the eye into an image; the window's default has no HUD.
            None => piece.insert(UiTargetCamera(eye)),
        };
        piece.id()
    };
    let vitals = on(
        crate::ui::visor::Corner::TopLeft,
        VITALS_LAID,
        Node::default(),
    );
    let place = on(
        crate::ui::visor::Corner::TopRight,
        PLACE_LAID,
        Node {
            align_items: AlignItems::End,
            ..default()
        },
    );
    row(&mut commands, vitals, 0);
    let under = commands
        .spawn((
            Node {
                width: Val::Px(WIDE),
                column_gap: Val::Px(16.0),
                ..default()
            },
            ChildOf(vitals),
        ))
        .id();
    for n in 1..3 {
        row(&mut commands, under, n);
    }
    commands.entity(place).insert(Hour).with_children(|plate| {
        plate
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                ..default()
            })
            .with_children(|head| {
                head.spawn((Clock, ui::over("", CLOCK, INK)));
                head.spawn((Spot, ui::over("", TEXT, LIVE)));
            });
        let right = TextLayout::justify(Justify::Right);
        plate.spawn((Frame, ui::over("", TEXT, FAINT)));
        plate.spawn((Place, ui::over("", TEXT, FAINT), right));
    });
    for plate in [vitals, place] {
        ui::frame_at(&mut commands, plate, ui::Framed::new(ui::PLATE, RIM), 1.0);
    }
}

fn say(text: &mut Mut<Text>, words: String) {
    if text.0 != words {
        text.0 = words;
    }
}

/// What a row of the plate reads: its name, how full and of how much, and
/// its colour; none for a row not shown.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Row {
    name: &'static str,
    now: f32,
    most: f32,
    colour: Color,
}

const MANA: Color = Color::srgb(0.45, 0.66, 1.0);
const STAMINA: Color = Color::srgb(0.5, 0.92, 0.72);

/// The rows: the ship's hull and shield while one is flown (no shield row
/// unless one is fitted), the player's health, mana and stamina otherwise.
fn rows(vitals: Option<&Vitals>, ship: Option<&Ship>) -> [Option<Row>; 3] {
    let row = |name, pool: Pool, colour| {
        Some(Row {
            name,
            now: pool.now,
            most: pool.most,
            colour,
        })
    };
    match (ship, vitals) {
        (Some(ship), _) => [
            row(said::HULL, ship.hull, INK),
            (ship.shield.most > 0.0)
                .then(|| row(said::SHIELD, ship.shield, LIVE))
                .flatten(),
            None,
        ],
        (None, Some(vitals)) => [
            row(said::HEALTH, vitals.health, INK),
            row(said::MANA, vitals.mana, MANA),
            row(said::STAMINA, vitals.stamina, STAMINA),
        ],
        (None, None) => [None; 3],
    }
}

fn share(of: f32, most: f32) -> f32 {
    match most > 0.0 {
        true => (of / most).clamp(0.0, 1.0),
        false => 0.0,
    }
}

/// A row's bar and number's colours: warning when the first is low, and the
/// others faint while they are full.
fn colours(n: usize, row: &Row) -> (Color, Color) {
    let full = share(row.now, row.most);
    match n {
        0 if full < LOW => (WARN, WARN),
        0 => (row.colour, INK),
        _ if full >= 1.0 => (row.colour.with_alpha(0.5), FAINT),
        _ => (row.colour, INK),
    }
}

/// The rows as last drawn: their numbers as they roll, and the share of each
/// that was just lost, with how long it has been marked.
#[derive(Default)]
struct Drawn {
    rows: [Option<Row>; 3],
    rolled: [f32; 3],
    lost: [f32; 3],
    marked: [f32; 3],
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn bars(
    time: Res<Time<Real>>,
    player: Query<&Vitals, With<Player>>,
    pilots: Query<&Aboard>,
    ships: Query<&Ship>,
    mut lines: Query<(&Line, &mut Node), (Without<Fill>, Without<Lost>)>,
    mut fills: Query<(&Fill, &mut Node, &mut BackgroundColor), (Without<Line>, Without<Lost>)>,
    mut lost: Query<(&Lost, &mut Node), (Without<Line>, Without<Fill>)>,
    mut names: Query<(Entity, &Name, Option<&mut Said>)>,
    mut figures: Query<(&Figure, &mut Text, &mut TextColor), Without<Most>>,
    mut mosts: Query<(&Most, &mut Text), Without<Figure>>,
    mut commands: Commands,
    mut drawn: Local<Option<Drawn>>,
) {
    let ship = pilots
        .iter()
        .find_map(|aboard| ships.get(aboard.ship()).ok());
    let rows = rows(player.iter().next(), ship);
    let dt = time.delta_secs().min(0.1);
    let was = drawn.take();
    let mut next = Drawn { rows, ..default() };
    for n in 0..3 {
        let Some(row) = rows[n] else {
            continue;
        };
        let now = share(row.now, row.most);
        let same = was
            .as_ref()
            .filter(|was| was.rows[n].is_some_and(|before| before.name == row.name));
        (next.rolled[n], next.lost[n], next.marked[n]) = match (same, &was) {
            (Some(was), _) => {
                let rolled = roll(was.rolled[n], row.now, dt);
                let (lost, marked) = marks(was.lost[n], was.marked[n], now, dt);
                (rolled, lost, marked)
            }
            // A row that changed what it reads counts up from nought.
            (None, Some(_)) => (0.0, now, MARKED),
            (None, None) => (row.now, now, MARKED),
        };
        if ui::still() {
            next.rolled[n] = row.now;
        }
    }
    let idle = was.as_ref().is_some_and(|was| {
        was.rows == next.rows && was.rolled == next.rolled && was.lost == next.lost
    });
    let rolled = next.rolled;
    let gone = next.lost;
    *drawn = Some(next);
    if idle {
        return;
    }
    for (Line(n), mut node) in &mut lines {
        let display = match rows[*n] {
            Some(_) => Display::Flex,
            None => Display::None,
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (Fill(n), mut node, mut colour) in &mut fills {
        let Some(row) = rows[*n] else {
            continue;
        };
        let width = Val::Percent(share(rolled[*n].min(row.now), row.most) * 100.0);
        if node.width != width {
            node.width = width;
        }
        colour.set_if_neq(BackgroundColor(colours(*n, &row).0));
    }
    for (Lost(n), mut node) in &mut lost {
        // What a run or a spell costs is spent, not lost.
        let width = Val::Percent(match (n, ship) {
            (0, _) | (_, Some(_)) => gone[*n] * 100.0,
            _ => 0.0,
        });
        if node.width != width {
            node.width = width;
        }
    }
    for (entity, Name(n), name) in &mut names {
        let Some(row) = rows[*n] else {
            continue;
        };
        let says = Said::key(row.name);
        match name {
            Some(mut name) => {
                name.set_if_neq(says);
            }
            None => {
                commands.entity(entity).insert(says);
            }
        }
    }
    for (Figure(n), mut text, mut colour) in &mut figures {
        if let Some(row) = rows[*n] {
            say(&mut text, format!("{:.0}", rolled[*n]));
            colour.set_if_neq(TextColor(colours(*n, &row).1));
        }
    }
    for (Most(n), mut text) in &mut mosts {
        if let Some(row) = rows[*n] {
            say(&mut text, format!("/ {:.0}", row.most));
        }
    }
}

/// The share of a bar up to which what was lost is marked, `now` being what
/// is left, and how long it still stays: held a moment, then drawn down.
fn marks(lost: f32, marked: f32, now: f32, dt: f32) -> (f32, f32) {
    match (lost <= now, marked > 0.0) {
        (true, _) => (now, MARKED),
        (false, true) => (lost, marked - dt),
        (false, false) => ((lost - FADES * dt).max(now), 0.0),
    }
}

/// `shown` a step of `dt` seconds toward `to`: quick across a big gap, never
/// slower than [`ROLLS_AT_LEAST`], and landing on it.
fn roll(shown: f32, to: f32, dt: f32) -> f32 {
    let gap = to - shown;
    let step = (gap.abs() * (1.0 - (-ROLLS * dt).exp())).max(ROLLS_AT_LEAST * dt);
    match step >= gap.abs() {
        true => to,
        false => shown + step * gap.signum(),
    }
}

/// The minute of the day an hour falls in.
fn minute_of(hour: f32) -> u32 {
    (hour.rem_euclid(24.0) * 60.0) as u32 % (24 * 60)
}

fn time_of(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn clock(day: Res<Day>, mut text: Query<&mut Text, With<Clock>>, mut shown: Local<Option<u32>>) {
    let minute = minute_of(day.hour);
    if *shown == Some(minute) {
        return;
    }
    for mut text in &mut text {
        say(&mut text, time_of(minute));
        *shown = Some(minute);
    }
}

/// The planet under the player and how far round it they are, to a few
/// hundred metres.
fn spot(
    at: Query<&Transform, With<Followed>>,
    globe: Res<Globe>,
    bodies: Option<Res<Bodies>>,
    words: Option<Res<I18n>>,
    mut text: Query<&mut Text, With<Spot>>,
    mut shown: Local<Option<(usize, IVec2)>>,
) {
    let (Ok(at), Some(bodies), Some(words)) = (at.single(), bodies, words) else {
        return;
    };
    let (north, east) = globe.spot(at.translation);
    let steps = (Vec2::new(north as f32, east as f32) * 100.0)
        .round()
        .as_ivec2();
    if *shown == Some((globe.body, steps)) && !words.is_changed() {
        return;
    }
    *shown = Some((globe.body, steps));
    let name = crate::ui::space_hud::named(Bearing::Body(globe.body), &bodies);
    let at = spot_of(steps.as_vec2() / 100.0, &words);
    for mut text in &mut text {
        say(&mut text, format!("{name}   {at}"));
    }
}

fn spot_of(at: Vec2, words: &I18n) -> String {
    let north = if at.x < 0.0 {
        said::point::S
    } else {
        said::point::N
    };
    let east = if at.y < 0.0 {
        said::point::W
    } else {
        said::point::E
    };
    format!(
        "{:.2}\u{b0}{} {:.2}\u{b0}{}",
        at.x.abs(),
        words.get(north),
        at.y.abs(),
        words.get(east)
    )
}

fn asked(set: Option<&Settings>) -> bool {
    set.is_some_and(|set| set.readings)
}

/// The frame's time and the place are put away unless asked for, and the
/// whole plate while the bag is open under it.
#[allow(clippy::type_complexity)]
fn readings(
    set: Option<Res<Settings>>,
    bag: Option<Res<crate::ui::inventory::Open>>,
    mut plate: Query<&mut Node, With<Hour>>,
    mut lines: Query<&mut Node, (Or<(With<Frame>, With<Place>)>, Without<Hour>)>,
) {
    let shown = |on: bool| match on {
        true => Display::Flex,
        false => Display::None,
    };
    let asked = shown(asked(set.as_deref()));
    let open = shown(!bag.is_some_and(|bag| bag.0));
    let lines = lines.iter_mut().map(|node| (node, asked));
    for (mut node, display) in lines.chain(plate.iter_mut().map(|node| (node, open))) {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Read every [`READ_EVERY`] too: each new reading draws the visor's atlas
/// again, and walking changes the tenths every frame.
fn place(
    time: Res<Time<Real>>,
    set: Option<Res<Settings>>,
    at: Query<&Transform, With<Followed>>,
    (globe, space): (Res<Globe>, Option<Res<crate::world::space::Space>>),
    mut text: Query<&mut Text, With<Place>>,
    mut shown: Local<Option<(IVec3, String)>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if !asked(set.as_deref()) || shown.is_some() && *since < READ_EVERY {
        return;
    }
    let Ok(at) = at.single() else {
        return;
    };
    // Metres from home on its plane, however far the world's origin has
    // moved with the eye.
    let home = globe.to_home(at.translation);
    let tenths = (home * 10.0).round().as_i64vec3().as_ivec3();
    // Out of the air, the ground passing under the ship.
    let under = space
        .and_then(|space| space.at)
        .map(|out| globe.grounded(out) - globe.centre);
    let about = whereabouts(&globe, at.translation, under);
    if shown
        .as_ref()
        .is_some_and(|(was, said)| *was == tenths && *said == about)
    {
        return;
    }
    *since = 0.0;
    let shown_at = tenths.as_dvec3() / 10.0;
    for mut text in &mut text {
        say(
            &mut text,
            format!(
                "x {:.1}  y {:.1}  z {:.1}\n{about}",
                shown_at.x, shown_at.y, shown_at.z,
            ),
        );
        *shown = Some((tenths, about.clone()));
    }
}

fn whereabouts(globe: &Globe, at: Vec3, under: Option<bevy::math::DVec3>) -> String {
    let (north, east, cell) = match under {
        Some(way) => {
            let (lat, long) = hexglobe::lat_long(way.to_array());
            let cell = globe.planet.cell_at(way.normalize().to_array());
            (lat.to_degrees(), long.to_degrees(), cell)
        }
        None => {
            let (north, east) = globe.spot(at);
            (north, east, globe.cell(at))
        }
    };
    format!(
        "{:.4} {}  {:.4} {}  cell {}",
        north.abs(),
        if north < 0.0 { 'S' } else { 'N' },
        east.abs(),
        if east < 0.0 { 'W' } else { 'E' },
        cell.0
    )
}

/// The frame's time in milliseconds, averaged over the frames since the last
/// reading, and read every [`READ_EVERY`].
fn frame(
    time: Res<Time<Real>>,
    set: Option<Res<Settings>>,
    mut text: Query<&mut Text, With<Frame>>,
    mut since: Local<(f32, u32)>,
) {
    let (seconds, frames) = &mut *since;
    *seconds += time.delta_secs();
    *frames += 1;
    if *seconds < READ_EVERY {
        return;
    }
    let reading = milliseconds(*seconds, *frames);
    *since = (0.0, 0);
    if !asked(set.as_deref()) {
        return;
    }
    for mut text in &mut text {
        say(&mut text, reading.clone());
    }
}

fn milliseconds(seconds: f32, frames: u32) -> String {
    let ms = seconds * 1000.0 / frames.max(1) as f32;
    format!("{ms:.1} ms  {:.0} fps", 1000.0 / ms.max(0.001))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_reads_as_its_average_in_milliseconds() {
        assert_eq!(milliseconds(0.25, 15), "16.7 ms  60 fps");
        assert_eq!(milliseconds(0.25, 30), "8.3 ms  120 fps");
        assert_eq!(milliseconds(0.0, 0), "0.0 ms  1000000 fps");
    }

    #[test]
    fn the_clock_reads_to_the_minute_and_wraps() {
        let read = |hour: f32| time_of(minute_of(hour));
        assert_eq!(read(0.0), "00:00");
        assert_eq!(read(10.5), "10:30");
        assert_eq!(read(23.999), "23:59");
        assert_eq!(read(24.0), "00:00");
        assert_eq!(read(-0.5), "23:30");
    }

    #[test]
    fn a_number_rolls_to_its_pool_and_lands_on_it() {
        let mut shown = 100.0;
        let mut seen = vec![];
        for _ in 0..30 {
            shown = roll(shown, 40.0, 1.0 / 60.0);
            seen.push(shown);
        }
        assert!(seen.windows(2).all(|w| w[1] <= w[0]), "only counts down");
        assert!(seen[0] > 90.0, "does not jump");
        for _ in 0..60 {
            shown = roll(shown, 40.0, 1.0 / 60.0);
        }
        assert_eq!(shown, 40.0);
        assert_eq!(roll(39.95, 40.0, 1.0 / 60.0), 40.0);
        assert!(roll(10.0, 50.0, 1.0 / 60.0) > 10.0);
    }

    #[test]
    fn what_is_lost_stays_marked_a_moment_and_then_is_drawn_down() {
        let (mut lost, mut marked) = marks(1.0, 0.0, 1.0, 0.1);
        assert_eq!((lost, marked), (1.0, MARKED));
        (lost, marked) = marks(lost, marked, 0.4, 0.1);
        assert_eq!(lost, 1.0, "held");
        for _ in 0..40 {
            (lost, marked) = marks(lost, marked, 0.4, 0.1);
        }
        assert_eq!(lost, 0.4);
        assert_eq!(marks(lost, marked, 0.9, 0.1), (0.9, MARKED), "healed");
    }

    #[test]
    fn a_place_reads_by_its_compass_points() {
        let words = crate::ui::language::words("en");
        assert_eq!(
            spot_of(Vec2::new(-12.5, 40.0), &words),
            "12.50\u{b0}S 40.00\u{b0}E"
        );
    }
}
