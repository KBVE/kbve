//! Each mount's pieces drawn weathered by the wear of what is fitted there,
//! and the hull's outside weathered too, so the weather reaches it.

use std::collections::HashMap;

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;
use bevy::render::render_resource::Face;

use super::{Ships, Sockets, mount};
use crate::world::weathering::{Fallen, Weathered, Weathering};

/// Wear changes smaller than this are not drawn.
const SEEN: f32 = 0.004;
/// The hull's own key among the mounts'.
const HULL: &str = "";

/// Whether a hull material, by its glTF name, faces the ship's inside.
fn faces_inside(name: Option<&GltfMaterialName>) -> bool {
    name.is_some_and(|name| {
        let name = name.0.to_lowercase();
        ["interior", "floor", "cargo"]
            .iter()
            .any(|word| name.contains(word))
    })
}

/// The weathered materials made for each mount, one per material its
/// pieces were drawn with.
#[derive(Resource, Default)]
pub struct Worn {
    made: HashMap<(String, AssetId<StandardMaterial>), Handle<Weathered>>,
    by_mount: HashMap<String, Vec<Handle<Weathered>>>,
}

type Drawn<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MeshMaterial3d<StandardMaterial>,
        &'static GlobalTransform,
        Option<&'static GltfMaterialName>,
    ),
    Without<super::snap::Ghost>,
>;

/// Each mount's meshes, as they come in, take the weathered material made
/// of their own for that mount.
#[allow(clippy::too_many_arguments)]
pub fn weather(
    mut commands: Commands,
    sockets: Res<Sockets>,
    ships: Res<Ships>,
    fallen: Res<Fallen>,
    mut worn: ResMut<Worn>,
    mut waiting: Local<bool>,
    added: Query<
        (),
        (
            Added<MeshMaterial3d<StandardMaterial>>,
            Without<super::snap::Ghost>,
        ),
    >,
    children: Query<&Children>,
    drawn: Drawn,
    standard: Res<Assets<StandardMaterial>>,
    mut weathered: ResMut<Assets<Weathered>>,
) {
    if !sockets.claimed {
        return;
    }
    if sockets.is_changed() || !added.is_empty() || *waiting {
        *waiting = false;
        let mut swapped = 0;
        let Worn { made, by_mount } = &mut *worn;
        let groups = (sockets.pieces.iter())
            .map(|(id, pieces)| {
                let wear = ships.at(id).map_or(0.0, |(_, wear)| wear);
                let inside = mount(id).is_some_and(|m| m.inside);
                (id.as_str(), pieces.as_slice(), wear, Some(inside))
            })
            .chain(std::iter::once((HULL, sockets.hull.as_slice(), 0.0, None)));
        for (id, pieces, wear, inside) in groups {
            for &piece in pieces {
                for part in children.iter_descendants(piece) {
                    let Ok((entity, material, at, name)) = drawn.get(part) else {
                        continue;
                    };
                    let key = (id.to_owned(), material.id());
                    let handle = match made.get(&key) {
                        Some(handle) => handle.clone(),
                        None => {
                            let Some(own) = standard.get(&material.0) else {
                                *waiting = true;
                                continue;
                            };
                            let mut base = own.clone();
                            if at.affine().matrix3.determinant() < 0.0 && base.cull_mode.is_some() {
                                base.cull_mode = Some(Face::Front);
                            }
                            let sheltered = inside.unwrap_or_else(|| faces_inside(name));
                            let handle = weathered.add(Weathered {
                                base,
                                extension: Weathering::new(wear, sheltered, &fallen),
                            });
                            made.insert(key, handle.clone());
                            if id != HULL {
                                by_mount
                                    .entry(id.to_owned())
                                    .or_default()
                                    .push(handle.clone());
                            }
                            handle
                        }
                    };
                    commands
                        .entity(entity)
                        .remove::<MeshMaterial3d<StandardMaterial>>()
                        .insert(MeshMaterial3d(handle));
                    swapped += 1;
                }
            }
        }
        if swapped > 0 {
            debug!(
                "aboard: {swapped} meshes weathered, {} materials",
                made.len()
            );
        }
    }
    if ships.is_changed() {
        for (id, handles) in &worn.by_mount {
            let wear = ships.at(id).map_or(0.0, |(_, wear)| wear);
            for handle in handles {
                let drawn_as = weathered.get(handle).map(|m| m.extension.wear());
                if drawn_as.is_some_and(|was| (was - wear).abs() >= SEEN)
                    && let Some(mut material) = weathered.get_mut(handle)
                {
                    material.extension.set_wear(wear);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mounts_pieces_are_drawn_as_worn_as_its_part_and_mending_cleans_them() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Weathered>>()
            .init_resource::<Fallen>()
            .init_resource::<Worn>()
            .insert_resource(Ships::of(Default::default()))
            .add_systems(Update, weather);
        let own = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let piece = app.world_mut().spawn(Transform::default()).id();
        let mesh = app
            .world_mut()
            .spawn((
                MeshMaterial3d(own),
                GlobalTransform::default(),
                ChildOf(piece),
            ))
            .id();
        let mut sockets = Sockets::default();
        sockets.pieces.insert("berth-aft".into(), vec![piece]);
        sockets.claimed = true;
        app.insert_resource(sockets);
        app.update();
        app.update();

        let drawn = |app: &App| {
            let handle = app
                .world()
                .get::<MeshMaterial3d<Weathered>>(mesh)
                .expect("weathered")
                .0
                .clone();
            let materials = app.world().resource::<Assets<Weathered>>();
            materials.get(&handle).unwrap().extension.wear()
        };
        let stock = app.world().resource::<Ships>().at("berth-aft").unwrap().1;
        assert!(stock > 0.5, "the stock aft berth comes worn");
        assert!((drawn(&app) - stock).abs() < 1e-6);
        assert!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(mesh)
                .is_none()
        );

        app.world_mut().resource_mut::<Ships>().mend("berth-aft");
        app.update();
        assert_eq!(drawn(&app), 0.0);
    }

    #[test]
    fn the_hulls_outside_takes_the_weather_and_its_inside_does_not() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Weathered>>()
            .init_resource::<Fallen>()
            .init_resource::<Worn>()
            .insert_resource(Ships::of(Default::default()))
            .add_systems(Update, weather);
        let piece = app.world_mut().spawn(Transform::default()).id();
        let mut skin = |name: &str| {
            let own = app
                .world_mut()
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial::default());
            app.world_mut()
                .spawn((
                    MeshMaterial3d(own),
                    GlobalTransform::default(),
                    GltfMaterialName(name.into()),
                    ChildOf(piece),
                ))
                .id()
        };
        let (outer, inner) = (skin("MI_metal_pannel_01"), skin("MI_metal_pannel_interior"));
        app.insert_resource(Sockets {
            hull: vec![piece],
            claimed: true,
            ..default()
        });
        app.update();
        app.update();

        let sheltered = |mesh: Entity| {
            let handle = &app
                .world()
                .get::<MeshMaterial3d<Weathered>>(mesh)
                .unwrap()
                .0;
            let materials = app.world().resource::<Assets<Weathered>>();
            let made = &materials.get(handle).unwrap().extension;
            (made.sheltered(), made.wear())
        };
        assert_eq!(sheltered(outer), (false, 0.0));
        assert_eq!(sheltered(inner), (true, 0.0));
    }
}
