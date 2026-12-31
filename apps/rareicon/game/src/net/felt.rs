//! A blow the server landed, felt on this end: a [`Struck`] for every drop in
//! a body's replicated health, so the number over its head, a rest broken off
//! and a temper roused answer a fight online as they do alone. Online nothing
//! raised one -- `vitals::strike` keeps off every body the server owns -- and
//! a fight showed nothing but a bar going down.

use bevy::prelude::*;
use mmorpg_net::Health as SentHealth;
use mmorpg_net::dim2::Beast;

use crate::GameSet;
use crate::actor::vitals::{Health, Struck};

/// The health a body was last seen with, so a drop can be told from news.
#[derive(Component)]
struct Felt(u16);

pub struct FeltPlugin;

impl Plugin for FeltPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, feel.in_set(GameSet::Simulate));
    }
}

/// A body whose health the server changed, and whatever draws it.
type Changed = (
    Entity,
    &'static SentHealth,
    Option<&'static mut Felt>,
    Option<&'static Children>,
    Has<Beast>,
);

fn feel(
    mut commands: Commands,
    mut struck: MessageWriter<Struck>,
    mut bodies: Query<Changed, bevy::ecs::query::Changed<SentHealth>>,
    art: Query<(), With<Health>>,
) {
    for (body, sent, felt, children, beast) in &mut bodies {
        let Some(mut felt) = felt else {
            // Health it arrived with is no blow anybody here saw.
            commands.entity(body).insert(Felt(sent.current));
            continue;
        };
        let was = felt.0;
        felt.0 = sent.current;
        if sent.current >= was {
            continue;
        }
        let pool = |current| crate::net::bodies::from_wire(current, sent.max).now();
        // A creature is drawn by its art, which is what carries the place a
        // number rises from and what its flinch answers on.
        let who = match beast {
            true => children
                .and_then(|children| children.iter().find(|child| art.contains(*child)))
                .unwrap_or(body),
            false => body,
        };
        struck.write(Struck {
            who,
            from: None,
            amount: pool(was).saturating_sub(pool(sent.current)),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn felt(app: &mut App) -> Vec<u32> {
        app.world_mut()
            .resource_mut::<Messages<Struck>>()
            .drain()
            .map(|blow| blow.amount)
            .collect()
    }

    /// A drop is felt as a blow of what it took; health a body arrived with,
    /// and health coming back, are not.
    #[test]
    fn a_drop_in_health_is_felt_and_nothing_else_is() {
        let mut app = App::new();
        app.add_message::<Struck>().add_systems(Update, feel);
        let body = app.world_mut().spawn(SentHealth::full(100)).id();
        app.update();
        assert!(felt(&mut app).is_empty(), "arriving was felt as a blow");

        app.world_mut().get_mut::<SentHealth>(body).unwrap().current = 70;
        app.update();
        let blows = felt(&mut app);
        assert_eq!(blows.len(), 1);
        assert!(blows[0] > 0);

        app.world_mut().get_mut::<SentHealth>(body).unwrap().current = 90;
        app.update();
        assert!(felt(&mut app).is_empty(), "mending was felt as a blow");
    }
}
