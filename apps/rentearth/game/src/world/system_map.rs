//! Out of the air M lays the system over the screen instead of the planet:
//! Replica Gaia at the middle, Ochre, the station and the ship round it, drawn
//! by a shader (`system_map.wesl`). Out from Gaia's ground each is set by the
//! log of how far off it is, so the ship a few kilometres up and Ochre
//! 400,000 km off are on one picture. Dragged it turns; scrolled it nears.

use bevy::asset::uuid_handle;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::actors::camera::Eye;
use crate::world::planet::Globe;
use crate::world::space::{Bodies, Space};

const SHADER: Handle<Shader> = uuid_handle!("6d0b3f81-2c4a-4e97-b1d5-8a3f60e2c7b4");
/// Gaia's drawn radius, and how far out a tenfold of distance sets a place,
/// in the picture's half-heights.
const HOME: f32 = 0.16;
const DECADE: f32 = 0.11;
/// Ochre's drawn radius, the station's and the ship's marks.
const OTHER: f32 = 0.06;
/// Half the picture's height at the nearest and furthest, and where it opens.
const NEAREST: f32 = 0.35;
const WHOLE: f32 = 1.4;
const OPENS: f32 = 1.0;
const PIXELS_A_LINE: f32 = 20.0;
const FADES: f32 = 6.0;
const INK: Color = Color::srgba(0.75, 1.0, 0.8, 0.9);

pub struct SystemMapPlugin;

impl Plugin for SystemMapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<Orrery>::default())
            .init_resource::<View>()
            .add_systems(Startup, compile)
            .add_systems(PostStartup, spawn)
            .add_systems(Update, (turn, show).chain());
    }
}

/// How the system is looked at: open or not and how far faded in, the way
/// it is looked from, and half the picture's height.
#[derive(Resource)]
pub struct View {
    pub open: bool,
    through: f32,
    yaw: f32,
    pitch: f32,
    span: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            open: false,
            through: 0.0,
            yaw: 0.6,
            pitch: 0.9,
            span: OPENS,
        }
    }
}

#[derive(Clone, PartialEq, ShaderType, Debug)]
struct Seen {
    /// The picture's right and up, in the planet's axes; the fourth of `up`
    /// is half the picture's height.
    right: Vec4,
    up: Vec4,
    /// Gaia's drawn radius, Ochre's place and drawn radius.
    home: Vec4,
    ochre: Vec4,
    /// The station's place and whether there is one; the ship's place and
    /// whether it is out; its heading on the picture.
    station: Vec4,
    ship: Vec4,
    heading: Vec4,
    /// How opaque the whole is; the rings' radii (100 km to 100,000 km).
    fade: Vec4,
    rings: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Orrery {
    #[uniform(0)]
    seen: Seen,
}

impl UiMaterial for Orrery {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Component)]
struct Sheet;

/// A name over what it is drawn at.
#[derive(Component, Clone, Copy, PartialEq)]
enum Named {
    Home,
    Ochre,
    Station,
    Ship,
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("system_map.wesl"),
            "rentearth/system_map.wesl".to_owned(),
        ),
    );
}

fn spawn(
    mut commands: Commands,
    mut orreries: ResMut<Assets<Orrery>>,
    eye: Query<Entity, With<Eye>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let sheet = commands
        .spawn((
            Sheet,
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(-1),
            Visibility::Hidden,
            MaterialNode(orreries.add(Orrery {
                seen: Seen {
                    right: Vec4::X,
                    up: Vec4::Y.with_w(OPENS),
                    home: Vec4::ZERO,
                    ochre: Vec4::ZERO,
                    station: Vec4::ZERO,
                    ship: Vec4::ZERO,
                    heading: Vec4::ZERO,
                    fade: Vec4::ZERO,
                    rings: Vec4::ZERO,
                },
            })),
        ))
        .id();
    for named in [Named::Home, Named::Ochre, Named::Station, Named::Ship] {
        commands.spawn((
            named,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(14.0),
                ..default()
            },
            TextColor(INK),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(200.0),
                margin: UiRect::left(Val::Px(-100.0)),
                ..default()
            },
            ChildOf(sheet),
        ));
    }
}

