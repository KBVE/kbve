//! A click picks the figure the cursor is on, or the nearest to it on screen
//! that no wall hides; Esc lets it go. A press that turns into a drag is the
//! camera's, so only one that barely moved between press and release selects.
//! A click on what is picked acts on it, as `actors::act` rules.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use crate::actors::act::{Act, Reach};
use crate::actors::camera::Eye;
use crate::actors::figure::{Figure, Selected};
use crate::actors::people::{Player, Sighting};
use crate::combat::hostile::Shootable;
use crate::craft::ship::Aboard;
use crate::places::scene::pieces::Part;
use crate::places::solid::Layer;

/// Pixels of the window a press may wander and still be a click.
const CLICK: f32 = 5.0;
/// Pixels from a figure's middle that still pick it.
const REACH: f32 = 60.0;
/// Pixels within which things are as near the cursor as each other.
const ALIKE: f32 = 20.0;
/// Metres short of a thing's middle that a wall no longer hides it.
const SHY: f32 = 0.4;
/// How faint a node may be and still not be in a click's way.
const FAINT: f32 = 0.1;
/// Of a figure, where on screen it is measured from.
const MIDDLE: f32 = 0.9;
/// Metres the cursor's ray reaches for a prop.
const POINTS: f32 = 1_500.0;
/// Metres off a prop may be and still be clicked.
pub const CLICKS: f32 = 60.0;

/// The prop under the cursor this frame, by one ray through the colliders.
#[derive(Resource, Default)]
pub struct Pointed(pub Option<Prop>);

#[derive(Clone, Copy, Debug)]
pub struct Prop {
    /// The whole piece the ray struck, not the collider of it.
    pub piece: Entity,
    pub at: Vec3,
    pub distance: f32,
}

impl Pointed {
    /// The piece under a click near enough to be clicked.
    pub fn clicked(&self, press: &Press) -> Option<Entity> {
        self.0
            .filter(|prop| press.clicked && !press.on_ui && prop.distance <= CLICKS)
            .map(|prop| prop.piece)
    }
}

/// A prop a click does something with, by the name the cursor gives it.
#[derive(Component, Clone, Debug)]
pub struct Usable(pub String);

/// What a click can pick besides a figure: a drone, say. It is measured from
/// its own middle.
#[derive(Component, Default)]
pub struct Targetable;

type Pickable = Or<(With<Figure>, With<Targetable>)>;

/// A click that picked something; `again` if it was already picked.
#[derive(Message, Clone, Copy, Debug)]
pub struct Clicked {
    pub entity: Entity,
    pub again: bool,
}

pub struct SelectPlugin;

impl Plugin for SelectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Press>()
            .init_resource::<Pointed>()
            .init_resource::<Under>()
            .add_message::<Clicked>()
            .add_systems(
                Update,
                (
                    point.before(crate::base::Phase::Pick),
                    (track, pick).chain().in_set(crate::base::Phase::Pick),
                ),
            )
            .add_systems(
                PostUpdate,
                still
                    .after(crate::base::Phase::Chase)
                    .before(crate::base::Phase::Orbit),
            );
    }
}

/// The left button's press: how far it has wandered over the window, and
/// whether it was let go this frame as a click.
#[derive(Resource, Default)]
pub struct Press {
    from: Option<Vec2>,
    travel: f32,
    /// It began on something the interface draws.
    on_ui: bool,
    pub clicked: bool,
}

impl Press {
    /// The button gone down with the cursor `at`.
    fn begun(at: Option<Vec2>, on_ui: bool) -> Self {
        Self {
            from: at,
            on_ui,
            ..default()
        }
    }

    /// The furthest it has been from where it began.
    fn moved(&mut self, at: Option<Vec2>) {
        if let (Some(from), Some(at)) = (self.from, at) {
            self.travel = self.travel.max(from.distance(at));
        }
    }

    fn dragged(&self) -> bool {
        self.travel > CLICK
    }
}

/// A node of the interface a click goes through to the world.
#[derive(Component, Default)]
pub struct Through;

