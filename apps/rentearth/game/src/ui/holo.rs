//! Hologram screens over a ship's computers: a screen of the UI kit drawn
//! to a texture by its own camera, on a quad turned to whoever looks, and
//! clicked through where the eye's ray meets it, as Bevy's
//! `render_ui_to_texture` does.

use bevy::asset::uuid::Uuid;
use bevy::camera::{NormalizedRenderTarget, RenderTarget};
use bevy::picking::PickingSystems;
use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::PrimaryWindow;

use crate::actors::camera::Eye;
use crate::craft::ship::Ship;
use crate::places::scene::pieces::Placed;
use crate::ui::language::keys::hud::{self, holo as said};
use crate::ui::{self, Ease, Look, Looks, Tint};
use kbve_i18n::I18n;

/// The pieces a hologram stands over.
const OVER: &str = "ship_computer__";
/// The screen as laid out, and how many texels to its pixel.
const LAID: Vec2 = Vec2::new(480.0, 270.0);
const DENSITY: f32 = 2.0;
/// Metres across, and where it stands over the computer's origin.
const WIDE: f32 = 0.7;
const STANDS: Vec3 = Vec3::new(0.0, 1.62, 0.33);
/// How much brighter than its texture it is drawn, for the bloom to take.
const GLOWS: f32 = 1.6;
/// Within this many metres of the eye a hologram is drawn afresh each frame.
const AWAKE: f32 = 14.0;
/// How far the eye may be to click one.
const REACH: f32 = 6.0;

const POINTER: PointerId =
    PointerId::Custom(Uuid::from_u128(0x7e1d_4a0b_9c3f_4e25_8b61_d2f0_a5c7_3e94));

const CYAN: Color = Color::srgb(0.55, 0.95, 1.0);
const DIM: Color = Color::srgba(0.55, 0.95, 1.0, 0.6);
const GLASS: Color = Color::srgba(0.01, 0.06, 0.09, 0.78);
const RIM: Color = Color::srgba(0.55, 0.95, 1.0, 0.7);

pub struct HoloPlugin;

impl Plugin for HoloPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, pointer)
            .add_systems(First, point.in_set(PickingSystems::Input))
            .add_systems(Update, (raise, face, read))
            .add_systems(PostUpdate, wake.after(bevy::ui::UiSystems::Layout))
            .add_observer(page);
    }
}

/// A hologram: its camera and texture, and the page shown.
#[derive(Component)]
pub struct Holo {
    camera: Entity,
    image: Handle<Image>,
    page: Page,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Flight,
    Ship,
}

impl Page {
    const ALL: [Page; 2] = [Page::Flight, Page::Ship];

    fn name(self) -> &'static str {
        match self {
            Page::Flight => said::FLIGHT,
            Page::Ship => said::SHIP,
        }
    }
}

/// A tab on a hologram, the page it turns to.
#[derive(Component)]
struct Turns(Entity, Page);

/// One of a hologram's lines, the nth of its page: its name, then what it
/// reads.
#[derive(Component)]
struct Reading(Entity, usize, usize);

/// What a page says of a ship, line by line: each reading's name and what it
/// reads.
fn readings(page: Page, ship: Option<&Ship>, words: &I18n) -> [[String; 2]; 3] {
    let line = |key: &str, reads: String| [words.get(key).to_uppercase(), reads];
    let keys = match page {
        Page::Flight => [hud::keys::COURSE, hud::SPEED, said::CLIMB],
        Page::Ship => [said::FRAME, said::GROUND, said::STATUS],
    };
    let Some(ship) = ship else {
        return keys.map(|key| line(key, "--".into()));
    };
    let reads = match page {
        Page::Flight => {
            let degrees = (-ship.heading.to_degrees()).rem_euclid(360.0);
            let rate = ship.velocity.y;
            [
                format!("{degrees:03.0}"),
                format!("{:.0} M/S", ship.velocity.length()),
                match rate.abs() < 0.3 {
                    true => words.get(hud::LEVEL).to_uppercase(),
                    false => format!("{rate:+.0} M/S"),
                },
            ]
        }
        Page::Ship => [
            ship.frame.to_uppercase(),
            format!("{:.0} M/S", ship.velocity.xz().length()),
            words
                .get(match ship.velocity.length() < 0.5 {
                    true => said::DOCKED,
                    false => said::UNDERWAY,
                })
                .to_uppercase(),
        ],
    };
    let mut reads = reads.into_iter();
    keys.map(|key| line(key, reads.next().unwrap_or_default()))
}

