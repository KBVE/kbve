//! The world map drawn into a picture, off unless `RAREICON_MAP_SHOT` names a
//! file. The window cannot be trusted for it: a display asleep or covered hands
//! back a black frame. Pair with `RAREICON_MAP` to say how far it has eased.
//!
//! ```sh
//! RAREICON_MAP=1 RAREICON_MAP_SHOT=dist/map.png cargo run --features dev
//! ```

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::ui::map::MapRoot;

/// Seconds for the bake to land, and again once the ways round the player
/// are worked out, which is what a map left up rebakes for.
const SETTLE: f32 = 30.0;

const SIZE: UVec2 = UVec2::new(1920, 1080);

pub struct ChartPlugin;

impl Plugin for ChartPlugin {
    fn build(&self, app: &mut App) {
        if super::asked("map_shot").is_none() {
            return;
        }
        app.add_systems(Update, (aim, take));
    }
}

#[derive(Resource)]
struct Picture(Handle<Image>);

fn aim(
    mut commands: Commands,
    picture: Option<Res<Picture>>,
    mut images: ResMut<Assets<Image>>,
    roots: Query<Entity, With<MapRoot>>,
) {
    if picture.is_some() {
        return;
    }
    let Ok(root) = roots.single() else { return };
    let image = images.add(Image::new_target_texture(
        SIZE.x,
        SIZE.y,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: 50,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
        ))
        .id();
    commands.entity(root).insert(UiTargetCamera(camera));
    commands.insert_resource(Picture(image));
}

fn take(
    mut commands: Commands,
    time: Res<Time>,
    picture: Option<Res<Picture>>,
    mut taken: Local<bool>,
    mut quit: MessageWriter<AppExit>,
) {
    let Some(picture) = picture else { return };
    if *taken {
        if time.elapsed_secs() > SETTLE + 1.5 {
            quit.write(AppExit::Success);
        }
        return;
    }
    if time.elapsed_secs() < SETTLE {
        return;
    }
    let to = super::asked("map_shot").unwrap_or_default();
    commands
        .spawn(Screenshot::image(picture.0.clone()))
        .observe(save_to_disk(to));
    *taken = true;
}
