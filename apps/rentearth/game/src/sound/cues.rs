//! What happens in the world, heard as it does: feet coming down, shots,
//! blows, shields, a boss's fight, the trades, and the screens. Each is told by what it changes.

use std::collections::HashMap;

use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;

use super::bank::{Sound, Surface};
use super::hear::{Ear, Listens};
use super::mix::{Cue, Desk};
use super::synth::Rng;
use crate::actors::boss::{Boss, Doing, Kind};
use crate::actors::figure::{Figure, Landing};
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::base::Screen;
use crate::combat::hostile::Hostile;
use crate::combat::shield::Shield;
use crate::combat::weapons::Guns;
use crate::combat::weapons::impacts::{self, Effect, Landed};
use crate::craft::aboard::board::Board;
use crate::craft::drone::Drone;
use crate::craft::drone::shot::{Fire, ShipHit};
use crate::craft::explosion::{Explode, What};
use crate::craft::scanner;
use crate::craft::ship::Aboard;
use crate::items::cooking::{Cooking, Galley};
use crate::items::inventory::Bag;
use crate::items::storage::Opened;
use crate::places::mining::work::Blow;
use crate::ui::inventory::Open;
use crate::ui::menu::{Picked, SettingsOpen};
use crate::ui::settings::Settings;
use crate::ui::story::moments::{self, Happened};
use crate::world::map::MapView;
use crate::world::planet::Globe;
use crate::world::terrain::{SEA, biome, normal};

/// Metres within which others' feet are heard, and the most of them in one
/// frame.
const OTHERS: f32 = 16.0;
const AT_ONCE: usize = 3;
/// Metres over the lowest it comes that a foot is up off the ground by, and
/// down on it by.
const UP: f32 = 0.07;
const DOWN: f32 = 0.03;
/// What is kept of whatever is not heard of again is let go past this many.
const KEPT: usize = 256;

pub struct CuesPlugin;

impl Plugin for CuesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                (
                    feet, others, lands, arms, ship_guns, lasers, bolts, blasts, told, hurts,
                    shields, hovers, screens,
                ),
                (boss, hull_hits, blows, pan, bagged, quests, chosen, turned),
            )
                .after(Listens)
                .run_if(heard),
        )
        .add_observer(clicked);
    }
}

fn heard(desk: Res<Desk>) -> bool {
    desk.loaded()
}

#[derive(bevy::ecs::system::SystemParam)]
struct Plays<'w, 's> {
    desk: Res<'w, Desk>,
    ear: Res<'w, Ear>,
    rng: Local<'s, Option<Rng>>,
}

impl Plays<'_, '_> {
    /// `sound` at a place in the world, never twice quite the same.
    fn at(&mut self, sound: Sound, at: Vec3, loud: f32) {
        self.paced(sound, at, loud, 1.0, 0.0);
    }

    /// The same at `rate`, `after` seconds.
    fn paced(&mut self, sound: Sound, at: Vec3, loud: f32, rate: f32, after: f32) {
        let plays = sound.plays();
        let Some(placed) = self.ear.place(at, plays.near, plays.far) else {
            return;
        };
        let rng = self.rng.get_or_insert_with(|| Rng::new(at.x.to_bits()));
        self.desk.cue(Cue {
            sound,
            nth: (rng.unit() * plays.made as f32) as usize,
            loud: loud * placed.loud * rng.within(0.88, 1.0),
            rate: rate * rng.within(0.95, 1.05),
            side: placed.side,
            tone: placed.tone,
            after: placed.after + after,
        });
    }

    /// Through the hull of the ship flown, `side` of it.
    fn aboard(&mut self, sound: Sound, loud: f32, side: f32) {
        let rng = self.rng.get_or_insert_with(|| Rng::new(side.to_bits()));
        self.desk.cue(Cue {
            sound,
            nth: (rng.unit() * sound.plays().made as f32) as usize,
            loud: loud * rng.within(0.88, 1.0),
            rate: rng.within(0.92, 1.08),
            side,
            tone: 17_000.0,
            after: 0.0,
        });
    }

