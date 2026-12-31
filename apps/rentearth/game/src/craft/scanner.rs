//! The ship's scanner, at the console by the lower deck's bench. A click on
//! it opens its window: a world picked there is read while the ship flies
//! itself and the crew is about the ship, its weather first, then, as it
//! nears, the ground it will come down on (`scanner_rules`). What is found is
//! kept with the game, and marked on the ground on arrival.

use bevy::input::InputSystems;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kbve_i18n::I18n;
use kbve_proto::kbve::common::v1::Vec3D;
use kbve_proto::kbve::map::v1::{ScanKept, ScansKept, SiteKept, SiteKind};

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press, Usable};
use crate::base::{Offload, Phase};
use crate::craft::aboard::{Fixture, Ships};
use crate::craft::scanner_rules::{Next, Reading, Site, Sky, forecast, next, survey};
use crate::craft::starship::Starship;
use crate::items::cooking::Galley;
use crate::places::scene::pieces::Placed;
use crate::ui;
use crate::ui::language::keys::scanner as words;
use crate::world::clouds::Held;
use crate::world::planet::Globe;
use crate::world::space::{Bodies, Body, Space};

/// The kit's console it is read at: those of it no mount draws.
const CONSOLE: &str = "ship_computer__sm_computer_03";
/// The mount whose part it reads by.
const HELM: &str = "helm";
/// Metres off the console it may be clicked, and the window stays up within.
const REACH: f32 = 3.0;
const KEPT_AS: &str = "scans";
/// Seconds between the window's readings of how far off things are.
const FRESHENS: f32 = 2.0;
/// Metres off a place it is marked from out of the air, on its world, and no
/// nearer than.
const MARKED_OUT: f64 = 3_000_000.0;
const MARKED: f64 = 60_000.0;
const REACHED: f64 = 60.0;
const MARKS: usize = 3;
const MARK_WIDE: f32 = 180.0;
const MARK_INK: Color = Color::srgb(0.55, 0.9, 1.0);

pub struct ScannerPlugin;

impl Plugin for ScannerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Scanner::found())
            .init_resource::<Screen>()
            .add_message::<Ask>()
            .add_systems(PostStartup, marks)
            .add_systems(
                PreUpdate,
                handle
                    .after(InputSystems)
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(
                Update,
                (fitted, open, asked, work, draw, fill, mark)
                    .chain()
                    .in_set(Phase::React),
            );
    }
}

/// On the console it is read at.
#[derive(Component)]
struct Console;

/// What the scanner has read, and what it is on.
#[derive(Resource, Default)]
pub struct Scanner {
    kept: ScansKept,
    job: Option<Job>,
}

/// A world being read: the seconds of this reading, and the ground surveyed.
#[derive(Default)]
struct Job {
    body: usize,
    t: f32,
    survey: Offload<Survey>,
    found: Option<Survey>,
}

type Survey = (DVec3, Vec<Site>);

impl Scanner {
    fn found() -> Self {
        #[cfg(not(test))]
        let kept = crate::base::save::read(KEPT_AS, None).unwrap_or_default();
        #[cfg(test)]
        let kept = ScansKept::default();
        Self { kept, job: None }
    }

    /// What has been read of a world.
    pub fn of(&self, body: &Body) -> Option<&ScanKept> {
        (self.kept.scans.iter()).find(|scan| scan.over.eq_ignore_ascii_case(body.key))
    }

    fn readings(&self, body: &Body) -> u32 {
        self.of(body).map_or(0, |scan| scan.readings)
    }

    fn of_mut(&mut self, body: &Body) -> &mut ScanKept {
        let at = (self.kept.scans.iter())
            .position(|scan| scan.over.eq_ignore_ascii_case(body.key))
            .unwrap_or_else(|| {
                self.kept.scans.push(ScanKept {
                    over: body.key.to_owned(),
                    ..default()
                });
                self.kept.scans.len() - 1
            });
        &mut self.kept.scans[at]
    }

