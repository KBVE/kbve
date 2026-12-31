//! The bar over a boss's fight: whose it is, the health left with a notch
//! where each stage begins, what is being wound up, and what he says.

use bevy::prelude::*;

use super::{Boss, Doing, Says};
use crate::actors::camera::Eye;
use crate::actors::vitals::Vitals;
use crate::ui::hud::Hud;
use crate::ui::language::Translated;
use crate::ui::{Framed, frame_at, heading, px, text};

const WIDE: f32 = 560.0;
const HIGH: f32 = 14.0;
const CAST_WIDE: f32 = 240.0;
const CAST_HIGH: f32 = 5.0;
const TOP: f32 = 22.0;
/// Seconds what he says stays up.
const SAID: f32 = 4.5;
/// How fast the trail behind the health closes on it, of the gap a second.
const TRAILS: f32 = 2.2;
/// Of a bar, the finest it moves: each move lays it out again.
const FINEST: f32 = 0.002;

const PLATE: Color = Color::srgba(0.02, 0.04, 0.03, 0.72);
const RIM: Color = Color::srgba(0.3, 1.0, 0.45, 0.4);
const TRACK: Color = Color::srgba(0.0, 0.0, 0.0, 0.6);
const LEFT: Color = Color::srgb(0.16, 0.85, 0.34);
const ENRAGED: Color = Color::srgb(0.92, 0.2, 0.12);
const TRAIL: Color = Color::srgb(0.95, 0.9, 0.7);
const CAST: Color = Color::srgb(1.0, 0.36, 0.2);
const INK: Color = Color::srgb(0.93, 0.98, 0.94);
const FAINT: Color = Color::srgb(0.6, 0.85, 0.66);

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (raise, fill, cast, speak).chain().after(super::think),
    );
}

/// Over whose fight it is.
#[derive(Component)]
struct Bar(Entity);

#[derive(Component)]
struct Fill;
#[derive(Component)]
struct Trail(f32);
#[derive(Component)]
struct Casting;
#[derive(Component)]
struct CastFill;
#[derive(Component)]
struct CastName;
#[derive(Component)]
struct Speech(f32);

fn share_of(node: &mut Mut<Node>, share: f32) {
    let was = match node.width {
        Val::Percent(was) => was / 100.0,
        _ => -1.0,
    };
    if (was - share).abs() > FINEST || (share == 0.0 && was != 0.0) {
        node.width = Val::Percent(share * 100.0);
    }
}

fn along(colour: Color, share: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::ZERO,
            width: Val::Percent(share * 100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(colour),
    )
}

fn raise(
    mut commands: Commands,
    eye: Query<Entity, With<Eye>>,
    bosses: Query<(Entity, &Boss)>,
    bars: Query<(Entity, &Bar)>,
    translated: Option<Res<Translated>>,
) {
    let fought = bosses.iter().find(|(_, boss)| boss.watched());
    for (bar, Bar(of)) in &bars {
        if fought.is_none_or(|(boss, _)| boss != *of) {
            commands.entity(bar).despawn();
        }
    }
    let (Some((entity, boss)), Ok(eye)) = (fought, eye.single()) else {
        return;
    };
    if bars.iter().any(|(_, Bar(of))| *of == entity) {
        return;
    }
    let him = &boss.fighter;
    let name = match &translated {
        Some(said) => said.row("npcdb", &him.row, "name", &him.name),
        None => &him.name,
    };
    let bar = commands
        .spawn((
            Bar(entity),
            Hud,
            UiTargetCamera(eye),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6.0),
                ..default()
            },
        ))
        .id();
    let plate = commands
        .spawn((
            ChildOf(bar),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(5.0),
                padding: UiRect::axes(px(18.0), px(9.0)),
                ..default()
            },
        ))
        .id();
    frame_at(
        &mut commands,
        plate,
        Framed::new(PLATE, RIM),
        crate::ui::scale(),
    );
    commands.entity(plate).with_children(|plate| {
        plate
            .spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(10.0),
                ..default()
            })
            .with_children(|line| {
                line.spawn((
                    Node {
                        padding: UiRect::axes(px(6.0), px(0.0)),
                        border: UiRect::all(px(1.0)),
                        ..default()
                    },
                    BorderColor::all(RIM),
                    children![heading(&him.level.to_string(), 14.0, FAINT)],
                ));
                line.spawn(heading(name, 22.0, INK));
            });
        plate
            .spawn((
                Node {
                    width: px(WIDE),
                    height: px(HIGH),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(TRACK),
            ))
            .with_children(|track| {
                track.spawn((Trail(1.0), along(TRAIL, 1.0)));
                track.spawn((Fill, along(LEFT, 1.0)));
                for stage in &him.stages {
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Percent(stage * 100.0),
                            width: px(2.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.85)),
                    ));
                }
            });
    });
    commands.entity(bar).with_children(|bar| {
        bar.spawn((
            Casting,
            Visibility::Hidden,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(2.0),
                ..default()
            },
        ))
        .with_children(|casting| {
            casting.spawn((CastName, heading("", 16.0, CAST)));
            casting
                .spawn((
                    Node {
                        width: px(CAST_WIDE),
                        height: px(CAST_HIGH),
                        ..default()
                    },
                    BackgroundColor(TRACK),
                ))
                .with_children(|track| {
                    track.spawn((CastFill, along(CAST, 0.0)));
                });
        });
        bar.spawn((
            Speech(0.0),
            text("", 17.0, LEFT),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::srgba(0.0, 0.0, 0.0, 0.9),
            },
        ));
    });
}

