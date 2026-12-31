//! The server's tick, system by system, under a load that can be run again.
//! Every system's time a tick is read off bevy's own spans (see
//! `bevy_span_clock`), and after a warm-up the run is summed up as JSON Lines
//! and a table, worst first, with what a client in the middle of it would be
//! sent a tick.
//!
//! `BENCH_SCENARIO` picks the load:
//! - `towns`, the default: a player standing in each of the first towns,
//!   which raises their squads and villagers and stocks the creatures round
//!   them, and the fights that follow. `BENCH_PLAYERS` of them.
//! - `battle`: `BENCH_N` scouts in squads of five and as many slimes, put
//!   among each other on one square as the warm-up ends, so every scout has a
//!   slime at hand from the first tick.
//! - `clash`: two armies of `BENCH_N` soldiers a side under regiments, `BENCH_APART`
//!   pixels apart, each squad going for the other's as a war's do: what line
//!   fighting costs. `BENCH_N` of 250 is a battle of 500 units. `BENCH_PITCH`
//!   is the pixels between two squads of a side's block.
//!   `BENCH_PASS=1` meets them in the nearest pass a line goes through as a
//!   column: a choke.
//! - `march`: a `clash`'s armies, each side marched `BENCH_APART` pixels away
//!   from the other under `BENCH_BANNERS` banners (one a squad by default), as
//!   a commander's orders raise them: what walking banners costs.
//! - `muster`: the real `war::muster`, on a server that has only just started,
//!   with a player there from the first tick: what a war's first tick costs.
//!   Run with `BENCH_WARMUP=0 BENCH_SETTLE_SECS=0` to count it, and read
//!   `wall_worst_ms`.
//! - `crowd`: `BENCH_PLAYERS` players walking town to town by the roads.
//! - `join`: a world with nobody in it through the warm-up, and then a player
//!   at the first town: what the first to come in costs. Read the slowest
//!   updates, which are printed with the systems that made them.
//! - `cold`: `BENCH_PLAYERS` players (4) at the spawn from a fresh server's first
//!   tick, then each in turn put in a far part of the world nobody has been
//!   in, at the tick rate: the longest update of each arrival, and digests of
//!   the places and of the warships and troopers then standing. `BENCH_SEED` picks the world. Run each time in
//!   a process of its own; nothing else of the bench is reported.
//! - `event`: a player walks into the nearest generated city as the warm-up
//!   ends, which the server lays out and peoples with its squads and
//!   residents as it streams in. Given `BENCH_N`, or with no city found, the
//!   biggest town is woken with `BENCH_N` of its villagers over and over
//!   instead, for a crowd bigger than any place has.
//!
//! The warm-up runs `BENCH_WARMUP` ticks and at least `BENCH_SETTLE_SECS` of
//! wall time (15), so the workers have laid out the world round the players
//! before anything is measured.
//!
//! `BENCH_CLIENTS` joins that many real clients, at the first town or on the
//! war's field, and paces the run at the tick rate, as a link needs: what they
//! are sent is then counted on the way past (see `bench_client`), beside
//! `sent_to`'s estimate.
//!
//! `BENCH_BYTES_KBPS` is the most the first of them may be sent, in kilobits a
//! second once warmed up: the bench exits 1 when `down_kbps_mean` passes it.
//!
//! `BENCH_SKY` holds one weather over any scenario (`clear`, `overcast`,
//! `rain`, `fog`), and `BENCH_HOUR` stands the clock at that fraction of the
//! first day, from 0 (midnight) up to 1: what night, fog and rain rules cost
//! a fight. Any other value of either exits 2.
//!
//! `BENCH_SWING=1` has every bench player hold the swing key at the nearest
//! creature once the warm-up ends, and every client ask each tick for a heal
//! on the first of them: what `throw` and `hear_casts` cost in a fight.
//!
//! Schedules run on one thread, as the deployed server's do;
//! `BENCH_PARALLEL=1` runs them on the multi-threaded executor instead.
//! `busy_*` is the tick's summed system time over its own: under 1 is a tick
//! whose systems never ran side by side.
//!
//! `tick_*` is the fixed schedule alone, which is what `TickSpans` closes round.
//! `wall_*` is the whole of `app.update()`, sight and replication's send
//! included, and is the number to hold to a tick's 33ms. Past the summary the
//! JSON Lines hold a row a tick, and `update_system` rows for every schedule.
//!
//! ```sh
//! moon run rareicon-server:bench
//! BENCH_SCENARIO=battle BENCH_N=400 moon run rareicon-server:bench
//! BENCH_SCENARIO=clash BENCH_N=250 BENCH_CLIENTS=1 BENCH_TICKS=1800 moon run rareicon-server:bench
//! BENCH_SCENARIO=crowd BENCH_PLAYERS=256 moon run rareicon-server:bench
//! BENCH_SCENARIO=battle BENCH_SWING=1 BENCH_CLIENTS=1 moon run rareicon-server:bench
//! ```

