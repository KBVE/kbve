//! Casting a line into deep water over a held key. Each cast is a swing the
//! rig draws and `net::toil` reports; what bites is the server's to say.

use bevy::prelude::*;

use crate::GameSet;
use crate::scenery::harvest::{Asked, Deed, Requested, What};

pub struct FishingPlugin;

impl Plugin for FishingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, cast.after(Asked).in_set(GameSet::Simulate));
    }
}

fn cast(
    mut commands: Commands,
    mut asked: MessageReader<Requested>,
    angler: Query<
        (
            Entity,
            &Transform,
            &crate::actor::memao::Facing,
            Has<crate::actor::memao::Working>,
        ),
        With<crate::actor::player::Player>,
    >,
) {
    let water = asked
        .read()
        .find_map(|asked| match (asked.deed, asked.found.what) {
            (Deed::Fish, What::Water) if asked.found.in_reach && asked.found.lacking.is_none() => {
                Some(asked.found.foot)
            }
            _ => None,
        });
    let (Some(water), Ok((who, at, facing, casting))) = (water, angler.single()) else {
        return;
    };
    // A cast lands when its swing ends; restarting it every held frame would
    // never let one finish.
    if casting {
        return;
    }
    let toward = crate::actor::memao::Facing::toward(water - at.translation.truncate(), *facing);
    commands
        .entity(who)
        .insert(crate::actor::memao::Working::striking(toward));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::harvest::Focused;

    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<Requested>().add_systems(Update, cast);
        let who = app
            .world_mut()
            .spawn((
                crate::actor::player::Player,
                Transform::default(),
                crate::actor::memao::Facing::Front,
            ))
            .id();
        (app, who)
    }

    fn asked(app: &mut App, lacking: Option<crate::scenery::harvest::Lacking>) {
        app.world_mut().write_message(Requested {
            deed: Deed::Fish,
            found: Focused {
                entity: Entity::PLACEHOLDER,
                foot: Vec2::new(0.0, 30.0),
                what: What::Water,
                in_reach: true,
                pointed: false,
                lacking,
            },
        });
        app.update();
    }

    #[test]
    fn a_held_key_at_the_water_casts() {
        let (mut app, who) = app();
        asked(&mut app, None);
        assert!(
            app.world()
                .get::<crate::actor::memao::Working>(who)
                .is_some()
        );
    }

    #[test]
    fn nothing_is_cast_without_a_rod() {
        let (mut app, who) = app();
        asked(
            &mut app,
            Some(crate::scenery::harvest::Lacking::Tool("a fishing rod")),
        );
        assert!(
            app.world()
                .get::<crate::actor::memao::Working>(who)
                .is_none()
        );
    }
}
