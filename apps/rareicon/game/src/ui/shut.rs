//! One close box for every window: a root marked [`Shuttable`] is given it,
//! and a press on it is a [`Shut`] on that root for its owner to answer.

use bevy::prelude::*;
use bevy::text::FontSize;

use super::pointed::{Pointed, Pressable};
use super::theme;
use crate::input::Touched;

#[derive(Component, Debug, Default)]
pub struct Shuttable;

#[derive(EntityEvent, Debug)]
pub struct Shut {
    pub entity: Entity,
}

#[derive(Component, Debug)]
pub struct ShutBox(Entity);

#[cfg(test)]
impl ShutBox {
    pub fn on(root: Entity) -> Self {
        Self(root)
    }
}

#[derive(Component, Debug)]
struct ShutMark;

pub struct ShutPlugin;

impl Plugin for ShutPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(give_the_box)
            .add_systems(Update, (press, light, fit_for_thumbs));
    }
}

fn side(thumb: bool) -> f32 {
    if thumb {
        theme::THUMB
    } else {
        theme::TITLE_HEIGHT
    }
}

fn give_the_box(add: On<Add<Shuttable>>, touched: Option<Res<Touched>>, mut commands: Commands) {
    let thumb = touched.is_some_and(|touched| touched.0);
    let side = side(thumb);
    let root = add.entity;
    let shut = commands
        .spawn((
            ShutBox(root),
            Pressable,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(0.0),
                right: Val::Px(0.0),
                width: Val::Px(side),
                height: Val::Px(side),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                ..default()
            },
            // It goes in before the window's title bar, whose fill would
            // otherwise cover it and take its press.
            ZIndex(1),
            BackgroundColor(Color::NONE),
            children![(
                ShutMark,
                Text::new("×"),
                TextFont {
                    font_size: FontSize::Px(if thumb {
                        theme::TITLE_TEXT * 2.0
                    } else {
                        theme::TITLE_TEXT * 1.5
                    }),
                    ..default()
                },
                TextColor(theme::INK),
            )],
        ))
        .id();
    commands.entity(root).add_child(shut);
}

fn press(boxes: Query<(&Pointed, &ShutBox), Changed<Pointed>>, mut commands: Commands) {
    for (pointed, shut) in &boxes {
        if *pointed == Pointed::Pressed {
            commands.trigger(Shut { entity: shut.0 });
        }
    }
}

fn light(
    mut boxes: Query<
        (&Pointed, &Children, &mut BackgroundColor),
        (With<ShutBox>, Changed<Pointed>),
    >,
    mut marks: Query<&mut TextColor, With<ShutMark>>,
) {
    for (pointed, children, mut fill) in &mut boxes {
        let (ink, under) = match pointed {
            Pointed::None => (theme::INK, Color::NONE),
            Pointed::Hovered | Pointed::Pressed => (theme::ACCENT, theme::CELL_HOVER),
        };
        fill.set_if_neq(BackgroundColor(under));
        for child in children {
            if let Ok(mut mark) = marks.get_mut(*child) {
                mark.set_if_neq(TextColor(ink));
            }
        }
    }
}

/// A title-high box is a click target, not a tap target: grown once, the
/// first time a finger lands, so a desktop keeps its compact corner.
fn fit_for_thumbs(
    touched: Option<Res<Touched>>,
    mut boxes: Query<&mut Node, With<ShutBox>>,
    mut marks: Query<&mut TextFont, With<ShutMark>>,
) {
    let Some(touched) = touched else {
        return;
    };
    if !touched.is_changed() || !touched.0 {
        return;
    }
    for mut node in &mut boxes {
        node.width = Val::Px(theme::THUMB);
        node.height = Val::Px(theme::THUMB);
    }
    for mut font in &mut marks {
        font.font_size = FontSize::Px(theme::TITLE_TEXT * 2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Heard(Vec<Entity>);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Touched>()
            .init_resource::<Heard>()
            .add_plugins(ShutPlugin)
            .add_observer(|shut: On<Shut>, mut heard: ResMut<Heard>| {
                heard.0.push(shut.entity);
            });
        app
    }

    fn the_box(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<ShutBox>>()
            .single(world)
            .expect("one box")
    }

    #[test]
    fn a_shuttable_window_is_given_a_box_that_shuts_it() {
        let mut app = app();
        let window = app.world_mut().spawn((Node::default(), Shuttable)).id();
        app.update();
        let shut = the_box(&mut app);
        assert_eq!(
            app.world().get::<ChildOf>(shut).map(ChildOf::parent),
            Some(window)
        );

        app.world_mut().entity_mut(shut).insert(Pointed::Pressed);
        app.update();
        assert_eq!(app.world().resource::<Heard>().0, vec![window]);
    }

    #[test]
    fn a_finger_grows_the_box_and_a_mouse_does_not() {
        let mut app = app();
        app.world_mut().spawn((Node::default(), Shuttable));
        app.update();
        let shut = the_box(&mut app);
        let width = |app: &App| app.world().get::<Node>(shut).unwrap().width;
        assert_eq!(width(&app), Val::Px(theme::TITLE_HEIGHT));

        app.world_mut().resource_mut::<Touched>().0 = true;
        app.update();
        assert_eq!(width(&app), Val::Px(theme::THUMB));
    }
}