    fn forget(&mut self, body: &Body) {
        self.kept
            .scans
            .retain(|scan| !scan.over.eq_ignore_ascii_case(body.key));
    }

    fn write(&self) {
        if cfg!(test) || crate::base::save::folder().is_none() {
            return;
        }
        let kept = self.kept.clone();
        bevy::tasks::IoTaskPool::get()
            .spawn(async move { crate::base::save::write(KEPT_AS, &kept) })
            .detach();
    }
}

/// Asked of the window: a world scanned, or the scanner let go.
#[derive(Message, Clone, Copy, Debug)]
enum Ask {
    Scan(usize),
    Stop,
}

/// The window: the console it is up for.
#[derive(Resource, Default)]
pub(crate) struct Screen {
    at: Option<Entity>,
    stale: bool,
    since: f32,
}

impl Screen {
    pub(crate) fn up(&self) -> bool {
        self.at.is_some()
    }
}

fn vec(way: DVec3) -> Vec3D {
    Vec3D {
        x: way.x,
        y: way.y,
        z: way.z,
    }
}

/// The way out from a world's middle to where a ship at `at` comes down on
/// it: home by the city, another where the ship is over it.
fn comes_down(n: usize, body: &Body, at: DVec3) -> DVec3 {
    match n {
        0 => Globe::home().out(Vec3::ZERO).normalize(),
        _ => (at - body.centre).normalize_or(DVec3::Y),
    }
}

fn called<'a>(n: usize, body: &'a Body, menu: &'a I18n) -> &'a str {
    match n {
        0 => menu.get(words::HOME),
        _ => body.name,
    }
}

fn reading_called(reading: Reading, menu: &I18n) -> &str {
    menu.get(match reading {
        Reading::Weather => words::what::WEATHER,
        Reading::Ground => words::what::GROUND,
        Reading::Heights => words::what::HEIGHTS,
    })
}

fn sky_called(sky: Sky, menu: &I18n) -> &str {
    menu.get(match sky {
        Sky::Fair => words::weather::FAIR,
        Sky::Broken => words::weather::BROKEN,
        Sky::Overcast => words::weather::OVERCAST,
        Sky::Rain => words::weather::RAIN,
        Sky::Storm => words::weather::STORM,
        Sky::Calm => words::weather::CALM,
        Sky::Haze => words::weather::HAZE,
        Sky::DustStorm => words::weather::DUST_STORM,
    })
}

fn site_called(kind: SiteKind, menu: &I18n) -> &str {
    menu.get(match kind {
        SiteKind::Summit => words::site::SUMMIT,
        SiteKind::Hollow => words::site::HOLLOW,
        _ => words::site::LANDING,
    })
}

/// The weather over a world, and what it turns to.
fn weather_said(held: Held, t: f32, body: &Body, menu: &I18n) -> String {
    let dry = body.land.rain <= 0.0;
    let (now, turns) = forecast(|on| held.weather_on(t + on, dry));
    let now = sky_called(now, menu);
    match turns {
        None => menu.fmt(words::STEADY, &[("now", &now)]),
        Some((then, secs)) => menu.fmt(
            words::TURNING,
            &[
                ("now", &now),
                ("next", &sky_called(then, menu)),
                ("minutes", &((secs / 60.0).ceil() as u32)),
            ],
        ),
    }
}

/// Which kinds of place a reading finds.
fn finds(reading: Reading) -> &'static [SiteKind] {
    match reading {
        Reading::Weather => &[],
        Reading::Ground => &[SiteKind::Landing],
        Reading::Heights => &[SiteKind::Summit, SiteKind::Hollow],
    }
}

/// The places a reading found of a world, as said.
fn sites_said(scan: &ScanKept, reading: Reading, menu: &I18n) -> String {
    let sites: Vec<&str> = (scan.sites.iter())
        .filter_map(|site| SiteKind::try_from(site.kind).ok())
        .filter(|kind| finds(reading).contains(kind))
        .map(|kind| site_called(kind, menu))
        .collect();
    match sites.is_empty() {
        true => menu.get(words::SITES_NONE).to_owned(),
        false => menu.fmt(words::MARKED, &[("sites", &sites.join(", "))]),
    }
}

