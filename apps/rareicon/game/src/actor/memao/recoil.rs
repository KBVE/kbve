//! A struck figure jolts back off the blow. The pack draws no hurt row, so
//! the rig is shoved rather than the body: where the body stands is the
//! simulation's, and online the server's.

use bevy::prelude::*;

use super::{Facing, MemaoAnim, MemaoRig};
use crate::actor::vitals::Struck;

/// World pixels a blow throws the figure.
const PUSH: f32 = 3.0;

/// Seconds it takes to come back.
const BACK_IN: f32 = 0.18;

/// On the rig only while it is coming back, so a crowd standing about costs
/// nothing.
#[derive(Component)]
pub(super) struct Recoil {
    away: Vec2,
    left: f32,
    /// What this last added to the rig, taken back before it adds again.
    drawn: Vec2,
}

pub(super) fn jolt(
    mut commands: Commands,
    mut landed: MessageReader<Struck>,
    bodies: Query<(&GlobalTransform, &Facing, &Children), With<MemaoAnim>>,
    at: Query<&GlobalTransform>,
    rigs: Query<Option<&Recoil>, With<MemaoRig>>,
) {
    for blow in landed.read() {
        let Ok((body, facing, children)) = bodies.get(blow.who) else {
            continue;
        };
        let Some(rig) = children.iter().find(|child| rigs.contains(*child)) else {
            continue;
        };
        let here = body.translation().truncate();
        let away = blow
            .from
            .and_then(|from| at.get(from).ok())
            .and_then(|from| (here - from.translation().truncate()).try_normalize())
            // Online the server names nobody, and a blow is mostly taken
            // from the way a body is turned.
            .unwrap_or_else(|| -facing.heading().normalize_or_zero());
        let drawn = rigs
            .get(rig)
            .ok()
            .flatten()
            .map_or(Vec2::ZERO, |recoil| recoil.drawn);
        commands.entity(rig).try_insert(Recoil {
            away,
            left: BACK_IN,
            drawn,
        });
    }
}

pub(super) fn come_back(
    mut commands: Commands,
    time: Res<Time>,
    mut rigs: Query<(Entity, &mut Recoil, &mut Transform)>,
) {
    for (rig, mut recoil, mut drawn) in &mut rigs {
        recoil.left -= time.delta_secs();
        let left = (recoil.left / BACK_IN).max(0.0);
        let off = recoil.away * PUSH * left * left;
        let step = off - recoil.drawn;
        drawn.translation.x += step.x;
        drawn.translation.y += step.y;
        recoil.drawn = off;
        if recoil.left <= 0.0 {
            commands.entity(rig).try_remove::<Recoil>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rigged(app: &mut App, at: Vec2) -> (Entity, Entity) {
        let body = app
            .world_mut()
            .spawn((
                MemaoAnim::default(),
                Facing::Front,
                GlobalTransform::from_translation(at.extend(0.0)),
            ))
            .id();
        let rig = app
            .world_mut()
            .spawn((MemaoRig, Transform::default(), ChildOf(body)))
            .id();
        (body, rig)
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    /// Thrown away from whoever struck it, the drawing alone, and back where
    /// it was once it has got over it.
    #[test]
    fn a_struck_figure_is_thrown_off_the_blow_and_comes_back() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Struck>()
            .add_systems(Update, (jolt, come_back).chain());
        let (body, rig) = rigged(&mut app, Vec2::ZERO);
        let striker = app
            .world_mut()
            .spawn(GlobalTransform::from_xyz(-20.0, 0.0, 0.0))
            .id();

        app.world_mut().write_message(Struck {
            who: body,
            from: Some(striker),
            amount: 5,
        });
        step(&mut app, 0.0);
        let thrown = app.world().get::<Transform>(rig).unwrap().translation;
        assert!(thrown.x > 0.0, "it was thrown at the blow: {thrown}");

        step(&mut app, BACK_IN);
        step(&mut app, 0.0);
        let back = app.world().get::<Transform>(rig).unwrap().translation;
        assert_eq!(back.truncate(), Vec2::ZERO);
        assert!(app.world().get::<Recoil>(rig).is_none());
    }

    /// Online a blow names nobody; it still lands.
    #[test]
    fn a_blow_from_nobody_still_jolts() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Struck>()
            .add_systems(Update, (jolt, come_back).chain());
        let (body, rig) = rigged(&mut app, Vec2::ZERO);

        app.world_mut().write_message(Struck {
            who: body,
            from: None,
            amount: 5,
        });
        step(&mut app, 0.0);
        let thrown = app.world().get::<Transform>(rig).unwrap().translation;
        assert_ne!(thrown.truncate(), Vec2::ZERO);
    }
}