    /// A screen's own, the same every time.
    fn ui(&mut self, sound: Sound) {
        self.desk.cue(Cue {
            sound,
            nth: 0,
            loud: 1.0,
            rate: 1.0,
            side: 0.0,
            tone: 17_000.0,
            after: 0.0,
        });
    }
}

/// What a figure at `at` stands on, `on` a prop's top if it is.
fn underfoot(at: Vec3, on: Option<f32>, streets: f32, wet: bool) -> Surface {
    if on.is_some() {
        return match streets > 0.5 {
            true => Surface::Metal,
            false => Surface::Stone,
        };
    }
    match at.y - SEA {
        up if wet && up < -0.06 => return Surface::Water,
        up if wet && up < 0.9 => return Surface::Sand,
        _ => {}
    }
    let shares = biome(at.x, at.z, at.y, normal(at.x, at.z).y, -40.0);
    let meadow = 1.0 - shares.iter().sum::<f32>();
    const KINDS: [Surface; 8] = [
        Surface::Sand,
        Surface::Leaves,
        Surface::Snow,
        Surface::Stone,
        Surface::Sand,
        Surface::Stone,
        Surface::Water,
        Surface::Grass,
    ];
    shares
        .into_iter()
        .chain([meadow])
        .zip(KINDS)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Surface::Grass, |(_, kind)| kind)
}

fn has_sea(globe: Option<&Globe>) -> bool {
    globe.is_none_or(|globe| globe.land.sea)
}

/// The player's own two feet, found in their model by name.
#[derive(Default)]
struct Feet {
    found: Option<[Entity; 2]>,
    wait: u32,
    foot: [Foot; 2],
}

/// One foot: the lowest it has been drawn over where the figure stands,
/// and whether it is up off the ground.
#[derive(Clone, Copy)]
struct Foot {
    lowest: f32,
    up: bool,
    since: f32,
}

impl Default for Foot {
    fn default() -> Self {
        Self {
            lowest: f32::INFINITY,
            up: false,
            since: 0.0,
        }
    }
}

impl Foot {
    /// Whether it has come down, drawn `over` where the figure stands.
    fn falls(&mut self, over: f32, dt: f32) -> bool {
        // Let back up slowly, for a body that stands another way.
        self.lowest = (self.lowest + 0.03 * dt).min(over);
        self.since += dt;
        let lifted = over - self.lowest;
        if lifted > UP {
            self.up = true;
        }
        let fell = self.up && lifted < DOWN && self.since > 0.14;
        if fell {
            (self.up, self.since) = (false, 0.0);
        }
        fell
    }
}

#[allow(clippy::too_many_arguments)]
fn feet(
    time: Res<Time>,
    player: Query<(Entity, &Figure, &GlobalTransform, Has<Aboard>), With<Player>>,
    places: Query<&GlobalTransform>,
    children: Query<&Children>,
    names: Query<&Name>,
    globe: Option<Res<Globe>>,
    mut plays: Plays,
    mut feet: Local<Feet>,
) {
    let Ok((entity, figure, stood, flies)) = player.single() else {
        return;
    };
    if flies {
        return;
    }
    let drawn = feet
        .found
        .and_then(|[left, right]| Some([places.get(left).ok()?, places.get(right).ok()?]));
    let Some(drawn) = drawn else {
        feet.found = None;
        feet.wait = feet.wait.wrapping_add(1);
        if feet.wait % 60 == 1 {
            let named = |wanted: &str| {
                children
                    .iter_descendants(entity)
                    .find(|part| names.get(*part).is_ok_and(|name| name.as_str() == wanted))
            };
            feet.found = named("foot_l").zip(named("foot_r")).map(|(l, r)| [l, r]);
            feet.foot = default();
        }
        return;
    };
    let dt = time.delta_secs();
    let walks = figure.speed > 0.3
        && figure.aloft.is_none()
        && figure.climb.is_none()
        && !figure.swimming
        && figure.sliding.is_none();
    for (n, place) in drawn.into_iter().enumerate() {
        let at = place.translation();
        let fell = feet.foot[n].falls(at.y - stood.translation().y, dt);
        if !fell || !walks {
            continue;
        }
        let on = underfoot(
            stood.translation(),
            figure.on,
            plays.ear.streets,
            has_sea(globe.as_deref()),
        );
        let hush = if figure.crouched { 0.35 } else { 1.0 };
        let loud = (0.45 + 0.1 * figure.speed).min(1.2) * hush;
        plays.at(Sound::Step(on), at, loud);
    }
}

