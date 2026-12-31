//! This end's half of `rareicon_world::estate`: following the swaps made of
//! what stands, and, playing alone with no server to ask, making them.
//!
//! `RAREICON_SWAP` (`rareicon:swap` on the page) asks for swaps as a game
//! alone starts, written as `Swap::parse` reads them, or `RAREICON_SWAP_AT`
//! that many seconds in. Online, or hosting, the server is asked instead and
//! this end only follows. Who holds a town, `rareicon_world::faction`, is
//! followed and made the same way; `RAREICON_SEIZE` (`rareicon:seize`) gives
//! one to a faction, written `town:faction`.

use bevy::prelude::*;
use rareicon_world::estate::{
    self, Bodies, Following, Rebuild, RebuildWay, Rebuilt, Refusal, WayRebuilt, WayRefusal,
    rebuild, rebuild_ways,
};

use rareicon_world::bridge::{BridgeRebuilt, rebuild_bridges};
use rareicon_world::faction::{Holding, HoldingPlugin, Seize, SeizeRefused, seize};

use crate::actor::player::Player;
use crate::net::Online;
use crate::world::route::Trails;

pub struct EstatePlugin;

impl Plugin for EstatePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<estate::EstatePlugin>() {
            app.add_plugins(estate::EstatePlugin);
        }
        if !app.is_plugin_added::<HoldingPlugin>() {
            app.add_plugins(HoldingPlugin);
        }
        let alone = not(resource_exists::<Online>);
        app.add_systems(
            Update,
            (
                (
                    ask_from_the_page,
                    bodies,
                    rebuild,
                    rebuild_ways,
                    rebuild_bridges,
                    seize,
                )
                    .chain()
                    .before(Following)
                    .before(Holding)
                    .run_if(alone),
                refused,
                refused_seizures,
            ),
        )
        .add_systems(Update, forget_trails.after(Following))
        // A town's bridges are laid over its river, which the drainage says.
        .configure_sets(Update, Following.run_if(crate::world::ground_ready));
    }
}

fn bodies(mut held: ResMut<Bodies>, bodies: Query<&Transform, With<Player>>) {
    held.0.clear();
    held.0
        .extend(bodies.iter().map(|at| at.translation.truncate()));
}

fn ask_from_the_page(
    time: Res<Time>,
    mut asked_yet: Local<bool>,
    mut asked: MessageWriter<Rebuild>,
    mut asked_ways: MessageWriter<RebuildWay>,
    mut seized: MessageWriter<Seize>,
) {
    let due = crate::dev::asked("swap_at")
        .and_then(|at| at.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    if *asked_yet || time.elapsed_secs() < due {
        return;
    }
    *asked_yet = true;
    if let Some(said) = crate::dev::asked("seize") {
        match Seize::parse(&said) {
            Ok(seize) => {
                info!("asked by RAREICON_SEIZE: {seize:?}");
                seized.write(seize);
            }
            Err(why) => warn!("RAREICON_SEIZE is not a seizure: {why}"),
        }
    }
    let Some(said) = crate::dev::asked("swap") else {
        return;
    };
    match rareicon_world::streets::parse_all(&said) {
        Ok((swaps, ways)) => {
            for swap in swaps {
                info!("asked by RAREICON_SWAP: {swap:?}");
                asked.write(Rebuild(swap));
            }
            for swap in ways {
                info!("asked by RAREICON_SWAP: {swap:?}");
                asked_ways.write(RebuildWay(swap));
            }
        }
        Err(why) => warn!("RAREICON_SWAP is not a swap: {why}"),
    }
}

fn refused(mut refused: MessageReader<Refusal>, mut ways: MessageReader<WayRefusal>) {
    for refusal in refused.read() {
        warn!("swap refused: {:?}: {:?}", refusal.swap, refusal.why);
    }
    for refusal in ways.read() {
        warn!("way swap refused: {:?}: {:?}", refusal.swap, refusal.why);
    }
}

fn refused_seizures(mut refused: MessageReader<SeizeRefused>) {
    for refusal in refused.read() {
        warn!("seizure refused: {:?}: {:?}", refusal.seize, refusal.why);
    }
}

/// A field spread before a swap leads through walls that have moved.
fn forget_trails(
    mut rebuilt: MessageReader<Rebuilt>,
    mut relaid: MessageReader<WayRebuilt>,
    mut bridged: MessageReader<BridgeRebuilt>,
    mut regrown: MessageReader<rareicon_world::generated::Regrown>,
    trails: Option<ResMut<Trails>>,
) {
    if rebuilt.read().count()
        + relaid.read().count()
        + bridged.read().count()
        + regrown.read().count()
        > 0
        && let Some(mut trails) = trails
    {
        trails.forget();
    }
}