use std::collections::BTreeMap;
use std::io::Write;
use std::str::FromStr;
use std::time::Duration;

use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_span_clock::{FrameSpans, SpanClockPlugin, TickSpans, span_clock};
use lightyear::input::native::prelude::ActionState;
use lightyear::prelude::RoomPlugin;
use lightyear::prelude::server::ServerPlugins;
use mmorpg_net::dim2::{CastRequest, Driven, PlayerInput, Position, Spell, Storey, Velocity};
use mmorpg_net::{Health, Outfit, PlayerId, PlayerName, TICK_HZ, TargetId, dim2};
use rareicon_server::bench_budget;
use rareicon_server::bench_client::{self, BenchClient};
use rareicon_server::bench_world::{self, Sent};
use rareicon_server::jitter::Jitter;
use rareicon_server::war::{WarMatch, field};
use rareicon_server::{ArriveAt, RareiconServer, on_one_thread};

fn knob<T: FromStr>(name: &str, otherwise: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|said| said.trim().parse().ok())
        .unwrap_or(otherwise)
}

fn held_sky() -> Option<rareicon_world::weather::Sky> {
    use rareicon_world::weather::{Sky, Weather};
    let said = std::env::var("BENCH_SKY").ok()?;
    let weather = match said.trim().to_ascii_lowercase().as_str() {
        "clear" => Weather::Clear,
        "overcast" => Weather::Overcast,
        "rain" => Weather::Rain,
        "fog" => Weather::Fog,
        _ => {
            eprintln!("BENCH_SKY={said:?}: want clear, overcast, rain or fog");
            std::process::exit(2);
        }
    };
    Some(Sky::Held(weather))
}

fn held_hour() -> Option<f32> {
    let said = std::env::var("BENCH_HOUR").ok()?;
    match said.trim().parse::<f32>() {
        Ok(hour) if (0.0..1.0).contains(&hour) => Some(hour),
        _ => {
            eprintln!("BENCH_HOUR={said:?}: want a fraction of the day, from 0 up to 1");
            std::process::exit(2);
        }
    }
}

/// One system over the run: what it cost the ticks it ran in, in
/// milliseconds, and what it spent in the ticks that went over budget -- every
/// system runs every tick, so it is the share of a slow tick that tells them
/// apart, not that they were in it.
#[derive(Default)]
struct Ran {
    ms: Vec<f32>,
    over_ms: f32,
}