type Drawn<'a> = (
    &'a ComputedNode,
    &'a ComputedUiTargetCamera,
    &'a UiGlobalTransform,
    &'a InheritedVisibility,
    &'a BackgroundColor,
    Option<&'a ImageNode>,
);

/// Whether the interface draws something at `at`, in pixels of a window
/// `window` large. What washes the whole window is not in the way, nor what
/// another camera draws into a picture.
fn covered(
    at: Vec2,
    window: Vec2,
    nodes: &Query<Drawn, Without<Through>>,
    eyes: &Query<(), With<Eye>>,
) -> bool {
    nodes
        .iter()
        .any(|(node, camera, place, seen, fill, image)| {
            seen.get()
                && camera.get().is_none_or(|camera| eyes.contains(camera))
                && (fill.0.alpha() > FAINT
                    || image.is_some_and(|image| image.color.alpha() > FAINT))
                && !node.size().cmpge(window * 0.9).all()
                && node.contains_point(*place, at)
        })
}

fn track(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Query<(&Window, Option<&CursorOptions>), With<PrimaryWindow>>,
    nodes: Query<Drawn, Without<Through>>,
    eyes: Query<(), With<Eye>>,
    mut press: ResMut<Press>,
) {
    let window = window.single().ok();
    let at = window.and_then(|(window, _)| window.cursor_position());
    if buttons.just_pressed(MouseButton::Left) {
        let on_ui = window.zip(at).is_some_and(|((window, _), at)| {
            let size = Vec2::new(window.width(), window.height());
            let k = window.scale_factor();
            covered(at * k, size * k, &nodes, &eyes)
        });
        *press = Press::begun(at, on_ui);
    }
    let released = buttons.just_released(MouseButton::Left);
    if released || buttons.pressed(MouseButton::Left) {
        press.moved(at);
    } else if press.on_ui {
        press.on_ui = false;
    }
    // A locked pointer is over nothing.
    let locked = window
        .and_then(|(_, cursor)| cursor)
        .is_some_and(|cursor| cursor.grab_mode != CursorGrabMode::None);
    press.clicked = released && !press.dragged() && !locked;
}

/// The mouse turns nothing until the left button's press is a drag, or
/// every click would nudge the view.
fn still(
    buttons: Res<ButtonInput<MouseButton>>,
    press: Res<Press>,
    sighting: Option<Res<Sighting>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
) {
    let held = buttons.pressed(MouseButton::Left) && !buttons.pressed(MouseButton::Right);
    let armed = sighting.is_some_and(|sighting| sighting.armed);
    if held && !armed && !press.dragged() && motion.delta != Vec2::ZERO {
        motion.delta = Vec2::ZERO;
    }
}

pub fn cursor(window: &Window) -> Option<Vec2> {
    if let Some(at) = crate::base::dev::get("RENTEARTH_HOVER") {
        let (x, y) = at.split_once(',')?;
        return Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?));
    }
    window.cursor_position()
}

/// What a click would pick with the cursor right on it: the figure or store
/// the cursor's ray strikes before any wall.
#[derive(Resource, Default)]
pub struct Under(pub Option<Entity>);

#[allow(clippy::too_many_arguments)]
fn point(
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    spatial: SpatialQuery,
    parts: Query<&Part>,
    parents: Query<&ChildOf>,
    pickable: Query<(), Pickable>,
    player: Query<(), With<Player>>,
    (mut pointed, mut under): (ResMut<Pointed>, ResMut<Under>),
) {
    pointed.0 = None;
    under.0 = None;
    let (Ok((camera, from)), Ok(window)) = (eye.single(), window.single()) else {
        return;
    };
    let Some(ray) = cursor(window).and_then(|at| camera.viewport_to_world(from, at).ok()) else {
        return;
    };
    let hit = spatial.cast_ray(
        ray.origin,
        ray.direction,
        POINTS,
        true,
        &SpatialQueryFilter::from_mask(Layer::Prop),
    );
    pointed.0 = hit.map(|hit| Prop {
        piece: parts.get(hit.entity).map_or(hit.entity, |part| part.0),
        at: ray.origin + *ray.direction * hit.distance,
        distance: hit.distance,
    });
    let reach = pointed.0.map_or(CLICKS, |prop| prop.distance.min(CLICKS));
    let whose = |body: Entity| {
        let up = parents.get(body).ok().map(ChildOf::parent);
        [Some(body), up]
            .into_iter()
            .flatten()
            .find(|each| pickable.contains(*each))
    };
    let figure = spatial.cast_ray_predicate(
        ray.origin,
        ray.direction,
        reach,
        true,
        &SpatialQueryFilter::from_mask(Layer::Figure),
        &|body| whose(body).is_some_and(|each| !player.contains(each)),
    );
    under.0 = match (figure, pointed.0) {
        (Some(figure), _) => whose(figure.entity),
        (None, Some(prop)) if prop.distance <= CLICKS => whose(prop.piece),
        _ => None,
    };
}

