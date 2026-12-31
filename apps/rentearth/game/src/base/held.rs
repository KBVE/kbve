//! A value a shader reads that changes often, kept in a storage buffer of its
//! own: written in place, it leaves the materials that bind it as they were.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

/// `value` into the buffer at `handle`, made there if it is not yet.
pub fn put(buffers: &mut Assets<ShaderBuffer>, handle: &Handle<ShaderBuffer>, value: Vec4) {
    put_all(buffers, handle, &[value]);
}

/// `values` into the buffer at `handle`, as [`put`] does one.
pub fn put_all(buffers: &mut Assets<ShaderBuffer>, handle: &Handle<ShaderBuffer>, values: &[Vec4]) {
    match buffers.get(handle).map(|b| b.cast_slice::<Vec4>()) {
        Some(Some(held)) if held == values => {}
        Some(Some(held)) if held.len() == values.len() => {
            if let Some(mut buffer) = buffers.get_mut(handle)
                && let Some(held) = buffer.cast_slice_mut::<Vec4>()
            {
                held.copy_from_slice(values);
            }
        }
        _ => {
            let made = ShaderBuffer::new(values.to_vec(), RenderAssetUsages::default());
            let _ = buffers.insert(handle, made);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_value_put_again_leaves_the_buffer_unchanged() {
        const AT: Handle<ShaderBuffer> =
            bevy::asset::uuid_handle!("2f0d6c1a-8e47-4b39-a5d2-71c9e30b6f84");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ShaderBuffer>();
        let modified = |app: &mut App, value: Vec4| {
            put(&mut app.world_mut().resource_mut(), &AT, value);
            app.update();
            app.world_mut()
                .resource_mut::<Messages<AssetEvent<ShaderBuffer>>>()
                .drain()
                .filter(|e| matches!(e, AssetEvent::Modified { .. }))
                .count()
        };
        modified(&mut app, Vec4::ONE);
        assert_eq!(modified(&mut app, Vec4::ONE), 0);
        assert_eq!(modified(&mut app, Vec4::X), 1);
        let held = app.world().resource::<Assets<ShaderBuffer>>();
        assert_eq!(
            held.get(&AT).unwrap().cast_slice::<Vec4>(),
            Some(&[Vec4::X][..])
        );
    }
}
