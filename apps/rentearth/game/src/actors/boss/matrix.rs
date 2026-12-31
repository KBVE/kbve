//! A datamind matrix lying loose: a neon-green cube of scrolling glyphs,
//! turning over where it fell, in place of the bundle other things lie as.

use bevy::prelude::*;

use super::fx::{Kit, cube};
use crate::items::loose::Loose;

const ITEM: &str = "datamind-matrix";
const SIDE: f32 = 0.2;
/// Metres over what it lies on its middle turns, and how far it rides up and
/// down.
const OVER: f32 = 0.42;
const RIDES: f32 = 0.05;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (dress, turn).chain());
}

/// On the cube itself.
#[derive(Component)]
struct Matrix;

fn dress(
    mut commands: Commands,
    kit: Option<Res<Kit>>,
    loose: Query<(Entity, &Loose, &Children), Added<Loose>>,
    drawn: Query<(), With<Mesh3d>>,
) {
    let Some(kit) = kit else {
        return;
    };
    for (lying, Loose(item), parts) in &loose {
        if item.key != ITEM {
            continue;
        }
        for part in parts.iter().filter(|part| drawn.contains(*part)) {
            commands.entity(part).despawn();
        }
        let made = cube(&mut commands, &kit, kit.faces.clone(), SIDE);
        commands.entity(made).insert((Matrix, ChildOf(lying)));
        commands.spawn((
            PointLight {
                color: Color::linear_rgb(0.1, 1.0, 0.3),
                intensity: 60_000.0,
                range: 5.0,
                ..default()
            },
            Transform::from_xyz(0.0, OVER, 0.0),
            ChildOf(lying),
        ));
    }
}

fn turn(time: Res<Time>, mut cubes: Query<&mut Transform, With<Matrix>>) {
    let t = time.elapsed_secs_wrapped();
    for mut at in &mut cubes {
        at.translation = Vec3::Y * (OVER + RIDES * (t * 1.7).sin());
        at.rotation = Quat::from_rotation_y(t * 0.9) * Quat::from_rotation_x(0.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::kinds::Item;

    #[test]
    fn a_matrix_lies_as_a_cube_of_glyphs_and_nothing_else_does() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<super::super::fx::GlyphMaterial>()
            .add_systems(Startup, super::super::fx::kit)
            .add_systems(Update, dress);
        for key in [ITEM, "scrap-metal"] {
            app.world_mut()
                .spawn(Loose(Item::new(key)))
                .with_children(|parts| {
                    parts.spawn(Transform::default());
                    parts.spawn(Mesh3d::default());
                });
        }
        app.update();
        let cubes = app
            .world_mut()
            .query_filtered::<&ChildOf, With<Matrix>>()
            .iter(app.world())
            .map(|of| app.world().get::<Loose>(of.parent()).unwrap().0.key.clone())
            .collect::<Vec<_>>();
        assert_eq!(cubes, [ITEM]);
        let bundles = app
            .world_mut()
            .query::<(&Mesh3d, &ChildOf)>()
            .iter(app.world())
            .filter(|(mesh, _)| mesh.0 == Handle::default())
            .count();
        assert_eq!(bundles, 1, "the matrix keeps no bundle, the scrap does");
    }
}