/// Metres a stride covers at `speed`.
fn stride(speed: f32) -> f32 {
    0.5 + 0.25 * speed
}

/// Everyone else's feet near by, paced by how far they go.
fn others(
    time: Res<Time>,
    figures: Query<(Entity, &Figure, &GlobalTransform), Without<Player>>,
    globe: Option<Res<Globe>>,
    mut plays: Plays,
    mut gone: Local<HashMap<Entity, f32>>,
) {
    let dt = time.delta_secs();
    let mut steps = 0;
    for (entity, figure, at) in &figures {
        if figure.speed < 0.4 || figure.aloft.is_some() || figure.swimming {
            continue;
        }
        let at = at.translation();
        if at.distance_squared(plays.ear.at) > OTHERS * OTHERS {
            continue;
        }
        let far = gone.entry(entity).or_default();
        *far += figure.speed * dt / stride(figure.speed);
        if *far < 1.0 || steps >= AT_ONCE {
            continue;
        }
        *far = far.fract();
        steps += 1;
        let on = underfoot(at, figure.on, plays.ear.streets, has_sea(globe.as_deref()));
        plays.at(Sound::Step(on), at, (0.3 + 0.06 * figure.speed).min(0.7));
    }
    if gone.len() > KEPT {
        gone.clear();
    }
}

/// The player off the ground and back on it, into the water, and over
/// their shoulder.
fn lands(
    time: Res<Time>,
    player: Query<(&Figure, &GlobalTransform), With<Player>>,
    globe: Option<Res<Globe>>,
    mut plays: Plays,
    mut was: Local<Option<Figure>>,
    mut stroke: Local<f32>,
) {
    let Ok((figure, at)) = player.single() else {
        return;
    };
    let at = at.translation();
    let Some(before) = was.replace(*figure) else {
        return;
    };
    if before.aloft.is_some() && figure.aloft.is_none() && !figure.swimming {
        let wet = has_sea(globe.as_deref());
        let on = underfoot(at, figure.on, plays.ear.streets, wet);
        let hard = match figure.landing {
            Landing::Light => 0.45,
            Landing::Stumble => 0.7,
            Landing::Heavy | Landing::Roll => 1.0,
        };
        if figure.flew > 0.25 || figure.landing != Landing::Light {
            plays.at(Sound::Land, at, hard);
        }
        plays.at(Sound::Step(on), at, 1.2);
    }
    if figure.swimming && !before.swimming {
        plays.at(
            Sound::Splash,
            at,
            if before.aloft.is_some() { 1.0 } else { 0.35 },
        );
    }
    if figure.swimming && figure.speed > 0.4 {
        *stroke += time.delta_secs() * (0.45 + 0.25 * figure.speed);
        if *stroke > 1.0 {
            *stroke = 0.0;
            plays.at(Sound::Step(Surface::Water), at, 0.8);
        }
    }
    let rolls = figure.rolling.is_some() && before.rolling.is_none();
    let slides = figure.sliding.is_some() && before.sliding.is_none();
    if rolls || slides {
        plays.at(Sound::Whoosh, at, 0.8);
    }
}

/// What of a figure under arms last was.
#[derive(Clone, Copy)]
struct Armed {
    fired: f32,
    clicked: f32,
    bashed: f32,
    reloading: bool,
}

