//! What a fight tells the eye: a mark over the sight when a shot lands, red
//! when it fells; and, hurt, an arc on the side it came from and the edges of
//! the view reddened a moment.

use bevy::prelude::*;

use super::Landed;
use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;

/// Seconds a landed shot is marked, and one that fells.
const MARKED: f32 = 0.22;
const FELLED: f32 = 0.5;
/// Seconds an arc is shown, how wide round the sight it lies, in pixels, how
/// thick, and how many at once.
const ARC: f32 = 1.3;
const ROUND: f32 = 300.0;
const THICK: f32 = 9.0;
const ARCS: usize = 4;
/// How deep the edges redden, and seconds they take to clear.
const REDDENS: f32 = 0.3;
const CLEARS: f32 = 0.6;
/// A mark's bars, in pixels, and how far from the middle they stand.
const BAR: Vec2 = Vec2::new(10.0, 2.5);
const OFF: f32 = 11.0;
const HIT: Color = Color::srgb(1.0, 1.0, 1.0);
const KILL: Color = Color::srgb(1.0, 0.18, 0.12);
const HURT: Color = Color::srgb(0.95, 0.1, 0.06);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, laid_out).add_systems(
            Update,
            (mark, (hurt, redden).chain()).in_set(crate::base::Phase::React),
        );
    }
}

/// The mark over the sight: seconds left of it, of how many, and whether it
/// fells.
#[derive(Component, Default)]
struct Mark {
    left: f32,
    of: f32,
    felled: bool,
}

/// One of its bars, by the quarter it stands in.
#[derive(Component)]
struct Bar(f32);

/// An arc on the side a blow came from: the way it came, as a yaw in the
/// world, and seconds left of it.
#[derive(Component)]
struct Arc {
    yaw: f32,
    left: f32,
}

/// The view's edges: seconds left of their reddening.
#[derive(Component)]
struct Edges(f32);

fn laid_out(mut commands: Commands, eye: Query<Entity, With<Eye>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let point = |commands: &mut Commands| {
        commands
            .spawn((
                UiTargetCamera(eye),
                Pickable::IGNORE,
                Visibility::Hidden,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Percent(50.0),
                    width: Val::ZERO,
                    height: Val::ZERO,
                    ..default()
                },
            ))
            .id()
    };
    let mark = point(&mut commands);
    commands
        .entity(mark)
        .insert(Mark::default())
        .with_children(|mark| {
            for quarter in 0..4 {
                mark.spawn((
                    Bar(std::f32::consts::FRAC_PI_4 + quarter as f32 * std::f32::consts::FRAC_PI_2),
                    Pickable::IGNORE,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(-BAR.x / 2.0),
                        top: Val::Px(-BAR.y / 2.0),
                        width: Val::Px(BAR.x),
                        height: Val::Px(BAR.y),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(HIT),
                    UiTransform::default(),
                ));
            }
        });
    for _ in 0..ARCS {
        let arc = point(&mut commands);
        commands
            .entity(arc)
            .insert((
                Arc {
                    yaw: 0.0,
                    left: 0.0,
                },
                UiTransform::default(),
            ))
            // A ring bordered on one side alone, which thins to nothing
            // round its sides.
            .with_child((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(-ROUND / 2.0),
                    top: Val::Px(-ROUND / 2.0),
                    width: Val::Px(ROUND),
                    height: Val::Px(ROUND),
                    border: UiRect::top(Val::Px(THICK)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(HURT),
            ));
    }
    commands.spawn((
        UiTargetCamera(eye),
        Pickable::IGNORE,
        Edges(0.0),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundGradient::from(RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::FarthestCorner,
            vec![
                ColorStop::new(HURT.with_alpha(0.0), Val::Percent(55.0)),
                ColorStop::new(HURT.with_alpha(0.0), Val::Percent(100.0)),
            ],
        )),
    ));
}

fn shown(on: bool) -> Visibility {
    match on {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
    }
}

/// The last shot that landed, marked: its bars struck out from the sight and
/// drawn in.
fn mark(
    time: Res<Time>,
    mut landed: MessageReader<Landed>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    mut marks: Query<(&mut Mark, &mut Node, &mut Visibility), Without<Bar>>,
    mut bars: Query<(&Bar, &mut UiTransform, &mut BackgroundColor)>,
) {
    let Ok((mut mark, mut node, mut seen)) = marks.single_mut() else {
        return;
    };
    for told in landed.read() {
        let felled = told.felled || (mark.felled && mark.left > 0.0);
        let of = if felled { FELLED } else { MARKED };
        *mark = Mark {
            left: of,
            of,
            felled,
        };
        let spot = told.at.and_then(|at| {
            let (camera, from) = eye.single().ok()?;
            camera.world_to_viewport(from, at).ok()
        });
        (node.left, node.top) = match spot {
            Some(spot) => (Val::Px(spot.x), Val::Px(spot.y)),
            None => (Val::Percent(50.0), Val::Percent(50.0)),
        };
    }
    if mark.left <= 0.0 {
        seen.set_if_neq(Visibility::Hidden);
        return;
    }
    seen.set_if_neq(Visibility::Inherited);
    let share = mark.left / mark.of;
    let (tint, grown) = match mark.felled {
        true => (KILL, 1.45),
        false => (HIT, 1.0),
    };
    let out = OFF * grown + 8.0 * grown * share.powi(3);
    let tint = BackgroundColor(tint.with_alpha((share * 2.0).min(1.0)));
    for (bar, mut laid, mut ink) in &mut bars {
        let (sin, cos) = bar.0.sin_cos();
        *laid = UiTransform {
            translation: Val2::px(cos * out, sin * out),
            rotation: Rot2::radians(bar.0),
            scale: Vec2::splat(grown),
        };
        ink.set_if_neq(tint);
    }
    mark.left -= time.delta_secs();
}

