//! The wind of a body nobody plays: spent and got back by `walk`'s own rule,
//! and kept on the server as `vitals::Fury` is. Nothing draws it, and as an
//! [`Energy`] it would go to every client in sight every tick it moved.

use bevy::prelude::*;
use lightyear::prelude::LocalTimeline;
use mmorpg_net::Energy;
use mmorpg_net::dim2::{Breath, Velocity, breathe_at, tick_of};
use rareicon_world::sheet::{NpcId, SCALE, Stats};

#[derive(Component, Debug, Clone, Copy, Deref, DerefMut)]
#[require(Breath)]
pub struct Lungs(pub Energy);

impl Lungs {
    /// A full pool by `sheet`; none for a row with no wind on it.
    pub fn of(sheet: Stats) -> Option<Lungs> {
        let most = sheet.max_ep.max(0) as u32 * SCALE;
        (most > 0).then(|| Lungs(Energy::full(most.min(u32::from(u16::MAX)) as u16)))
    }
}

/// The wind a body of row `npc` is raised with.
pub fn lungs_of(npc: NpcId) -> Option<Lungs> {
    Lungs::of(npc.sheet())
}

/// A tick of going, or of getting it back, for every body awake: most of them
/// are at a `continue` of their own in whatever walks them.
pub(crate) fn draw_breath(
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    mut bodies: Query<(&mut Lungs, &mut Breath, &Velocity), Without<crate::dormant::Dormant>>,
) {
    let (step, tick) = (time.delta_secs(), tick_of(timeline.as_deref(), &time));
    for (mut lungs, mut breath, velocity) in &mut bodies {
        breathe_at(&mut lungs.0, &mut breath, velocity.0, tick, step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::{CATCH_BREATH, RUN_SPEED};

    fn tick(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    /// Every body raised to fight or work has wind to spend: a row without it
    /// would never be asked, and run and swing for ever.
    #[test]
    fn every_row_of_the_watch_and_the_town_has_wind() {
        for scout in rareicon_world::squad::squads() {
            assert!(lungs_of(scout.npc).is_some(), "{}", scout.name);
        }
        for villager in rareicon_world::villagers::villagers().iter() {
            assert!(lungs_of(villager.npc).is_some(), "{}", villager.name);
        }
        assert!(Lungs::of(*rareicon_world::sheet::MINION).is_some());
    }

    /// A run spends it and a rest gives it back, as a player's pool; and it
    /// is no [`Energy`], which would go on the wire.
    #[test]
    fn a_run_spends_it_and_a_rest_gives_it_back() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(FixedUpdate, draw_breath);
        let who = app
            .world_mut()
            .spawn((Lungs(Energy::full(1200)), Velocity(Vec2::X * RUN_SPEED)))
            .id();
        tick(&mut app, 30);
        let spent = app.world().get::<Lungs>(who).unwrap().current;
        assert!(spent < 1200, "a run for nothing");
        assert!(
            app.world().get::<Energy>(who).is_none(),
            "an Energy to send"
        );

        app.world_mut().get_mut::<Velocity>(who).unwrap().0 = Vec2::ZERO;
        tick(&mut app, (CATCH_BREATH * 30.0) as usize + 30);
        assert!(app.world().get::<Lungs>(who).unwrap().current > spent);
    }
}
