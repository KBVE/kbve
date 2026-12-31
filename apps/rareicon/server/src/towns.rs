//! The generated places round every player, on entities as the baked ones
//! are, for the rules that query them. Each client lays out the same places
//! from their regions, so none is sent. See `rareicon_world::generated`.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_tasker::SpawnedTask;
use mmorpg_net::dim2::{Driven, Position};
use rareicon_world::generated::{self, Asker, GO_OUT};
use rareicon_world::settle::region_of;

pub struct TownsPlugin;

impl Plugin for TownsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laying>()
            .init_resource::<Sites>()
            .add_message::<generated::Regrown>()
            .add_systems(Update, (stream, forget_regrown).chain());
    }
}

/// This process is the deployed server, which is up with nobody on and has
/// workers to spare. Only `ListenPlugin` says so: a server inside the game
/// may have the frame's own thread for its workers.
#[derive(Resource)]
pub struct Deployed(pub(crate) ());

/// Places being laid out off the tick, by region: a town takes longer to lay
/// out than a tick has, so one is started as soon as a player might reach it.
#[derive(Resource, Default)]
struct Laying(HashMap<IVec2, SpawnedTask<()>>);

/// Where places stand being worked out off the tick: round each region a
/// player has come into, and round the regions the rules asked in and went
/// without.
#[derive(Resource, Default)]
struct Sites {
    round: HashMap<IVec2, SpawnedTask<()>>,
    wanted: Option<SpawnedTask<()>>,
}

impl Sites {
    fn work_out(&mut self, bodies: &[Vec2]) {
        self.round.retain(|_, task| !task.is_finished());
        for &at in bodies {
            if generated::sites_known(at, 1) {
                continue;
            }
            let home = region_of(rareicon_world::chunk::world_to_tile(at));
            self.round.entry(home).or_insert_with(|| {
                bevy_tasker::spawn(async move { generated::work_out_sites_round(at) })
            });
        }
        if self.wanted.as_ref().is_none_or(SpawnedTask::is_finished) {
            self.wanted = generated::take_wanted()
                .map(|home| bevy_tasker::spawn(async move { generated::work_out_wanted(home) }));
        }
    }
}

/// The roads of the provinces round them being worked out off the tick, by
/// province.
#[derive(Resource, Default)]
struct Roads(HashMap<IVec2, SpawnedTask<()>>);

/// Round the bodies players steer: a companion working far off does not
/// bring a town in on its own. With nobody here, what the next to arrive will
/// stand among is laid out ahead of them where the server is [`Deployed`], and
/// nothing is spawned.
fn stream(
    world: &mut World,
    steered: &mut QueryState<&Position, With<Driven>>,
    mut kept: Local<(Vec<Vec2>, Vec<IVec2>, Vec<IVec2>)>,
) {
    let (bodies, near, unbuilt) = &mut *kept;
    bodies.clear();
    bodies.extend(steered.iter(world).map(|at| at.0));
    let mut laying = world.remove_resource::<Laying>().unwrap_or_default();
    laying.0.retain(|_, task| !task.is_finished());
    let arrival = [world
        .get_resource::<crate::ArriveAt>()
        .map_or(crate::session::SPAWN, |at| at.0)];
    let ahead = bodies.is_empty() && world.contains_resource::<Deployed>();
    let about: &[Vec2] = if ahead { &arrival } else { bodies };
    world.resource_mut::<Sites>().work_out(about);
    // Those known so far: the rest are asked for again next tick.
    let _ = generated::within_into(about, GO_OUT, near);
    for &region in near.iter() {
        if !generated::is_ready(region) && !laying.0.contains_key(&region) {
            let task = bevy_tasker::spawn(async move { generated::make_ready(region) });
            laying.0.insert(region, task);
        }
    }
    // The roads round them too: a tick answers only from roads already worked
    // out, so a road's cutting through a cliff is never rock to a player.
    let mut roads = world.remove_resource::<Roads>().unwrap_or_default();
    roads.0.retain(|_, task| !task.is_finished());
    rareicon_world::settle::network::unbuilt_round(about, unbuilt);
    for &province in unbuilt.iter() {
        if !roads.0.contains_key(&province) {
            let task = bevy_tasker::spawn(async move {
                rareicon_world::settle::network::build(province);
            });
            roads.0.insert(province, task);
        }
    }
    world.insert_resource(roads);
    generated::stream(world, Asker::Server, bodies, |region| {
        !laying.0.contains_key(&region)
    });
    rareicon_world::bridge::stream(world, Asker::Server, bodies);
    world.insert_resource(laying);
    forget_streamed_out(world);
}

