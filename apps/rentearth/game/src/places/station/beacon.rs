//! The station's beacon: a mark over where it is on the screen, its name and
//! how far off it is, so it can be flown to from anywhere it can be seen.
//! Gone once the eye is among its pads.

use bevy::prelude::*;

use super::Station;
use crate::actors::camera::Eye;

/// Nearer than this the station speaks for itself.
const QUIET_WITHIN: f32 = 400.0;
const MARK: f32 = 14.0;
const INK: Color = Color::srgba(1.0, 0.82, 0.45, 0.9);

#[derive(Component)]
struct Beacon;

#[derive(Component)]
struct Said;

pub struct BeaconPlugin;

impl Plugin for BeaconPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, build)
            .add_systems(PostUpdate, show.after(TransformSystems::Propagate));
    }
}

fn build(mut commands: Commands, eye: Query<Entity, With<Eye>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let beacon = commands
        .spawn((
            Beacon,
            UiTargetCamera(eye),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .id();
    commands.spawn((
        Node {
            width: Val::Px(MARK),
            height: Val::Px(MARK),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BorderColor::all(INK),
        UiTransform::from_rotation(Rot2::degrees(45.0)),
        ChildOf(beacon),
    ));
    commands.spawn((
        Said,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(13.0),
            ..default()
        },
        TextColor(INK),
        Node {
            margin: UiRect::top(Val::Px(6.0)),
            ..default()
        },
        ChildOf(beacon),
    ));
}

/// How far off, as the readout gives it.
pub fn distance(metres: f32) -> String {
    match metres < 1_000.0 {
        true => format!("{metres:.0} m"),
        false => format!("{:.1} km", metres / 1_000.0),
    }
}

fn show(
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    station: Query<(&GlobalTransform, &InheritedVisibility), With<Station>>,
    mut beacon: Query<(&mut Node, &mut Visibility, &ComputedNode), With<Beacon>>,
    mut said: Query<&mut Text, With<Said>>,
) {
    let (Ok((camera, from)), Ok((mut node, mut seen, size))) = (eye.single(), beacon.single_mut())
    else {
        return;
    };
    let Ok((stood, shown)) = station.single() else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    let off = from.translation().distance(stood.translation());
    let on_screen = camera
        .world_to_viewport(from, stood.translation())
        .ok()
        .filter(|_| shown.get() && off > QUIET_WITHIN);
    let Some(spot) = on_screen else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    let half = size.size().x * size.inverse_scale_factor() / 2.0;
    node.left = Val::Px(spot.x - half);
    node.top = Val::Px(spot.y - MARK / 2.0);
    if let Ok(mut text) = said.single_mut() {
        let line = format!("{}  {}", super::name(), distance(off));
        if text.0 != line {
            text.0 = line;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_in_metres_and_far_in_kilometres() {
        assert_eq!(distance(350.0), "350 m");
        assert_eq!(distance(42_195.0), "42.2 km");
    }
}