/// How far out from Gaia's middle a place `away` metres over her ground is
/// drawn.
fn out(away: f64) -> f32 {
    HOME + DECADE * (1.0 + away.max(0.0) / 1000.0).log10() as f32
}

/// Where a place from Gaia's middle is drawn, in the planet's axes.
fn drawn(at: DVec3, radius: f64) -> Vec3 {
    let away = at.length() - radius;
    at.normalize_or_zero().as_vec3() * out(away)
}

/// The picture's right and up for a view turned `yaw` about the planet's
/// axis and tipped `pitch` toward it.
fn frame(yaw: f32, pitch: f32) -> (Vec3, Vec3) {
    let turned = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
    (turned * Vec3::X, turned * Vec3::Y)
}

#[allow(clippy::too_many_arguments)]
fn turn(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time<Real>>,
    space: Res<Space>,
    mut view: ResMut<View>,
) {
    let out = space.at.is_some();
    // `RENTEARTH_MAP`, which opens the planet's map on the ground, opens this
    // out of the air, for shots.
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let asked = *ASKED.get_or_init(|| crate::base::dev::get("RENTEARTH_MAP").is_some());
    if !out {
        view.open = false;
    } else if asked && !view.open && view.through == 0.0 {
        view.open = true;
    } else if keys.just_pressed(KeyCode::KeyM) || (view.open && keys.just_pressed(KeyCode::Escape))
    {
        keys.reset(KeyCode::Escape);
        view.open = !view.open;
    }
    let wanted = if view.open { 1.0 } else { 0.0 };
    view.through += (wanted - view.through).clamp(-1.0, 1.0) * (time.delta_secs() * FADES).min(1.0);
    if (view.through - wanted).abs() < 1e-3 {
        view.through = wanted;
    }
    if !view.open {
        return;
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_A_LINE,
    };
    if lines != 0.0 {
        view.span = (view.span * (-lines * 0.15).exp()).clamp(NEAREST, WHOLE);
    }
    if buttons.any_pressed([MouseButton::Left, MouseButton::Right]) && motion.delta != Vec2::ZERO {
        view.yaw -= motion.delta.x * 0.006;
        view.pitch = (view.pitch + motion.delta.y * 0.006).clamp(-1.5, 1.5);
    }
}

