//! The ground's levels worked out ahead of whoever walks on it. A chunk's
//! levels are worked out the first time anything asks about a tile of it, and
//! that is more than a tick has: a creature wandering, a scout on its beat or
//! a body levelled for a fight stepped onto a chunk nobody had and the tick
//! that did took tens of milliseconds. So a body coming into a chunk has the
//! chunks round it worked out on a worker, and is a chunk ahead by the time it
//! walks on.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_tasker::SpawnedTask;
use mmorpg_net::dim2::Position;
use rareicon_world::chunk::ChunkCoord;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Working>()
            .add_systems(FixedUpdate, look_ahead);
    }
}

/// The chunk a body was last in, so it is asked about the chunks round it
/// only when it comes into a new one.
#[derive(Component)]
struct InChunk(IVec2);

/// Chunks being worked out on a worker.
#[derive(Resource, Default)]
struct Working(HashMap<IVec2, SpawnedTask<()>>);

fn look_ahead(
    mut commands: Commands,
    mut working: ResMut<Working>,
    mut bodies: Query<(Entity, &Position, Option<&mut InChunk>), Changed<Position>>,
) {
    working.0.retain(|_, task| !task.is_finished());
    for (body, at, was) in &mut bodies {
        let here = ChunkCoord::from_world(at.0).0;
        match was {
            Some(was) if was.0 == here => continue,
            Some(mut was) => was.0 = here,
            None => {
                commands.entity(body).insert(InChunk(here));
            }
        }
        for y in -1..=1 {
            for x in -1..=1 {
                let chunk = ChunkCoord(here + IVec2::new(x, y));
                if working.0.contains_key(&chunk.0) || rareicon_world::levels_worked(chunk) {
                    continue;
                }
                let task =
                    bevy_tasker::spawn(async move { rareicon_world::work_out_levels(chunk) });
                working.0.insert(chunk.0, task);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_coming_into_a_chunk_has_the_chunks_round_it_worked_out() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(TerrainPlugin);
        let far = Vec2::new(91_234.0, -57_321.0);
        app.world_mut().spawn(Position(far));
        let here = ChunkCoord::from_world(far);
        crate::waits::answered("the chunks round the body", || {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedUpdate);
            rareicon_world::levels_worked(ChunkCoord(here.0 + IVec2::ONE)).then_some(())
        });
    }
}