/// Metres as a figure to read at a glance.
pub(crate) fn far(metres: f64) -> String {
    match metres / 1000.0 {
        km if km < 1.0 => format!("{:.0} m", (metres / 10.0).round().max(0.0) * 10.0),
        km if km < 100.0 => format!("{km:.1} km"),
        km if km < 1_000.0 => format!("{km:.0} km"),
        km => format!("{:.0},{:03.0} km", (km / 1000.0).floor(), km % 1000.0),
    }
}

/// Once the ship's parts have their pieces, its console left over is the
/// scanner's.
fn fitted(
    mut commands: Commands,
    menu: Res<I18n>,
    claimed: Query<(), With<Fixture>>,
    consoles: Query<(), With<Console>>,
    starship: Query<Entity, With<Starship>>,
    placed: Query<(Entity, &Placed), Without<Fixture>>,
    parents: Query<&ChildOf>,
) {
    if claimed.is_empty() || !consoles.is_empty() {
        return;
    }
    let Ok(ship) = starship.single() else {
        return;
    };
    for (piece, placed) in &placed {
        if placed.piece.contains(CONSOLE) && parents.iter_ancestors(piece).any(|up| up == ship) {
            commands
                .entity(piece)
                .insert((Console, Usable(menu.get(words::CONSOLE).to_owned())));
        }
    }
}

