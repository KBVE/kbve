//! What the game is showing, and what the player is doing in play. The
//! play phases run only while the world does: in play, or behind the title.

use bevy::prelude::*;

use super::Phase;

/// Where the player is: at the title, playing, paused, or in the museum.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Screen {
    #[default]
    Title,
    Playing,
    Paused,
    Museum,
}

impl Screen {
    /// Whether the game is played or paused, not behind the title or museum.
    pub fn in_game(self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }

    fn first() -> Self {
        let set = |name: &str| crate::base::dev::get(name).is_some_and(|v| v != "0");
        match () {
            _ if set("RENTEARTH_MUSEUM") => Self::Museum,
            _ if crate::base::dev::get("RENTEARTH_MENU").is_some_and(|v| v == "1") => Self::Title,
            _ if crate::base::dev::get("RENTEARTH_MENU").is_some_and(|v| v == "0")
                || crate::base::dev::set("RENTEARTH_SHOT") =>
            {
                Self::Playing
            }
            _ => Self::Title,
        }
    }
}

/// What the player is doing in play, kept through a pause; set by
/// `craft::mode`.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Screen = Screen::Playing | Screen::Paused)]
pub enum Mode {
    #[default]
    OnFoot,
    Seated,
    Piloting,
    Space,
}

/// The world runs in play and behind the title, which settles what starts
/// it; not while paused or in the museum.
pub fn world_runs(screen: Option<Res<State<Screen>>>) -> bool {
    screen.is_none_or(|s| matches!(s.get(), Screen::Playing | Screen::Title))
}

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        use Phase::*;
        app.insert_state(Screen::first())
            .add_sub_state::<Mode>()
            .configure_sets(
                Update,
                (Pick, Launch, Fly, Board, Sit, React).run_if(world_runs),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[derive(Resource, Default)]
    struct Ran(u32);

    fn app(screen: Screen) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            super::super::phase::PhasePlugin,
        ))
        .add_plugins(StatePlugin)
        .insert_state(screen)
        .init_resource::<Ran>()
        .add_systems(Update, (|mut r: ResMut<Ran>| r.0 += 1).in_set(Phase::React));
        app
    }

    #[test]
    fn the_world_stops_while_paused_and_runs_behind_the_title() {
        for (screen, runs) in [
            (Screen::Playing, true),
            (Screen::Title, true),
            (Screen::Paused, false),
            (Screen::Museum, false),
        ] {
            let mut app = app(screen);
            app.update();
            assert_eq!(app.world().resource::<Ran>().0 == 1, runs, "{screen:?}");
        }
    }

    #[test]
    fn a_mode_is_kept_through_a_pause_and_gone_at_the_title() {
        let mut app = app(Screen::Playing);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<Mode>>()
            .set(Mode::Seated);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Paused);
        app.update();
        assert_eq!(*app.world().resource::<State<Mode>>().get(), Mode::Seated);
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        assert!(app.world().get_resource::<State<Mode>>().is_none());
    }
}