impl Armed {
    fn of(figure: &Figure) -> Self {
        Self {
            fired: figure.fired,
            clicked: figure.clicked,
            bashed: figure.bashed,
            reloading: figure.reloading.is_some(),
        }
    }

    /// What has been done with the weapon since: each count set back to
    /// nought as it is.
    fn done(self, now: Self) -> impl Iterator<Item = Sound> {
        [
            (now.fired < self.fired, Sound::Rifle),
            (now.clicked < self.clicked, Sound::DryFire),
            (now.bashed < self.bashed, Sound::Whoosh),
            (now.reloading && !self.reloading, Sound::Reload),
        ]
        .into_iter()
        .filter_map(|(is, sound)| is.then_some(sound))
    }
}

fn arms(
    figures: Query<(Entity, &Figure, &GlobalTransform, Has<Boss>), With<Weapon>>,
    mut plays: Plays,
    mut was: Local<HashMap<Entity, Armed>>,
) {
    for (entity, figure, at, boss) in &figures {
        let now = Armed::of(figure);
        let Some(before) = was.insert(entity, now) else {
            continue;
        };
        for sound in before.done(now) {
            let sound = match sound {
                Sound::Rifle if boss => Sound::Laser,
                sound => sound,
            };
            plays.at(sound, at.translation() + Vec3::Y * 1.4, 1.0);
        }
    }
    if was.len() > KEPT {
        was.clear();
    }
}

fn ship_guns(
    ships: Query<(Entity, &Guns, &GlobalTransform)>,
    mut plays: Plays,
    mut was: Local<HashMap<Entity, f32>>,
) {
    for (entity, guns, at) in &ships {
        let now = guns.waiting();
        let before = was.insert(entity, now).unwrap_or(now);
        if now > before + 0.01 {
            plays.at(Sound::ShipGun, at.translation(), 1.0);
        }
    }
}

/// The range of the light a laser's bolt flashes at its muzzle
/// (`craft::drone::fire::bolt`), which nothing else in the world shares:
/// each bolt lays one afresh.
const FLASH: f32 = 4.0;

type Flashed = (Changed<PointLight>, Without<ChildOf>, Without<Name>);

fn lasers(flashes: Query<(&PointLight, &GlobalTransform), Flashed>, mut plays: Plays) {
    let lit = flashes
        .iter()
        .filter(|(light, _)| light.range == FLASH && light.intensity > 10_000.0);
    for (light, at) in lit.take(4) {
        // A turret's is three times the drone's.
        let big = light.intensity > 100_000.0;
        plays.at(Sound::Laser, at.translation(), if big { 1.3 } else { 0.8 });
    }
}

/// What turrets and the rogues they fight fire.
fn bolts(mut fired: MessageReader<Fire>, mut plays: Plays) {
    for fire in fired.read().take(4) {
        plays.at(Sound::Laser, fire.from, 1.3);
    }
}

/// What goes up, and shots going home, once a frame each however many ways
/// it is told, and shots meeting the ground.
fn blasts(
    mut exploded: MessageReader<Explode>,
    mut effects: MessageReader<Effect>,
    mut plays: Plays,
) {
    let (mut up, mut home) = (None, None);
    for explode in exploded.read() {
        match explode.what {
            What::Blast => up = Some(explode.at),
            What::Hit => home = Some(explode.at),
            What::Smoke => {}
        }
    }
    for effect in effects.read() {
        let Effect::Met { at, on, .. } = *effect else {
            continue;
        };
        let on = match on {
            impacts::Surface::Blast => {
                up = Some(at);
                continue;
            }
            impacts::Surface::Stone => Surface::Stone,
            impacts::Surface::Ground => Surface::Sand,
            impacts::Surface::Water => Surface::Water,
            _ => continue,
        };
        plays.at(Sound::Step(on), at, 2.0);
    }
    if let Some(at) = up {
        plays.at(Sound::Explosion, at, 1.0);
    }
    if let Some(at) = home {
        plays.at(Sound::ShotHome, at, 1.0);
    }
}

