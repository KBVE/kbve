//! Both armies' strength as two banners at the top of the screen, each filled
//! by how much of the most it has stood at is still up.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::Order;
use super::panel::Panel;
use crate::i18n::keys::war;
use crate::ui::theme;
use crate::ui::widget::label;

const WIDE: f32 = 220.0;
const HIGH: f32 = 22.0;
/// Logical pixels from the top the banners stand.
pub(super) const TOP: f32 = 8.0;
/// Logical pixels from the top the line under the banners stands.
pub(super) const UNDER: f32 = TOP + HIGH + 4.0;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(super) enum Banner {
    Ours,
    Theirs,
}

#[derive(Component)]
pub(super) struct Fill(Banner);

#[derive(Component)]
pub(super) struct Count(Banner);

/// The most either side has had up this war.
#[derive(Component, Default)]
pub(super) struct Strongest {
    ours: u16,
    theirs: u16,
}

/// The share of `most` that `now` is.
fn share(now: u16, most: u16) -> f32 {
    match most {
        0 => 0.0,
        most => (f32::from(now) / f32::from(most)).clamp(0.0, 1.0),
    }
}

pub(super) fn raise(mut commands: Commands) {
    let banner = |side: Banner| {
        let (color, from) = match side {
            Banner::Ours => (theme::OURS, UiRect::left(Val::Px(0.0))),
            Banner::Theirs => (theme::DANGER, UiRect::right(Val::Px(0.0))),
        };
        (
            side,
            Node {
                width: Val::Px(WIDE),
                height: Val::Px(HIGH),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::PANEL_EDGE),
            children![
                (
                    Fill(side),
                    Node {
                        position_type: PositionType::Absolute,
                        left: from.left,
                        right: from.right,
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        width: Val::Percent(0.0),
                        ..default()
                    },
                    BackgroundColor(color.with_alpha(0.55)),
                ),
                (Count(side), label("", theme::SMALL_TEXT, theme::INK)),
            ],
        )
    };
    commands.spawn((
        Panel,
        Strongest::default(),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(TOP),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(theme::ROW_GAP * 2.0),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER - 1),
        children![banner(Banner::Ours), banner(Banner::Theirs)],
    ));
}

pub(super) fn show(
    order: Res<Order>,
    i18n: Res<I18n>,
    mut strongest: Query<&mut Strongest>,
    mut fills: Query<(&Fill, &mut Node)>,
    mut counts: Query<(&Count, &mut Text)>,
) {
    let (Some(tally), Ok(mut most)) = (order.tally, strongest.single_mut()) else {
        return;
    };
    most.ours = most.ours.max(tally.ours);
    most.theirs = most.theirs.max(tally.theirs);
    for (fill, mut node) in &mut fills {
        let width = Val::Percent(
            100.0
                * match fill.0 {
                    Banner::Ours => share(tally.ours, most.ours),
                    Banner::Theirs => share(tally.theirs, most.theirs),
                },
        );
        if node.width != width {
            node.width = width;
        }
    }
    for (count, mut text) in &mut counts {
        let said = match count.0 {
            Banner::Ours => i18n.fmt(war::OURS, &[("count", &tally.ours)]),
            Banner::Theirs => i18n.fmt(war::THEIRS, &[("count", &tally.theirs)]),
        };
        if text.0 != said {
            text.0 = said;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_fills_by_what_is_left_of_the_most_it_stood_at() {
        assert_eq!(share(0, 0), 0.0);
        assert_eq!(share(60, 120), 0.5);
        assert_eq!(share(120, 120), 1.0);
        assert_eq!(share(130, 120), 1.0);
    }
}
