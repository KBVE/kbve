//! The ground taking itself back when nobody is playing against a server.
//!
//! Online the server lets go of a removal and says so in a patch; see
//! `net::ground`. Alone, the same rule -- `props::grown_back` -- is run here, so
//! a picked meadow comes back offline on the day it would online.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use rareicon_world::props::{grown_back, trunk_tile};

use crate::GameSet;
use crate::scenery::flora::Harvested;
use crate::scenery::mine::Mined;
use crate::scenery::tree::{Fed, Felled};
use crate::world::chunk::ChunkCoord;
use crate::world::clock::Clock;
use crate::world::scatter::Restream;

pub struct RegrowPlugin;

impl Plugin for RegrowPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Restream>().add_systems(
            Update,
            regrow
                .in_set(GameSet::Simulate)
                .run_if(not(resource_exists::<crate::net::Online>)),
        );
    }
}

fn regrow(
    clock: Res<Clock>,
    mut last: Local<Option<u32>>,
    mut harvested: ResMut<Harvested>,
    mut mined: ResMut<Mined>,
    mut felled: ResMut<Felled>,
    fed: Res<Fed>,
    mut restream: MessageWriter<Restream>,
) {
    let now = clock.0;
    if last.replace(now.day()) == Some(now.day()) {
        return;
    }
    let mut back = HashSet::new();
    let mut keep = |tile: IVec2, went: u32, fed: f32| {
        let gone = grown_back(tile, went, fed, now);
        if gone {
            back.insert(ChunkCoord::from_tile(tile));
        }
        !gone
    };
    harvested.0.retain(|tile, went| keep(*tile, *went, 0.0));
    mined.0.retain(|tile, went| keep(*tile, *went, 0.0));
    felled.0.retain(|cell, went| {
        keep(
            trunk_tile(*cell),
            *went,
            fed.0.get(cell).copied().unwrap_or_default(),
        )
    });
    for chunk in back {
        restream.write(Restream(chunk));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::WorldTime;
    use rareicon_world::props::{STUMP_DAYS, has_plant};

    #[test]
    fn a_picked_flower_comes_back_after_the_stump_days() {
        let flower = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| has_plant(*tile))
            .expect("no plant in a hundred and sixty thousand tiles");
        let mut app = App::new();
        app.insert_resource(Clock(WorldTime::from_days(3.0)))
            .insert_resource(Harvested(bevy::platform::collections::HashMap::from_iter(
                [(flower, 3)],
            )))
            .init_resource::<Mined>()
            .init_resource::<Felled>()
            .init_resource::<Fed>()
            .add_message::<Restream>()
            .add_systems(Update, regrow);
        app.update();
        assert!(app.world().resource::<Harvested>().0.contains_key(&flower));

        app.world_mut().resource_mut::<Clock>().0 = WorldTime::from_days((3 + STUMP_DAYS) as f64);
        app.update();
        assert!(
            !app.world().resource::<Harvested>().0.contains_key(&flower),
            "a flower picked alone never came back"
        );
    }
}
