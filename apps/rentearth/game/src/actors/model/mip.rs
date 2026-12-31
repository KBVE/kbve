//! Mipmaps made for the model's textures, which come without them.

use super::*;

/// The model's materials whose textures are still without mipmaps.
#[derive(Resource, Default)]
pub(super) struct Unmipped(pub(super) Vec<Handle<StandardMaterial>>);

/// Every texture a model's materials use, given its mip chain and sampled
/// through it, trilinear and anisotropic. bevy makes no mipmaps for a glTF's
/// images, so a 2K atlas drawn a few dozen pixels high picked different texels
/// every frame and its hair and skin shimmered as the figure moved.
pub(super) fn mipmap(
    mut unmipped: ResMut<Unmipped>,
    materials: Res<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut done: Local<bevy::platform::collections::HashSet<AssetId<Image>>>,
) {
    for handle in std::mem::take(&mut unmipped.0) {
        let Some(material) = materials.get(&handle) else {
            continue;
        };
        let textures = [
            &material.base_color_texture,
            &material.normal_map_texture,
            &material.metallic_roughness_texture,
            &material.occlusion_texture,
        ];
        for texture in textures.into_iter().flatten() {
            if !done.insert(texture.id()) {
                continue;
            }
            if let Some(mut image) = images.get_mut(texture) {
                mipmapped(&mut image);
            }
        }
    }
}

/// The image's own mip chain, each level the box average of the one above,
/// for RGBA8 images that have none.
pub fn mipmapped(image: &mut Image) -> bool {
    use bevy::image::{ImageFilterMode, ImageSamplerDescriptor};
    use bevy::render::render_resource::TextureFormat;
    let format = image.texture_descriptor.format;
    if !matches!(
        format,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
    ) || image.texture_descriptor.mip_level_count != 1
        || image.texture_descriptor.size.depth_or_array_layers != 1
    {
        return false;
    }
    let Some(base) = image.data.as_ref() else {
        return false;
    };
    let (mut w, mut h) = (image.width() as usize, image.height() as usize);
    let mut chain = base.clone();
    let mut level = base.clone();
    let mut levels = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                        sum += level[(sy * w + sx) * 4 + c] as u32;
                    }
                    next[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        chain.extend_from_slice(&next);
        level = next;
        (w, h) = (nw, nh);
        levels += 1;
    }
    image.data = Some(chain);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = bevy::image::ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        address_mode_v: bevy::image::ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::default()
    });
    true
}
