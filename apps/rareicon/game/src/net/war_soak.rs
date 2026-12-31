//! War Sim at a size the first battle does not offer, for `soak.sh`: a hosted
//! war joined with no menu, and `RAREICON_WAR_SOAK` units all told put on its
//! field once the commander stands there, two armies of soldiers behind the
//! muster's own lines that go for each other. `war::muster`'s own count toward
//! them. `RAREICON_WAR_FRAMES` names a file for every frame's length,
//! since the hitch log only keeps the ones past [`crate::hitch::MISSED`], with
//! how many baked figures turned to a new cell on it: a figure that stopped
//! animating draws just as fast.
//!
//! The server's half goes in by [`Listen`], as a lobby's does, which is the
//! one way to reach an app that lives on a thread of its own.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;

use bevy::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Beast, Soldier};
use rareicon_server::bench_world::{SQUAD_PITCH, clash};
use rareicon_server::war::field;
use rareicon_world::array::{self, SIDES};
use rareicon_world::squad::SCOUTS;

use super::host::Listen;
use crate::actor::memao::Whole;
use crate::front::{Hosting, WarSim};
use crate::iso::Sprite;

/// What `war::muster` stands on the field itself.
fn mustered() -> usize {
    usize::from(SIDES) * (usize::from(array::squads()) * SCOUTS + usize::from(array::generals()))
}

/// Server ticks from the commander's arrival to the battle: frames to compare
/// the battle's with, and a client that has settled.
const CALM: u32 = 450;

/// Pixels between the two raised armies: twice `war::muster`'s, so each
/// stands behind its own side's line.
const APART: f32 = 768.0;

pub struct WarSoakPlugin;

impl Plugin for WarSoakPlugin {
    fn build(&self, app: &mut App) {
        let Some(units) =
            crate::dev::asked("war_soak").and_then(|s| s.trim().parse::<usize>().ok())
        else {
            return;
        };
        let each = units.saturating_sub(mustered()) / 2;
        app.insert_resource(WarSim)
            .insert_resource(Hosting)
            .insert_resource(Listen(Arc::new(move |server: &mut App| {
                server.add_systems(Update, raiser(each));
            })));
        if let Some(path) = crate::dev::asked("war_frames")
            && let Ok(file) = File::create(path)
        {
            app.insert_resource(Frames(BufWriter::new(file)))
                .add_systems(Last, (record, census));
        }
    }
}

fn raiser(each: usize) -> impl FnMut(&mut World) {
    let mut calm = 0;
    move |world: &mut World| {
        if calm > CALM {
            return;
        }
        let mut players = world.query_filtered::<(), With<PlayerId>>();
        if players.iter(world).next().is_none() {
            return;
        }
        calm += 1;
        if calm > CALM {
            if each > 0 {
                clash(world, field(), each, APART, SQUAD_PITCH, array::squads());
            }
            info!("war soak: {each} a side raised");
        }
    }
}

#[derive(Resource)]
struct Frames(BufWriter<File>);

fn record(
    time: Res<Time<Real>>,
    soldiers: Query<(), With<Soldier>>,
    beasts: Query<(), With<Beast>>,
    everything: Query<()>,
    posed: Query<(), (With<Whole>, Changed<Sprite>)>,
    mut frames: ResMut<Frames>,
) {
    let _ = writeln!(
        frames.0,
        "{:.3} {:.3} {} {} {} {}",
        time.elapsed_secs_f64(),
        time.delta_secs_f64() * 1000.0,
        soldiers.iter().count(),
        beasts.iter().count(),
        everything.iter().count(),
        posed.iter().count(),
    );
    if time.elapsed_secs() as u32 != (time.elapsed_secs() - time.delta_secs()) as u32 {
        let _ = frames.0.flush();
    }
}

/// Seconds between counts of what the entities are.
const CENSUS_EVERY: f64 = 15.0;

/// What a body costs, by archetype: the whole-world count cannot say.
fn census(world: &mut World, mut next: Local<f64>) {
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + CENSUS_EVERY;
    let components = world.components();
    let mut rows: Vec<(usize, String)> = world
        .archetypes()
        .iter()
        .filter(|archetype| !archetype.is_empty())
        .map(|archetype| {
            let mut names: Vec<String> = archetype
                .components()
                .iter()
                .filter_map(|id| components.get_name(*id))
                .map(|name| name.shortname().to_string())
                .filter(|name| !CENSUS_NOISE.iter().any(|noise| name.starts_with(noise)))
                .collect();
            names.sort();
            (archetype.len() as usize, names.join(","))
        })
        .collect();
    rows.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    for (count, names) in rows.iter().take(24) {
        info!("war census {now:.0}s: {count} {names}");
    }
}

const CENSUS_NOISE: [&str; 6] = [
    "Transform",
    "GlobalTransform",
    "TransformTreeChanged",
    "InheritedVisibility",
    "ViewVisibility",
    "VisibilityClass",
];