fn texels() -> UVec2 {
    (LAID * DENSITY).as_uvec2()
}

fn px(laid: f32) -> Val {
    Val::Px(laid * DENSITY)
}

fn words(said: &str, size: f32, colour: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(said),
        TextFont {
            font: ui::display(),
            font_size: FontSize::Px(size * DENSITY),
            ..default()
        },
        TextColor(colour),
    )
}

/// A hologram raised over each computer placed.
#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    placed: Query<(Entity, &Placed), Added<Placed>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (computer, piece) in &placed {
        if !piece.piece.starts_with(OVER) {
            continue;
        }
        let size = texels();
        let image = images.add(Image::new_target_texture(
            size.x,
            size.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        let camera = commands
            .spawn((
                Camera2d,
                Camera {
                    order: -10,
                    is_active: false,
                    clear_color: ClearColorConfig::Custom(Color::NONE),
                    ..default()
                },
                RenderTarget::Image(image.clone().into()),
            ))
            .id();
        let tall = WIDE * LAID.y / LAID.x;
        let holo = commands
            .spawn((
                Mesh3d(meshes.add(Rectangle::new(WIDE, tall))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::LinearRgba(LinearRgba::rgb(GLOWS, GLOWS, GLOWS)),
                    base_color_texture: Some(image.clone()),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })),
                Transform::from_translation(STANDS),
                bevy::light::NotShadowCaster,
                Holo {
                    camera,
                    image,
                    page: Page::Flight,
                },
                ChildOf(computer),
            ))
            .id();
        lay(&mut commands, holo, camera);
    }
}

