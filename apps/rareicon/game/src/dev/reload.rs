//! A saved sheet, drawn again without a relaunch. Bevy reloads a loose file in
//! a `dev` build by itself; art made once from one is made again here.

use bevy::prelude::*;

/// `into` is to be made again from `from` whenever one of them is saved. A
/// no-op unless the build is `dev`, which also keeps `from` loaded: a sheet
/// nobody holds is not watched.
pub fn remade(
    commands: &mut Commands,
    from: &[Handle<Image>],
    into: &Handle<Image>,
    make: impl Fn(&[&Image]) -> Option<Image> + Send + Sync + 'static,
) {
    #[cfg(feature = "dev")]
    {
        let made = watch::Made {
            from: from.to_vec(),
            into: into.clone(),
            make: std::sync::Arc::new(make),
            task: None,
        };
        commands.queue(move |world: &mut World| {
            world.get_resource_or_init::<watch::Remade>().0.push(made);
        });
    }
    #[cfg(not(feature = "dev"))]
    let _ = (commands, from, into, make);
}

pub struct ReloadPlugin;

impl Plugin for ReloadPlugin {
    #[cfg_attr(not(feature = "dev"), allow(unused_variables))]
    fn build(&self, app: &mut App) {
        #[cfg(feature = "dev")]
        app.init_resource::<watch::Remade>()
            .add_message::<super::rows::Swapped>()
            .add_systems(Update, watch::remake);
    }
}

/// The ids saved since `events` was last read, as a sheet's own reload or a
/// [`remade`] image's tells them.
#[cfg(feature = "dev")]
pub fn saved(events: &mut MessageReader<AssetEvent<Image>>) -> Vec<AssetId<Image>> {
    events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect()
}

#[cfg(feature = "dev")]
mod watch {
    use bevy::prelude::*;
    use bevy::tasks::futures_lite::future::{block_on, poll_once};
    use bevy_tasker::SpawnedTask;

    /// What a sheet is made into: the sheets as they are now, to the image drawn.
    type Make = std::sync::Arc<dyn Fn(&[&Image]) -> Option<Image> + Send + Sync>;

    pub(super) struct Made {
        pub(super) from: Vec<Handle<Image>>,
        pub(super) into: Handle<Image>,
        pub(super) make: Make,
        pub(super) task: Option<SpawnedTask<Option<Image>>>,
    }

    #[derive(Resource, Default)]
    pub(super) struct Remade(pub(super) Vec<Made>);

    pub(super) fn remake(
        mut events: MessageReader<AssetEvent<Image>>,
        mut swapped: MessageReader<crate::dev::rows::Swapped>,
        mut remade: ResMut<Remade>,
        mut images: ResMut<Assets<Image>>,
    ) {
        let saved = super::saved(&mut events);
        // Nothing says which rows a `make` reads.
        let swapped = swapped.read().count() > 0;
        for made in &mut remade.0 {
            if swapped || made.from.iter().any(|sheet| saved.contains(&sheet.id())) {
                let sheets: Option<Vec<Image>> = made
                    .from
                    .iter()
                    .map(|sheet| images.get(sheet).cloned())
                    .collect();
                if let Some(sheets) = sheets {
                    let make = made.make.clone();
                    made.task = Some(bevy_tasker::spawn(async move {
                        let sheets: Vec<&Image> = sheets.iter().collect();
                        make(&sheets)
                    }));
                }
            }
            let Some(done) = made
                .task
                .as_mut()
                .and_then(|task| block_on(poll_once(task)))
            else {
                continue;
            };
            made.task = None;
            match done {
                Some(image) => {
                    let _ = images.insert(&made.into, image);
                    info!("reload: made {:?} again", made.into.id());
                }
                None => warn!("reload: a saved sheet is not one its art can be made from"),
            }
        }
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use bevy::asset::RenderAssetUsages;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    use super::*;

    fn pixel(rgba: [u8; 4]) -> Image {
        Image::new(
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba.to_vec(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        )
    }

    #[test]
    fn a_saved_sheet_makes_its_art_again() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Image>()
            .add_plugins(ReloadPlugin);
        let (sheet, art) = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            (
                images.add(pixel([10, 0, 0, 255])),
                images.add(pixel([0; 4])),
            )
        };
        let inverted = |sheets: &[&Image]| {
            let mut made = sheets[0].clone();
            for byte in made.data.as_mut()?.iter_mut().take(3) {
                *byte = 255 - *byte;
            }
            Some(made)
        };
        app.world_mut()
            .run_system_once({
                let (sheet, art) = (sheet.clone(), art.clone());
                move |mut commands: Commands| {
                    remade(&mut commands, std::slice::from_ref(&sheet), &art, inverted)
                }
            })
            .expect("the art is registered");
        app.update();

        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(&sheet, pixel([40, 0, 0, 255]))
            .expect("the sheet is saved over");
        let drawn = |app: &App| {
            app.world()
                .resource::<Assets<Image>>()
                .get(&art)
                .and_then(|image| image.data.clone())
        };
        for _ in 0..2_000 {
            app.update();
            if drawn(&app) == Some(vec![215, 255, 255, 255]) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the art was never made again: {:?}", drawn(&app));
    }
}
