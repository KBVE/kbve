//! The museum's two cameras, fixed and free.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::{Exhibit, Focus, Wing, first_wing, open, plinth};
use crate::GameSet;
use crate::actor::camera::{
    CameraAnchor, FOLLOW_RATE, MAX_ZOOM, MIN_ZOOM, MainCamera, PixelZoom, to_pixel_grid,
};
use crate::input::{Finger, cursor};
use crate::ui::PointerOverUi;

/// Past the game's own stops, far enough for single pixels to be counted.
pub const FREE_MAX_ZOOM: f32 = 12.0;

/// Screen pixels a second the keys pan the free camera by, whatever the zoom.
const PAN_SPEED: f32 = 720.0;

/// A press that moves less than this far is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;

/// The wheel's travel per stop of the free zoom: finer than the game's, which
/// takes a whole notch to step.
const ZOOM_PER_NOTCH: f32 = 0.5;
const PIXELS_PER_NOTCH: f32 = 100.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Lens {
    /// The game's own camera, one plinth at a time.
    #[default]
    Fixed,
    Free,
}

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Gaze {
    pub lens: Lens,
    /// The wing the fixed camera walks, so a wing with nothing in it yet can
    /// still be stood in.
    pub wing: Wing,
    /// Where the fixed camera is gliding to.
    pub target: Vec2,
    /// The free camera's zoom, drawn as it is rather than at a stop.
    pub zoom: f32,
    dragged: Option<Drag>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    from: Vec2,
    last: Vec2,
    moved: bool,
}

impl Default for Gaze {
    fn default() -> Self {
        let wing = first_wing();
        Gaze {
            lens: Lens::Fixed,
            wing,
            target: framing(wing, 0),
            zoom: 3.0,
            dragged: None,
        }
    }
}

/// From one camera to the other. The fixed one is back on the game's stops,
/// as a player would see it.
pub fn switch(gaze: &mut Gaze, zoom: &mut PixelZoom) {
    gaze.dragged = None;
    gaze.lens = match gaze.lens {
        Lens::Fixed => Lens::Free,
        Lens::Free => Lens::Fixed,
    };
    match gaze.lens {
        Lens::Free => {
            gaze.zoom = zoom.level as f32;
            zoom.between = Some(gaze.zoom);
        }
        Lens::Fixed => {
            let level = zoom.level.clamp(MIN_ZOOM, MAX_ZOOM);
            if zoom.level != level {
                zoom.level = level;
            }
            zoom.between = None;
        }
    }
}

/// While the museum's free camera has the wheel, the game's own zoom does not.
pub fn free(gaze: Option<Res<Gaze>>, way: Option<Res<State<crate::front::Way>>>) -> bool {
    open(way) && gaze.is_some_and(|gaze| gaze.lens == Lens::Free)
}

pub struct MuseumCameraPlugin;

impl Plugin for MuseumCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gaze>()
            .add_systems(OnEnter(crate::front::Way::Museum), enter)
            .add_systems(OnExit(crate::front::Way::Museum), leave)
            .add_systems(
                Update,
                (step, look, pick)
                    .chain()
                    .in_set(GameSet::Input)
                    .run_if(open),
            )
            .add_systems(
                Update,
                (settle, glide).chain().in_set(GameSet::Camera).run_if(open),
            );
    }
}

/// Where the camera stands to frame a plinth: a little behind its feet, so
/// what stands on it is in the middle of the view rather than over it.
pub fn framing(wing: Wing, n: usize) -> Vec2 {
    plinth(wing, n) + crate::actor::camera::from_screen(Vec2::Y) * wing.spacing().y * 0.2
}

/// The next exhibit along a wing, round to the other end past the last.
pub fn beside(row: &[(usize, Entity)], at: usize, by: i32) -> Option<Entity> {
    let mut row = row.to_vec();
    row.sort_by_key(|(n, _)| *n);
    let here = row.iter().position(|(n, _)| *n == at).unwrap_or(0) as i32;
    let len = row.len() as i32;
    (len > 0).then(|| row[(here + by).rem_euclid(len) as usize].1)
}

/// The wing north or south of this one, stopping at the ends of the hall.
pub fn wing_beside(wing: Wing, by: i32) -> Wing {
    let here = Wing::ALL.iter().position(|w| *w == wing).unwrap_or(0) as i32;
    Wing::ALL[(here + by).clamp(0, Wing::ALL.len() as i32 - 1) as usize]
}