/// A hologram's screen: a framed glass, its tabs and its lines.
fn lay(commands: &mut Commands, holo: Entity, camera: Entity) {
    let root = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(px(14.0)),
                flex_direction: FlexDirection::Column,
                row_gap: px(6.0),
                ..default()
            },
            UiTargetCamera(camera),
        ))
        .id();
    ui::frame_at(commands, root, ui::Framed::new(GLASS, RIM), DENSITY);
    let tabs = commands
        .spawn((
            Node {
                column_gap: px(8.0),
                margin: UiRect::bottom(px(6.0)),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    for page in Page::ALL {
        let tab = commands
            .spawn((
                Node {
                    width: px(96.0),
                    height: px(28.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Hovered::default(),
                Ease::shown(),
                Looks::still(Look::default()),
                Turns(holo, page),
                ChildOf(tabs),
            ))
            .id();
        let framed = ui::Framed::new(Color::NONE, DIM).lit(
            Color::srgba(0.55, 0.95, 1.0, 0.18),
            CYAN,
            Color::srgba(0.55, 0.95, 1.0, 0.25),
        );
        ui::frame_at(commands, tab, framed, DENSITY);
        commands.spawn((
            words("", 15.0, DIM),
            ui::Said::key(page.name()),
            Tint {
                by: tab,
                rest: DIM,
                lit: CYAN,
            },
            Pickable::IGNORE,
            ChildOf(tab),
        ));
    }
    for nth in 0..3 {
        let line = commands
            .spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(root),
            ))
            .id();
        for (part, size, colour) in [(0, 15.0, DIM), (1, 24.0, CYAN)] {
            commands.spawn((
                words("", size, colour),
                Reading(holo, nth, part),
                Pickable::IGNORE,
                ChildOf(line),
            ));
        }
    }
}

/// A hologram near the eye is drawn on a frame its face changed, and on the
/// frame it comes near; otherwise each keeps its last picture, as the visor
/// does.
fn wake(
    eye: Query<&GlobalTransform, With<Eye>>,
    holos: Query<(&Holo, &GlobalTransform)>,
    changed: Query<&ComputedUiTargetCamera, crate::ui::visor::Redrawn>,
    mut cameras: Query<&mut Camera, Without<Eye>>,
    mut drawn: Local<bevy::platform::collections::HashSet<Entity>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for (holo, at) in &holos {
        let toward = at.translation() - eye.translation();
        let near = toward.length() < AWAKE && toward.dot(*eye.forward()) > 0.0;
        let fresh = match near {
            true => drawn.insert(holo.camera),
            false => {
                drawn.remove(&holo.camera);
                false
            }
        };
        let draw = near && (fresh || changed.iter().any(|on| on.get() == Some(holo.camera)));
        if let Ok(mut camera) = cameras.get_mut(holo.camera)
            && camera.is_active != draw
        {
            camera.is_active = draw;
        }
    }
}

/// Each hologram turns about the up of its computer to face the eye.
fn face(
    eye: Query<&GlobalTransform, With<Eye>>,
    parents: Query<&GlobalTransform, Without<Holo>>,
    mut holos: Query<(&mut Transform, &GlobalTransform, &ChildOf), With<Holo>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for (mut local, at, under) in &mut holos {
        let Ok(parent) = parents.get(under.parent()) else {
            continue;
        };
        let toward = parent
            .rotation()
            .inverse()
            .mul_vec3(eye.translation() - at.translation());
        if toward.xz().length_squared() < 1e-4 {
            continue;
        }
        let turned = Quat::from_rotation_y(toward.x.atan2(toward.z));
        if local.rotation.angle_between(turned) > 1e-3 {
            local.rotation = turned;
        }
    }
}

/// The ship is found each time, as it is made the ship after its pieces are.
fn read(
    holos: Query<&Holo>,
    parents: Query<&ChildOf>,
    ships: Query<&Ship>,
    words: Option<Res<I18n>>,
    mut lines: Query<(&Reading, &mut Text)>,
) {
    // A hologram's lines come together: its readings are made once for them.
    let Some(words) = words else {
        return;
    };
    let mut made: Option<(Entity, [[String; 2]; 3])> = None;
    for (reading, mut text) in &mut lines {
        let Ok(holo) = holos.get(reading.0) else {
            continue;
        };
        if made.as_ref().is_none_or(|(of, _)| *of != reading.0) {
            let ship = parents
                .iter_ancestors(reading.0)
                .find_map(|e| ships.get(e).ok());
            made = Some((reading.0, readings(holo.page, ship, &words)));
        }
        let Some((_, said)) = &made else {
            continue;
        };
        let said = &said[reading.1][reading.2];
        if text.0 != *said {
            text.0.clone_from(said);
        }
    }
}

fn page(mut click: On<PointerClick>, tabs: Query<&Turns>, mut holos: Query<&mut Holo>) {
    let Ok(Turns(holo, page)) = tabs.get(click.event_target()) else {
        return;
    };
    click.propagate(false);
    if let Ok(mut holo) = holos.get_mut(*holo) {
        holo.page = *page;
    }
}

/// How far along `ray` it meets a hologram standing at `at`, within reach,
/// and where on its face, from the top left.
fn met(ray: Ray3d, at: &GlobalTransform) -> Option<(f32, Vec2)> {
    let tall = WIDE * LAID.y / LAID.x;
    let local = at.affine().inverse();
    let o = local.transform_point3(ray.origin);
    let d = local.transform_vector3(*ray.direction);
    if d.z.abs() < 1e-6 {
        return None;
    }
    let t = -o.z / d.z;
    let p = o + d * t;
    let inside = p.x.abs() <= WIDE / 2.0 && p.y.abs() <= tall / 2.0;
    let distance = (at.transform_point(p) - ray.origin).length();
    (t > 0.0 && inside && distance < REACH)
        .then(|| (distance, Vec2::new(p.x / WIDE + 0.5, 0.5 - p.y / tall)))
}

/// Where the eye's ray through the cursor meets a hologram within reach, as
/// a point of its texture: the hologram's own pointer moves there, and the
/// mouse's buttons press it.
#[allow(clippy::too_many_arguments)]
fn point(
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    holos: Query<(&Holo, &GlobalTransform)>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut last: Local<Option<(Handle<Image>, Vec2)>>,
    mut input: MessageWriter<PointerInput>,
) {
    let hit = (|| {
        let cursor = window.single().ok()?.cursor_position()?;
        let (camera, from) = eye.single().ok()?;
        let ray = camera.viewport_to_world(from, cursor).ok()?;
        holos
            .iter()
            .filter_map(|(holo, at)| {
                let (distance, uv) = met(ray, at)?;
                Some((distance, holo.image.clone(), uv * texels().as_vec2()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, image, at)| (image, at))
    })();
    let location = |image: &Handle<Image>, position: Vec2| Location {
        target: NormalizedRenderTarget::Image(image.clone().into()),
        position,
    };
    match (&hit, &*last) {
        (Some((image, at)), _) => {
            let delta = last.as_ref().map_or(Vec2::ZERO, |(_, was)| *at - *was);
            input.write(PointerInput::new(
                POINTER,
                location(image, *at),
                PointerAction::Move { delta },
            ));
            let press = match (
                buttons.just_pressed(MouseButton::Left),
                buttons.just_released(MouseButton::Left),
            ) {
                (true, _) => Some(PointerAction::Press(PointerButton::Primary)),
                (_, true) => Some(PointerAction::Release(PointerButton::Primary)),
                _ => None,
            };
            if let Some(press) = press {
                input.write(PointerInput::new(POINTER, location(image, *at), press));
            }
        }
        (None, Some((image, _))) => {
            input.write(PointerInput::new(
                POINTER,
                location(image, Vec2::splat(-1.0)),
                PointerAction::Move { delta: Vec2::ZERO },
            ));
        }
        (None, None) => {}
    }
    *last = hit;
}

fn pointer(mut commands: Commands) {
    commands.spawn(POINTER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hologram_with_no_ship_says_so_and_never_panics() {
        let words = ui::language::words("en");
        for page in Page::ALL {
            for [name, reads] in readings(page, None, &words) {
                assert!(!name.is_empty());
                assert_eq!(reads, "--");
            }
        }
    }

    #[test]
    fn a_ray_meets_a_hologram_where_it_points_and_not_past_its_edge_or_reach() {
        let at = GlobalTransform::from(
            Transform::from_xyz(2.0, 1.5, -3.0).with_rotation(Quat::from_rotation_y(0.4)),
        );
        let point = |uv: Vec2| {
            let tall = WIDE * LAID.y / LAID.x;
            at.transform_point(Vec3::new((uv.x - 0.5) * WIDE, (0.5 - uv.y) * tall, 0.0))
        };
        let from = at.transform_point(Vec3::new(0.0, 0.0, 2.0));
        for uv in [
            Vec2::new(0.5, 0.5),
            Vec2::new(0.1, 0.2),
            Vec2::new(0.9, 0.8),
        ] {
            let ray = Ray3d::new(from, Dir3::new(point(uv) - from).unwrap());
            let (distance, got) = met(ray, &at).expect("it meets");
            assert!((got - uv).length() < 1e-4, "{got} for {uv}");
            assert!((distance - (point(uv) - from).length()).abs() < 1e-4);
        }
        let past = Ray3d::new(from, Dir3::new(point(Vec2::new(1.2, 0.5)) - from).unwrap());
        assert!(met(past, &at).is_none());
        let away = Ray3d::new(from, Dir3::new(from - point(Vec2::splat(0.5))).unwrap());
        assert!(met(away, &at).is_none());
        let far = at.transform_point(Vec3::new(0.0, 0.0, REACH + 1.0));
        let beyond = Ray3d::new(far, Dir3::new(point(Vec2::splat(0.5)) - far).unwrap());
        assert!(met(beyond, &at).is_none());
    }

    #[test]
    fn its_texture_is_its_layout_at_its_density() {
        assert_eq!(texels(), UVec2::new(960, 540));
    }
}
