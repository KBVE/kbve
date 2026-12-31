//! The HUD as a helmet's visor: every plate laid in one atlas texture, drawn
//! only when a plate changes, and shown on panels turned in toward the eye by
//! a camera of its own over the world, so walls never cut it and the world's
//! TAA never smears it. Two cameras however many panels. Panels trail the
//! eye's turns and spring back. Worn with a helmet, off without.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{BlendState, TextureFormat};
use bevy::text::TextLayoutInfo;
use bevy::ui::{ComputedUiTargetCamera, IsDefaultUiCamera, UiGlobalTransform, UiSystems};

use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::base::Screen;
use crate::items::gear::{Slot, Wears};

/// The layer only the visor draws.
const LAYER: usize = 3;
const FOV: f32 = 40.0_f32.to_radians();
/// Metres from the visor's eye to where its panels stand.
const DEPTH: f32 = 1.0;
/// How far a panel is turned in round its outer edge, and tipped toward the
/// eye round its top.
const TURN: f32 = 20.0_f32.to_radians();
const TIP: f32 = 8.0_f32.to_radians();
/// How far a panel at the foot leans back, as a console does.
const LEAN: f32 = 28.0_f32.to_radians();
/// Texels to a laid-out pixel, so words stay sharp on a turned panel.
const DENSITY: f32 = 2.0;
/// The atlas laid out, its panels stacked down it a gap apart.
const ATLAS: Vec2 = Vec2::new(640.0, 768.0);
const GAP: f32 = 4.0;
/// Seconds of the eye's turn the panels trail by, and the most they trail,
/// as a share of the visor's half height.
const LAG: f32 = 0.012;
const MOST: f32 = 0.12;
/// Of the gap a second the trail closes, and the power comes and goes.
const SETTLES: f32 = 9.0;
const POWERS: f32 = 2.5;

pub struct VisorPlugin;

impl Plugin for VisorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Power>()
            .add_systems(Startup, spawn)
            .add_systems(Update, (default_ui, follow, power, lay, sway).chain())
            .add_systems(PostUpdate, redraw.after(UiSystems::Layout));
    }
}

/// Which corner of the screen a panel stands in, or the middle of its foot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corner {
    TopLeft,
    TopRight,
    Foot,
}

impl Corner {
    /// Which way out from the middle its sides lie.
    fn side(self) -> f32 {
        match self {
            Corner::TopLeft => -1.0,
            Corner::TopRight => 1.0,
            Corner::Foot => 0.0,
        }
    }
}

/// The visor's camera, what its panels hang from, the atlas's camera and
/// the panels' one material, and how far down the atlas is taken.
#[derive(Resource)]
struct Visor {
    camera: Entity,
    rig: Entity,
    atlas: Entity,
    material: Handle<StandardMaterial>,
    taken: f32,
}

/// How far the visor is on, nought to one.
#[derive(Resource, Default)]
struct Power(f32);

/// A panel: its corner, where in from it a plate stands, and its size laid
/// out.
#[derive(Component)]
struct Panel {
    corner: Corner,
    inset: Vec2,
    laid: Vec2,
}

/// What a panel's quad is to its pivot.
#[derive(Component)]
struct Pane;

fn spawn(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let camera = commands
        .spawn((
            Camera3d::default(),
            Camera {
                order: 1,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                },
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                fov: FOV,
                ..default()
            }),
            Msaa::Off,
            Tonemapping::None,
            DebandDither::Disabled,
            RenderLayers::layer(LAYER),
        ))
        .id();
    let rig = commands
        .spawn((Transform::default(), Visibility::default(), ChildOf(camera)))
        .id();
    let size = (ATLAS * DENSITY).as_uvec2();
    let image = images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let atlas = commands
        .spawn((
            Camera2d,
            Camera {
                order: -9,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                ..default()
            },
            RenderTarget::Image(ImageRenderTarget {
                handle: image.clone(),
                scale_factor: DENSITY,
            }),
        ))
        .id();
    let material = materials.add(StandardMaterial {
        base_color: Color::NONE,
        base_color_texture: Some(image),
        alpha_mode: AlphaMode::Premultiplied,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(Visor {
        camera,
        rig,
        atlas,
        material,
        taken: 0.0,
    });
}

/// The eye keeps the screens laid on it, though the visor's camera is later.
fn default_ui(
    mut commands: Commands,
    eyes: Query<Entity, (With<Eye>, Without<IsDefaultUiCamera>)>,
) {
    for eye in &eyes {
        commands.entity(eye).insert(IsDefaultUiCamera);
    }
}

/// Makes the visor's panels for a screen's plates.
#[derive(SystemParam)]
pub struct Panels<'w> {
    visor: Option<ResMut<'w, Visor>>,
    meshes: ResMut<'w, Assets<Mesh>>,
}