pub fn zoomed(zoom: f32, travel: f32) -> f32 {
    (zoom + travel * ZOOM_PER_NOTCH).clamp(MIN_ZOOM as f32, FREE_MAX_ZOOM)
}

/// The game's stop nearest the free zoom, for the panel and a report to name.
pub fn drawn_stop(zoom: f32) -> u32 {
    zoom.round().clamp(MIN_ZOOM as f32, FREE_MAX_ZOOM) as u32
}

/// The one of `near` whose body is nearest the cursor, if it is within reach
/// of one: each is its feet and head on the screen and how far to either side
/// it reaches.
pub fn nearest(
    near: impl IntoIterator<Item = (Entity, Vec2, Vec2, f32)>,
    at: Vec2,
) -> Option<Entity> {
    near.into_iter()
        .filter_map(|(entity, feet, head, reach)| {
            let along = head - feet;
            let t = match along.length_squared() > 0.0 {
                true => ((at - feet).dot(along) / along.length_squared()).clamp(0.0, 1.0),
                false => 0.0,
            };
            let off = at.distance(feet + along * t);
            (off <= reach).then_some((entity, off))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _)| entity)
}

fn enter(mut gaze: ResMut<Gaze>) {
    *gaze = Gaze::default();
}

fn leave(mut gaze: ResMut<Gaze>, mut zoom: ResMut<PixelZoom>) {
    *gaze = Gaze::default();
    if zoom.level > MAX_ZOOM {
        zoom.level = MAX_ZOOM;
    }
    if zoom.between.is_some() {
        zoom.between = None;
    }
}

fn shifted(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

fn row_of(exhibits: &Query<(Entity, &Exhibit)>, wing: Wing) -> Vec<(usize, Entity)> {
    exhibits
        .iter()
        .filter(|(_, exhibit)| exhibit.wing == wing)
        .map(|(entity, exhibit)| (exhibit.n, entity))
        .collect()
}

/// Tab between the cameras; in the fixed one, plinth to plinth and wing to wing.
fn step(
    keys: Res<ButtonInput<KeyCode>>,
    exhibits: Query<(Entity, &Exhibit)>,
    mut gaze: ResMut<Gaze>,
    mut focus: ResMut<Focus>,
    mut zoom: ResMut<PixelZoom>,
) {
    if keys.just_pressed(KeyCode::Tab) {
        switch(&mut gaze, &mut zoom);
    }
    if gaze.lens != Lens::Fixed || shifted(&keys) {
        return;
    }
    let along = i32::from(keys.any_just_pressed([KeyCode::KeyD, KeyCode::ArrowRight]))
        - i32::from(keys.any_just_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]));
    let across = i32::from(keys.any_just_pressed([KeyCode::KeyS, KeyCode::ArrowDown]))
        - i32::from(keys.any_just_pressed([KeyCode::KeyW, KeyCode::ArrowUp]));
    if across != 0 {
        let wing = wing_beside(gaze.wing, across);
        if wing != gaze.wing {
            gaze.wing = wing;
            let first = row_of(&exhibits, wing).into_iter().min_by_key(|(n, _)| *n);
            focus.0 = first.map(|(_, entity)| entity);
            if first.is_none() {
                gaze.target = framing(wing, 0);
            }
        }
    } else if along != 0 {
        let at = focus
            .0
            .and_then(|entity| exhibits.get(entity).ok())
            .filter(|(_, exhibit)| exhibit.wing == gaze.wing)
            .map_or(0, |(_, exhibit)| exhibit.n);
        let row = row_of(&exhibits, gaze.wing);
        if let Some(next) = beside(&row, at, along)
            && focus.0 != Some(next)
        {
            focus.0 = Some(next);
        }
    }
}