fn open(
    press: Res<Press>,
    pointed: Res<Pointed>,
    mut screen: ResMut<Screen>,
    consoles: Query<&GlobalTransform, With<Console>>,
    player: Query<&GlobalTransform, With<Player>>,
) {
    let (Some(piece), Ok(at)) = (pointed.clicked(&press), player.single()) else {
        return;
    };
    let near = consoles
        .get(piece)
        .is_ok_and(|there| there.translation().distance(at.translation()) <= REACH);
    if near {
        screen.at = Some(piece);
        screen.stale = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn asked(
    mut asks: MessageReader<Ask>,
    menu: Res<I18n>,
    mut scanner: ResMut<Scanner>,
    mut screen: ResMut<Screen>,
    mut galley: ResMut<Galley>,
    ships: Res<Ships>,
    space: Res<Space>,
    bodies: Option<Res<Bodies>>,
) {
    for ask in asks.read() {
        screen.stale = true;
        let n = match *ask {
            Ask::Stop => {
                scanner.job = None;
                galley.say(menu.get(words::STOPPED), false);
                continue;
            }
            Ask::Scan(n) => n,
        };
        let Some(body) = bodies.as_ref().and_then(|bodies| bodies.0.get(n)) else {
            continue;
        };
        if let Err(why) = ships.serves(HELM) {
            galley.say(why, true);
            continue;
        }
        let Some(at) = space.at else {
            galley.say(menu.get(words::LOW), true);
            continue;
        };
        if next(
            scanner.readings(body),
            at.distance(body.centre) - body.radius,
        ) == Next::Whole
        {
            scanner.forget(body);
            scanner.write();
        }
        scanner.job = Some(Job {
            body: n,
            ..default()
        });
        galley.say(
            menu.fmt(words::BEGUN, &[("place", &called(n, body, &menu))]),
            false,
        );
    }
}

/// The scan goes on while the ship is out of the air and has the power for
/// it, whatever the crew are about; each reading taken is said and kept.
#[allow(clippy::too_many_arguments)]
fn work(
    time: Res<Time>,
    menu: Res<I18n>,
    mut scanner: ResMut<Scanner>,
    mut screen: ResMut<Screen>,
    mut galley: ResMut<Galley>,
    ships: Res<Ships>,
    space: Res<Space>,
    bodies: Option<Res<Bodies>>,
    held: Res<Held>,
) {
    let Some(mut job) = scanner.bypass_change_detection().job.take() else {
        return;
    };
    let Some(body) = bodies.as_ref().and_then(|bodies| bodies.0.get(job.body)) else {
        return;
    };
    let refused = match (ships.serves(HELM), space.at) {
        (Err(why), _) => Err(why),
        (Ok(()), None) => Err(menu.get(words::LOW).to_owned()),
        (Ok(()), Some(at)) => Ok(at),
    };
    let at = match refused {
        Ok(at) => at,
        Err(why) => {
            galley.say(why, true);
            screen.stale = true;
            return;
        }
    };
    let away = at.distance(body.centre) - body.radius;
    let place = called(job.body, body, &menu);
    let (reading, secs) = match next(scanner.readings(body), away) {
        Next::Read(reading, secs) => (reading, secs),
        Next::Wait(..) => {
            job.t = 0.0;
            scanner.bypass_change_detection().job = Some(job);
            return;
        }
        Next::Whole => {
            galley.say(menu.fmt(words::WHOLE, &[("place", &place)]), false);
            screen.stale = true;
            return;
        }
    };
    job.t += time.delta_secs();
    let finds = finds(reading);
    if !finds.is_empty() && job.found.is_none() {
        if let Some(found) = job.survey.done() {
            job.found = Some(found);
        } else if !job.survey.busy() {
            let (land, radius) = (body.land, body.radius);
            let way = comes_down(job.body, body, at);
            job.survey.start(move || (way, survey(&land, radius, way)));
        }
    }
    if job.t < secs || (!finds.is_empty() && job.found.is_none()) {
        scanner.bypass_change_detection().job = Some(job);
        return;
    }
    job.t = 0.0;
    let scan = scanner.of_mut(body);
    scan.readings += 1;
    if let Some((way, sites)) = &job.found {
        scan.way = Some(vec(*way));
        let sites = sites.iter().filter(|site| finds.contains(&site.kind));
        scan.sites.extend(sites.map(|site| SiteKept {
            kind: site.kind as i32,
            way: Some(vec(site.way)),
            up: f64::from(site.up),
        }));
    }
    let said = match reading {
        Reading::Weather => weather_said(*held, time.elapsed_secs(), body, &menu),
        _ => sites_said(scan, reading, &menu),
    };
    let words = menu.fmt(words::TAKEN, &[("place", &place), ("said", &said)]);
    info!("scanner: {words}");
    galley.say(words, false);
    scanner.job = Some(job);
    scanner.write();
    screen.stale = true;
}

/// The window's parts, in the screen kit's pixels.
struct Layout {
    panel: Rect,
    rows: Vec<Rect>,
    progress: Rect,
    said: Vec2,
}

const WIDE: f32 = 520.0;
const ROW: f32 = 104.0;
const BUTTON: Vec2 = Vec2::new(84.0, 28.0);

impl Layout {
    fn of(worlds: usize) -> Self {
        let at = Vec2::new(40.0, 150.0);
        let (left, right) = (at.x + ui::PAD, at.x + WIDE - ui::PAD);
        let first = at.y + ui::PAD + ui::TITLE + 4.0;
        let rows = (0..worlds)
            .map(|n| first + n as f32 * ROW)
            .map(|y| Rect::new(left, y, right, y + ROW - 12.0))
            .collect();
        let after = first + worlds as f32 * ROW;
        Self {
            panel: Rect::new(at.x, at.y, at.x + WIDE, after + 64.0),
            rows,
            progress: Rect::new(left, after, right, after + 8.0),
            said: Vec2::new(left, after + 18.0),
        }
    }

    fn button(row: Rect) -> Rect {
        let at = Vec2::new(row.max.x - BUTTON.x, row.min.y);
        Rect::from_corners(at, at + BUTTON)
    }
}

/// The window's clicks, before the world sees them: its x and Esc shut it, a
/// world's button scans it or stops. A click anywhere on it is its own.
#[allow(clippy::too_many_arguments)]
fn handle(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut screen: ResMut<Screen>,
    scanner: Res<Scanner>,
    bodies: Option<Res<Bodies>>,
    mut asks: MessageWriter<Ask>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    if screen.at.is_none() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        screen.at = None;
        screen.stale = true;
        return;
    }
    let layout = Layout::of(bodies.map_or(0, |bodies| bodies.0.len()));
    let at = window.single().ok().and_then(|w| w.cursor_position());
    let Some(at) = at.map(ui::laid).filter(|at| layout.panel.contains(*at)) else {
        return;
    };
    if buttons.just_pressed(MouseButton::Left) {
        if ui::close(layout.panel).contains(at) {
            screen.at = None;
            screen.stale = true;
        }
        for (n, row) in layout.rows.iter().enumerate() {
            if Layout::button(*row).contains(at) {
                let on = scanner.job.as_ref().is_some_and(|job| job.body == n);
                asks.write(match on {
                    true => Ask::Stop,
                    false => Ask::Scan(n),
                });
            }
        }
    }
    if buttons.just_pressed(MouseButton::Left) || buttons.just_released(MouseButton::Left) {
        buttons.reset_all();
    }
}

/// On the window's root.
#[derive(Component)]
struct ScannerWindow;

/// On the bar that fills as a reading is taken.
#[derive(Component)]
struct Fill;

/// The window drawn afresh whenever what it shows changed; shut when the
/// console is out of reach.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    (time, real): (Res<Time>, Res<Time<Real>>),
    menu: Res<I18n>,
    scanner: Res<Scanner>,
    mut screen: ResMut<Screen>,
    (space, globe, bodies, held): (Res<Space>, Res<Globe>, Option<Res<Bodies>>, Res<Held>),
    windows: Query<Entity, With<ScannerWindow>>,
    eye: Query<Entity, With<Eye>>,
    consoles: Query<&GlobalTransform, With<Console>>,
    player: Query<&GlobalTransform, With<Player>>,
) {
    let (Ok(me), Some(bodies)) = (player.single(), bodies) else {
        return;
    };
    if screen.at.is_none() && !screen.stale {
        return;
    }
    if let Some(console) = screen.at {
        let near = consoles
            .get(console)
            .is_ok_and(|at| at.translation().distance(me.translation()) <= REACH);
        if !near {
            screen.at = None;
            screen.stale = true;
        }
    }
    screen.since += real.delta_secs();
    if !screen.stale && screen.since < FRESHENS {
        return;
    }
    screen.stale = false;
    screen.since = 0.0;
    for window in &windows {
        commands.entity(window).despawn();
    }
    let (Some(_), Ok(eye)) = (screen.at, eye.single()) else {
        return;
    };
    let layout = Layout::of(bodies.0.len());
    let root = commands
        .spawn((
            ScannerWindow,
            UiTargetCamera(eye),
            GlobalZIndex(85),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    ui::panel(&mut commands, root, layout.panel, menu.get(words::TITLE));
    let at = space.at.unwrap_or_else(|| globe.out(me.translation()));
    for ((n, body), row) in bodies.0.iter().enumerate().zip(&layout.rows) {
        let away = at.distance(body.centre) - body.radius;
        let taken = scanner.readings(body);
        let wide = row.width();
        let title = format!("{}   {}", called(n, body, &menu), far(away));
        ui::line(
            &mut commands,
            root,
            row.min,
            wide - BUTTON.x,
            (&title, 18.0, ui::INK),
        );
        let on = scanner.job.as_ref().is_some_and(|job| job.body == n);
        let (says, colour) = match (on, next(taken, away)) {
            (true, _) => (words::STOP, ui::ACCENT),
            (false, Next::Whole) => (words::AGAIN, ui::FAINT),
            (false, _) => (words::SCAN, ui::INK),
        };
        ui::button(
            &mut commands,
            root,
            Layout::button(*row),
            menu.get(says),
            colour,
        );
        for (nth, (reading, ..)) in super::scanner_rules::READINGS.iter().enumerate() {
            let said = match (scanner.of(body), (nth as u32) < taken) {
                (Some(_), true) if *reading == Reading::Weather => {
                    weather_said(*held, time.elapsed_secs(), body, &menu)
                }
                (Some(scan), true) => sites_said(scan, *reading, &menu),
                _ => menu.get(words::UNREAD).to_owned(),
            };
            let ink = match (nth as u32) < taken {
                true => MARK_INK,
                false => ui::FAINT,
            };
            let what = reading_called(*reading, &menu);
            ui::line(
                &mut commands,
                root,
                row.min + Vec2::new(0.0, 32.0 + nth as f32 * 18.0),
                wide,
                (&format!("{what}: {said}"), 13.0, ink),
            );
        }
    }
    let track = layout.progress;
    let mut node = ui::block(track.min.x, track.min.y, track.width(), track.height());
    node.border_radius = BorderRadius::all(ui::px(2.0));
    ui::put(
        &mut commands,
        root,
        (node.clone(), BackgroundColor(ui::CELL_BG)),
        None,
    );
    node.width = ui::px(track.width() * share(&scanner, &bodies, at));
    let fill = ui::put(&mut commands, root, (node, BackgroundColor(MARK_INK)), None);
    commands.entity(fill).insert(Fill);
    let doing = scanner.job.as_ref().and_then(|job| {
        let body = bodies.0.get(job.body)?;
        let place = called(job.body, body, &menu);
        let away = at.distance(body.centre) - body.radius;
        match next(scanner.readings(body), away) {
            Next::Read(reading, _) => Some(menu.fmt(
                words::READING,
                &[("place", &place), ("what", &reading_called(reading, &menu))],
            )),
            Next::Wait(reading, within) => Some(menu.fmt(
                words::WAITS,
                &[
                    ("place", &place),
                    ("what", &reading_called(reading, &menu)),
                    ("far", &far(within)),
                ],
            )),
            Next::Whole => None,
        }
    });
    let (said, colour) = match doing {
        Some(doing) => (doing, ui::INK),
        None if space.at.is_none() => (menu.get(words::LOW).to_owned(), ui::WARN),
        None => (menu.get(words::IDLE).to_owned(), ui::FAINT),
    };
    ui::line(
        &mut commands,
        root,
        layout.said,
        WIDE - ui::PAD * 2.0,
        (&said, 13.0, colour),
    );
}

/// How far through the reading the scanner is.
fn share(scanner: &Scanner, bodies: &Bodies, at: DVec3) -> f32 {
    let read = || {
        let job = scanner.job.as_ref()?;
        let body = bodies.0.get(job.body)?;
        let away = at.distance(body.centre) - body.radius;
        match next(scanner.readings(body), away) {
            Next::Read(_, secs) => Some((job.t / secs).min(1.0)),
            _ => None,
        }
    };
    read().unwrap_or(0.0)
}

fn fill(
    scanner: Res<Scanner>,
    space: Res<Space>,
    bodies: Option<Res<Bodies>>,
    mut fills: Query<&mut Node, With<Fill>>,
) {
    let (Ok(mut node), Some(at), Some(bodies)) = (fills.single_mut(), space.at, bodies) else {
        return;
    };
    let track = Layout::of(bodies.0.len()).progress;
    let width = ui::px(track.width() * share(&scanner, &bodies, at));
    if node.width != width {
        node.width = width;
    }
}

/// A place's mark on the screen.
#[derive(Component)]
struct Mark;

fn marks(mut commands: Commands, eye: Query<Entity, With<Eye>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for _ in 0..MARKS {
        commands.spawn((
            Mark,
            crate::ui::hud::Hud,
            UiTargetCamera(eye),
            Text::new(""),
            TextFont {
                font: ui::faces(),
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(MARK_INK),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(MARK_WIDE),
                margin: UiRect::left(Val::Px(-MARK_WIDE / 2.0)),
                display: Display::None,
                ..default()
            },
            Pickable::IGNORE,
        ));
    }
}

/// The way to a place from `eye`, in the world, and the metres to it, if it
/// is marked: on its world near enough, or from out of the air over it.
fn marked(
    site: &SiteKept,
    body: &Body,
    on: bool,
    (space, globe): (&Space, &Globe),
    eye: Vec3,
) -> Option<(Vec3, f64)> {
    let way = site.way.as_ref()?;
    let out = DVec3::new(way.x, way.y, way.z).try_normalize()?;
    let place = body.centre + out * (body.radius + site.up);
    let (way, off, within) = match space.at {
        Some(at) => {
            let off = place - at;
            // Under the world's edge it is not seen.
            if off.dot(out) >= 0.0 {
                return None;
            }
            (globe.turned(off.normalize()), off.length(), MARKED_OUT)
        }
        None if on => {
            let off = globe.back(place)? - eye;
            (off.normalize_or_zero(), f64::from(off.length()), MARKED)
        }
        None => return None,
    };
    (off <= within && off > REACHED).then_some((way, off))
}

/// The places a scan found are marked where they lie.
#[allow(clippy::too_many_arguments)]
fn mark(
    menu: Res<I18n>,
    scanner: Res<Scanner>,
    space: Res<Space>,
    globe: Res<Globe>,
    bodies: Option<Res<Bodies>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    mut marks: Query<(&mut Text, &mut Node), With<Mark>>,
) {
    let (Some(bodies), Ok((camera, eye))) = (bodies, eye.single()) else {
        return;
    };
    let mut found = (bodies.0.iter().enumerate())
        .filter_map(|(n, body)| Some((n, body, scanner.of(body)?)))
        .flat_map(|(n, body, scan)| scan.sites.iter().map(move |site| (n, body, site)))
        .filter_map(|(n, body, site)| {
            let on = n == globe.body;
            let (way, off) = marked(site, body, on, (&space, &globe), eye.translation())?;
            if (eye.rotation().inverse() * way).z >= 0.0 {
                return None;
            }
            let at = camera
                .world_to_viewport(eye, eye.translation() + way)
                .ok()?;
            let kind = SiteKind::try_from(site.kind).ok()?;
            Some((at, kind, off))
        });
    for (mut text, mut node) in &mut marks {
        let Some((at, kind, off)) = found.next() else {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        if node.display != Display::Flex {
            node.display = Display::Flex;
        }
        ui::moved(&mut node, at.x, at.y, None);
        let said = format!("\u{25C7}\n{}\n{}", site_called(kind, &menu), far(off));
        if text.0 != said {
            text.0 = said;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use kbve_proto::kbve::vehicle::v1::Fleet;
    use std::time::Duration;

    const OCHRE: usize = 1;

    /// The ship `away` metres over Ochre, seconds going by a half at a time.
    fn app(away: f64) -> App {
        let mut app = App::new();
        let globe = Globe::starter();
        let bodies = Bodies::of(&globe);
        let body = &bodies.0[OCHRE];
        let at = body.centre - body.centre.normalize() * (body.radius + away);
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                500,
            )))
            .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(5)))
            .insert_resource(Space {
                at: Some(at),
                ..default()
            })
            .insert_resource(globe)
            .insert_resource(bodies)
            .insert_resource(Held(Some(4)))
            .insert_resource(Ships::of(Fleet::default()))
            .insert_resource(crate::ui::language::words("en"))
            .insert_resource(Scanner::found())
            .init_resource::<Screen>()
            .init_resource::<Galley>()
            .add_message::<Ask>()
            .add_systems(Update, (asked, work).chain());
        app
    }

    fn runs(app: &mut App, updates: usize) -> ScanKept {
        for _ in 0..updates {
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        let scanner = app.world().resource::<Scanner>();
        scanner.kept.scans.first().cloned().unwrap_or_default()
    }

    #[test]
    fn a_scan_reads_everything_from_near_and_keeps_it() {
        let mut app = app(50_000.0);
        app.world_mut().write_message(Ask::Scan(OCHRE));
        let mut scan = runs(&mut app, 200);
        for _ in 0..40 {
            if scan.readings < 3 {
                scan = runs(&mut app, 50);
            }
        }
        assert_eq!((scan.over.as_str(), scan.readings), ("ochre", 3));
        assert!((scan.sites.iter()).any(|site| site.kind == SiteKind::Landing as i32));
        assert!((scan.sites.iter()).any(|site| site.kind == SiteKind::Summit as i32));
        assert!(app.world().resource::<Scanner>().job.is_none());
        let kept = app.world().resource::<Scanner>().kept.clone();
        let text = kbve_proto::json::to_value(&kept).unwrap().to_string();
        assert_eq!(
            kbve_proto::json::from_str::<ScansKept>(&text).unwrap(),
            kept
        );
    }

    #[test]
    fn from_far_it_reads_the_weather_and_waits_for_the_rest() {
        let mut app = app(380_000_000.0);
        app.world_mut().write_message(Ask::Scan(OCHRE));
        let scan = runs(&mut app, 120);
        assert_eq!(scan.readings, 1);
        assert!(app.world().resource::<Scanner>().job.is_some(), "it waits");
    }

    #[test]
    fn nothing_is_scanned_in_the_air_or_with_the_helm_broken() {
        let mut low = app(50_000.0);
        low.world_mut().resource_mut::<Space>().at = None;
        low.world_mut().write_message(Ask::Scan(OCHRE));
        assert_eq!(runs(&mut low, 60).readings, 0);
        assert!(low.world().resource::<Scanner>().job.is_none());
        let mut broken = app(50_000.0);
        broken.world_mut().resource_mut::<Ships>().wear(HELM, 1.0);
        broken.world_mut().write_message(Ask::Scan(OCHRE));
        assert_eq!(runs(&mut broken, 60).readings, 0);
    }

    #[test]
    fn a_whole_scan_asked_again_begins_afresh() {
        let mut app = app(380_000_000.0);
        let globe = Globe::starter();
        let body = &Bodies::of(&globe).0[OCHRE];
        app.world_mut()
            .resource_mut::<Scanner>()
            .of_mut(body)
            .readings = 3;
        app.world_mut().write_message(Ask::Scan(OCHRE));
        assert_eq!(runs(&mut app, 2).readings, 0);
    }

    #[test]
    fn a_place_is_marked_from_over_it_and_on_its_world() {
        let home = Globe::starter();
        let bodies = Bodies::of(&home);
        let body = &bodies.0[OCHRE];
        let way = -body.centre.normalize();
        let site = SiteKept {
            kind: SiteKind::Summit as i32,
            way: Some(vec(way)),
            up: 500.0,
        };
        let over = |up: f64, side: f64| Space {
            at: Some(body.centre + way * side * (body.radius + up)),
            ..default()
        };
        let seen = |space: &Space, globe: &Globe, on| {
            marked(&site, body, on, (space, globe), Vec3::ZERO).map(|(_, off)| off)
        };
        let off = seen(&over(100_500.0, 1.0), &home, false).expect("over it");
        assert!((off - 100_000.0).abs() < 1.0, "{off}");
        assert!(seen(&over(100_500.0, -1.0), &home, false).is_none());
        assert!(seen(&over(9_000_000.0, 1.0), &home, false).is_none());
        let aside = body.centre + (way + way.any_orthonormal_vector() * 0.001) * body.radius;
        let there = home.landing(OCHRE, body.centre, body.radius, body.land, aside);
        let off = seen(&Space::default(), &there, true).expect("on its world");
        assert!((2_000.0..6_000.0).contains(&off), "{off}");
        assert!(seen(&Space::default(), &there, false).is_none());
    }
}
