//! The generated places round the player, on entities as the baked ones are:
//! laid out here from their regions, as the server lays out its own, and
//! never sent. See `rareicon_world::generated`.

use bevy::prelude::*;
use rareicon_world::generated::{self, Asker, GO_OUT};

use crate::GameSet;
use crate::actor::player::Player;
use crate::world::chunk::TILE_SIZE;
use crate::world::forge::Pending;

pub struct TownsPlugin;

impl Plugin for TownsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laying>()
            .init_resource::<Roads>()
            .init_resource::<Sites>()
            .init_resource::<Wanted>()
            .add_systems(Startup, warm)
            .add_systems(Update, stream.in_set(GameSet::Streaming));
    }
}

/// Places being laid out on a worker, by region. A town takes longer to lay
/// out than a frame has, so one is started as soon as the player might reach
/// it and spawned once it is done.
#[derive(Resource, Default)]
struct Laying(Pending<(), IVec2>);

/// The roads of the provinces round the player being worked out on a worker,
/// by province: a frame answers only from roads already worked out, so they
/// are worked out before the player walks among them.
#[derive(Resource, Default)]
struct Roads(Pending<(), IVec2>);

/// The sites round each region the player has stood in lately being worked
/// out on a worker, by region, and those regions: a frame asking what
/// anything stands on reads the sites round it.
#[derive(Resource, Default)]
struct Sites(Pending<(), IVec2>, Vec<IVec2>);

/// Those round the regions a frame asked in and went without, on a worker.
#[derive(Resource, Default)]
struct Wanted(Option<bevy_tasker::SpawnedTask<()>>);

impl Sites {
    fn ahead_of(&mut self, at: Vec2) {
        let home = rareicon_world::settle::region_of((at / TILE_SIZE as f32).floor().as_ivec2());
        if !self.1.contains(&home) {
            self.1.push(home);
            self.0.start(home, move || {
                generated::work_out_sites_round(at);
                crate::iso::warm_ground(at);
            });
        }
    }
}

/// The sites round where the player will stand, from the start: a world's
/// first frames ask what its carts and its camera stand on before there is a
/// player to stream round.
fn warm(mut sites: ResMut<Sites>) {
    sites.ahead_of(crate::actor::player::spawn_at());
}

/// [`stream`]'s lists, kept from frame to frame.
type Scratch = (Vec<Vec2>, Vec<IVec2>, Vec<IVec2>, Vec<IVec2>);

fn stream(
    world: &mut World,
    players: &mut QueryState<&Transform, With<Player>>,
    mut kept: Local<Scratch>,
) {
    let (bodies, homes, near, unbuilt) = &mut *kept;
    let pan = world
        .get_resource::<crate::actor::camera::Pan>()
        .map_or(Vec2::ZERO, |pan| pan.0);
    bodies.clear();
    bodies.extend(
        players
            .iter(world)
            .flat_map(|at| [at.translation.truncate(), at.translation.truncate() + pan]),
    );
    bodies.dedup();
    if bodies.is_empty() {
        bodies.extend(
            world
                .get_resource::<super::Watched>()
                .and_then(|watched| watched.0),
        );
    }
    let mut sites = world.resource_mut::<Sites>();
    sites.0.collect(usize::MAX);
    if !bodies.is_empty() {
        homes.clear();
        homes.extend(bodies.iter().map(|at| {
            rareicon_world::settle::region_of((*at / TILE_SIZE as f32).floor().as_ivec2())
        }));
        sites.1.retain(|was| {
            homes
                .iter()
                .any(|home| (*home - *was).abs().max_element() <= 1)
        });
    }
    for at in bodies.iter().copied() {
        sites.ahead_of(at);
    }
    let mut wanted = world.resource_mut::<Wanted>();
    if wanted.0.as_ref().is_none_or(|task| task.is_finished()) {
        wanted.0 = generated::take_wanted()
            .map(|home| bevy_tasker::spawn(async move { generated::work_out_wanted(home) }));
    }
    let mut laying = world.resource_mut::<Laying>();
    laying.0.collect(usize::MAX);
    // Nothing streamed, in or out, until the sites round every player are
    // worked out: asked cold, a frame works them out itself.
    let known = bodies.iter().all(|at| generated::sites_known(*at, 1));
    near.clear();
    if known {
        let _ = generated::within_into(bodies, GO_OUT, near);
    }
    for &region in near.iter() {
        if !generated::is_ready(region) {
            laying
                .0
                .start(region, move || generated::make_ready(region));
        }
    }
    let mut roads = world.resource_mut::<Roads>();
    roads.0.collect(usize::MAX);
    rareicon_world::settle::network::unbuilt_round(bodies, unbuilt);
    for &province in unbuilt.iter() {
        roads.0.start(province, move || {
            rareicon_world::settle::network::build(province);
        });
    }
    let laying = world.remove_resource::<Laying>().expect("just used");
    if known {
        generated::stream(world, Asker::Client, bodies, |region| {
            !laying.0.building(region)
        });
    }
    rareicon_world::bridge::stream(world, Asker::Client, bodies);
    world.insert_resource(laying);
}