/// The free camera: keys and a drag pan it, the wheel zooms it.
#[allow(clippy::too_many_arguments)]
fn look(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    over_ui: Res<PointerOverUi>,
    finger: Res<Finger>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut wheel: MessageReader<MouseWheel>,
    mut gaze: ResMut<Gaze>,
    mut zoom: ResMut<PixelZoom>,
    mut anchor: Query<&mut CameraAnchor>,
    showing: Option<Res<crate::ui::options::Showing>>,
) {
    if gaze.lens != Lens::Free || showing.is_some_and(|showing| showing.0) {
        wheel.clear();
        gaze.dragged = None;
        return;
    }
    let Ok(mut anchor) = anchor.single_mut() else {
        return;
    };
    let mut travel = 0.0;
    for event in wheel.read() {
        travel += match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / PIXELS_PER_NOTCH,
        };
    }
    if travel != 0.0 {
        gaze.zoom = zoomed(gaze.zoom, travel);
        if zoom.between != Some(gaze.zoom) {
            zoom.between = Some(gaze.zoom);
        }
        let stop = drawn_stop(gaze.zoom);
        if zoom.level != stop {
            zoom.level = stop;
        }
    }

    let screen = Vec2::new(
        f32::from(i8::from(
            keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]),
        )) - f32::from(i8::from(
            keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]),
        )),
        f32::from(i8::from(
            keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]),
        )) - f32::from(i8::from(
            keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]),
        )),
    );
    if screen != Vec2::ZERO {
        let ground = crate::actor::camera::from_screen(screen.normalize());
        anchor.0 += ground * PAN_SPEED / zoom.shown.max(1.0) * time.delta_secs();
    }

    let at = windows
        .single()
        .ok()
        .and_then(|window| cursor(window, &finger));
    if mouse.just_pressed(MouseButton::Left) && !over_ui.0 {
        gaze.dragged = at.map(|at| Drag {
            from: at,
            last: at,
            moved: false,
        });
    }
    if let (Some(drag), Some(at)) = (gaze.dragged.as_mut(), at)
        && mouse.pressed(MouseButton::Left)
        && at != drag.last
    {
        if let (Some(was), Some(now)) = (
            crate::iso::from_window(drag.last),
            crate::iso::from_window(at),
        ) {
            anchor.0 += was - now;
        }
        drag.last = at;
        drag.moved |= at.distance(drag.from) > CLICK_SLOP;
    }
    if !mouse.pressed(MouseButton::Left) && !mouse.just_released(MouseButton::Left) {
        gaze.dragged = None;
    }
}

/// A click that did not drag focuses the exhibit under it.
fn pick(
    mouse: Res<ButtonInput<MouseButton>>,
    mut gaze: ResMut<Gaze>,
    exhibits: Query<(Entity, &Exhibit)>,
    mut focus: ResMut<Focus>,
) {
    if gaze.lens != Lens::Free || !mouse.just_released(MouseButton::Left) {
        return;
    }
    let Some(drag) = gaze.dragged.take() else {
        return;
    };
    if drag.moved {
        return;
    }
    let near = exhibits.iter().filter_map(|(entity, exhibit)| {
        let spacing = exhibit.wing.spacing();
        let feet = plinth(exhibit.wing, exhibit.n);
        let low = crate::iso::to_window(feet, 0.0)?;
        let high = crate::iso::to_window(feet, spacing.y * 0.5)?;
        let side = crate::iso::to_window(feet, 0.0)
            .zip(crate::iso::to_window(feet + Vec2::X * spacing.x * 0.5, 0.0))?;
        Some((entity, low, high, side.0.distance(side.1)))
    });
    if let Some(entity) = nearest(near, drag.last)
        && focus.0 != Some(entity)
    {
        focus.0 = Some(entity);
        if let Ok((_, exhibit)) = exhibits.get(entity) {
            gaze.wing = exhibit.wing;
        }
    }
}

/// The fixed camera frames whatever has focus, and takes the wing's first
/// exhibit once one is streamed in to a wing it stood in empty.
fn settle(exhibits: Query<(Entity, &Exhibit)>, mut gaze: ResMut<Gaze>, mut focus: ResMut<Focus>) {
    if gaze.lens != Lens::Fixed {
        return;
    }
    let framed = focus.0.and_then(|entity| exhibits.get(entity).ok());
    let framed = match framed {
        Some((_, exhibit)) => Some(exhibit),
        None => {
            let first = row_of(&exhibits, gaze.wing)
                .into_iter()
                .min_by_key(|(n, _)| *n);
            let Some((_, entity)) = first else {
                if focus.0.is_some() {
                    focus.0 = None;
                }
                return;
            };
            focus.0 = Some(entity);
            exhibits.get(entity).ok().map(|(_, exhibit)| exhibit)
        }
    };
    if let Some(exhibit) = framed {
        let target = framing(exhibit.wing, exhibit.n);
        if gaze.wing != exhibit.wing {
            gaze.wing = exhibit.wing;
        }
        if gaze.target != target {
            gaze.target = target;
        }
    }
}

