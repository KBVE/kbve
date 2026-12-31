//! The frame's order, set once. A plugin puts its systems in a [`Phase`]
//! rather than after another module's function.

use bevy::app::AnimationSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// `PreUpdate`: the story hearing input before the scene takes it.
    Listen,
    /// `Update`: what the cursor picked.
    Pick,
    /// `Update`: the starship rigged and posed before it is flown.
    Launch,
    /// `Update`: ships boarded and flown.
    Fly,
    /// `Update`: the crew put aboard.
    Board,
    /// `Update`: the player sat or held in a seat.
    Sit,
    /// `Update`: what follows from all of the above.
    React,
    /// `PostUpdate`: what the camera chases, set before it turns.
    Chase,
    /// `PostUpdate`: the orbit turned, followed and placed.
    Orbit,
    /// `PostUpdate`: what reads the placed camera.
    Framed,
    /// `PostUpdate`: joints moved after the animation.
    Bend,
    /// `PostUpdate`: the face takes the body's pose.
    Copy,
}

pub struct PhasePlugin;

impl Plugin for PhasePlugin {
    fn build(&self, app: &mut App) {
        use Phase::*;
        app.configure_sets(Update, (Pick, Launch, Fly, Board, Sit, React).chain())
            .configure_sets(
                PostUpdate,
                (Chase, Orbit, Framed)
                    .chain()
                    .before(TransformSystems::Propagate),
            )
            .configure_sets(
                PostUpdate,
                (Bend, Copy)
                    .chain()
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Ran(Vec<Phase>);

    fn mark(phase: Phase) -> impl FnMut(ResMut<Ran>) {
        move |mut ran: ResMut<Ran>| ran.0.push(phase)
    }

    #[test]
    fn phases_run_in_order_whatever_order_they_are_added() {
        use Phase::*;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(PhasePlugin)
            .init_resource::<Ran>();
        for phase in [React, Sit, Board, Fly, Launch, Pick] {
            app.add_systems(Update, mark(phase).in_set(phase));
        }
        for phase in [Framed, Orbit, Chase] {
            app.add_systems(PostUpdate, mark(phase).in_set(phase));
        }
        app.update();
        assert_eq!(
            app.world().resource::<Ran>().0,
            [Pick, Launch, Fly, Board, Sit, React, Chase, Orbit, Framed]
        );
    }
}
