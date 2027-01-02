//! What can be heard. Anything loud goes in here, and the horde comes to it.

use bevy::prelude::*;
use simgrid::float_move::WALK_SPEED;
use simgrid::proto::Tile;
use simgrid::{FloatMove, Floor, GridPos, Health, PlayerSlotTag};

use crate::horde::Zombie;

pub const RUN: i32 = 7;
pub const BLOW: i32 = 6;
pub const DUEL: i32 = 14;

#[derive(Resource, Default)]
pub struct Noises(pub Vec<(Tile, i32)>);

impl Noises {
    pub fn make(&mut self, at: Tile, reach: i32) {
        self.0.push((at, reach));
    }

    /// The nearest noise that carries to `from`.
    pub fn heard(&self, from: Tile) -> Option<Tile> {
        self.0
            .iter()
            .filter(|(at, reach)| at.chebyshev(from) <= *reach)
            .min_by_key(|(at, _)| at.chebyshev(from))
            .map(|(at, _)| *at)
    }
}

#[allow(clippy::type_complexity)]
pub fn listen(
    mut noises: ResMut<Noises>,
    players: Query<(&GridPos, &FloatMove, Option<&Floor>), With<PlayerSlotTag>>,
    struck: Query<(&GridPos, &Health), (With<Zombie>, Changed<Health>)>,
) {
    for (pos, step, floor) in &players {
        if floor.is_none_or(|f| f.0 == 0) && step.run && step.body.speed() > WALK_SPEED * 1.1 {
            noises.make(pos.tile, RUN);
        }
    }
    for (pos, hp) in &struck {
        if hp.hp < hp.max_hp {
            noises.make(pos.tile, BLOW);
        }
    }
}

pub fn hush(mut noises: ResMut<Noises>) {
    noises.0.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_noise_in_reach_is_heard() {
        let mut n = Noises::default();
        n.make(Tile::new(10, 0), 14);
        n.make(Tile::new(4, 0), 3);
        assert_eq!(n.heard(Tile::new(0, 0)), Some(Tile::new(10, 0)));
        assert_eq!(n.heard(Tile::new(2, 0)), Some(Tile::new(4, 0)));
        assert_eq!(n.heard(Tile::new(40, 0)), None);
    }
}