/// A thing near the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Near {
    entity: Entity,
    /// The player's own figure, picked only for want of any other.
    own: bool,
    /// Pixels from the cursor, and metres from the eye.
    pixels: f32,
    metres: f32,
    middle: Vec3,
}

/// In the order they are picked: of those about as near the cursor, the
/// nearest to the eye.
fn in_turn(near: &mut [Near]) {
    let key = |n: &Near| (n.own, (n.pixels / ALIKE) as u32);
    near.sort_by(|a, b| key(a).cmp(&key(b)).then(a.metres.total_cmp(&b.metres)));
}

type Looked<'a> = (Entity, &'a GlobalTransform, Has<Figure>, Has<Player>);

#[derive(SystemParam)]
pub struct Walls<'w, 's> {
    spatial: Option<SpatialQuery<'w, 's>>,
    parts: Query<'w, 's, &'static Part>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Walls<'_, '_> {
    /// Whether nothing solid but `thing` itself stands between `eye` and
    /// its middle.
    fn open(&self, eye: Vec3, thing: &Near) -> bool {
        let Some(spatial) = &self.spatial else {
            return true;
        };
        let to = thing.middle - eye;
        let Ok(way) = Dir3::new(to) else {
            return true;
        };
        let others = |solid: Entity| {
            let piece = self.parts.get(solid).map_or(solid, |part| part.0);
            let up = self.parents.get(piece).ok().map(ChildOf::parent);
            piece != thing.entity && up != Some(thing.entity)
        };
        let filter = SpatialQueryFilter::from_mask(Layer::Prop);
        let reach = (to.length() - SHY).max(0.0);
        spatial
            .cast_ray_predicate(eye, way, reach, true, &filter, &others)
            .is_none()
    }
}

/// What holds a click back from the world: a weapon out, whose shot it is,
/// and the maps.
type Held<'w> = (
    Option<Res<'w, Sighting>>,
    Option<Res<'w, crate::world::map::MapView>>,
    Option<Res<'w, crate::world::system_map::View>>,
);

