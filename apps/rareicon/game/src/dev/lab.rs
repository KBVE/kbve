//! A cliff lab render drawn over the world, off unless `RAREICON_LAB_OVERLAY` names one.
//!
//! ```sh
//! RAREICON_LAB_OVERLAY=dist/cliff/lab/overlay_spawn.png,-32,22,64,44 cargo run -p rareicon --features dev
//! ```
//!
//! The numbers are the tiles the render covers: its west column, its north row, and how many of
//! each. It is a picture laid over the ground and nothing else -- what walks and what blocks is
//! still the terrain under it -- so it shows how edges would look at the game's own scale before
//! the game draws them.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::world::GROUND_TOP;
use crate::world::chunk::TILE_SIZE;

pub struct LabPlugin;

impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var_os("RAREICON_LAB_OVERLAY").is_some() {
            app.add_systems(Startup, lay);
        }
    }
}

fn lay(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let Ok(raw) = std::env::var("RAREICON_LAB_OVERLAY") else {
        return;
    };
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    let [path, west, north, wide, tall] = parts[..] else {
        warn!("RAREICON_LAB_OVERLAY wants path,west,north,width,height");
        return;
    };
    let number = |s: &str| s.parse::<i32>().ok();
    let (Some(west), Some(north), Some(wide), Some(tall)) =
        (number(west), number(north), number(wide), number(tall))
    else {
        warn!("RAREICON_LAB_OVERLAY's tiles are not whole numbers");
        return;
    };
    let picture = match image::open(path) {
        Ok(picture) => picture.to_rgba8(),
        Err(error) => {
            warn!("RAREICON_LAB_OVERLAY: {error}");
            return;
        }
    };
    let (width, height) = picture.dimensions();
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        picture.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());

    let tile = TILE_SIZE as f32;
    let size = Vec2::new(wide as f32, tall as f32) * tile;
    // The north row's top edge is a tile above where the row starts.
    let centre =
        Vec2::new(west as f32 * tile, (north + 1) as f32 * tile) + Vec2::new(size.x, -size.y) / 2.0;
    commands.spawn((
        Sprite {
            image: images.add(image),
            custom_size: Some(size),
            ..default()
        },
        Transform::from_translation(centre.extend(GROUND_TOP + 0.001)),
    ));
}