impl Panels<'_> {
    /// A panel in `corner` of `laid` pixels, a plate standing `inset` in from
    /// its corner; the node its plate is laid in, or none when the HUD is
    /// the atlas is full, when it is drawn flat.
    pub fn panel(
        &mut self,
        commands: &mut Commands,
        corner: Corner,
        laid: Vec2,
        inset: Vec2,
    ) -> Option<Entity> {
        let visor = self.visor.as_mut()?;
        let Some(top) = room(visor.taken, laid) else {
            warn!("visor: no room in the atlas for a {laid} panel");
            return None;
        };
        visor.taken = top + laid.y + GAP;
        let slot = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(top),
                    width: Val::Px(laid.x),
                    height: Val::Px(laid.y),
                    overflow: Overflow::clip(),
                    ..default()
                },
                UiTargetCamera(visor.atlas),
            ))
            .id();
        let mut quad = Mesh::from(Rectangle::new(1.0, 1.0));
        if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            quad.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        {
            for uv in uvs.iter_mut() {
                *uv = within(Vec2::from(*uv), top, laid).into();
            }
        }
        commands.spawn((
            Panel {
                corner,
                inset,
                laid,
            },
            Transform::default(),
            Visibility::default(),
            ChildOf(visor.rig),
            children![(
                Pane,
                Mesh3d(self.meshes.add(quad)),
                MeshMaterial3d(visor.material.clone()),
                Transform::default(),
                RenderLayers::layer(LAYER),
                bevy::light::NotShadowCaster,
                Pickable::IGNORE,
            )],
        ));
        Some(slot)
    }
}

/// Where down the atlas a panel `laid` goes, `taken` of it gone; none if it
/// does not fit.
fn room(taken: f32, laid: Vec2) -> Option<f32> {
    (laid.x <= ATLAS.x && taken + laid.y <= ATLAS.y).then_some(taken)
}

/// A quad's `uv` moved to a panel's part of the atlas, `top` down it.
fn within(uv: Vec2, top: f32, laid: Vec2) -> Vec2 {
    (Vec2::new(0.0, top) + uv * laid) / ATLAS
}

/// The visor draws wherever the eye does, a shot's canvas too.
fn follow(
    visor: Res<Visor>,
    eye: Query<&RenderTarget, (With<Eye>, Changed<RenderTarget>)>,
    mut cameras: Query<&mut RenderTarget, Without<Eye>>,
) {
    let (Ok(target), Ok(mut ours)) = (eye.single(), cameras.get_mut(visor.camera)) else {
        return;
    };
    *ours = target.clone();
}

/// Whether a helmet is drawn on the player, not just held in the head slot.
fn helmeted(wears: Option<&Wears>) -> bool {
    wears.is_some_and(|drawn| drawn.0.contains_key(&Slot::Head))
}

