//! What the pointer is doing to a piece of the UI, read by every panel.
//!
//! A [`Pressable`] is a `ui_widgets::Button`, which keeps `Pressed` and gives
//! it the button role in the accessibility tree. The panels read [`Pointed`],
//! kept from that and the hover map here.
//!
//! Only a pressable piece is picked: any other node lets the pointer through,
//! as `FocusPolicy::Pass` did, so a layer laid over the screen (a phone's
//! stick and pads) does not take every press meant for a window under it.

use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::{PointerId, PointerPressState};
use bevy::picking::{Pickable, PickingSystems};
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui::picking_backend::{UiPickingCamera, UiPickingSettings};
use bevy::ui_widgets::Button;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};

use super::swipe::Swipe;

/// A piece of the UI the pointer can press.
#[derive(Component, Default, Clone, Copy, Debug)]
#[require(Node, Button, Pickable, Pointed)]
pub struct Pressable;

/// The pointer over a [`Pressable`].
#[derive(Component, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointed {
    /// Pressed on it.
    Pressed,
    /// Over it, not pressed.
    Hovered,
    /// Neither.
    #[default]
    None,
}

pub struct PointedPlugin;

impl Plugin for PointedPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(UiPickingSettings {
            require_markers: true,
        })
        .init_resource::<Swipe>()
        .register_required_components::<crate::actor::camera::MainCamera, UiPickingCamera>()
        .add_systems(PreUpdate, follow.after(PickingSystems::Last))
        .add_systems(Update, point.after(crate::GameSet::Simulate));
    }
}

/// Pieces a [`Swipe`] keeps from reading as pressed until they are let go.
#[derive(Default)]
struct Withheld {
    pieces: Vec<Entity>,
    /// The one of them the swiping finger landed on.
    landed: Option<Entity>,
}

/// Hovered is the nearest [`Pressable`] at or above what a pointer is over, so
/// a close button does not also hover the title bar it sits in.
///
/// A press that opens a window over its own button is released on the window,
/// so the button never hears it and stays `Pressed`; the menu's Options did,
/// and reopened the sheet the moment Back shut it. With no pointer held, no
/// piece is pressed.
///
/// A piece under a [`Swipe`] is pressed only once that turns out a press.
fn follow(
    swipe: Res<Swipe>,
    mut withheld: Local<Withheld>,
    hovers: Res<HoverMap>,
    parents: Query<&ChildOf>,
    pointers: Query<&PointerPressState>,
    mut pieces: Query<(Entity, &mut Pointed, Has<Pressed>), With<Pressable>>,
    mut commands: Commands,
) {
    let held = pointers.iter().any(PointerPressState::is_any_pressed);
    let piece_at = |hit: &Entity| {
        std::iter::once(*hit)
            .chain(parents.iter_ancestors(*hit))
            .find(|entity| pieces.contains(*entity))
    };
    let over: Vec<Entity> = hovers
        .values()
        .flat_map(|hits| hits.keys())
        .filter_map(piece_at)
        .collect();
    let resting = match *swipe {
        Swipe::Resting { touch, .. } => Some(PointerId::Touch(touch)),
        _ => None,
    };
    // By its own pointer: another finger's press is no part of the swipe.
    let under_it = resting
        .and_then(|finger| hovers.get(&finger))
        .and_then(|hits| hits.keys().find_map(piece_at));
    let pressing = matches!(*swipe, Swipe::Press(_));
    if resting.is_none() && !pressing {
        withheld.landed = None;
    }
    let landed = withheld.landed.filter(|_| pressing);
    withheld.pieces.retain(|piece| {
        landed != Some(*piece) && pieces.get(*piece).is_ok_and(|(.., pressed)| pressed)
    });
    for (entity, mut pointed, pressed) in &mut pieces {
        if pressed && swipe.waits() && !withheld.pieces.contains(&entity) {
            withheld.pieces.push(entity);
            if under_it == Some(entity) {
                withheld.landed.get_or_insert(entity);
            }
        }
        if pressed && !held {
            commands.entity(entity).remove::<Pressed>();
        }
        let free = pressed && held && !withheld.pieces.contains(&entity);
        let wanted = if free || landed == Some(entity) {
            Pointed::Pressed
        } else if over.contains(&entity) {
            Pointed::Hovered
        } else {
            Pointed::None
        };
        pointed.set_if_neq(wanted);
    }
}