/// One of the run's longest updates and the systems it went on, longest first.
struct Slow {
    nth: usize,
    wall: f32,
    systems: Vec<(&'static str, f32)>,
}

const SLOWEST: usize = 5;
const SYSTEMS_NAMED: usize = 8;

fn keep_slowest(kept: &mut Vec<Slow>, nth: usize, wall: f32, ran: &[(&'static str, f32)]) {
    if kept.len() == SLOWEST && kept.last().is_some_and(|slow| slow.wall >= wall) {
        return;
    }
    let mut systems = ran.to_vec();
    systems.sort_by(|a, b| b.1.total_cmp(&a.1));
    systems.truncate(SYSTEMS_NAMED);
    kept.push(Slow { nth, wall, systems });
    kept.sort_by(|a, b| b.wall.total_cmp(&a.wall));
    kept.truncate(SLOWEST);
}

fn at(sorted: &[f32], share: f32) -> f32 {
    match sorted.len() {
        0 => 0.0,
        len => sorted[((len - 1) as f32 * share).round() as usize],
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scenario {
    Towns,
    Battle,
    Clash,
    March,
    Muster,
    Crowd,
    Event,
    Join,
    Cold,
}

impl Scenario {
    fn asked() -> Scenario {
        match knob("BENCH_SCENARIO", String::new()).as_str() {
            "battle" => Scenario::Battle,
            "clash" => Scenario::Clash,
            "march" => Scenario::March,
            "muster" => Scenario::Muster,
            "crowd" => Scenario::Crowd,
            "event" => Scenario::Event,
            "join" => Scenario::Join,
            "cold" => Scenario::Cold,
            _ => Scenario::Towns,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Scenario::Towns => "towns",
            Scenario::Battle => "battle",
            Scenario::Clash => "clash",
            Scenario::March => "march",
            Scenario::Muster => "muster",
            Scenario::Crowd => "crowd",
            Scenario::Event => "event",
            Scenario::Join => "join",
            Scenario::Cold => "cold",
        }
    }
}

fn met_in(pass: Option<Vec2>, apart: f32) -> Result<Vec2, String> {
    pass.ok_or_else(|| format!("clash: no pass found open {apart} across near {}", field()))
}

fn player(app: &mut App, n: usize, at: Vec2) -> Entity {
    app.world_mut()
        .spawn((
            PlayerId(9_000 + n as u64),
            PlayerName(format!("bench-{n}")),
            Outfit(n as u8),
            Health::full(1000),
            Position(at),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            ActionState::<PlayerInput>::default(),
            // Steered, as a joined player's body is: what streams the towns
            // and the roads round it.
            Driven,
        ))
        .id()
}

/// A crowd walker: its body, the towns it walks between, and which it is
/// bound for.
struct Walker {
    body: Entity,
    towns: [Vec2; 2],
    bound: usize,
}

/// Each walker a tick's walk on toward its town by the roads, and turned
/// round once there. Done between ticks, as a client's input would arrive:
/// the road it asks after is laid out here and not in the tick.
fn walk_on(app: &mut App, walkers: &mut [Walker], tick: f32) {
    let stride = rareicon_world::sheet::WALK_SPEED * tick;
    for walker in walkers {
        let Some(at) = app.world().get::<Position>(walker.body).map(|at| at.0) else {
            continue;
        };
        let goal = walker.towns[walker.bound];
        if at.distance(goal) < stride * 2.0 {
            walker.bound = 1 - walker.bound;
            continue;
        }
        let toward = rareicon_world::settle::network::building(|| {
            rareicon_world::journey::waypoint(at, goal)
        })
        .unwrap_or(goal);
        let heading = (toward - at).normalize_or_zero();
        if let Some(mut position) = app.world_mut().get_mut::<Position>(walker.body) {
            position.0 = at + heading * stride;
        }
        if let Some(mut velocity) = app.world_mut().get_mut::<Velocity>(walker.body) {
            velocity.0 = heading * rareicon_world::sheet::WALK_SPEED;
        }
    }
}

/// One update of the server and of everybody on it, held to the tick when
/// `paced`: how long the server's took, and the slowest client's, in ms.
fn step(app: &mut App, clients: &mut [BenchClient], paced: Option<Duration>) -> (f32, f32) {
    let began = std::time::Instant::now();
    app.update();
    let wall = began.elapsed().as_secs_f32() * 1000.0;
    let client = clients
        .iter_mut()
        .map(BenchClient::pump)
        .fold(0.0, f32::max);
    if let Some(rest) = paced.and_then(|tick| tick.checked_sub(began.elapsed())) {
        std::thread::sleep(rest);
    }
    (wall, client)
}

/// Every system's allocations counted beside its time.
#[global_allocator]
static HEAP: bevy_span_clock::Counting = bevy_span_clock::Counting;

/// Tiles nobody has been near, far apart.
const FAR: [IVec2; 4] = [
    IVec2::new(3_000, -2_600),
    IVec2::new(-5_200, 4_100),
    IVec2::new(6_100, 5_200),
    IVec2::new(-7_000, -3_800),
];

fn digest_of(what: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut digest = DefaultHasher::new();
    what.hash(&mut digest);
    digest.finish()
}

/// How many generated places stand, and a digest of their houses.
fn places_standing(world: &mut World) -> (usize, u64) {
    let mut houses = rareicon_server::census::houses(world);
    let digest = digest_of(&houses);
    houses.dedup_by_key(|(region, ..)| *region);
    (houses.len(), digest)
}

/// Arrivals on a server that has only just started, one line each.
fn cold(app: &mut App, players: usize, tick: Duration) {
    let tile = rareicon_world::TILE_SIZE as f32;
    let watched = Duration::from_secs_f32(knob("BENCH_SETTLE_SECS", 10.0));
    let bodies: Vec<Entity> = (0..players)
        .map(|nth| player(app, nth, Vec2::new(nth as f32 * 24.0, 0.0)))
        .collect();
    let far = bodies.iter().zip(FAR).map(|(body, at)| (Some(*body), at));
    for (moved, to) in std::iter::once((None, IVec2::ZERO)).chain(far) {
        if let Some(mut at) = moved.and_then(|body| app.world_mut().get_mut::<Position>(body)) {
            at.0 = to.as_vec2() * tile;
        }
        let began = std::time::Instant::now();
        let (mut longest, mut over, mut updates) = (0.0_f32, 0, 0);
        let (mut standing, mut settled) = (places_standing(app.world_mut()), 0.0);
        let mut slowest = Vec::new();
        let mut last = 0.0;
        while began.elapsed() < watched {
            let (wall, _) = step(app, &mut [], Some(tick));
            // Spans close at the next update's `First`.
            if updates > 0 {
                keep_slowest(
                    &mut slowest,
                    updates - 1,
                    last,
                    &app.world().resource::<FrameSpans>().systems,
                );
            }
            last = wall;
            updates += 1;
            longest = longest.max(wall);
            over += u32::from(wall > tick.as_secs_f32() * 1000.0);
            let now = places_standing(app.world_mut());
            if now != standing {
                (standing, settled) = (now, began.elapsed().as_secs_f32());
            }
        }
        let (places, digest) = standing;
        let airborne = rareicon_server::census::airborne(app.world_mut());
        let (troops, posts) = (airborne.len(), digest_of(&airborne));
        println!(
            "{{\"scenario\":\"cold\",\"players\":{players},\"arrival\":[{},{}],\"longest_ms\":{longest:.1},\"over_tick\":{over},\"updates\":{updates},\"places\":{places},\"places_up_s\":{settled:.2},\"digest\":\"{digest:016x}\",\"airborne\":{troops},\"airborne_digest\":\"{posts:016x}\"}}",
            to.x, to.y,
        );
        for slow in slowest.iter().take(2) {
            let named: Vec<String> = (slow.systems.iter().take(3))
                .map(|(system, ms)| format!("{system} {ms:.1}"))
                .collect();
            eprintln!(
                "  update {} {:.1} ms: {}",
                slow.nth,
                slow.wall,
                named.join(", ")
            );
        }
    }
}

fn main() {
    if let Ok(seed) = std::env::var("BENCH_SEED") {
        let seed = seed.parse().expect("BENCH_SEED: a seed");
        rareicon_world::realm::enter(rareicon_world::realm::Realm::of(seed));
    }
    let scenario = Scenario::asked();
    let players: usize = knob(
        "BENCH_PLAYERS",
        match scenario {
            Scenario::Crowd => 64,
            Scenario::Towns => 8,
            Scenario::Cold => 4,
            Scenario::Battle
            | Scenario::Clash
            | Scenario::March
            | Scenario::Muster
            | Scenario::Event
            | Scenario::Join => 1,
        },
    );
    let n: usize = knob(
        "BENCH_N",
        match scenario {
            Scenario::Event => 2000,
            _ => 100,
        },
    );
    let apart: f32 = knob("BENCH_APART", 384.0);
    let pitch: f32 = knob("BENCH_PITCH", bench_world::SQUAD_PITCH);
    let banners: usize = knob("BENCH_BANNERS", usize::MAX);
    let wanted_clients: usize = knob("BENCH_CLIENTS", 0);
    let asked_cap = std::env::var("BENCH_BYTES_KBPS").ok();
    let cap = bench_budget::cap(asked_cap.as_deref(), wanted_clients).unwrap_or_else(|why| {
        eprintln!("{why}");
        std::process::exit(2);
    });
    let swinging = knob::<u8>("BENCH_SWING", 0) != 0;
    let ticks: usize = knob("BENCH_TICKS", 900);
    let warmup: usize = knob("BENCH_WARMUP", 300);
    let budget: f32 = knob("BENCH_BUDGET_MS", 2.0);
    let out: String = knob("BENCH_OUT", "target/rareicon-bench.jsonl".to_string());

    let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        // One fixed tick an update, however long the update took.
        .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(LogPlugin {
            // Systems' spans are bevy_ecs's at info: the rest kept quiet.
            filter: "warn,bevy_ecs=info".into(),
            custom_layer: span_clock,
            ..default()
        })
        .add_plugins(ServerPlugins {
            tick_duration: tick,
        })
        .add_plugins(RoomPlugin)
        .add_plugins(dim2::ProtocolPlugin)
        .add_plugins((RareiconServer, SpanClockPlugin));
    if matches!(
        scenario,
        Scenario::Clash | Scenario::March | Scenario::Muster
    ) {
        app.insert_resource(ArriveAt(field()));
    }
    if matches!(scenario, Scenario::March | Scenario::Muster) {
        app.insert_resource(WarMatch);
    }
    if let Some(sky) = held_sky() {
        app.insert_resource(dim2::Sky(sky));
    }
    if let Some(hour) = held_hour() {
        let day = rareicon_world::WorldTime::default().day();
        app.insert_resource(dim2::HeldHour(rareicon_world::WorldTime::on_day(day, hour)));
    }
    // Banners walk only in a war, and one under way is never mustered.
    if scenario == Scenario::March {
        rareicon_server::war::under_way(app.world_mut());
    }
    app.finish();
    app.cleanup();
    // As the deployed server runs, unless asked to set it against the
    // multi-threaded executor.
    if !knob("BENCH_PARALLEL", false) {
        on_one_thread(&mut app);
    }
    if scenario == Scenario::Cold {
        return cold(&mut app, players, tick);
    }
    let mut clients = bench_client::open(&mut app, wanted_clients, tick);
    let paced = (!clients.is_empty()).then_some(tick);

    // A player at the first post of each of the first towns.
    let mut towns = Vec::new();
    // Asked here, the squads would be laid out before the first tick, and a
    // muster is measured against a server still laying them out.
    let scouts = match scenario {
        Scenario::Muster => Vec::new(),
        _ => rareicon_world::squad::squads(),
    };
    for scout in scouts {
        if towns.iter().all(|(town, _)| *town != scout.town) {
            towns.push((scout.town, scout.post.at));
        }
    }
    if scenario == Scenario::Muster {
        towns.push((rareicon_world::settlement::settlements()[0].id, field()));
    }
    let mut walkers = Vec::new();
    let crowded = std::env::var_os("BENCH_N").is_some();
    let city = match scenario {
        Scenario::Event if !crowded => bench_world::nearest_city(towns[0].1, 24),
        _ => None,
    };
    let middle = match (scenario, city) {
        (Scenario::Event, Some((_, at))) => at,
        (Scenario::Event, None) => bench_world::biggest_town()
            .map(|(_, at)| at)
            .unwrap_or(towns[0].1),
        (Scenario::Clash, _) if knob("BENCH_PASS", 0_u8) == 1 => {
            match met_in(bench_world::pass_near(field(), apart / 2.0), apart) {
                Ok(gap) => {
                    eprintln!("clash: met in the pass at {gap}");
                    gap
                }
                Err(said) => {
                    eprintln!("{said}");
                    std::process::exit(2);
                }
            }
        }
        (Scenario::Clash | Scenario::March | Scenario::Muster, _) => field(),
        _ => towns[0].1,
    };
    if let Some((region, at)) = city {
        eprintln!("event: the city of region {region} at {at}");
    }
    let mut bodies = Vec::new();
    let from_the_start = match scenario {
        Scenario::Join => 0,
        _ => players,
    };
    for nth in 0..from_the_start {
        let (home, next) = (towns[nth % towns.len()].1, towns[(nth + 1) % towns.len()].1);
        let at = match scenario {
            Scenario::Towns => home + Vec2::new((nth / towns.len().max(1)) as f32 * 24.0, 0.0),
            Scenario::Crowd => home + Vec2::new((nth / towns.len().max(1)) as f32 * 12.0, 0.0),
            // Walked into the city once the warm-up is over.
            Scenario::Event if city.is_some() => home,
            Scenario::Battle
            | Scenario::Clash
            | Scenario::March
            | Scenario::Muster
            | Scenario::Event
            | Scenario::Join
            | Scenario::Cold => middle + Vec2::new(nth as f32 * 24.0, 0.0),
        };
        let body = player(&mut app, nth, at);
        bodies.push(body);
        if scenario == Scenario::Crowd {
            walkers.push(Walker {
                body,
                towns: [home, next],
                bound: 1,
            });
        }
    }
    let stride = tick.as_secs_f32();

    // Ticks run as fast as the machine allows here, so a warm-up counted in
    // ticks alone is over before the workers have laid out the world round
    // the players, and a fight asked of the near index waits behind them.
    let settle = Duration::from_secs_f32(knob("BENCH_SETTLE_SECS", 15.0));
    let started = std::time::Instant::now();
    let mut warmed = 0;
    while warmed < warmup || started.elapsed() < settle {
        walk_on(&mut app, &mut walkers, stride);
        step(&mut app, &mut clients, paced);
        warmed += 1;
    }
    bench_budget::warmed(clients.iter_mut().map(|client| &mut client.meter));
    match scenario {
        Scenario::Battle => {
            bench_world::battle(app.world_mut(), middle + Vec2::new(0.0, 120.0), n);
        }
        Scenario::Clash => {
            bench_world::clash(app.world_mut(), middle, n, apart, pitch, 0);
        }
        Scenario::March => {
            bench_world::clash(app.world_mut(), middle, n, apart, pitch, 0);
            bench_world::under_banners(app.world_mut(), apart, banners);
        }
        Scenario::Event if city.is_some() => {
            for body in &bodies {
                if let Some(mut at) = app.world_mut().get_mut::<Position>(*body) {
                    at.0 = middle;
                }
            }
        }
        Scenario::Event => {
            if let Some((town, _)) = bench_world::biggest_town() {
                bench_world::residents(app.world_mut(), town, n);
            }
        }
        Scenario::Join => {
            for nth in 0..players {
                bodies.push(player(
                    &mut app,
                    nth,
                    middle + Vec2::new(nth as f32 * 24.0, 0.0),
                ));
            }
        }
        Scenario::Towns | Scenario::Crowd | Scenario::Muster | Scenario::Cold => {}
    }
    let watcher = bodies[0];

    let mut runs: BTreeMap<&'static str, Ran> = BTreeMap::new();
    let mut tick_ms = Vec::with_capacity(ticks);
    let mut busy = Vec::with_capacity(ticks);
    let mut over_ticks = 0u32;
    let mut sent: Vec<Sent> = Vec::with_capacity(ticks);
    let mut wall_ms = Vec::with_capacity(ticks);
    let mut client_ms = Vec::with_capacity(ticks);
    let mut down: Vec<f32> = Vec::with_capacity(ticks);
    let mut rows_by_tick = Vec::with_capacity(ticks);
    let mut whole: BTreeMap<&'static str, (f32, f32)> = BTreeMap::new();
    // Allocations, bytes and the most allocations in one update, by system.
    let mut allocated: BTreeMap<&'static str, (u64, u64, u64)> = BTreeMap::new();
    let mut slowest: Vec<Slow> = Vec::new();
    let mut jitter = Jitter::default();
    bench_world::near_batches(app.world_mut());
    let squads_before = rareicon_world::squad::asked();
    for nth in 0..ticks {
        walk_on(&mut app, &mut walkers, stride);
        if swinging {
            bench_world::swing_at_beasts(app.world_mut(), &bodies);
            for client in &mut clients {
                client.cast(CastRequest {
                    spell: Spell::Heal,
                    toward: Vec2::X,
                    on: Some(TargetId::Player(9_000)),
                });
            }
        }
        let since = app.world().read_change_tick();
        let (wall, client) = step(&mut app, &mut clients, paced);
        jitter.watch(app.world_mut());
        wall_ms.push(wall);
        client_ms.push(client);
        let frame = app.world().resource::<FrameSpans>();
        // Spans close at the next update's `First`, so these are the last one's.
        if let Some(before) = nth.checked_sub(1) {
            keep_slowest(&mut slowest, before, wall_ms[before], &frame.systems);
        }
        for (system, ms) in &frame.systems {
            let row = whole.entry(*system).or_default();
            row.0 += *ms;
            row.1 = row.1.max(*ms);
        }
        for (system, count, bytes) in &frame.allocs {
            let row = allocated.entry(*system).or_default();
            row.0 += count;
            row.1 += bytes;
            row.2 = row.2.max(*count);
        }
        let (bytes, packets) = clients
            .first_mut()
            .map_or((0, 0), |client| client.meter.take());
        for client in clients.iter_mut().skip(1) {
            client.meter.take();
        }
        down.push(bytes as f32);
        let (up, left) = bench_world::war_left(app.world_mut(), middle, 1500.0);
        let (hp, fighting, off_worst, off_mean, first) = bench_world::war_shape(app.world_mut());
        let [broken_0, broken_1] = bench_world::war_broken(app.world_mut());
        let [holding_0, holding_1] = bench_world::war_holding(app.world_mut());
        let spans = app.world().resource::<TickSpans>();
        let spent = spans.ms;
        // Long only on a tick that copied a batch out: `near::gather` passes
        // while the last is with its worker, so this counts answers a second.
        let gather = spans
            .systems
            .iter()
            .find(|(system, _)| system.ends_with("near::gather"))
            .map_or(0.0, |(_, ms)| *ms);
        rows_by_tick.push(format!(
            "{{\"tick\":{nth},\"wall_ms\":{wall:.3},\"fixed_ms\":{spent:.3},\"client_ms\":{client:.3},\"bytes\":{bytes},\"packets\":{packets},\"soldiers\":{up},\"foes\":{left},\"first_side\":{first},\"hp\":{hp},\"fighting\":{fighting},\"off_worst\":{off_worst:.1},\"off_mean\":{off_mean:.1},\"broken\":[{broken_0},{broken_1}],\"holding\":[{holding_0},{holding_1}],\"gather_ms\":{gather:.4}}}"
        ));
        let at = app
            .world()
            .get::<Position>(watcher)
            .map_or(middle, |at| at.0);
        sent.push(bench_world::sent_to(app.world_mut(), at, since));
        let spans = app.world().resource::<TickSpans>();
        let over = spans.ms > budget;
        over_ticks += u32::from(over);
        tick_ms.push(spans.ms);
        if spans.ms > 0.0 {
            busy.push(spans.systems.iter().map(|(_, ms)| ms).sum::<f32>() / spans.ms);
        }
        for (system, ms) in &spans.systems {
            let ran = runs.entry(system).or_default();
            ran.ms.push(*ms);
            if over {
                ran.over_ms += *ms;
            }
        }
    }
    let (squads_asked, squads_laid) = rareicon_world::squad::asked();
    let squads_asked = (squads_asked - squads_before.0) as f32 / ticks.max(1) as f32;
    let squads_laid = squads_laid - squads_before.1;
    let realm_scouts = rareicon_world::squad::squads().len();
    let scout_bytes = std::mem::size_of::<rareicon_world::squad::Scout>();
    tick_ms.sort_by(f32::total_cmp);
    busy.sort_by(f32::total_cmp);
    wall_ms.sort_by(f32::total_cmp);
    client_ms.sort_by(f32::total_cmp);
    down.sort_by(f32::total_cmp);
    let tick_budget = 1000.0 / f32::from(TICK_HZ);
    let wall_over = wall_ms.iter().filter(|ms| **ms > tick_budget).count();
    let (batches, worst_gap) = bench_world::near_batches(app.world_mut());
    let batches_per_s = batches as f32 / ticks.max(1) as f32 * f32::from(TICK_HZ);
    let largest = clients.first().map_or(0, |client| client.meter.largest);
    let told = clients.first_mut().map_or(0, BenchClient::seen);

    let mut rows: Vec<(&'static str, f32, f32, f32, f32, usize, f32)> = runs
        .into_iter()
        .map(|(system, mut ran)| {
            ran.ms.sort_by(f32::total_cmp);
            let mean = ran.ms.iter().sum::<f32>() / ticks as f32;
            let worst = ran.ms.last().copied().unwrap_or(0.0);
            (
                system,
                mean,
                at(&ran.ms, 0.5),
                at(&ran.ms, 0.99),
                worst,
                ran.ms.len(),
                ran.over_ms,
            )
        })
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut bytes: Vec<f32> = sent.iter().map(|sent| sent.bytes as f32).collect();
    bytes.sort_by(f32::total_cmp);
    let seen = sent.iter().map(|sent| sent.bodies).sum::<usize>() as f32 / ticks.max(1) as f32;
    let mut weighted: Vec<f32> = sent.iter().map(|sent| sent.weighted).collect();
    weighted.sort_by(f32::total_cmp);
    let kbps = |bytes: &[f32]| {
        bytes.iter().sum::<f32>() / ticks.max(1) as f32 * f32::from(TICK_HZ) * 8.0 / 1000.0
    };
    let living = bench_world::residents_living(app.world_mut());
    let (asleep, hurt) = bench_world::fought(app.world_mut());
    let left = match scenario {
        Scenario::Battle => bench_world::beasts_near(app.world_mut(), middle, 400.0) as i64,
        _ => -1,
    };
    let summary = format!(
        "{{\"summary\":true,\"scenario\":\"{}\",\"players\":{players},\"n\":{n},\"ticks\":{ticks},\"budget_ms\":{budget},\"tick_p50_ms\":{:.4},\"tick_p99_ms\":{:.4},\"tick_worst_ms\":{:.4},\"busy_p50\":{:.2},\"busy_mean\":{:.2},\"over_budget_ticks\":{over_ticks},\"seen_bodies\":{seen:.1},\"sent_bytes_p50\":{},\"sent_bytes_p99\":{},\"sent_bytes_worst\":{},\"sent_kbps_mean\":{:.1},\"sent_weighted_p50\":{:.0},\"sent_weighted_kbps_mean\":{:.1},\"beasts_left\":{left},\"residents\":{living},\"asleep\":{asleep},\"scouts_hurt\":{hurt},\"wall_p50_ms\":{:.4},\"wall_p99_ms\":{:.4},\"wall_worst_ms\":{:.4},\"wall_over_tick\":{wall_over},\"clients\":{wanted_clients},\"client_p50_ms\":{:.4},\"client_worst_ms\":{:.4},\"down_bytes_p50\":{},\"down_bytes_p99\":{},\"down_bytes_worst\":{},\"down_kbps_mean\":{:.1},\"largest_packet\":{largest},\"client_told_bodies\":{told},\"near_batches_per_s\":{batches_per_s:.1},\"near_worst_gap_ticks\":{worst_gap},\"squads_asked_per_tick\":{squads_asked:.2},\"squads_laid\":{squads_laid},\"realm_scouts\":{realm_scouts},\"scout_bytes\":{scout_bytes}}}",
        scenario.name(),
        at(&tick_ms, 0.5),
        at(&tick_ms, 0.99),
        tick_ms.last().copied().unwrap_or(0.0),
        at(&busy, 0.5),
        busy.iter().sum::<f32>() / busy.len().max(1) as f32,
        at(&bytes, 0.5),
        at(&bytes, 0.99),
        bytes.last().copied().unwrap_or(0.0),
        kbps(&bytes),
        at(&weighted, 0.5),
        kbps(&weighted),
        at(&wall_ms, 0.5),
        at(&wall_ms, 0.99),
        wall_ms.last().copied().unwrap_or(0.0),
        at(&client_ms, 0.5),
        client_ms.last().copied().unwrap_or(0.0),
        at(&down, 0.5),
        at(&down, 0.99),
        down.last().copied().unwrap_or(0.0),
        kbps(&down),
    );
    let walked = jitter.summary();
    let mut lines = vec![summary.clone(), walked.clone()];
    for (system, mean, p50, p99, worst, ran, over) in &rows {
        lines.push(format!(
            "{{\"system\":{system:?},\"mean_ms\":{mean:.5},\"p50_ms\":{p50:.5},\"p99_ms\":{p99:.5},\"worst_ms\":{worst:.5},\"ticks\":{ran},\"over_budget_ms\":{over:.3}}}"
        ));
    }
    let mut whole: Vec<(&'static str, (f32, f32))> = whole.into_iter().collect();
    whole.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    for (system, (sum, worst)) in &whole {
        lines.push(format!(
            "{{\"update_system\":{system:?},\"mean_ms\":{:.5},\"worst_ms\":{worst:.5}}}",
            sum / ticks.max(1) as f32
        ));
    }
    let mut allocated: Vec<(&'static str, (u64, u64, u64))> = allocated.into_iter().collect();
    allocated.sort_by_key(|(_, (count, ..))| std::cmp::Reverse(*count));
    let each = |total: u64| total as f64 / ticks.max(1) as f64;
    for (system, (count, bytes, most)) in &allocated {
        lines.push(format!(
            "{{\"alloc_system\":{system:?},\"allocs_mean\":{:.1},\"bytes_mean\":{:.0},\"allocs_worst\":{most}}}",
            each(*count),
            each(*bytes)
        ));
    }
    lines.extend(rows_by_tick);
    if let Some(dir) = std::path::Path::new(&out).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match std::fs::File::create(&out) {
        Ok(mut file) => {
            for line in &lines {
                let _ = writeln!(file, "{line}");
            }
        }
        Err(why) => eprintln!("could not write {out}: {why}"),
    }

    println!("{summary}");
    println!("{walked}");
    println!(
        "{:>9} {:>9} {:>9} {:>9} {:>6}  system (by mean)",
        "mean", "p50", "p99", "worst", "in over"
    );
    for (system, mean, p50, p99, worst, _, over) in rows.iter().take(25) {
        println!("{mean:>9.4} {p50:>9.4} {p99:>9.4} {worst:>9.4} {over:>9.1}  {system}");
    }
    let mut by_over = rows.clone();
    by_over.sort_by(|a, b| b.6.total_cmp(&a.6));
    println!("\nmost of the over-budget ticks' time, ms summed over the run:");
    for (system, _, _, _, worst, _, over) in by_over.iter().take(10).filter(|row| row.6 > 0.0) {
        println!("{over:>9.1}  worst {worst:>8.4}  {system}");
    }
    println!("\nthe slowest updates, and what each spent it on:");
    for slow in &slowest {
        println!("{:>9.1}  update {}", slow.wall, slow.nth);
        for (system, ms) in &slow.systems {
            println!("{ms:>19.2}  {system}");
        }
    }
    println!("\nevery schedule, by mean:");
    for (system, (sum, worst)) in whole.iter().take(25) {
        println!("{:>9.4} {worst:>9.4}  {system}", sum / ticks.max(1) as f32);
    }
    println!("\nallocations an update, by mean count:");
    println!("{:>9} {:>11} {:>9}  system", "allocs", "bytes", "worst");
    for (system, (count, bytes, most)) in allocated.iter().take(25) {
        println!(
            "{:>9.1} {:>11.0} {most:>9}  {system}",
            each(*count),
            each(*bytes)
        );
    }
    println!("\nwritten to {out}");
    let down_kbps = kbps(&down);
    if bench_budget::over(cap, down_kbps) {
        eprintln!("over budget: {down_kbps:.1} kbps down, past BENCH_BYTES_KBPS");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slowest_updates_are_kept_longest_first() {
        let mut kept = Vec::new();
        for (nth, wall) in [1.0, 9.0, 3.0, 7.0, 5.0, 2.0, 8.0].into_iter().enumerate() {
            keep_slowest(&mut kept, nth, wall, &[("small", 0.1), ("big", wall)]);
        }
        let walls: Vec<f32> = kept.iter().map(|slow| slow.wall).collect();
        assert_eq!(walls, [9.0, 8.0, 7.0, 5.0, 3.0]);
        assert_eq!(kept[0].systems[0], ("big", 9.0));
    }

    #[test]
    fn a_clash_with_no_pass_is_not_met_in_one() {
        assert!(met_in(None, 96.0).unwrap_err().contains("no pass found"));
        assert_eq!(met_in(Some(Vec2::ONE), 96.0), Ok(Vec2::ONE));
    }
}
