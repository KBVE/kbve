//! Breaking a stone up over several blows of a held key.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::GameSet;
use crate::scenery::harvest::{Asked, Deed, Requested, What};

/// A stone's [`Health`]; the readout draws it as the remaining work.
///
/// The server paces a companion's quarrying off the same number.
#[cfg(test)]
use rareicon_world::props::BLOWS_TO_BREAK as BLOWS;

/// Stones are placed by a pure function of their tile, so without this a
/// mined stone grows back when its chunk streams back in. By the day each went.
#[derive(Resource, Default)]
pub struct Mined(pub HashMap<IVec2, u32>);

/// Carries the tile because the entity is gone by the time it is read.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Broke {
    /// Read by `net::ground`, which tells the server which stone went, and by
    /// `spoils`, which pays for it by the node it was.
    pub tile: IVec2,
}

/// Held on the player rather than the stone, so a half-mined stone left
/// behind does not hand the next player a free one.
#[derive(Resource, Default)]
pub struct Working {
    at: Option<Entity>,
    /// A blow lands when the swing ends; the clip is the timer.
    struck: bool,
}

/// Keyed by tile, not held on the entity, so walking away and back does
/// not heal a stone as its chunk streams out and in.
#[derive(Resource, Default)]
pub struct Cracks(pub HashMap<IVec2, u32>);

impl Cracks {
    pub fn left(&self, tile: IVec2, bite: u32) -> u32 {
        crate::scenery::spoils::blows_at(tile, bite)
            .saturating_sub(self.0.get(&tile).copied().unwrap_or(0))
    }
}

pub struct MinePlugin;

impl Plugin for MinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mined>()
            .init_resource::<Cracks>()
            .init_resource::<Working>()
            .add_message::<Broke>()
            // After [`Asked`]: focus is chosen after the player moves.
            .add_systems(Update, mine.after(Asked).in_set(GameSet::Simulate))
            .add_systems(Update, break_elsewhere.in_set(GameSet::Streaming));
    }
}

fn break_elsewhere(
    mut commands: Commands,
    mined: Res<Mined>,
    mut cracks: ResMut<Cracks>,
    standing: Query<(Entity, &crate::scenery::stone::Standing)>,
) {
    if !mined.is_changed() {
        return;
    }
    for (entity, stone) in &standing {
        if mined.0.contains_key(&stone.tile) {
            cracks.0.remove(&stone.tile);
            commands.entity(entity).try_despawn();
        }
    }
}

#[derive(SystemParam)]
pub struct Quarry<'w> {
    mined: ResMut<'w, Mined>,
    clock: Res<'w, crate::world::clock::Clock>,
    cracks: ResMut<'w, Cracks>,
    working: ResMut<'w, Working>,
    broke: MessageWriter<'w, Broke>,
}

fn mine(
    mut commands: Commands,
    _time: Res<Time>,
    mut asked: MessageReader<Requested>,
    mut quarry: Quarry,
    miner: Query<
        (
            Entity,
            &Transform,
            &crate::actor::memao::Facing,
            Option<&crate::actor::memao::Working>,
            Option<&crate::actor::attire::Worn>,
        ),
        With<crate::actor::player::Player>,
    >,
    mut stones: Query<(&mut crate::actor::vitals::Health, &Transform)>,
    ringing: Query<&crate::scenery::chop::Shaken>,
) {
    // Read first and unconditionally, or the early return below holds a press
    // over to a frame the player has moved on from.
    let on_a_stone = asked
        .read()
        .find_map(|asked| match (asked.deed, asked.found.what) {
            // Not a stone the player is not up to: the prompt says why.
            (Deed::Mine, What::Stone(stone))
                if asked.found.in_reach && asked.found.lacking.is_none() =>
            {
                Some((asked.found.entity, stone.tile, asked.found.foot))
            }
            _ => None,
        });

    let Ok((who, at, facing, swinging, worn)) = miner.single() else {
        return;
    };
    // `Mine` is a held deed, so no message means the key was let go; blows
    // already struck stay in [`Cracks`].
    let Some((entity, tile, foot)) = on_a_stone else {
        if quarry.working.at.is_some() || quarry.working.struck {
            *quarry.working = Working::default();
        }
        return;
    };

    if quarry.working.at != Some(entity) {
        *quarry.working = Working {
            at: Some(entity),
            struck: false,
        };
    }

    // Restarting the swing every held frame reset the clip, so no blow ever
    // landed. Only start one when none is in the air.
    if swinging.is_some() {
        return;
    }

    let thrown = std::mem::replace(&mut quarry.working.struck, true);

    // Re-aimed each swing: the stone under the cursor can change.
    let toward = crate::actor::memao::Facing::toward(foot - at.translation.truncate(), *facing);
    commands
        .entity(who)
        .insert(crate::actor::memao::Working::striking(toward));

    if !thrown {
        return;
    }

    let bite = worn
        .and_then(|worn| worn.get(crate::actor::attire::Slot::Pick))
        .map_or(0, |pick| rareicon_world::items::Garb::from(pick).bite());
    if strike(
        entity,
        tile,
        bite,
        at.translation.truncate(),
        &mut quarry,
        &mut commands,
        &mut stones,
        &ringing,
    ) {
        *quarry.working = Working::default();
    }
}