/// The player's shots telling, and felling.
fn told(mut landed: MessageReader<Landed>, mut plays: Plays) {
    match landed.read().map(|landed| landed.felled).max() {
        Some(true) => plays.ui(Sound::UiClick),
        Some(false) => plays.ui(Sound::UiHover),
        None => {}
    }
}

type Struck<'a> = (
    Entity,
    &'a Vitals,
    &'a GlobalTransform,
    Has<Hostile>,
    Has<Drone>,
);

fn hurts(
    bodies: Query<Struck, Changed<Vitals>>,
    mut plays: Plays,
    mut was: Local<HashMap<Entity, f32>>,
) {
    for (entity, vitals, at, rogue, drone) in &bodies {
        let now = vitals.health.now;
        let before = was.insert(entity, now).unwrap_or(now);
        let lost = before - now;
        if lost < 0.5 {
            continue;
        }
        let at = at.translation();
        let hit = match rogue || drone {
            true => Sound::HitMetal,
            false => Sound::HitBody,
        };
        plays.at(hit, at, (lost / 30.0).clamp(0.25, 1.0));
        if now > 0.0 {
            continue;
        }
        match (rogue, drone) {
            (true, _) => {
                plays.at(Sound::Falling, at, 1.0);
            }
            (_, true) => plays.at(Sound::Falling, at, 0.8),
            _ => {}
        }
    }
    if was.len() > KEPT {
        was.clear();
    }
}

/// What a shield that held `before` and holds `now` is heard doing.
fn rung(before: f32, now: f32) -> Option<Sound> {
    match now < before - 0.01 {
        true if now <= 0.0 => Some(Sound::ShieldDown),
        true => Some(Sound::ShieldHit),
        false => None,
    }
}

fn shields(
    shields: Query<(Entity, &Shield, &GlobalTransform), Changed<Shield>>,
    mut plays: Plays,
    mut was: Local<HashMap<Entity, f32>>,
) {
    for (entity, shield, at) in &shields {
        let now = shield.pool.now;
        let before = was.insert(entity, now).unwrap_or(now);
        if let Some(sound) = rung(before, now) {
            plays.at(sound, at.translation(), 1.0);
        }
    }
    if was.len() > KEPT {
        was.clear();
    }
}

type Lit = (
    Changed<Hovered>,
    With<crate::ui::Looks>,
    Without<crate::ui::Held>,
);

fn hovers(pieces: Query<&Hovered, Lit>, mut plays: Plays) {
    if pieces.iter().any(Hovered::get) {
        plays.ui(Sound::UiHover);
    }
}

/// The game's screens coming up, and going.
#[allow(clippy::too_many_arguments)]
fn screens(
    map: Option<Res<MapView>>,
    screen: Option<Res<State<Screen>>>,
    bag: Option<Res<Open>>,
    store: Option<Res<Opened>>,
    galley: Option<Res<Galley>>,
    scan: Option<Res<scanner::Screen>>,
    board: Option<Res<Board>>,
    mut plays: Plays,
    mut was: Local<Option<usize>>,
) {
    let up = [
        map.is_some_and(|map| map.open),
        screen.is_some_and(|screen| *screen.get() == Screen::Paused),
        bag.is_some_and(|bag| bag.0),
        store.is_some_and(|store| store.0.is_some()),
        galley.is_some_and(|galley| galley.up()),
        scan.is_some_and(|scan| scan.up()),
        board.is_some_and(|board| board.up()),
    ]
    .into_iter()
    .filter(|up| *up)
    .count();
    match was.replace(up) {
        Some(before) if before < up => plays.ui(Sound::UiOpen),
        Some(before) if before > up => plays.ui(Sound::UiShut),
        _ => {}
    }
}

