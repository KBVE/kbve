//! The places this player has come into, kept on this machine by the land's
//! seed: the map marks what is in no other.

use std::collections::HashSet;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use rareicon_world::estate::Town;
use rareicon_world::settlement::{RowId, Settlement, settlements};
use rareicon_world::structures::Storey;
use rareicon_world::world_to_tile;

use crate::GameSet;
use crate::actor::player::Player;
use crate::front::WarSim;
use crate::settings;

const LOOKS_EVERY: Duration = Duration::from_secs(1);

/// `None` until this world's are read.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct Known(Option<HashSet<Town>>);

impl Known {
    #[cfg(test)]
    pub fn of(towns: impl IntoIterator<Item = Town>) -> Self {
        Self(Some(towns.into_iter().collect()))
    }

    pub fn towns(&self) -> impl Iterator<Item = Town> + '_ {
        self.0.iter().flatten().copied()
    }
}

pub struct KnownPlugin;

impl Plugin for KnownPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Known>().add_systems(
            Update,
            come_in
                .in_set(GameSet::Simulate)
                .run_if(on_timer(LOOKS_EVERY).and_then(not(resource_exists::<WarSim>))),
        );
        crate::front::on_leaving(app, forget);
    }
}

/// The next world may be on another seed's land.
fn forget(mut known: ResMut<Known>) {
    known.0 = None;
}

fn kept_as() -> String {
    format!("known:{:x}", rareicon_world::realm::current().seed)
}

/// A place flown over aboard an airship is not come into, as the server's
/// `visits` has it.
fn come_in(
    mut known: ResMut<Known>,
    player: Query<(&Transform, Option<&Storey>), With<Player>>,
    places: Query<&Settlement>,
) {
    let Ok((body, storey)) = player.single() else {
        return;
    };
    if known.0.is_none() {
        known.0 = Some(read(&settings::asked(&kept_as()).unwrap_or_default()));
    }
    if storey == Some(&Storey::ABOARD) {
        return;
    }
    let tile = world_to_tile(body.translation.truncate());
    let new: Vec<Town> = places
        .iter()
        .filter(|place| place.within(tile))
        .map(|place| place.town)
        .filter(|town| !known.towns().any(|had| had == *town))
        .collect();
    if new.is_empty() {
        return;
    }
    if let Some(towns) = known.0.as_mut() {
        towns.extend(new);
        settings::keep(&kept_as(), &written(towns));
    }
}

/// By a row's ref and a region's cell, which outlive a build.
fn written(towns: &HashSet<Town>) -> String {
    let mut names: Vec<String> = towns
        .iter()
        .filter_map(|town| match town {
            Town::Row(id) => settlements()
                .iter()
                .find(|row| row.id == *id)
                .map(|row| row.slug.clone()),
            Town::Region(at) => Some(format!("{},{}", at.x, at.y)),
        })
        .collect();
    names.sort();
    names.join(" ")
}

fn read(kept: &str) -> HashSet<Town> {
    kept.split_whitespace()
        .filter_map(|name| match name.split_once(',') {
            Some((x, y)) => Some(Town::Region(IVec2::new(x.parse().ok()?, y.parse().ok()?))),
            None => {
                let id = RowId::of(name);
                let laid = settlements().iter().any(|row| row.id == id);
                laid.then_some(Town::Row(id))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use rareicon_world::TILE_SIZE;

    use super::*;

    fn stand(app: &mut App, at: Vec2, storey: Storey) {
        let world = app.world_mut();
        let mut bodies = world.query_filtered::<Entity, With<Player>>();
        if let Ok(body) = bodies.single(world) {
            world.despawn(body);
        }
        world.spawn((Player, storey, Transform::from_translation(at.extend(0.0))));
        // On this thread, whose kept settings a test reads back.
        world.run_system_cached(come_in).expect("it runs");
    }

    fn towns(app: &App) -> Vec<Town> {
        app.world().resource::<Known>().towns().collect()
    }

    #[test]
    fn a_place_is_known_once_come_into_and_kept() {
        let row = settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("a row for rareford");
        let town = Town::Row(row.id);
        let middle = (row.origin.as_vec2() + row.extent.as_vec2() / 2.0) * TILE_SIZE as f32;
        let mut app = App::new();
        app.init_resource::<Known>();
        app.world_mut().spawn(Settlement::of(row, town));

        stand(&mut app, Vec2::splat(-1.0e6), Storey::GROUND);
        assert!(towns(&app).is_empty(), "known without going there");
        stand(&mut app, middle, Storey::ABOARD);
        assert!(towns(&app).is_empty(), "known from the air");
        stand(&mut app, middle, Storey::GROUND);
        assert_eq!(towns(&app), [town]);

        *app.world_mut().resource_mut::<Known>() = Known::default();
        stand(&mut app, Vec2::splat(-1.0e6), Storey::GROUND);
        assert_eq!(towns(&app), [town], "forgotten between runs");
    }

    #[test]
    fn a_kept_list_is_read_back_and_a_row_since_gone_left_out() {
        let towns = HashSet::from([
            Town::Row(RowId::of("rareford")),
            Town::Region(IVec2::new(-3, 12)),
        ]);
        assert_eq!(read(&written(&towns)), towns);
        assert_eq!(read("no-such-place 4,x"), HashSet::new());
    }
}
