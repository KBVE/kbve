//! What the scene's materials read that moves every frame, held in one small
//! texture rather than in the materials themselves.
//!
//! Bevy re-extracts and re-specialises every mesh whose material asset
//! changed, so a value written into a material shared by every tree or every
//! building -- where the player stands, what flies over -- cost the whole
//! forest or town every frame the player moved. The texture is never changed
//! as an asset: its texels are written in place on the GPU, and the bind
//! groups that hold it never go stale.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat, TextureId,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};

/// Bound to every material that reads [`Globals`], as a texture of one row.
pub const GLOBALS: Handle<Image> = uuid_handle!("e0a5ed46-0c11-4c62-b438-fdabb500d1e6");

/// Which texel holds what. Read in WGSL with `textureLoad` at `(slot, 0)`.
#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Slot {
    /// The middle of the player's body in the scene, and one while there is
    /// one: what of a tree stands in front of it near it is seen through.
    See = 0,
    /// The same, but only while the player is not aboard a ship: what of a
    /// ship over them is seen through. Aboard, their own ship is not.
    Under = 1,
    /// How far into spring, autumn and winter the year is, each nought to
    /// one and summer the rest: what the lawn is turned toward.
    Season = 2,
    /// The mouth of the lift the player is near, in the scene, and one while
    /// they are: a tree in front of it is seen through as round the player.
    Mouth = 3,
    /// How soaked the ground is from the rain, nought to one: what puddles
    /// the lawn holds. See `iso::weather`.
    Wet = 4,
    /// Rain, mist and overcast, and seconds: what `iso::weather` draws.
    Look = 5,
    /// The window's top left on the world in art pixels, window pixels to
    /// one, and the lightning: where `iso::weather` draws it.
    View = 6,
    /// The time of day's light, as `iso::weather` tints its sheet.
    Light = 7,
    /// The smoke grid's top left in art pixels, and its width and height
    /// in them: where `iso::smoke` lays it.
    Smoke = 8,
}

const SLOTS: usize = 9;

/// This frame's values, written into [`GLOBALS`] once the render world has it.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct Globals([Vec4; SLOTS]);

impl Globals {
    /// Written only when it differs, so a still frame leaves the resource
    /// unchanged and nothing is sent.
    pub fn set(globals: &mut ResMut<Globals>, slot: Slot, value: Vec4) {
        if globals.0[slot as usize] != value {
            globals.0[slot as usize] = value;
        }
    }
}

pub struct GlobalsPlugin;

impl Plugin for GlobalsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Globals>()
            .add_plugins(ExtractResourcePlugin::<Globals>::default())
            .add_systems(Startup, make);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, send.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn make(mut images: ResMut<Assets<Image>>) {
    let image = Image::new_fill(
        Extent3d {
            width: SLOTS as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 16],
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    let _ = images.insert(GLOBALS.id(), image);
}

/// Only on a frame the values or the texture changed: a still frame wrote the
/// same few bytes through a staging buffer of their own.
fn send(
    globals: Option<Res<Globals>>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut written: Local<Option<TextureId>>,
) {
    let (Some(globals), Some(target)) = (globals, images.get(GLOBALS.id())) else {
        return;
    };
    let texture = target.texture.id();
    if !globals.is_changed() && *written == Some(texture) {
        return;
    }
    *written = Some(texture);
    let texels: Vec<u8> = globals
        .0
        .iter()
        .flat_map(|v| v.to_array())
        .flat_map(f32::to_le_bytes)
        .collect();
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &target.texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        &texels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SLOTS as u32 * 16),
            rows_per_image: None,
        },
        Extent3d {
            width: SLOTS as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}