const ARRIVE: f32 = 4096.0;

fn glide(
    time: Res<Time>,
    gaze: Res<Gaze>,
    zoom: Res<PixelZoom>,
    mut anchor: Query<&mut CameraAnchor>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
) {
    let Ok(mut anchor) = anchor.single_mut() else {
        return;
    };
    if gaze.lens == Lens::Fixed && anchor.0 != gaze.target {
        let t = 1.0 - (-FOLLOW_RATE * time.delta_secs()).exp();
        let apart = anchor.0.distance(gaze.target);
        // A launch straight into the museum spawns the camera after the hall
        // is raised, at the world's origin: eased, it swept the whole world.
        anchor.0 = match apart < 0.01 || apart > ARRIVE {
            true => gaze.target,
            false => anchor.0.lerp(gaze.target, t),
        };
    }
    if let Ok(mut camera) = camera.single_mut() {
        let drawn = to_pixel_grid(anchor.0, zoom.shown);
        if camera.translation.truncate() != drawn {
            camera.translation.x = drawn.x;
            camera.translation.y = drawn.y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ns: &[usize]) -> Vec<(usize, Entity)> {
        ns.iter()
            .map(|n| (*n, Entity::from_raw_u32(*n as u32 + 1).unwrap()))
            .collect()
    }

    fn at(n: usize) -> Entity {
        Entity::from_raw_u32(n as u32 + 1).unwrap()
    }

    #[test]
    fn a_step_goes_to_the_next_plinth_in_order_and_wraps() {
        let row = row(&[2, 0, 1]);
        assert_eq!(beside(&row, 0, 1), Some(at(1)));
        assert_eq!(beside(&row, 2, 1), Some(at(0)));
        assert_eq!(beside(&row, 0, -1), Some(at(2)));
        assert_eq!(beside(&[], 0, 1), None);
    }

    #[test]
    fn a_step_from_nowhere_starts_at_the_first() {
        let row = row(&[4, 7]);
        assert_eq!(beside(&row, 99, 0), Some(at(4)));
    }

    #[test]
    fn wings_stop_at_the_ends_of_the_hall() {
        assert_eq!(wing_beside(Wing::People, -1), Wing::People);
        assert_eq!(wing_beside(Wing::People, 1), Wing::Attire);
        assert_eq!(wing_beside(Wing::Ground, 1), Wing::Ground);
        assert_eq!(wing_beside(Wing::Ground, -1), Wing::Carts);
    }

    #[test]
    fn the_free_zoom_goes_past_the_games_and_no_further() {
        let mut zoom = MAX_ZOOM as f32;
        for _ in 0..100 {
            zoom = zoomed(zoom, 1.0);
        }
        assert_eq!(zoom, FREE_MAX_ZOOM);
        for _ in 0..100 {
            zoom = zoomed(zoom, -3.0);
        }
        assert_eq!(zoom, MIN_ZOOM as f32);
        assert!(zoomed(3.0, 0.1) > 3.0);
        assert_eq!(drawn_stop(FREE_MAX_ZOOM), 12);
        assert_eq!(drawn_stop(0.2), MIN_ZOOM);
    }

    #[test]
    fn a_click_takes_the_body_it_lands_on() {
        let near = [
            (at(0), Vec2::new(0.0, 100.0), Vec2::new(0.0, 40.0), 20.0),
            (at(1), Vec2::new(60.0, 100.0), Vec2::new(60.0, 40.0), 20.0),
        ];
        assert_eq!(nearest(near, Vec2::new(5.0, 60.0)), Some(at(0)));
        assert_eq!(nearest(near, Vec2::new(55.0, 95.0)), Some(at(1)));
        assert_eq!(nearest(near, Vec2::new(30.0, 0.0)), None);
    }

    #[test]
    fn every_wing_frames_its_first_plinth_near_its_feet() {
        for wing in Wing::ALL {
            let off = framing(wing, 0).distance(plinth(wing, 0));
            assert!(off < wing.spacing().y * 0.5, "{wing:?} framed {off} off");
        }
    }

    use bevy::input::touch::TouchPhase;
    use std::time::Duration;

    /// The cameras, keys, wheel and pointer as a player has them, over three
    /// plinths of the first wing and one of the next.
    fn hall() -> (App, Vec<Entity>) {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(crate::front::Way::Museum)
            .init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<PointerOverUi>()
            .init_resource::<Finger>()
            .init_resource::<PixelZoom>()
            .init_resource::<Focus>()
            .add_message::<MouseWheel>()
            .configure_sets(Update, (GameSet::Input, GameSet::Camera).chain())
            .add_plugins(MuseumCameraPlugin);
        // On this thread, where the test's view and flat floor are.
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::default());
        });
        app.world_mut().spawn(CameraAnchor::default());
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        let first = first_wing();
        let next = wing_beside(first, 1);
        let exhibits = [(first, 0), (first, 1), (first, 2), (next, 0)]
            .into_iter()
            .map(|(wing, n)| {
                app.world_mut()
                    .spawn(Exhibit {
                        wing,
                        n,
                        name: format!("{wing:?} {n}"),
                        slug: String::new(),
                        sheet: String::new(),
                    })
                    .id()
            })
            .collect();
        app.update();
        (app, exhibits)
    }

    fn press(app: &mut App, keys: &[KeyCode]) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in keys {
            input.press(*key);
        }
        app.update();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release_all();
        input.clear();
    }

    fn focused(app: &App) -> Option<Entity> {
        app.world().resource::<Focus>().0
    }

    fn gaze(app: &App) -> &Gaze {
        app.world().resource::<Gaze>()
    }

    fn anchor(app: &mut App) -> Vec2 {
        app.world_mut()
            .query::<&CameraAnchor>()
            .single(app.world())
            .unwrap()
            .0
    }

    fn wheel(app: &mut App, unit: MouseScrollUnit, y: f32) {
        app.world_mut().write_message(MouseWheel {
            unit,
            x: 0.0,
            y,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    #[test]
    fn the_fixed_camera_steps_plinth_to_plinth_and_wing_to_wing() {
        let (mut app, at) = hall();
        let first = first_wing();
        assert_eq!(focused(&app), Some(at[0]), "the wing's first, unasked");
        assert_eq!(gaze(&app).target, framing(first, 0));
        for (keys, wanted) in [
            (&[KeyCode::KeyD][..], at[1]),
            (&[KeyCode::ArrowRight], at[2]),
            (&[KeyCode::KeyD], at[0]),
            (&[KeyCode::KeyA], at[2]),
            (&[KeyCode::ArrowLeft], at[1]),
            (&[KeyCode::ShiftLeft, KeyCode::KeyD], at[1]),
            (&[KeyCode::KeyS], at[3]),
            (&[KeyCode::KeyW], at[0]),
            (&[KeyCode::ArrowDown], at[3]),
            (&[KeyCode::ArrowUp], at[0]),
        ] {
            press(&mut app, keys);
            assert_eq!(focused(&app), Some(wanted), "{keys:?}");
        }
        press(&mut app, &[KeyCode::KeyD]);
        assert_eq!(gaze(&app).target, framing(first, 1));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        let was = anchor(&mut app);
        app.update();
        let now = anchor(&mut app);
        assert!(
            now.distance(framing(first, 1)) < was.distance(framing(first, 1)),
            "the camera glides to what it frames"
        );
    }

    #[test]
    fn tab_trades_the_cameras_and_the_free_one_zooms_between_stops() {
        let (mut app, _) = hall();
        let level = app.world().resource::<PixelZoom>().level;
        press(&mut app, &[KeyCode::Tab]);
        assert_eq!(gaze(&app).lens, Lens::Free);

        wheel(&mut app, MouseScrollUnit::Line, 1.0);
        let free = level as f32 + ZOOM_PER_NOTCH;
        assert_eq!(gaze(&app).zoom, free);
        assert_eq!(app.world().resource::<PixelZoom>().between, Some(free));
        wheel(&mut app, MouseScrollUnit::Pixel, PIXELS_PER_NOTCH * 0.1);
        let free = free + 0.1 * ZOOM_PER_NOTCH;
        assert!((gaze(&app).zoom - free).abs() < 1e-5);
        assert_eq!(
            app.world().resource::<PixelZoom>().between,
            Some(gaze(&app).zoom),
            "drawn as it is, not at the nearest stop"
        );
        for _ in 0..40 {
            wheel(&mut app, MouseScrollUnit::Line, 1.0);
        }
        assert_eq!(gaze(&app).zoom, FREE_MAX_ZOOM);

        press(&mut app, &[KeyCode::Tab]);
        assert_eq!(gaze(&app).lens, Lens::Fixed);
        let zoom = app.world().resource::<PixelZoom>();
        assert_eq!(zoom.between, None);
        assert_eq!(zoom.level, MAX_ZOOM);
        wheel(&mut app, MouseScrollUnit::Line, -1.0);
        assert_eq!(
            app.world().resource::<PixelZoom>().between,
            None,
            "the fixed camera leaves the wheel to the game"
        );
    }

    #[test]
    fn the_free_camera_pans_by_keys_and_not_the_fixed_one() {
        let (mut app, at) = hall();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        let was = anchor(&mut app);
        press(&mut app, &[KeyCode::KeyW]);
        assert_eq!(anchor(&mut app), was, "the fixed camera only steps");
        press(&mut app, &[KeyCode::Tab]);
        for (key, screen) in [
            (KeyCode::KeyD, Vec2::X),
            (KeyCode::ArrowRight, Vec2::X),
            (KeyCode::KeyA, Vec2::NEG_X),
            (KeyCode::ArrowLeft, Vec2::NEG_X),
            (KeyCode::KeyW, Vec2::Y),
            (KeyCode::ArrowUp, Vec2::Y),
            (KeyCode::KeyS, Vec2::NEG_Y),
            (KeyCode::ArrowDown, Vec2::NEG_Y),
        ] {
            let was = anchor(&mut app);
            press(&mut app, &[key]);
            let moved = anchor(&mut app) - was;
            let along = crate::actor::camera::from_screen(screen);
            assert!(moved.dot(along) > 0.0, "{key:?} moved {moved}");
            assert_eq!(focused(&app), Some(at[0]), "{key:?} stepped a plinth");
        }
    }

    /// A view over the first plinth, on a floor of nought, for the pointer.
    fn looking(app: &mut App) {
        super::super::FLAT_HERE.set(true);
        let at = crate::iso::standing(plinth(first_wing(), 1));
        crate::iso::look_here(Some((at, 3.0, Vec2::new(640.0, 360.0))));
        app.update();
    }

    fn unlook() {
        crate::iso::look_here(None);
        super::super::FLAT_HERE.set(false);
    }

    fn point(app: &mut App, at: Vec2) {
        app.world_mut().resource_mut::<Finger>().0 = Some(at);
    }

    fn mouse(app: &mut App, down: bool) {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        match down {
            true => mouse.press(MouseButton::Left),
            false => mouse.release(MouseButton::Left),
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }

    #[test]
    fn a_click_focuses_the_plinth_under_it_and_a_drag_pans() {
        let (mut app, at) = hall();
        press(&mut app, &[KeyCode::Tab]);
        looking(&mut app);
        let body = |n: usize| crate::iso::to_window(plinth(first_wing(), n), 10.0).unwrap();

        point(&mut app, body(2));
        mouse(&mut app, true);
        mouse(&mut app, false);
        assert_eq!(focused(&app), Some(at[2]));

        point(&mut app, body(1));
        app.world_mut().resource_mut::<PointerOverUi>().0 = true;
        mouse(&mut app, true);
        mouse(&mut app, false);
        assert_eq!(
            focused(&app),
            Some(at[2]),
            "a click on the panel is the panel's"
        );
        app.world_mut().resource_mut::<PointerOverUi>().0 = false;

        let was = anchor(&mut app);
        mouse(&mut app, true);
        point(&mut app, body(1) + Vec2::new(60.0, 0.0));
        app.update();
        mouse(&mut app, false);
        let moved = anchor(&mut app) - was;
        unlook();
        assert!(
            moved.dot(crate::actor::camera::from_screen(Vec2::NEG_X)) > 0.0,
            "a drag right pulls the hall right, the view left: {moved}"
        );
        assert_eq!(focused(&app), Some(at[2]), "a drag is not a click");
    }
}