/// A hand over whatever a press would take, a button or what the world has
/// picked out, so it shows before it is clicked; the arrow anywhere else.
/// The one writer of the cursor: two would flicker it between them.
fn point(
    pieces: Query<&Pointed, With<Pressable>>,
    focus: Option<Res<crate::scenery::harvest::Focus>>,
    windows: Query<(Entity, Option<&CursorIcon>), With<PrimaryWindow>>,
    mut commands: Commands,
) {
    let Ok((window, was)) = windows.single() else {
        return;
    };
    let pressable = pieces.iter().any(|pointed| *pointed != Pointed::None);
    let picked = focus.is_some_and(|focus| focus.0.is_some_and(|found| found.pointed));
    let wanted = CursorIcon::System(match pressable || picked {
        true => SystemCursorIcon::Pointer,
        false => SystemCursorIcon::Default,
    });
    if was != Some(&wanted) {
        commands.entity(window).insert(wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_released_elsewhere_is_let_go() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<HoverMap>()
            .init_resource::<Swipe>()
            .add_systems(Update, follow);
        app.world_mut().spawn(PointerPressState::default());
        let options = app.world_mut().spawn((Pressable, Pressed)).id();
        app.update();
        app.update();
        assert!(!app.world().entity(options).contains::<Pressed>());
        assert_eq!(app.world().get::<Pointed>(options), Some(&Pointed::None));
    }

    #[test]
    fn a_finger_that_may_scroll_presses_only_when_it_lifts() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<HoverMap>()
            .init_resource::<Swipe>()
            .add_systems(Update, follow);
        app.world_mut().spawn(PointerPressState::default());
        let square = app.world_mut().spawn((Pressable, Pressed)).id();
        hover(&mut app, 1, square);
        let pointed = |app: &mut App, swipe: Swipe| {
            app.insert_resource(swipe);
            app.update();
            *app.world().get::<Pointed>(square).unwrap()
        };
        let resting = Swipe::Resting {
            touch: 1,
            body: square,
        };
        assert_eq!(pointed(&mut app, resting), Pointed::Hovered);
        let press = Swipe::Press(Vec2::ZERO);
        assert_eq!(pointed(&mut app, press), Pointed::Pressed);
        assert_eq!(pointed(&mut app, Swipe::Idle), Pointed::Hovered);
        assert_eq!(pointed(&mut app, press), Pointed::Hovered, "pressed twice");
    }

    fn hover(app: &mut App, finger: u64, piece: Entity) {
        use bevy::picking::backend::HitData;

        app.world_mut()
            .resource_mut::<HoverMap>()
            .entry(PointerId::Touch(finger))
            .or_default()
            .insert(piece, HitData::new(Entity::PLACEHOLDER, 0.0, None, None));
    }

    #[test]
    fn a_resting_fingers_tap_is_not_a_second_fingers_square() {
        for (later, lifted) in [(true, true), (true, false), (false, false)] {
            let (mut app, one, other) = pressing_two();
            app.world_mut().entity_mut(one).remove::<Pressed>();
            hover(&mut app, 2, other);
            if later {
                app.world_mut().entity_mut(other).remove::<Pressed>();
            }
            let resting = Swipe::Resting {
                touch: 1,
                body: Entity::PLACEHOLDER,
            };
            assert_eq!(swiped(&mut app, resting, other), Pointed::Hovered);
            app.world_mut().entity_mut(other).insert(Pressed);
            app.update();
            if lifted {
                app.world_mut().entity_mut(other).remove::<Pressed>();
                app.update();
            }
            for swipe in [Swipe::Press(Vec2::ZERO), Swipe::Idle] {
                let pointed = swiped(&mut app, swipe, other);
                assert_eq!(pointed, Pointed::Hovered, "{swipe:?} pressed it");
            }
        }
    }

    /// An app with a finger held down, and two pieces it and another press.
    fn pressing_two() -> (App, Entity, Entity) {
        use bevy::camera::NormalizedRenderTarget;
        use bevy::picking::pointer::{
            Location, PointerAction, PointerButton, PointerInput, PointerLocation, PointerMap,
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<PointerInput>()
            .init_resource::<PointerMap>()
            .init_resource::<HoverMap>()
            .init_resource::<Swipe>()
            .add_systems(Update, (PointerInput::receive, follow).chain());
        app.world_mut().spawn((
            PointerId::Mouse,
            PointerLocation::default(),
            PointerPressState::default(),
        ));
        app.world_mut().write_message(PointerInput::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::None {
                    width: 1,
                    height: 1,
                },
                position: Vec2::ZERO,
            },
            PointerAction::Press(PointerButton::Primary),
        ));
        let one = app.world_mut().spawn((Pressable, Pressed)).id();
        let other = app.world_mut().spawn((Pressable, Pressed)).id();
        (app, one, other)
    }

    fn swiped(app: &mut App, swipe: Swipe, piece: Entity) -> Pointed {
        app.insert_resource(swipe);
        app.update();
        *app.world().get::<Pointed>(piece).unwrap()
    }

    fn scrolling(body: Entity) -> Swipe {
        Swipe::Scrolling {
            touch: 1,
            body,
            at: 0.0,
            by: 0.0,
        }
    }

    #[test]
    fn a_cancelled_swipe_presses_nothing() {
        let body = Entity::PLACEHOLDER;
        for swipe in [Swipe::Resting { touch: 1, body }, scrolling(body)] {
            let (mut app, one, _) = pressing_two();
            assert_eq!(swiped(&mut app, swipe, one), Pointed::None);
            assert_eq!(swiped(&mut app, Swipe::Idle, one), Pointed::None);

            app.world_mut().entity_mut(one).remove::<Pressed>();
            app.update();
            app.world_mut().entity_mut(one).insert(Pressed);
            let again = swiped(&mut app, Swipe::Idle, one);
            assert_eq!(again, Pointed::Pressed, "a new press was not heard");
        }
    }

    #[test]
    fn a_second_finger_on_a_square_does_not_press_it_as_the_scroll_ends() {
        let (mut app, one, other) = pressing_two();
        swiped(&mut app, scrolling(one), one);
        app.world_mut().entity_mut(one).remove::<Pressed>();
        for _ in 0..2 {
            assert_eq!(swiped(&mut app, Swipe::Idle, other), Pointed::None);
        }
    }

    #[test]
    fn a_hand_over_what_a_press_would_take_and_the_arrow_off_it() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, point);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let button = app.world_mut().spawn(Pressable).id();
        let cursor = |app: &App| app.world().get::<CursorIcon>(window).cloned();

        app.update();
        assert_eq!(cursor(&app), Some(SystemCursorIcon::Default.into()));
        app.world_mut().entity_mut(button).insert(Pointed::Hovered);
        app.update();
        assert_eq!(cursor(&app), Some(SystemCursorIcon::Pointer.into()));
        app.world_mut().entity_mut(button).insert(Pointed::None);
        app.update();
        assert_eq!(cursor(&app), Some(SystemCursorIcon::Default.into()));
    }
}