/// The menu's button the keys have come to, and the menu left for another
/// screen by them.
fn chosen(
    picked: Option<Res<Picked>>,
    settings: Option<Res<SettingsOpen>>,
    screen: Option<Res<State<Screen>>>,
    mut plays: Plays,
    mut was: Local<Option<usize>>,
    mut on: Local<Option<Screen>>,
) {
    if let Some(picked) = picked
        && std::mem::replace(&mut *was, picked.0) != picked.0
        && picked.0.is_some()
    {
        plays.ui(Sound::UiHover);
    }
    let Some(screen) = screen.map(|screen| *screen.get()) else {
        return;
    };
    let left = on
        .replace(screen)
        .is_some_and(|before| before != screen && ![before, screen].contains(&Screen::Paused));
    if left || settings.is_some_and(|s| s.is_changed() && !s.is_added()) {
        plays.ui(Sound::UiClick);
    }
}

/// A setting turned.
fn turned(settings: Option<Res<Settings>>, mut plays: Plays) {
    if settings.is_some_and(|set| set.is_changed() && !set.is_added()) {
        plays.ui(Sound::UiClick);
    }
}

/// What a boss that did `before` and does `now` is heard doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turns {
    Rises,
    Winds { at: usize, left: f32 },
    Let { at: usize },
    Breaks,
    Wakes,
    Falls,
}

fn turns(before: Doing, now: Doing) -> Option<Turns> {
    match (before, now) {
        (Doing::Winding { .. }, Doing::Winding { .. }) => None,
        (Doing::Down { .. } | Doing::Waiting, Doing::Waiting) => None,
        (Doing::Down { .. }, Doing::Down { .. }) => None,
        (Doing::Rebooting { .. }, Doing::Rebooting { .. }) => None,
        (Doing::Waiting, Doing::Circling) => Some(Turns::Rises),
        (_, Doing::Winding { at, left, .. }) => Some(Turns::Winds { at, left }),
        (Doing::Winding { at, .. }, Doing::Circling) => Some(Turns::Let { at }),
        (_, Doing::Rebooting { .. }) => Some(Turns::Breaks),
        (Doing::Rebooting { .. }, Doing::Circling) => Some(Turns::Wakes),
        (_, Doing::Down { .. }) => Some(Turns::Falls),
        _ => None,
    }
}

fn boss(
    bosses: Query<(Entity, &Boss, &GlobalTransform)>,
    mut plays: Plays,
    mut was: Local<HashMap<Entity, Doing>>,
) {
    for (entity, boss, at) in &bosses {
        let Some(before) = was.insert(entity, boss.doing) else {
            continue;
        };
        let Some(turn) = turns(before, boss.doing) else {
            continue;
        };
        let at = at.translation() + Vec3::Y;
        let kind = |nth: usize| boss.fighter.moves.get(nth).map(|move_| move_.kind);
        match turn {
            Turns::Rises => plays.at(Sound::BossRises, at, 1.0),
            Turns::Wakes => plays.paced(Sound::BossRises, at, 0.6, 1.4, 0.0),
            Turns::Breaks => plays.at(Sound::ShieldDown, at, 1.0),
            Turns::Falls => plays.at(Sound::BossFalls, at, 1.0),
            Turns::Winds { at: nth, left } => match kind(nth) {
                Some(Kind::Blink) => plays.at(Sound::BossBlink, at, 0.7),
                _ => plays.paced(
                    Sound::BossWinds,
                    at,
                    1.0,
                    (1.0 / left.max(0.1)).clamp(0.5, 2.0),
                    0.0,
                ),
            },
            Turns::Let { at: nth } => match kind(nth) {
                Some(Kind::Wave) => plays.at(Sound::BossWave, at, 1.0),
                Some(Kind::Blink) => plays.at(Sound::BossBlink, at, 1.0),
                Some(Kind::Field) => {
                    let Doing::Winding { aim, .. } = before else {
                        continue;
                    };
                    let most = Sound::BossBlast.most() as u32;
                    for n in 0..boss.fighter.moves[nth].count.min(most) {
                        // As far apart as the marks fill.
                        plays.paced(Sound::BossBlast, aim, 1.0, 1.0, 0.18 * n as f32);
                    }
                }
                _ => {}
            },
        }
    }
    if was.len() > KEPT {
        was.clear();
    }
}

