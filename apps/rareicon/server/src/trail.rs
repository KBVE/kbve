//! Where each body that can be struck has stood over the last half second,
//! so a blow is judged against where its striker saw it.
//!
//! A striker sees everybody else a tenth of a second and half a round trip
//! late, and its blow reaches here half a round trip after that. Judged
//! against where the target stands now, a runner the striker plainly caught
//! had moved on, and the blow was turned away with nothing to show for it.
//! Held to [`KEPT`] ticks, it is generous to the striker by no more than that.

use bevy::prelude::*;
use mmorpg_net::Health;
use mmorpg_net::dim2::Position;

use crate::dormant::Dormant;

/// Ticks of where a body stood that are kept: half a second, as late as a
/// striker on a poor link sees anybody.
pub const KEPT: usize = 15;

/// The last [`KEPT`] places a body stood at the end of a tick.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Trail {
    at: [Vec2; KEPT],
    next: u8,
    filled: u8,
}

impl Trail {
    fn push(&mut self, at: Vec2) {
        self.at[usize::from(self.next)] = at;
        self.next = ((usize::from(self.next) + 1) % KEPT) as u8;
        self.filled = (usize::from(self.filled) + 1).min(KEPT) as u8;
    }

    /// Every place it has stood that is kept, in no order.
    pub fn points(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.at[..usize::from(self.filled)].iter().copied()
    }

    /// Where it stood `ago` ticks back, nought being the last tick's end.
    pub fn ago(&self, ago: usize) -> Option<Vec2> {
        (ago < usize::from(self.filled))
            .then(|| self.at[(usize::from(self.next) + KEPT - 1 - ago) % KEPT])
    }

    /// Where it stood from `slack` ticks either side of `ago` back.
    pub fn around(&self, ago: usize, slack: usize) -> impl Iterator<Item = Vec2> + '_ {
        (ago.saturating_sub(slack)..=ago + slack).filter_map(|back| self.ago(back))
    }
}

pub struct TrailPlugin;

impl Plugin for TrailPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(trailed)
            .add_systems(FixedPostUpdate, remember);
    }
}

fn trailed(added: On<Add<Health>>, mut commands: Commands) {
    commands.entity(added.entity).try_insert(Trail::default());
}

/// Where every body awake stood once this tick's walking is done.
fn remember(mut bodies: Query<(&Position, &mut Trail), Without<Dormant>>) {
    for (at, mut trail) in &mut bodies {
        trail.push(at.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kept for as many ticks as it holds, and no more.
    #[test]
    fn a_trail_keeps_its_last_places() {
        let mut trail = Trail::default();
        assert_eq!(trail.points().count(), 0);
        for step in 0..KEPT + 5 {
            trail.push(Vec2::new(step as f32, 0.0));
        }
        let mut kept: Vec<f32> = trail.points().map(|at| at.x).collect();
        kept.sort_by(f32::total_cmp);
        let first = 5.0;
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept[0], first, "an old place was kept");
    }

    /// Looked up by how many ticks back, the last tick nought.
    #[test]
    fn a_place_is_found_by_how_long_ago() {
        let mut trail = Trail::default();
        for step in 0..KEPT + 3 {
            trail.push(Vec2::new(step as f32, 0.0));
        }
        let last = (KEPT + 2) as f32;
        assert_eq!(trail.ago(0), Some(Vec2::new(last, 0.0)));
        assert_eq!(trail.ago(4), Some(Vec2::new(last - 4.0, 0.0)));
        assert_eq!(trail.ago(KEPT), None, "kept past what it holds");
        let around: Vec<f32> = trail.around(4, 1).map(|at| at.x).collect();
        assert_eq!(around, [last - 3.0, last - 4.0, last - 5.0]);
    }
}
