//! War Sim's loading screen: up from the moment a war is chosen until the
//! field is laid, both armies are mustered, every squad of ours is drawn, and
//! a few frames have been drawn with all of it, so the first look at the
//! battle is not the frame its pipelines compile on. Everything goes on
//! being built and drawn behind it.

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;
use rareicon_world::array;

use super::Order;
use crate::i18n::keys::war;
use crate::ui::theme;
use crate::world::ready::{Preparing, Uncovered};

/// Frames drawn with everything in before the screen goes: the soldiers'
/// rigs and materials are drawn first on them, behind it.
const WARM: u32 = 30;

/// Seconds the screen fades over once ready.
const FADES: f32 = 0.4;

/// Seconds after which it lifts whatever is still to come, so nothing that
/// never arrives keeps a commander from the field.
const AT_MOST: f32 = 90.0;

const BAR_WIDE: f32 = 360.0;
const BAR_HIGH: f32 = 8.0;

#[derive(Component)]
pub(super) struct Loading;

#[derive(Component)]
pub(super) struct Stage;

#[derive(Component)]
pub(super) struct Fill;

/// How far the screen has got: frames warmed, seconds up, and the fade once
/// begun.
#[derive(Resource, Default)]
pub(super) struct Readying {
    warmed: u32,
    up: f32,
    fading: Option<f32>,
}

/// What the screen waits on, in order, and whether each holds.
fn stages(preparing: &Preparing, uncovered: bool, order: &Order) -> [(&'static str, bool); 4] {
    let squads = usize::from(array::squads());
    [
        (war::LOADING_FIELD, uncovered || preparing.ready()),
        (war::LOADING_MUSTER, order.tally.is_some()),
        (war::LOADING_ARMIES, order.ours.len() >= squads),
        (war::LOADING_WARM, false),
    ]
}

/// The share of the way there: the world's own steps and the war's together,
/// the warm-up last.
fn through(preparing: &Preparing, uncovered: bool, order: &Order, warmed: u32) -> f32 {
    let world = match uncovered {
        true => 1.0,
        false => preparing.held as f32 / preparing.of.max(1) as f32,
    };
    let war = stages(preparing, uncovered, order)[1..3]
        .iter()
        .filter(|(_, holds)| *holds)
        .count() as f32;
    let warm = warmed.min(WARM) as f32 / WARM as f32;
    (world * 2.0 + war + warm) / 5.0
}

pub(super) fn raise(mut commands: Commands, i18n: Res<I18n>) {
    commands.insert_resource(Readying::default());
    commands.insert_resource(crate::hitch::Screened);
    let text = |words: &str, size: f32, color: Color| {
        (
            Text::new(words),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
        )
    };
    commands.spawn((
        Loading,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(theme::PAD * 1.5),
            ..default()
        },
        BackgroundColor(theme::PANEL.with_alpha(1.0)),
        GlobalZIndex(theme::MENU_LAYER + 20),
        children![
            text(i18n.get(war::LOADING_TITLE), 34.0, theme::BRASS),
            (
                Stage,
                text(i18n.get(war::LOADING_FIELD), theme::TEXT, theme::PARCHMENT)
            ),
            (
                Node {
                    width: Val::Px(BAR_WIDE),
                    height: Val::Px(BAR_HIGH),
                    border_radius: BorderRadius::all(Val::Px(BAR_HIGH / 2.0)),
                    ..default()
                },
                BackgroundColor(theme::CELL_EMPTY),
                children![(
                    Fill,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(BAR_HIGH / 2.0)),
                        ..default()
                    },
                    BackgroundColor(theme::BRASS),
                )],
            ),
        ],
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    time: Res<Time>,
    i18n: Res<I18n>,
    order: Res<Order>,
    preparing: Res<Preparing>,
    uncovered: Option<Res<Uncovered>>,
    mut readying: ResMut<Readying>,
    mut screens: Query<(Entity, &mut BackgroundColor), (With<Loading>, Without<Fill>)>,
    mut stage: Query<&mut Text, With<Stage>>,
    mut fills: Query<&mut Node, With<Fill>>,
    mut commands: Commands,
) {
    let Ok((screen, mut backdrop)) = screens.single_mut() else {
        return;
    };
    let step = time.delta_secs();
    readying.up += step;
    if let Some(fading) = readying.fading.as_mut() {
        *fading += step;
        let left = (1.0 - *fading / FADES).max(0.0);
        backdrop.0.set_alpha(left);
        if left <= 0.0 {
            commands.entity(screen).despawn();
        }
        return;
    }
    let uncovered = uncovered.is_some();
    let held = stages(&preparing, uncovered, &order);
    let waiting = held[..3].iter().find(|(_, holds)| !holds);
    match waiting {
        Some(_) => readying.warmed = 0,
        None => readying.warmed += 1,
    }
    let said = i18n.get(waiting.map_or(war::LOADING_WARM, |(key, _)| key));
    for mut text in &mut stage {
        if text.0 != said {
            text.0 = said.to_string();
        }
    }
    let width = Val::Percent(100.0 * through(&preparing, uncovered, &order, readying.warmed));
    for mut fill in &mut fills {
        if fill.width != width {
            fill.width = width;
        }
    }
    if readying.warmed > WARM || readying.up > AT_MOST {
        match readying.up > AT_MOST {
            true => warn!("the war's loading screen lifted on its deadline, still waiting"),
            false => info!("the war's loading screen lifts after {:.1}s", readying.up),
        }
        readying.fading = Some(0.0);
        commands.remove_resource::<crate::hitch::Screened>();
        commands.entity(screen).despawn_children();
    }
}

pub(super) fn fold(screens: Query<Entity, With<Loading>>, mut commands: Commands) {
    for screen in &screens {
        commands.entity(screen).despawn();
    }
    commands.remove_resource::<Readying>();
    commands.remove_resource::<crate::hitch::Screened>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_fills_with_the_world_then_the_war_then_the_warm_up() {
        let mut order = super::super::tests::with_generals();
        order.tally = None;
        order.ours.clear();
        let half = Preparing { held: 2, of: 4 };
        let none = through(&half, false, &order, 0);
        assert!(none > 0.0 && none < 0.4, "{none}");
        let whole = Preparing { held: 4, of: 4 };
        let laid = through(&whole, true, &order, 0);
        assert!(laid > none);
        order.tally = Some(mmorpg_net::dim2::WarTally {
            side: 0,
            ours: 0,
            theirs: 0,
            won: None,
        });
        order.ours = (0..array::squads()).collect();
        let mustered = through(&whole, true, &order, 0);
        assert!(mustered > laid);
        assert_eq!(through(&whole, true, &order, WARM), 1.0);
        let held = stages(&whole, true, &order);
        assert!(held[..3].iter().all(|(_, holds)| *holds));
    }
}