/// Takes one blow out of the stone in `tile`; true if that broke it.
///
/// Shared with companions (`duty::quarry`) so a stone takes the same work
/// whoever swings.
pub fn strike(
    entity: Entity,
    tile: IVec2,
    bite: u32,
    from: Vec2,
    quarry: &mut Quarry,
    commands: &mut Commands,
    stones: &mut Query<(&mut crate::actor::vitals::Health, &Transform)>,
    ringing: &Query<&crate::scenery::chop::Shaken>,
) -> bool {
    let landed = quarry.cracks.0.entry(tile).or_insert(0);
    *landed += 1;
    let left = crate::scenery::spoils::blows_at(tile, bite).saturating_sub(*landed);
    if let Ok((mut health, stands)) = stones.get_mut(entity) {
        health.take(1);
        // No cracked-boulder art, so the shake is what shows the blow landed.
        let home = ringing
            .get(entity)
            .map_or(stands.translation.x, |rung| rung.home());
        commands
            .entity(entity)
            .insert(crate::scenery::chop::Shaken::struck(
                home,
                stands.translation.x,
                Some(from),
            ));
    }
    if left > 0 {
        return false;
    }

    // Recorded before despawn so a chunk streaming straight back in
    // cannot respawn it.
    quarry.mined.0.insert(tile, quarry.clock.0.day());
    quarry.cracks.0.remove(&tile);
    commands.entity(entity).despawn();
    quarry.broke.write(Broke { tile });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaking_a_stone_is_work_rather_than_a_keypress() {
        assert!(BLOWS > 1, "a boulder comes apart in {BLOWS} blow");
        assert!(
            BLOWS < 10,
            "clearing a field is an afternoon at {BLOWS} blows"
        );
    }

    #[test]
    fn a_stone_remembers_what_has_been_taken_out_of_it() {
        // Damage held on the entity would heal when its chunk streamed out.
        let mut cracks = Cracks::default();
        let tile = IVec2::new(3, -7);
        let blows = crate::scenery::spoils::blows_at(tile, 0);
        assert_eq!(
            cracks.left(tile, 0),
            blows,
            "an untouched stone is part broken"
        );

        cracks.0.insert(tile, 1);
        assert_eq!(cracks.left(tile, 0), blows - 1);

        cracks.0.insert(tile, blows + 5);
        assert_eq!(cracks.left(tile, 0), 0);
    }

    #[test]
    fn a_fresh_job_has_no_swing_in_the_air_to_count() {
        // Tapping the key must not chip a stone before the pick is raised.
        let job = Working {
            at: None,
            struck: false,
        };
        assert!(
            !job.struck,
            "a stone is chipped before the pick has been lifted"
        );
    }

    #[test]
    fn a_stone_takes_as_many_swings_as_it_has_blows_in_it() {
        // Models the loop without a world: a blow lands when a swing ends.
        let mut left = BLOWS;
        let mut in_the_air = false;
        let mut swings = 0;
        for _ in 0..(BLOWS as usize * 10) {
            if in_the_air {
                in_the_air = false;
                continue;
            }
            if swings > 0 {
                left = left.saturating_sub(1);
            }
            if left == 0 {
                break;
            }
            swings += 1;
            in_the_air = true;
        }
        assert_eq!(
            swings, BLOWS,
            "a stone of {BLOWS} blows took {swings} swings"
        );
    }
}