/// Radians clockwise from the top of the screen to what lies `yaw` off, the
/// eye looking along `eye`: each a yaw, counter-clockwise from above.
fn round(yaw: f32, eye: f32) -> f32 {
    -(yaw - eye)
}

/// An arc for each blow the player takes, turning as the eye does to stay
/// toward where it came from.
#[allow(clippy::type_complexity)]
fn hurt(
    time: Res<Time>,
    mut was: Local<Option<u32>>,
    player: Query<&Figure, With<Player>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut arcs: Query<(&mut Arc, &mut UiTransform, &mut Visibility, &Children)>,
    mut inks: Query<&mut BorderColor>,
    mut edges: Query<&mut Edges>,
) {
    let (Ok(figure), Ok(eye)) = (player.single(), eye.single()) else {
        return;
    };
    let blows = figure.blows;
    if was.replace(blows).is_some_and(|was| was != blows) {
        let oldest = arcs.iter_mut().min_by(|a, b| a.0.left.total_cmp(&b.0.left));
        if let Some((mut arc, ..)) = oldest {
            (arc.yaw, arc.left) = (figure.yaw + figure.struck_from, ARC);
        }
        for mut edge in &mut edges {
            edge.0 = CLEARS;
        }
    }
    let ahead = crate::actors::figure::yaw_of(eye.forward().xz());
    for (mut arc, mut laid, mut seen, children) in &mut arcs {
        seen.set_if_neq(shown(arc.left > 0.0));
        if arc.left <= 0.0 {
            continue;
        }
        let rotation = Rot2::radians(round(arc.yaw, ahead));
        // Struck in from a little out, and held there.
        let fresh = ((arc.left - ARC + 0.15) / 0.15).max(0.0);
        *laid = UiTransform {
            rotation,
            scale: Vec2::splat(1.0 + 0.12 * fresh),
            ..default()
        };
        let ink = BorderColor::all(HURT.with_alpha((arc.left / ARC * 1.6).min(0.9)));
        for child in children {
            if let Ok(mut was) = inks.get_mut(*child) {
                was.set_if_neq(ink);
            }
        }
        arc.left -= time.delta_secs();
    }
}

fn redden(
    time: Res<Time>,
    mut edges: Query<(&mut Edges, &mut BackgroundGradient, &mut Visibility)>,
) {
    for (mut edge, mut tint, mut seen) in &mut edges {
        seen.set_if_neq(shown(edge.0 > 0.0));
        if edge.0 <= 0.0 {
            continue;
        }
        let share = edge.0 / CLEARS;
        if let Some(Gradient::Radial(radial)) = tint.0.first_mut()
            && let Some(rim) = radial.stops.last_mut()
        {
            rim.color = HURT.with_alpha(REDDENS * share);
        }
        edge.0 -= time.delta_secs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_lies_on_the_side_the_blow_came_from() {
        use std::f32::consts::FRAC_PI_2;
        assert_eq!(round(1.0, 1.0), 0.0, "ahead, at the top");
        assert_eq!(round(FRAC_PI_2, 0.0), -FRAC_PI_2, "left");
        assert_eq!(round(0.0, FRAC_PI_2), FRAC_PI_2, "right");
    }

    #[test]
    fn a_blow_shows_one_arc_and_it_goes_again() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(100),
            ))
            .add_systems(Update, hurt);
        app.world_mut().spawn((Eye, GlobalTransform::IDENTITY));
        let player = app.world_mut().spawn((Player, Figure::default())).id();
        for _ in 0..ARCS {
            app.world_mut()
                .spawn((
                    Arc {
                        yaw: 0.0,
                        left: 0.0,
                    },
                    UiTransform::default(),
                    Visibility::Hidden,
                ))
                .with_child(BorderColor::all(HURT));
        }
        let lit = |app: &mut App| {
            let mut arcs = app.world_mut().query::<(&Arc, &Visibility)>();
            arcs.iter(app.world())
                .filter(|(_, seen)| **seen != Visibility::Hidden)
                .count()
        };
        app.update();
        assert_eq!(lit(&mut app), 0);
        app.world_mut().get_mut::<Figure>(player).unwrap().strike(
            Vec3::ZERO,
            Vec3::X,
            crate::actors::figure::Force::Light,
        );
        app.update();
        app.update();
        assert_eq!(lit(&mut app), 1);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(lit(&mut app), 0);
    }
}