/// Metres as a figure to read at a glance.
fn far(metres: f64) -> String {
    let km = metres / 1000.0;
    match km {
        k if k < 10.0 => format!("{:.0} m", metres.max(0.0)),
        k if k < 1_000.0 => format!("{k:.1} km"),
        k => {
            let mut digits = (k.round() as u64).to_string();
            let mut at = digits.len();
            while at > 3 {
                at -= 3;
                digits.insert(at, ',');
            }
            format!("{digits} km")
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    view: Res<View>,
    space: Res<Space>,
    globe: Res<Globe>,
    bodies: Option<Res<Bodies>>,
    ships: Query<&crate::craft::ship::Ship>,
    mut sheet: Query<(&mut Visibility, &MaterialNode<Orrery>, &ComputedNode), With<Sheet>>,
    mut names: Query<(&Named, &mut Text, &mut Node, &mut Visibility), Without<Sheet>>,
    mut orreries: ResMut<Assets<Orrery>>,
) {
    let Ok((mut seen, orrery, node)) = sheet.single_mut() else {
        return;
    };
    let shown = view.through > 0.0;
    seen.set_if_neq(match shown {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    });
    let (Some(bodies), Some(ship), true) = (bodies, space.at, shown) else {
        return;
    };
    let Some(was) = orreries.get(&orrery.0).map(|o| o.seen.clone()) else {
        return;
    };
    let home = &bodies.0[0];
    let (right, up) = frame(view.yaw, view.pitch);
    let ochre = bodies.0.get(1);
    let ochre_at = ochre.map_or(Vec3::ZERO, |o| drawn(o.centre, home.radius));
    let station = crate::places::station::orbit();
    let ship_at = drawn(ship, home.radius);
    let heading = ships
        .iter()
        .max_by(|a, b| a.speed().total_cmp(&b.speed()))
        .map(|s| globe.planetward(s.velocity).as_vec3())
        .and_then(|v| v.try_normalize())
        .map_or(Vec2::ZERO, |v| Vec2::new(v.dot(right), v.dot(up)));
    let rings = Vec4::new(out(1e5), out(1e6), out(1e7), out(1e8));
    let drawn_now = Seen {
        right: right.extend(0.0),
        up: up.extend(view.span),
        home: Vec4::new(0.0, 0.0, 0.0, HOME),
        ochre: ochre_at.extend(if ochre.is_some() { OTHER } else { 0.0 }),
        station: station
            .map(|at| drawn(at, home.radius))
            .unwrap_or(Vec3::ZERO)
            .extend(if station.is_some() { 1.0 } else { 0.0 }),
        ship: ship_at.extend(1.0),
        heading: heading.extend(0.0).extend(0.0),
        fade: Vec4::new(view.through, 0.0, 0.0, 0.0),
        rings,
    };
    if drawn_now != was
        && let Some(mut orrery) = orreries.get_mut(&orrery.0)
    {
        orrery.seen = drawn_now;
    }
    // The names, where the shader draws what they name.
    let size = (node.size() * node.inverse_scale_factor()).max(Vec2::ONE);
    // Set off from what it names by `by`, in pixels.
    let on = |at: Vec3, by: Vec2| {
        let flat = Vec2::new(at.dot(right), at.dot(up)) / view.span;
        let px = size / 2.0 + Vec2::new(flat.x * size.y / 2.0, -flat.y * size.y / 2.0) + by;
        (px.x, px.y)
    };
    let below = |radius: f32| Vec2::new(0.0, (radius + 0.02) * size.y / 2.0 / view.span);
    for (named, mut text, mut node, mut seen) in &mut names {
        let (said, (x, y)) = match named {
            Named::Home => (
                format!("REPLICA GAIA\n{} up", far(ship.length() - home.radius)),
                on(Vec3::ZERO, below(HOME)),
            ),
            Named::Ochre => match ochre {
                Some(o) => (
                    format!("OCHRE\n{}", far(ship.distance(o.centre) - o.radius)),
                    on(ochre_at, below(OTHER)),
                ),
                None => (String::new(), (0.0, 0.0)),
            },
            Named::Station => match station {
                Some(at) => (
                    format!(
                        "{}\n{}",
                        crate::places::station::name().to_uppercase(),
                        far(ship.distance(at))
                    ),
                    on(drawn(at, home.radius), Vec2::new(-130.0, -46.0)),
                ),
                None => (String::new(), (0.0, 0.0)),
            },
            Named::Ship => ("YOU".to_owned(), on(ship_at, Vec2::new(70.0, -24.0))),
        };
        seen.set_if_neq(match said.is_empty() {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
        if text.0 != said {
            text.0 = said;
        }
        let (left, top) = (Val::Px(x.round()), Val::Px(y.round()));
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ship a few kilometres up and Ochre 400,000 km off are both on the
    /// picture, the ship just off Gaia and Ochre inside the furthest view.
    #[test]
    fn near_and_far_are_on_one_picture() {
        let ship = out(30_000.0);
        let ochre = out(397_000_000.0);
        assert!(ship > HOME && ship < HOME + 0.2, "{ship}");
        assert!(ochre < WHOLE - OTHER, "{ochre}");
        assert!(ochre > ship + 0.3, "{ochre} vs {ship}");
    }
}