/// On with a helmet in play and the bag shut, flickering up and fading down.
#[allow(clippy::too_many_arguments)]
fn power(
    time: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    map: Option<Res<crate::world::map::MapView>>,
    bag: Option<Res<crate::ui::inventory::Open>>,
    player: Query<Option<&Wears>, With<Player>>,
    visor: Res<Visor>,
    mut level: ResMut<Power>,
    mut cameras: Query<&mut Camera>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let on = *screen.get() == Screen::Playing
        && !map.as_ref().is_some_and(|map| map.open)
        && !bag.as_ref().is_some_and(|bag| bag.0)
        && player.iter().any(helmeted);
    let dt = time.delta_secs().min(0.1);
    let was = level.0;
    if (was >= 1.0) != on {
        debug!(
            "visor: power {} (screen {:?}, map {}, bag {}, helmeted {})",
            if on { "on" } else { "off" },
            screen.get(),
            map.as_ref().is_some_and(|map| map.open),
            bag.as_ref().is_some_and(|bag| bag.0),
            player.iter().any(helmeted)
        );
    }
    level.0 = match on {
        true => (was + POWERS * dt).min(1.0),
        false => (was - 2.0 * POWERS * dt).max(0.0),
    };
    let lit = level.0 > 0.0;
    if let Ok(mut camera) = cameras.get_mut(visor.camera)
        && camera.is_active != lit
    {
        camera.is_active = lit;
    }
    if level.0 == was && (level.0 == 0.0 || level.0 == 1.0) {
        return;
    }
    let shown = glow(level.0, time.elapsed_secs());
    let colour = Color::LinearRgba(LinearRgba::new(shown, shown, shown, shown));
    if let Some(mut material) = materials.get_mut(&visor.material)
        && material.base_color != colour
    {
        material.base_color = colour;
    }
}

pub(crate) type Redrawn = Or<(
    Changed<ComputedNode>,
    Changed<UiGlobalTransform>,
    Changed<InheritedVisibility>,
    Changed<TextLayoutInfo>,
    Changed<TextColor>,
    Changed<BackgroundColor>,
    Changed<BorderColor>,
    Changed<ImageNode>,
)>;

/// Frames the atlas is drawn for once its plates change: what is on it may
/// take a few to be ready to draw.
const DRAWS: u32 = 8;

/// The atlas is drawn while it wakes and as its plates change, and kept as it
/// is otherwise; a change while the visor is off is drawn when it comes on.
fn redraw(
    visor: Res<Visor>,
    power: Res<Power>,
    changed: Query<&ComputedUiTargetCamera, Redrawn>,
    mut gone: RemovedComponents<ComputedUiTargetCamera>,
    mut cameras: Query<&mut Camera>,
    mut owed: Local<u32>,
) {
    let waking = power.0 > 0.0 && power.0 < 1.0;
    if waking || gone.read().count() > 0 || changed.iter().any(|on| on.get() == Some(visor.atlas)) {
        *owed = DRAWS;
    }
    // `RENTEARTH_VISOR_ALWAYS=1` draws it every frame it is on.
    let always = crate::base::dev::on("RENTEARTH_VISOR_ALWAYS");
    let draw = (*owed > 0 || always) && power.0 > 0.0;
    if draw {
        *owed -= 1;
    }
    if let Ok(mut camera) = cameras.get_mut(visor.atlas)
        && camera.is_active != draw
    {
        camera.is_active = draw;
    }
}

/// How bright the panels are at `power`: they stutter on as a screen waking.
fn glow(power: f32, t: f32) -> f32 {
    if power <= 0.0 || power >= 1.0 {
        return power;
    }
    let stutter = ((t * 37.0).sin() * (t * 23.0).sin()).abs();
    power * (0.55 + 0.45 * stutter)
}

/// Each panel at its corner, turned in round its outer edge, as large as its
/// plate was flat; growing from a line as the visor wakes.
fn lay(
    visor: Res<Visor>,
    power: Res<Power>,
    cameras: Query<&Camera>,
    mut panels: Query<(&Panel, &Children, &mut Transform), Without<Pane>>,
    mut panes: Query<&mut Transform, With<Pane>>,
) {
    let Some(screen) = cameras
        .get(visor.camera)
        .ok()
        .and_then(|camera| camera.logical_viewport_size())
    else {
        return;
    };
    let half = (FOV * 0.5).tan() * DEPTH;
    let per_pixel = 2.0 * half / screen.y.max(1.0);
    let half_wide = half * screen.x / screen.y.max(1.0);
    let woken = smooth(power.0).max(0.02);
    for (panel, children, mut at) in &mut panels {
        let side = panel.corner.side();
        let inset = panel.inset * per_pixel;
        let size = panel.laid * per_pixel * Vec2::new(1.0, woken);
        let (corner, turn, down) = match panel.corner {
            Corner::Foot => (
                Vec3::new(0.0, inset.y - half, -DEPTH),
                Quat::from_rotation_x(-LEAN),
                -1.0,
            ),
            _ => (
                Vec3::new(side * (half_wide - inset.x), half - inset.y, -DEPTH),
                Quat::from_rotation_y(-side * TURN) * Quat::from_rotation_x(TIP),
                1.0,
            ),
        };
        at.set_if_neq(Transform::from_translation(corner).with_rotation(turn));
        let pane = Transform::from_xyz(-side * size.x * 0.5, -down * size.y * 0.5, 0.0)
            .with_scale(size.extend(1.0));
        for child in children {
            if let Ok(mut at) = panes.get_mut(*child) {
                at.set_if_neq(pane);
            }
        }
    }
}