#[allow(clippy::type_complexity)]
fn fill(
    time: Res<Time>,
    bosses: Query<(&Boss, &Vitals)>,
    mut fills: Query<(&mut Node, &mut BackgroundColor), (With<Fill>, Without<Trail>)>,
    mut trails: Query<(&mut Node, &mut Trail), Without<Fill>>,
) {
    let Some((boss, vitals)) = bosses.iter().find(|(boss, _)| boss.watched()) else {
        return;
    };
    let share = vitals.health.share();
    for (mut node, mut colour) in &mut fills {
        share_of(&mut node, share);
        colour.set_if_neq(BackgroundColor(match boss.fighter.enraged(share) {
            true => ENRAGED,
            false => LEFT,
        }));
    }
    let closes = 1.0 - (-TRAILS * time.delta_secs()).exp();
    for (mut node, mut trail) in &mut trails {
        if trail.0 != share {
            trail.0 = match trail.0 - share > FINEST {
                true => trail.0 + (share - trail.0) * closes,
                false => share,
            };
            share_of(&mut node, trail.0);
        }
    }
}

fn cast(
    bosses: Query<&Boss>,
    translated: Option<Res<Translated>>,
    mut casting: Query<&mut Visibility, With<Casting>>,
    mut names: Query<&mut Text, With<CastName>>,
    mut fills: Query<&mut Node, With<CastFill>>,
) {
    let wound = bosses.iter().find_map(|boss| match boss.doing {
        Doing::Winding { at, left, .. } => Some((boss, &boss.fighter.moves[at], left)),
        _ => None,
    });
    for mut shown in &mut casting {
        shown.set_if_neq(match wound {
            Some(_) => Visibility::Inherited,
            None => Visibility::Hidden,
        });
    }
    let Some((boss, what, left)) = wound else {
        return;
    };
    let field = format_args!("abilities.{}.name", what.id).to_string();
    let name = match &translated {
        Some(said) => said.row("npcdb", &boss.fighter.row, &field, &what.name),
        None => &what.name,
    };
    for mut text in &mut names {
        if text.0 != name {
            text.0 = name.to_owned();
        }
    }
    for mut node in &mut fills {
        share_of(
            &mut node,
            (1.0 - left / what.windup.max(0.01)).clamp(0.0, 1.0),
        );
    }
}

/// One of the lines his row has for what has come about.
fn speak(
    time: Res<Time>,
    mut says: MessageReader<Says>,
    bosses: Query<&Boss>,
    translated: Option<Res<Translated>>,
    mut speeches: Query<(&mut Text, &mut Speech)>,
) {
    let last = says.read().last();
    for (mut text, mut left) in &mut speeches {
        if let Some((Says { trigger, nth }, boss)) = last.zip(bosses.iter().next()) {
            let row = &boss.fighter.row;
            let english = crate::base::rows::npc(row)
                .and_then(|npc| npc.flavor_text.iter().find(|pool| pool.trigger == *trigger))
                .and_then(|pool| pool.messages.get(*nth))
                .map_or("", String::as_str);
            let field = format!("flavor_text.{trigger}.{nth}");
            text.0 = match &translated {
                Some(said) => said.row("npcdb", row, &field, english),
                None => english,
            }
            .to_owned();
            left.0 = SAID;
        }
        if left.0 > 0.0 {
            left.0 -= time.delta_secs();
            if left.0 <= 0.0 {
                text.0.clear();
            }
        }
    }
}