/// What is kept of a generated house -- its workshop's making, its purse, a
/// haul to or from it -- let go once its place has streamed out: kept, a
/// long-running server held every house it had ever loaded.
fn forget_streamed_out(world: &mut World) {
    if !world.contains_resource::<generated::Streamed>() {
        return;
    }
    world.resource_scope(|world, streamed: Mut<generated::Streamed>| {
        let gone = |key: rareicon_world::structures::HouseKey| {
            key.region
                .is_some_and(|region| streamed.get(region).is_none())
        };
        if let Some(mut beds) = world.get_resource_mut::<crate::stow::Beds>() {
            beds.forget_houses(gone);
        }
        if let Some(mut purses) = world.get_resource_mut::<crate::purse::Purses>() {
            purses.forget_houses(gone);
        }
        if let Some(mut hauls) = world.get_resource_mut::<crate::haul::Hauls>() {
            hauls.forget_houses(gone);
        }
    });
}

/// What was kept of a grown place's houses that no longer stand where they
/// stood let go, as if their place had streamed out: a household keeps its
/// home where its lot still stands.
fn forget_regrown(
    mut regrown: MessageReader<generated::Regrown>,
    beds: Option<ResMut<crate::stow::Beds>>,
    purses: Option<ResMut<crate::purse::Purses>>,
    hauls: Option<ResMut<crate::haul::Hauls>>,
) {
    let gone: Vec<(IVec2, u16)> = regrown
        .read()
        .flat_map(|regrown| regrown.gone.iter().map(|id| (regrown.region, *id)))
        .collect();
    if gone.is_empty() {
        return;
    }
    let gone = |key: rareicon_world::structures::HouseKey| {
        key.region
            .is_some_and(|region| gone.contains(&(region, key.id)))
    };
    if let Some(mut beds) = beds {
        beds.forget_moved(gone);
    }
    if let Some(mut purses) = purses {
        purses.forget_houses(gone);
    }
    if let Some(mut hauls) = hauls {
        hauls.forget_houses(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::generated::{Generated, Streamed, kept_site};
    use rareicon_world::settlement::Building;

    /// A grown place's houses that no longer stand where they stood are let
    /// go; one whose lot still stands keeps its household's state.
    #[test]
    fn a_grown_place_lets_go_of_the_houses_it_moved() {
        let region = (-3..=3)
            .flat_map(|y| (-3..=3).map(move |x| IVec2::new(x, y)))
            .find(|region| generated::place(*region).is_some_and(|place| place.houses.len() > 1))
            .expect("nothing builds near the spawn");
        let place = generated::place(region).unwrap();
        let (moved, stays) = (place.houses[0].house, place.houses[1].house);
        let town = rareicon_world::estate::Town::Region(region);
        let now = rareicon_world::WorldTime::from_days(2.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::stow::Beds>()
            .add_message::<generated::Regrown>()
            .add_systems(Update, forget_regrown);
        {
            let mut beds = app.world_mut().resource_mut::<crate::stow::Beds>();
            beds.move_out(&moved, town, now);
            beds.move_out(&stays, town, now);
        }
        app.world_mut().write_message(generated::Regrown {
            region,
            gone: vec![moved.id],
        });
        app.update();
        let beds = app.world().resource::<crate::stow::Beds>();
        assert!(
            beds.left_since(moved.key()).is_none(),
            "kept a house that moved"
        );
        assert!(
            beds.left_since(stays.key()).is_some(),
            "let go of one that stayed"
        );
    }

    /// A server whose next player arrives on `at`, a tile.
    fn arriving_at(at: IVec2) -> App {
        let mut app = App::new();
        app.add_plugins(TownsPlugin)
            .insert_resource(crate::ArriveAt(
                at.as_vec2() * rareicon_world::TILE_SIZE as f32,
            ));
        app
    }

    /// The deployed server's sockets, never opened: nothing here runs `Startup`.
    #[cfg(feature = "deploy")]
    fn deployed_at(at: IVec2) -> App {
        let mut app = arriving_at(at);
        app.add_plugins(crate::ListenPlugin);
        app
    }

    /// The provinces and the places a tick has set workers on.
    fn started(app: &App) -> (Vec<IVec2>, usize) {
        let roads = app.world().resource::<Roads>().0.keys().copied().collect();
        (roads, app.world().resource::<Laying>().0.len())
    }

    /// With nobody on, the ground the next to come arrives on is laid out,
    /// and no place on it is spawned.
    #[cfg(feature = "deploy")]
    #[test]
    fn the_arrival_is_laid_out_before_anybody_comes() {
        use rareicon_world::settle::{network, province_of};
        let at = IVec2::new(-9_000, 4_000);
        let home = province_of(at);
        let mut app = deployed_at(at);
        app.world_mut().run_schedule(Update);
        assert!(started(&app).0.contains(&home), "nobody was set on it");
        let began = std::time::Instant::now();
        while !network::is_built(home) {
            assert!(began.elapsed().as_secs() < 600, "no worker laid it out");
            app.world_mut().run_schedule(Update);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            app.world()
                .get_resource::<Streamed>()
                .is_none_or(|streamed| streamed.regions().next().is_none()),
            "a place spawned with nobody on"
        );
    }

    /// The server inside the game, offline or on a page without workers, is
    /// `RareiconServer` with no sockets: it lays nothing until somebody is on.
    #[test]
    fn a_server_inside_the_game_lays_nothing_with_nobody_on() {
        let at = IVec2::new(9_000, -4_000);
        let tile = rareicon_world::TILE_SIZE as f32;
        assert!(
            !rareicon_world::settle::network::is_built(rareicon_world::settle::province_of(at)),
            "laid already, so this shows nothing"
        );
        // Its sites known, so that they are not what the places wait on.
        generated::work_out_sites_round(at.as_vec2() * tile);
        assert!(generated::sites_known(at.as_vec2() * tile, 1));
        let mut app = arriving_at(at);
        for _ in 0..5 {
            app.update();
            assert_eq!(started(&app), (Vec::new(), 0));
        }
    }

    /// Whichever server it is, somebody on has the ground they stand on laid,
    /// and the arrival's waits.
    #[cfg(feature = "deploy")]
    #[test]
    fn a_players_own_ground_is_laid_and_not_the_arrivals() {
        use rareicon_world::settle::{network, province_of};
        let tile = rareicon_world::TILE_SIZE as f32;
        for (mut app, stood) in [
            (
                arriving_at(IVec2::new(9_000, 9_000)),
                IVec2::new(-9_000, -9_000),
            ),
            (
                deployed_at(IVec2::new(9_000, 9_000)),
                IVec2::new(-9_000, 9_000),
            ),
        ] {
            let body = stood.as_vec2() * tile;
            let mut wanted = Vec::new();
            network::unbuilt_round(&[body], &mut wanted);
            assert_eq!(wanted.first(), Some(&province_of(stood)));
            app.world_mut().spawn((Position(body), Driven));
            app.world_mut().run_schedule(Update);
            let (roads, _) = started(&app);
            assert!(roads.contains(&province_of(stood)));
            assert!(
                roads.iter().all(|province| wanted.contains(province)),
                "laid ground nobody stands near: {roads:?}"
            );
        }
    }

    fn standing(app: &App) -> Vec<IVec2> {
        let mut standing: Vec<IVec2> = app.world().resource::<Streamed>().regions().collect();
        standing.sort_by_key(|region| (region.y, region.x));
        standing
    }

    /// Somebody put down in country nobody has asked about: no tick works a
    /// site out, which panics here, a place already up stays while it is not
    /// known what is near, and then every place near them stands, the ones a
    /// thread that works them out finds.
    #[test]
    fn a_tick_works_out_no_site_and_takes_nothing_away_meanwhile() {
        use rareicon_world::settle::network::as_a_frame;
        let tile = rareicon_world::TILE_SIZE as f32;
        let region = (-3..=3)
            .flat_map(|y| (-3..=3).map(move |x| IVec2::new(x, y)))
            .find(|region| kept_site(*region).is_some())
            .expect("nothing builds near the spawn");
        let (low, high) = kept_site(region).unwrap().bounds();
        let mut app = App::new();
        app.add_plugins(TownsPlugin);
        let here = ((low + high) / 2).as_vec2() * tile;
        let body = app.world_mut().spawn((Position(here), Driven)).id();
        let tick = |app: &mut App| as_a_frame(|| app.world_mut().run_schedule(Update));
        crate::waits::answered("the place by the spawn", || {
            tick(&mut app);
            standing(&app).contains(&region).then_some(())
        });

        let cold = IVec2::new(3_000, -2_600).as_vec2() * tile;
        assert!(!generated::sites_known(cold, 1), "known already");
        app.world_mut().entity_mut(body).insert(Position(cold));
        tick(&mut app);
        assert!(
            standing(&app).contains(&region),
            "taken away before it was known what is near"
        );
        crate::waits::answered("the places far off, and the first gone", || {
            tick(&mut app);
            let mut near = Vec::new();
            (as_a_frame(|| generated::within_into(&[cold], generated::COME_IN, &mut near))
                && near.iter().all(|near| standing(&app).contains(near))
                && !standing(&app).contains(&region))
            .then_some(())
        });
        let mut near = Vec::new();
        assert!(generated::within_into(
            &[cold],
            generated::COME_IN,
            &mut near
        ));
        near.sort_by_key(|region| (region.y, region.x));
        assert!(
            !near.is_empty(),
            "nothing builds there, so this shows little"
        );
        assert_eq!(standing(&app), near);
        for region in near {
            let place = generated::place(region).expect("it stands");
            let mut built = app.world_mut().query::<(&Building, &Generated)>();
            let houses = (built.iter(app.world()))
                .filter(|(_, generated)| generated.region == region)
                .count();
            assert_eq!(houses, place.houses.len(), "an empty town at {region}");
        }
    }

    /// A player walking up to a generated place has it spawned, and walking
    /// far off has it despawned.
    #[test]
    fn a_place_comes_and_goes_with_the_player() {
        let region = (-3..=3)
            .flat_map(|y| (-3..=3).map(move |x| IVec2::new(x, y)))
            .find(|region| kept_site(*region).is_some())
            .expect("nothing builds near the spawn");
        let (low, high) = kept_site(region).unwrap().bounds();
        let tile = rareicon_world::TILE_SIZE as f32;
        let middle = ((low + high) / 2).as_vec2() * tile;
        let mut app = App::new();
        app.add_plugins(TownsPlugin);
        let body = app.world_mut().spawn((Position(middle), Driven)).id();
        // Laid out on a pool, where one runs, and spawned a tick after.
        crate::waits::answered("the place laid out and spawned", || {
            app.update();
            let streamed = app.world().resource::<Streamed>();
            streamed.get(region).is_some().then_some(())
        });
        let mut built = app.world_mut().query::<(&Building, &Generated)>();
        let houses = built
            .iter(app.world())
            .filter(|(_, generated)| generated.region == region)
            .count();
        assert_eq!(houses, generated::place(region).unwrap().houses.len());
        let far = middle + Vec2::splat(40.0 * 128.0 * tile);
        app.world_mut().entity_mut(body).insert(Position(far));
        app.update();
        assert!(app.world().resource::<Streamed>().get(region).is_none());
        let mut built = app.world_mut().query::<&Generated>();
        assert!(
            built
                .iter(app.world())
                .all(|generated| generated.region != region)
        );
    }
}