/// The panels trail the eye's turns, and spring back when it is still.
fn sway(
    time: Res<Time<Real>>,
    visor: Res<Visor>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut rig: Query<&mut Transform>,
    mut last: Local<Option<Quat>>,
    mut trail: Local<Vec2>,
) {
    let (Ok(eye), Ok(mut at)) = (eye.single(), rig.get_mut(visor.rig)) else {
        return;
    };
    let dt = time.delta_secs().clamp(1e-4, 0.1);
    let now = eye.rotation();
    let turned = last.map_or(Vec2::ZERO, |was| turn(was, now));
    *last = Some(now);
    let most = MOST * (FOV * 0.5).tan() * DEPTH;
    let toward = (turned / dt * LAG * DEPTH).clamp_length_max(most);
    let was = *trail;
    *trail = was + (toward - was) * (1.0 - (-SETTLES * dt).exp());
    let laid = Transform::from_xyz(trail.x, trail.y, 0.0);
    at.set_if_neq(laid);
}

/// Where the eye looked a moment ago, `was`, as seen from how it looks now:
/// leftward and down are negative, in radians across its view.
fn turn(was: Quat, now: Quat) -> Vec2 {
    let then = now.inverse() * was * Vec3::NEG_Z;
    Vec2::new(then.x.atan2(-then.z), then.y.atan2(-then.z))
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_right_leaves_the_last_look_on_the_left() {
        let was = Quat::IDENTITY;
        let right = Quat::from_rotation_y(-0.1);
        let then = turn(was, right);
        assert!((then.x + 0.1).abs() < 1e-4, "{then:?}");
        assert!(then.y.abs() < 1e-4);
        let up = Quat::from_rotation_x(0.05);
        assert!((turn(was, up).y + 0.05).abs() < 1e-4);
    }

    #[test]
    fn the_visor_wakes_in_a_stutter_and_settles_steady() {
        assert_eq!(glow(0.0, 1.0), 0.0);
        assert_eq!(glow(1.0, 1.0), 1.0);
        let waking: Vec<f32> = (0..20).map(|n| glow(0.5, n as f32 * 0.013)).collect();
        assert!(waking.iter().all(|g| (0.27..=0.5).contains(g)));
        assert!(waking.iter().any(|g| *g < 0.4) && waking.iter().any(|g| *g > 0.45));
    }

    #[test]
    fn panels_stack_down_the_atlas_until_it_is_full() {
        let laid = Vec2::new(300.0, 130.0);
        assert_eq!(room(0.0, laid), Some(0.0));
        assert_eq!(room(ATLAS.y - 130.0, laid), Some(ATLAS.y - 130.0));
        assert_eq!(room(ATLAS.y - 129.0, laid), None);
        assert_eq!(room(0.0, Vec2::new(ATLAS.x + 1.0, 10.0)), None);
        assert_eq!(
            within(Vec2::ZERO, 140.0, laid),
            Vec2::new(0.0, 140.0) / ATLAS
        );
        assert_eq!(
            within(Vec2::ONE, 140.0, laid),
            Vec2::new(300.0, 270.0) / ATLAS
        );
    }

    #[test]
    fn a_helmet_is_what_covers_the_head() {
        let mut worn = Wears::default();
        assert!(!helmeted(Some(&worn)));
        worn.0.insert(Slot::Head, "soldier_v1".into());
        assert!(helmeted(Some(&worn)));
        assert!(!helmeted(None));
    }
}
