//! A day of the whole server with its players gone, and who came to harm in it.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use lightyear::prelude::RoomPlugin;
use lightyear::prelude::server::ServerPlugins;
use mmorpg_net::dim2::{Driven, PlayerInput, Position, Storey, Velocity};
use mmorpg_net::{Health, Outfit, PlayerId, PlayerName, TICK_HZ, dim2};
use rareicon_world::WorldTime;
use rareicon_world::chunk::world_to_tile;
use rareicon_world::settlement::RowId;

use crate::dormant::Dormant;
use crate::hours::Hours;
use crate::session::SlainBy;
use crate::trips::Travelling;
use crate::villagers::Lives;

/// A villager's health gone down: whose, the hour, the tile, by how much, and
/// what they were about.
#[derive(Debug)]
#[allow(dead_code)]
struct Harm {
    name: String,
    hour: f32,
    tile: IVec2,
    lost: u16,
    left: u16,
    blow: bool,
    asleep: bool,
    errand: Option<crate::trips::Errand>,
}

fn realm() -> App {
    let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(ServerPlugins {
            tick_duration: tick,
        })
        .add_plugins(RoomPlugin)
        .add_plugins(dim2::ProtocolPlugin)
        .add_plugins(crate::RareiconServer);
    app.finish();
    app.cleanup();
    // As the server runs, and in under half the time.
    crate::on_one_thread(&mut app);
    app
}

fn player(app: &mut App, at: Vec2) -> Entity {
    app.world_mut()
        .spawn((
            PlayerId(9_001),
            PlayerName("visitor".into()),
            Outfit(0),
            Health::full(1000),
            Position(at),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
            Driven,
        ))
        .id()
}

/// Every harm to `town`'s villagers over `days`, how many of them there are,
/// and who set out on each journey.
fn harms(app: &mut App, town: RowId, days: f64) -> (Vec<Harm>, usize, Vec<String>) {
    let mut bodies = app.world_mut().query::<(
        Entity,
        &Lives,
        &Health,
        &Position,
        Option<&SlainBy>,
        Has<Dormant>,
        Option<&Travelling>,
    )>();
    let mut was: HashMap<Entity, (u16, bool)> = HashMap::default();
    let (mut found, mut journeys) = (Vec::new(), Vec::new());
    let until = app.world().resource::<Hours>().0.days() + days;
    while app.world().resource::<Hours>().0.days() < until {
        app.update();
        let hour = (app.world().resource::<Hours>().0.days().fract() * 24.0) as f32;
        for (body, lives, health, at, by, asleep, travelling) in bodies.iter(app.world()) {
            if lives.0.settlement != town {
                continue;
            }
            let before = was.insert(body, (health.current, travelling.is_some()));
            let Some((had, away)) = before else {
                continue;
            };
            if !away && travelling.is_some() {
                journeys.push(lives.0.name.to_string());
            }
            if health.current < had {
                found.push(Harm {
                    name: lives.0.name.to_string(),
                    hour,
                    tile: world_to_tile(at.0),
                    lost: had - health.current,
                    left: health.current,
                    blow: by.is_some(),
                    asleep,
                    errand: travelling.map(|on| on.errand),
                });
            }
        }
    }
    (found, was.len(), journeys)
}

fn rareford() -> (RowId, Vec2) {
    let row = rareicon_world::settlement::settlements()
        .iter()
        .find(|row| row.id == RowId::of("rareford"))
        .expect("Rareford");
    let middle = row.origin.as_vec2() + row.extent.as_vec2() / 2.0;
    (row.id, middle * rareicon_world::TILE_SIZE as f32)
}

/// Rareford peopled by a player who then either goes or stays.
fn a_day(stays: bool) -> Vec<Harm> {
    let (town, middle) = rareford();
    let mut app = realm();
    app.insert_resource(Hours(WorldTime::from_days(3.0)));
    let visitor = player(&mut app, middle);
    for _ in 0..90 {
        app.update();
    }
    if !stays {
        app.world_mut().despawn(visitor);
    }
    let (found, people, journeys) = harms(&mut app, town, 1.0);
    let oakes = journeys.iter().filter(|who| who.contains(" Oakes"));
    println!(
        "{people} people, {} journeys, {} of them by the Oakes",
        journeys.len(),
        oakes.count()
    );
    assert!(people > 0 && !journeys.is_empty(), "nobody went anywhere");
    found
}

#[test]
fn nobody_of_rareford_is_hurt_in_a_day_with_nobody_online() {
    let found = a_day(false);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
#[ignore = "a day with the town awake, two minutes: cargo test -- --ignored"]
fn nobody_of_rareford_is_hurt_in_a_day_watched() {
    let found = a_day(true);
    assert!(found.is_empty(), "{found:#?}");
}
