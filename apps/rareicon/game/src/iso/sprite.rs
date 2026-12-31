//! A figure's or a prop's picture, which its card draws. Bevy's own `Sprite`
//! is drawn by bevy as well, as a 2D mesh with a material made again every
//! animation frame; nothing of that is ever seen here, and it took a frame
//! from 4ms to 30ms.

use bevy::prelude::*;
use bevy::sprite::Anchor;

#[derive(Component, Debug, Default, Clone)]
#[require(Transform, Visibility, Anchor)]
pub struct Sprite {
    pub image: Handle<Image>,
    pub texture_atlas: Option<TextureAtlas>,
    pub color: Color,
    pub flip_x: bool,
    pub flip_y: bool,
    pub custom_size: Option<Vec2>,
    /// Of the image, in pixels; an atlas's cell wins over it.
    pub rect: Option<Rect>,
}

impl Sprite {
    pub fn from_image(image: Handle<Image>) -> Self {
        Self { image, ..default() }
    }

    pub fn from_color(color: impl Into<Color>, size: Vec2) -> Self {
        Self {
            color: color.into(),
            custom_size: Some(size),
            ..default()
        }
    }
}
