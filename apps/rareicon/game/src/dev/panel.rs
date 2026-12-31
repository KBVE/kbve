//! One window drawn into a picture, off unless `RAREICON_PANEL_SHOT` names a
//! file; `RAREICON_PANEL` says which (`mail`, `bag`). Not the window shot: a
//! display asleep or covered hands that back black, as `chart` found.
//!
//! ```sh
//! RAREICON_PANEL=mail RAREICON_PANEL_SHOT=dist/mail.png cargo run
//! ```

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::ui::{Open, Panel};

const SIZE: UVec2 = UVec2::new(1280, 720);

pub struct PanelShotPlugin;

impl Plugin for PanelShotPlugin {
    fn build(&self, app: &mut App) {
        if super::asked("panel_shot").is_none() {
            return;
        }
        app.add_systems(Update, (aim, take));
    }
}

fn asked_panel() -> Option<Panel> {
    match super::asked("panel").as_deref() {
        Some("mail") => Some(Panel::Mail),
        Some("bag") => Some(Panel::Bag),
        Some("goods") => Some(Panel::Goods),
        _ => None,
    }
}

#[derive(Resource)]
struct Picture(Handle<Image>);

fn aim(
    mut commands: Commands,
    picture: Option<Res<Picture>>,
    mut images: ResMut<Assets<Image>>,
    mut open: ResMut<Open>,
    roots: Query<(Entity, &Panel)>,
) {
    if picture.is_some() {
        return;
    }
    let Some(wanted) = asked_panel() else { return };
    let Some(root) = roots
        .iter()
        .find_map(|(root, panel)| (*panel == wanted).then_some(root))
    else {
        return;
    };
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
                clear_color: ClearColorConfig::Custom(Color::srgb(0.22, 0.26, 0.20)),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
        ))
        .id();
    commands.entity(root).insert(UiTargetCamera(camera));
    if !open.is_open(wanted) {
        open.toggle(wanted);
    }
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
    let settle = super::shot::settle();
    if *taken {
        if time.elapsed_secs() > settle + 1.5 {
            quit.write(AppExit::Success);
        }
        return;
    }
    if time.elapsed_secs() < settle {
        return;
    }
    let to = super::asked("panel_shot").unwrap_or_default();
    commands
        .spawn(Screenshot::image(picture.0.clone()))
        .observe(save_to_disk(to));
    *taken = true;
}
