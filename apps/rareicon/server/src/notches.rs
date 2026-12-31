//! How far into felling each standing tree somebody is.
//!
//! Not in the overlay: a notch is not a difference from generation worth
//! saving, and it goes the moment the tree does. Kept here so a second axe --
//! another player's or a companion's -- carries on from the first, and so
//! everybody draws the same notch.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Notch, Notched};
use rareicon_world::props::standing;

use crate::ground::Ground;
use crate::hours::Hours;

/// Blows struck, by the tile each trunk stands on.
///
/// Counted here and only here, never taken from a client: a player's swings
/// arrive as paced `DeedRequest`s, a companion's are struck by `labour`.
#[derive(Resource, Default)]
pub struct Notches {
    blows: HashMap<IVec2, u32>,
    moved: HashSet<IVec2>,
    paced: crate::cracks::Paced,
}

impl Notches {
    /// Whether a swing at `tile` by `who` at `now` would count; ask before
    /// charging for it.
    pub fn due(&self, who: Entity, tile: IVec2, now: f32) -> bool {
        self.paced.due(who, tile, now)
    }

    /// A player's swing at `tile`, counted unless it came faster than a swing
    /// can. The count it comes to.
    pub fn swing(&mut self, who: Entity, tile: IVec2, now: f32) -> u32 {
        if self.paced.take(who, tile, now) {
            return self.strike(tile);
        }
        self.struck(tile)
    }

    pub fn struck(&self, tile: IVec2) -> u32 {
        self.blows.get(&tile).copied().unwrap_or(0)
    }

    /// One more blow on `tile`, and the count it comes to.
    pub fn strike(&mut self, tile: IVec2) -> u32 {
        let blows = self.blows.entry(tile).or_default();
        *blows += 1;
        self.moved.insert(tile);
        *blows
    }

    pub fn left(&mut self, who: Entity) {
        self.paced.forget_link(who);
    }
}

#[derive(Component)]
struct NotchedUp;

pub struct NotchPlugin;

impl Plugin for NotchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Notches>().add_systems(
            Update,
            (hear_notches, forget_fallen, catch_up, keep_up).chain(),
        );
    }
}

/// Drained and dropped: the count is this end's own. Still on the wire so an
/// older client is not refused for sending it.
fn hear_notches(mut links: Query<&mut MessageReceiver<Notch>>) {
    for mut receiver in links.iter_mut() {
        receiver.receive().for_each(drop);
    }
}

fn forget_fallen(mut notches: ResMut<Notches>, ground: Res<Ground>, hours: Res<Hours>) {
    if !ground.is_changed() {
        return;
    }
    let gone: Vec<IVec2> = notches
        .blows
        .keys()
        .filter(|tile| !standing(&ground, **tile, hours.0))
        .copied()
        .collect();
    for tile in gone {
        notches.blows.remove(&tile);
        notches.paced.forget(tile);
    }
}

fn catch_up(
    mut commands: Commands,
    notches: Res<Notches>,
    mut arriving: Query<(Entity, &mut MessageSender<Notched>), Without<NotchedUp>>,
) {
    for (link, mut sender) in arriving.iter_mut() {
        for (tile, blows) in &notches.blows {
            sender.send::<GameChannel>(Notched {
                tile: *tile,
                blows: *blows,
            });
        }
        commands.entity(link).insert(NotchedUp);
    }
}

fn keep_up(mut notches: ResMut<Notches>, mut senders: Query<&mut MessageSender<Notched>>) {
    if notches.moved.is_empty() {
        return;
    }
    let notches = &mut *notches;
    let moved: Vec<Notched> = notches
        .moved
        .drain()
        .filter_map(|tile| notches.blows.get(&tile).map(|blows| (tile, *blows)))
        .map(|(tile, blows)| Notched { tile, blows })
        .collect();
    for mut sender in senders.iter_mut() {
        for notched in &moved {
            sender.send::<GameChannel>(*notched);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swing_a_tick_notches_no_faster_than_a_swing_can_land() {
        let mut notches = Notches::default();
        let who = Entity::from_raw_u32(1).unwrap();
        let tile = IVec2::new(4, 4);
        for tick in 0..30 {
            notches.swing(who, tile, tick as f32 / 30.0);
        }
        assert_eq!(notches.struck(tile), 3);
        assert_eq!(
            notches.strike(tile),
            4,
            "a companion's blow did not add to it"
        );
    }
}