/// The ship flown being hit.
fn hull_hits(mut hits: MessageReader<ShipHit>, mut plays: Plays) {
    let hit = hits
        .read()
        .max_by(|a, b| a.damage.total_cmp(&b.damage))
        .copied();
    if let Some(hit) = hit
        && plays.ear.aboard.is_some()
    {
        let loud = (0.45 + hit.damage / 40.0).min(1.0);
        plays.aboard(Sound::HullHit, loud, (hit.at.x / 8.0).clamp(-0.6, 0.6));
    }
}

/// Picks landing on rock, and what comes of it.
fn blows(mut blows: MessageReader<Blow>, mut plays: Plays) {
    for blow in blows.read().take(AT_ONCE) {
        plays.at(Sound::PickStrike, blow.at, 1.0);
        if blow.paid {
            plays.at(Sound::OreBreaks, blow.at, 1.0);
        }
    }
}

/// What is on the player's hob going on it, coming to be done, and burning.
fn pan(
    cooks: Query<(&Cooking, &GlobalTransform), With<Player>>,
    mut plays: Plays,
    mut was: Local<Option<usize>>,
    mut burnt: Local<bool>,
) {
    let cooking = cooks.single().ok();
    let now = cooking.and_then(|(cooking, _)| cooking.stage());
    let before = std::mem::replace(&mut *was, now);
    let black = cooking.is_some_and(|(cooking, _)| cooking.burnt());
    let blackens = !std::mem::replace(&mut *burnt, black) && black;
    let Some((_, at)) = cooking else {
        return;
    };
    let at = at.translation() + Vec3::Y;
    match (before, now) {
        _ if blackens => plays.at(Sound::Burns, at, 1.0),
        (None, Some(_)) => plays.at(Sound::PanDown, at, 1.0),
        (Some(0), Some(1)) => plays.at(Sound::Ding, at, 0.7),
        (Some(0 | 1), Some(2)) => plays.paced(Sound::Ding, at, 1.0, 1.335, 0.0),
        _ => {}
    }
}

/// Something more in the player's bag, while they are not at it themselves.
fn bagged(
    bags: Query<Ref<Bag>, (With<Player>, Changed<Bag>)>,
    open: Option<Res<Open>>,
    screen: Option<Res<State<Screen>>>,
    mut plays: Plays,
    mut was: Local<Option<u32>>,
) {
    let Ok(bag) = bags.single() else {
        return;
    };
    let now = bag.0.iter().map(|(_, placed)| placed.item.count).sum();
    let before = was.replace(now).unwrap_or(now);
    let at_it = open.is_some_and(|open| open.0);
    let playing = screen.is_none_or(|screen| *screen.get() == Screen::Playing);
    if now > before && !at_it && playing && !bag.is_added() {
        plays.ui(Sound::Taken);
    }
}

/// How a quest's moment is heard, and how much that matters by another.
fn chimed(what: &moments::What) -> (u8, Sound) {
    match what {
        moments::What::Accepted => (0, Sound::QuestTaken),
        moments::What::Met(_) | moments::What::Ready => (1, Sound::QuestStep),
        moments::What::Done => (2, Sound::QuestDone),
    }
}

fn quests(mut happened: MessageReader<Happened>, mut plays: Plays) {
    let most = happened.read().map(|it| chimed(&it.what));
    if let Some((_, sound)) = most.max_by_key(|(matters, _)| *matters) {
        plays.ui(sound);
    }
}

/// The widest and tallest, in the window's pixels, a thing pressed on a
/// screen is; what is larger is the screen itself.
const PRESSED: Vec2 = Vec2::new(420.0, 90.0);