#[allow(clippy::too_many_arguments)]
pub fn pick(
    mut commands: Commands,
    mut clicks: MessageWriter<Clicked>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    press: Res<Press>,
    under: Res<Under>,
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    figures: Query<Looked, Pickable>,
    shootable: Query<(), With<Shootable>>,
    pilots: Query<(), With<Aboard>>,
    selected: Query<Entity, With<Selected>>,
    (walls, reach): (Walls, Reach),
    (sighting, map, system): Held,
) {
    let clear = |commands: &mut Commands| {
        for entity in &selected {
            commands.entity(entity).remove::<Selected>();
        }
    };
    if keys.just_pressed(KeyCode::Escape) && !selected.is_empty() {
        clear(&mut commands);
        keys.reset(KeyCode::Escape);
    }
    if !press.clicked
        || press.on_ui
        || map.is_some_and(|map| map.open)
        || system.is_some_and(|view| view.open)
    {
        return;
    }
    let (Ok(window), Ok((camera, from))) = (window.single(), eye.single()) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    // Armed, a click is a shot: it picks only what can be shot, for the
    // drone, and acts on nothing.
    let armed = pilots.is_empty() && sighting.is_some_and(|sighting| sighting.armed);
    let picks = |entity: Entity| !armed || shootable.contains(entity);
    let found = under.0.filter(|entity| picks(*entity)).or_else(|| {
        let mut near: Vec<Near> = figures
            .iter()
            .filter(|(entity, ..)| picks(*entity))
            .filter_map(|(entity, at, figure, own)| {
                let middle = at.translation() + Vec3::Y * if figure { MIDDLE } else { 0.0 };
                let on_screen = camera.world_to_viewport(from, middle).ok()?;
                let pixels = on_screen.distance(cursor);
                (pixels <= REACH).then(|| Near {
                    entity,
                    own,
                    pixels,
                    metres: middle.distance(from.translation()),
                    middle,
                })
            })
            .collect();
        in_turn(&mut near);
        let seen = |thing: &&Near| walls.open(from.translation(), thing);
        near.iter().find(seen).map(|thing| thing.entity)
    });
    if armed && found.is_none() {
        return;
    }
    let picked = found.is_some_and(|entity| selected.contains(entity));
    if let Some(entity) = found {
        clicks.write(Clicked {
            entity,
            again: picked && !armed && reach.act(entity) != Act::TooFar,
        });
    }
    if picked {
        return;
    }
    clear(&mut commands);
    if let Some(entity) = found {
        commands.entity(entity).insert(Selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_another_camera_draws_is_not_in_a_clicks_way() {
        use bevy::reflect::GetPath;
        for (another, in_the_way) in [(false, true), (true, false)] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .init_resource::<ButtonInput<MouseButton>>()
                .init_resource::<Press>()
                .add_systems(Update, track);
            let mut window = Window::default();
            window.set_cursor_position(Some(Vec2::new(60.0, 60.0)));
            app.world_mut().spawn((window, PrimaryWindow));
            let eye = app.world_mut().spawn(Eye).id();
            let screen = app.world_mut().spawn_empty().id();
            let mut on = ComputedUiTargetCamera::default();
            *on.path_mut::<Option<Entity>>("camera").unwrap() =
                Some(if another { screen } else { eye });
            app.world_mut().spawn((
                Node::default(),
                ComputedNode {
                    size: Vec2::splat(100.0),
                    ..default()
                },
                UiGlobalTransform::from_xy(50.0, 50.0),
                on,
                BackgroundColor(Color::BLACK),
                InheritedVisibility::VISIBLE,
            ));
            let mut buttons = ButtonInput::default();
            buttons.press(MouseButton::Left);
            app.insert_resource(buttons);
            app.update();
            assert_eq!(app.world().resource::<Press>().on_ui, in_the_way);
        }
    }

    #[test]
    fn only_a_click_on_a_prop_near_enough_picks_it() {
        let piece = Entity::from_raw_u32(7).unwrap();
        let at = |distance| {
            Pointed(Some(Prop {
                piece,
                at: Vec3::ZERO,
                distance,
            }))
        };
        let clicked = Press {
            clicked: true,
            ..default()
        };
        assert_eq!(at(CLICKS - 1.0).clicked(&clicked), Some(piece));
        assert_eq!(at(CLICKS + 1.0).clicked(&clicked), None);
        assert_eq!(at(1.0).clicked(&Press::default()), None);
        assert_eq!(Pointed(None).clicked(&clicked), None);
        let on_ui = Press {
            clicked: true,
            on_ui: true,
            ..default()
        };
        assert_eq!(at(1.0).clicked(&on_ui), None, "not through a window");
    }

    #[test]
    fn a_press_is_a_drag_by_the_cursor_s_own_pixels_however_far_the_mouse_goes() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Press>()
            .add_systems(Update, (track, still).chain());
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let mut go = |x: f64, down: bool| {
            let mut to = app.world_mut().get_mut::<Window>(window).unwrap();
            to.set_physical_cursor_position(Some(bevy::math::DVec2::new(x, 100.0)));
            app.world_mut()
                .resource_mut::<AccumulatedMouseMotion>()
                .delta = Vec2::X * 80.0;
            let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            buttons.clear();
            match down {
                true => buttons.press(MouseButton::Left),
                false => buttons.release(MouseButton::Left),
            }
            app.update();
            let turned = app.world().resource::<AccumulatedMouseMotion>().delta.x != 0.0;
            (app.world().resource::<Press>().clicked, turned)
        };
        assert_eq!(go(100.0, true), (false, false), "held still at first");
        assert_eq!(go(103.0, true), (false, false));
        assert!(go(103.0, false).0, "let go near where it began, a click");
        go(100.0, true);
        assert_eq!(go(140.0, true), (false, true), "a drag turns the view");
        assert_eq!(go(140.0, true), (false, true));
        go(100.0, true);
        assert!(!go(100.0, false).0, "back where it began, still a drag");
    }

    fn near(n: u32, pixels: f32, metres: f32) -> Near {
        Near {
            entity: Entity::from_raw_u32(n).unwrap(),
            own: false,
            pixels,
            metres,
            middle: Vec3::ZERO,
        }
    }

    #[test]
    fn of_things_about_as_near_the_cursor_the_nearest_to_the_eye_is_picked() {
        let first = |mut all: Vec<Near>| {
            in_turn(&mut all);
            all[0].entity.index_u32()
        };
        assert_eq!(first(vec![near(1, 3.0, 30.0), near(2, 9.0, 5.0)]), 2);
        assert_eq!(first(vec![near(1, 3.0, 30.0), near(2, 55.0, 5.0)]), 1);
        let own = Near {
            own: true,
            ..near(1, 0.0, 2.0)
        };
        assert_eq!(first(vec![own, near(2, 55.0, 90.0)]), 2);
    }

    fn picking(shootable: bool) -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<Clicked>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, pick);
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.world_mut()
            .spawn((Eye, Camera::default(), GlobalTransform::IDENTITY));
        app.world_mut().spawn((Player, GlobalTransform::IDENTITY));
        let at = GlobalTransform::from_xyz(2.0, 0.0, 0.0);
        let mut figure = app.world_mut().spawn((Figure::default(), at));
        if shootable {
            figure.insert(Shootable {
                centre: 1.0,
                radius: 1.0,
            });
        }
        let figure = figure.id();
        app.insert_resource(Under(Some(figure)));
        (app, figure)
    }

    fn clicked(app: &mut App) -> Option<bool> {
        app.insert_resource(Press {
            clicked: true,
            ..default()
        });
        app.update();
        let mut clicks = app.world_mut().resource_mut::<Messages<Clicked>>();
        clicks.drain().last().map(|click| click.again)
    }

    #[test]
    fn a_click_picks_and_the_next_acts_within_reach() {
        let (mut app, figure) = picking(false);
        assert_eq!(clicked(&mut app), Some(false));
        assert!(app.world().get::<Selected>(figure).is_some());
        assert_eq!(clicked(&mut app), Some(true));
        let far = GlobalTransform::from_xyz(12.0, 0.0, 0.0);
        app.world_mut().entity_mut(figure).insert(far);
        assert_eq!(clicked(&mut app), Some(false), "too far to act on");
    }

    #[test]
    fn an_armed_shot_neither_picks_nor_talks_but_marks_a_foe() {
        let armed = Sighting {
            armed: true,
            ..default()
        };
        let (mut app, figure) = picking(false);
        app.insert_resource(armed);
        assert_eq!(clicked(&mut app), None);
        assert!(app.world().get::<Selected>(figure).is_none());
        app.world_mut().entity_mut(figure).insert(Selected);
        assert_eq!(clicked(&mut app), None, "nor talks to one picked before");
        assert!(app.world().get::<Selected>(figure).is_some());
        let (mut app, foe) = picking(true);
        app.insert_resource(armed);
        clicked(&mut app);
        assert!(app.world().get::<Selected>(foe).is_some());
        assert_eq!(clicked(&mut app), Some(false), "and acts on nothing");
    }
}
