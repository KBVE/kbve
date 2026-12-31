//! The venom the server is ticking, shown as the venom this client draws.
//!
//! The server owns the course -- `vitals::strike` keeps off a body it owns --
//! and replicates it as the same [`Afflicted`] this end ticks offline, so all
//! this end adds is the arrival: `ailment::fester` flushes the ticks and the
//! HUD counts the time left off the component itself.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::GameSet;
use crate::actor::ailment::{Afflicted, Condition, MoteArt, arrive};
use crate::actor::vitals::Mirrored;

pub struct NetVenomPlugin;

impl Plugin for NetVenomPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow_venom.in_set(GameSet::Simulate));
    }
}

/// A course's end moves only when a dose lands, so a venom course ending
/// somewhere new is a dose; a bleed changing beside it is not.
fn follow_venom(
    mut seen: Local<HashMap<Entity, f64>>,
    mut commands: Commands,
    art: Option<Res<MoteArt>>,
    sent: Query<(Entity, &Afflicted), (Changed<Afflicted>, With<Mirrored>)>,
    mut gone: RemovedComponents<Afflicted>,
) {
    for who in gone.read() {
        seen.remove(&who);
    }
    for (who, sent) in sent.iter() {
        let Some(venom) = sent.course(Condition::Venom) else {
            seen.remove(&who);
            continue;
        };
        if seen.insert(who, venom.until) != Some(venom.until) {
            arrive(&mut commands, art.as_deref(), who);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::ailment::Flare;
    use rareicon_world::WorldTime;

    fn arena() -> App {
        let mut app = App::new();
        app.add_systems(Update, follow_venom);
        app
    }

    /// Whether the arrival flushed it this update, taking the flush off.
    fn arrived(app: &mut App, who: Entity) -> bool {
        app.world_mut().entity_mut(who).take::<Flare>().is_some()
    }

    #[test]
    fn a_dose_the_server_gives_is_drawn_once_and_again_on_the_next() {
        let mut app = arena();
        let now = WorldTime::default();
        let who = app
            .world_mut()
            .spawn((Afflicted::new(Condition::Venom, 2, now), Mirrored))
            .id();
        app.update();
        assert!(arrived(&mut app, who));

        app.update();
        assert!(
            !arrived(&mut app, who),
            "a course running was drawn as a dose"
        );

        app.world_mut().get_mut::<Afflicted>(who).unwrap().dose(
            Condition::Venom,
            3,
            WorldTime { elapsed: 1000.0 },
        );
        app.update();
        assert!(arrived(&mut app, who));
    }

    #[test]
    fn a_bleed_beside_the_venom_is_no_dose() {
        let mut app = arena();
        let now = WorldTime::default();
        let who = app
            .world_mut()
            .spawn((Afflicted::new(Condition::Venom, 2, now), Mirrored))
            .id();
        app.update();
        arrived(&mut app, who);
        app.world_mut()
            .get_mut::<Afflicted>(who)
            .unwrap()
            .dose(Condition::Bleed, 1, now);
        app.update();
        assert!(!arrived(&mut app, who), "a cut was drawn as venom");
    }
}
