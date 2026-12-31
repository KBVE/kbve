//! The pick-up flourish. What flies is a sprite copy of the drawing: the plant
//! itself is despawned by `harvest::pick` the frame the key goes down.

use crate::iso::Sprite;
use bevy::prelude::*;

use crate::GameSet;
use crate::scenery::flora::{self, Flora};

/// Seconds.
const FLIGHT: f32 = 0.45;

/// Fraction of the flight spent lifting; the rest shrinks into the bag.
const LIFTS_FOR: f32 = 0.45;

/// World units above the taker's foot; the figure is 47px tall.
const OVERHEAD: f32 = 56.0;

/// Not zero: a sprite scaled to nothing ends as a smear of filtered pixels.
const INTO_THE_BAG: f32 = 0.25;

/// Clear of the figure's whole layer stack, so it never sorts into the hair.
const IN_FRONT: f32 = crate::actor::memao::FIGURE_DEPTH * 2.0;

#[derive(Component)]
pub struct Pocketed {
    /// Followed live, so a taker who walks off mid-flight takes it along.
    who: Entity,
    from: Vec2,
    left: Timer,
}

/// Called directly by the picker: the `Harvest` message does not carry the
/// drawing.
pub fn pocket(commands: &mut Commands, flora: &Flora, drawing: usize, from: Vec2, who: Entity) {
    commands.spawn((
        Pocketed {
            who,
            from,
            left: Timer::from_seconds(FLIGHT, TimerMode::Once),
        },
        Sprite {
            image: flora.atlas.clone(),
            rect: Some(flora::cell_of(drawing)),
            ..default()
        },
        bevy::sprite::Anchor::BOTTOM_CENTER,
        Transform::from_translation(from.extend(flora::sort_z_at(from.y) + IN_FRONT)),
    ));
}

fn fly(
    time: Res<Time>,
    mut commands: Commands,
    mut flying: Query<(Entity, &mut Pocketed, &mut Sprite, &mut Transform)>,
    takers: Query<&Transform, Without<Pocketed>>,
) {
    for (what, mut pocketed, mut sprite, mut at) in &mut flying {
        if pocketed.left.tick(time.delta()).just_finished() {
            commands.entity(what).despawn();
            continue;
        }
        let gone = pocketed.left.fraction();

        // A despawned taker leaves it finishing where it was picked.
        let toward = takers
            .get(pocketed.who)
            .map(|taker| taker.translation.truncate())
            .unwrap_or(pocketed.from);

        let (lift, shrink) = match gone < LIFTS_FOR {
            true => (gone / LIFTS_FOR, 0.0),
            false => (1.0, (gone - LIFTS_FOR) / (1.0 - LIFTS_FOR)),
        };

        let held = toward + Vec2::new(0.0, OVERHEAD);
        let here = pocketed.from.lerp(held, ease(lift));
        // Shrinking while still overhead reads as thrown away, so it descends.
        let here = here.lerp(toward, shrink);

        let scale = 1.0 - (1.0 - INTO_THE_BAG) * shrink;
        at.translation = here.extend(flora::sort_z_at(toward.y) + IN_FRONT);
        at.scale = Vec3::new(scale, scale, 1.0);
        sprite.color = sprite.color.with_alpha(1.0 - shrink);
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}

pub struct PocketPlugin;

impl Plugin for PocketPlugin {
    fn build(&self, app: &mut App) {
        // After movement, or it trails a frame behind a walking taker.
        app.add_systems(Update, fly.in_set(GameSet::Camera));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, fly);

        let taker = app
            .world_mut()
            .spawn(Transform::from_xyz(0.0, 0.0, 0.0))
            .id();
        let flower = app
            .world_mut()
            .spawn((
                Pocketed {
                    who: taker,
                    from: Vec2::new(30.0, 0.0),
                    left: Timer::from_seconds(FLIGHT, TimerMode::Once),
                },
                Sprite::default(),
                Transform::from_xyz(30.0, 0.0, 0.0),
            ))
            .id();
        (app, taker, flower)
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    #[test]
    fn a_picked_flower_goes_up_before_it_goes_away() {
        let (mut app, _, flower) = flight();
        tick(&mut app, FLIGHT * LIFTS_FOR * 0.9);

        let at = app.world().get::<Transform>(flower).unwrap();
        assert!(
            at.translation.y > OVERHEAD * 0.5,
            "it was still on the ground at {}",
            at.translation.y
        );
        assert!(
            at.scale.x > 0.95,
            "it started shrinking before it was picked up"
        );
    }

    #[test]
    fn it_ends_up_small_and_gone() {
        let (mut app, _, flower) = flight();
        tick(&mut app, FLIGHT * 0.95);

        let at = app.world().get::<Transform>(flower).unwrap();
        let sprite = app.world().get::<Sprite>(flower).unwrap();
        assert!(at.scale.x < 0.5, "it never shrank");
        assert!(sprite.color.alpha() < 0.2, "it never faded");
        assert!(
            at.translation.y < OVERHEAD,
            "it folded away over the taker's head rather than into them"
        );

        tick(&mut app, FLIGHT);
        assert!(
            app.world().get_entity(flower).is_err(),
            "it is still in the world"
        );
    }

    #[test]
    fn it_follows_whoever_picked_it() {
        let (mut app, taker, flower) = flight();
        tick(&mut app, FLIGHT * 0.2);
        app.world_mut()
            .get_mut::<Transform>(taker)
            .unwrap()
            .translation
            .x = 200.0;
        tick(&mut app, FLIGHT * 0.2);

        let at = app.world().get::<Transform>(flower).unwrap();
        assert!(
            at.translation.x > 60.0,
            "it stayed at {} while the taker walked to 200",
            at.translation.x
        );
    }

    #[test]
    fn a_taker_who_vanished_does_not_take_it_anywhere() {
        let (mut app, taker, flower) = flight();
        app.world_mut().entity_mut(taker).despawn();
        tick(&mut app, FLIGHT * 0.5);

        let at = app.world().get::<Transform>(flower).unwrap();
        assert!(
            (at.translation.x - 30.0).abs() < 1.0,
            "it set off for {} with nobody to carry it",
            at.translation.x
        );
    }
}