fn clicked(
    click: On<PointerClick>,
    nodes: Query<(&ComputedNode, Has<crate::ui::Held>)>,
    mut plays: Plays,
) {
    // Once, at what was clicked, not again at all it is in.
    if click.event_target() != click.original_event_target() {
        return;
    }
    let Ok((node, held)) = nodes.get(click.event_target()) else {
        return;
    };
    let size = node.size() * node.inverse_scale_factor();
    if !held && size.x <= PRESSED.x && size.y <= PRESSED.y {
        plays.ui(Sound::UiClick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_foot_is_heard_once_each_time_it_comes_down() {
        let mut foot = Foot::default();
        let dt = 1.0 / 60.0;
        let mut heard = 0;
        // Two strides a second of one foot, lifted twenty centimetres.
        for n in 0..300 {
            let over = 0.1 + 0.2 * (n as f32 * dt * 2.0 * std::f32::consts::TAU).sin().max(0.0);
            heard += u32::from(foot.falls(over, dt));
        }
        assert!((9..=10).contains(&heard), "{heard}");
    }

    #[test]
    fn a_foot_that_only_shuffles_is_not_heard() {
        let mut foot = Foot::default();
        let heard = (0..300)
            .filter(|n| foot.falls(0.1 + 0.03 * (*n as f32 * 0.4).sin(), 1.0 / 60.0))
            .count();
        assert_eq!(heard, 0);
    }

    #[test]
    fn a_shot_is_heard_as_its_count_goes_back_to_nought() {
        let armed = Armed {
            fired: f32::MAX,
            clicked: 3.0,
            bashed: 3.0,
            reloading: false,
        };
        let shot = Armed {
            fired: 0.0,
            ..armed
        };
        assert_eq!(armed.done(shot).collect::<Vec<_>>(), [Sound::Rifle]);
        let after = Armed {
            fired: 0.016,
            ..armed
        };
        assert_eq!(shot.done(after).count(), 0);
        let reloads = Armed {
            reloading: true,
            ..after
        };
        assert_eq!(after.done(reloads).collect::<Vec<_>>(), [Sound::Reload]);
    }

    #[test]
    fn a_shield_rings_when_struck_and_is_heard_go() {
        assert_eq!(rung(20.0, 12.0), Some(Sound::ShieldHit));
        assert_eq!(rung(4.0, 0.0), Some(Sound::ShieldDown));
        assert_eq!(rung(4.0, 5.0), None);
    }

    #[test]
    fn a_boss_is_heard_once_at_each_turn_of_its_fight() {
        let winds = |left| Doing::Winding {
            at: 2,
            left,
            aim: Vec3::ZERO,
        };
        let fight = [
            Doing::Waiting,
            Doing::Circling,
            winds(1.0),
            winds(0.5),
            Doing::Circling,
            Doing::Rebooting { left: 2.0 },
            Doing::Rebooting { left: 1.0 },
            Doing::Circling,
            Doing::Down { left: 4.0 },
            Doing::Down { left: 3.0 },
        ];
        let heard: Vec<_> = fight
            .windows(2)
            .filter_map(|pair| turns(pair[0], pair[1]))
            .collect();
        assert_eq!(
            heard,
            [
                Turns::Rises,
                Turns::Winds { at: 2, left: 1.0 },
                Turns::Let { at: 2 },
                Turns::Breaks,
                Turns::Wakes,
                Turns::Falls,
            ]
        );
        assert_eq!(turns(winds(0.5), Doing::Waiting), None, "left");
    }

    #[test]
    fn decks_are_metal_props_stone_and_the_shallows_water() {
        assert_eq!(underfoot(Vec3::ZERO, Some(0.0), 1.0, true), Surface::Metal);
        assert_eq!(underfoot(Vec3::ZERO, Some(0.0), 0.0, true), Surface::Stone);
        let wading = Vec3::new(0.0, SEA - 0.3, 0.0);
        assert_eq!(underfoot(wading, None, 0.0, true), Surface::Water);
        assert_ne!(underfoot(wading, None, 0.0, false), Surface::Water);
    }
}
