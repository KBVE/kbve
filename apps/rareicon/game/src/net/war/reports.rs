//! What a side's outriders tell their commander: a line under the tally for
//! each report, and a ring where the enemy was seen, both gone once
//! docs/battledb's `heard_for` is up. The ring is where they were, not where
//! they are. A route that lost an outpost says so on a line of its own, kept
//! as long.

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;
use lightyear::prelude::*;
use mmorpg_net::dim2::{StopLost, WarSighting};
use rareicon_world::array;

use crate::i18n::keys::war;
use crate::ui::theme;

use super::super::war_marks::Marks;

/// Reports kept on screen at once, newest first.
const SHOWN: usize = 4;

/// Logical pixels the tally line above takes.
const LINE: f32 = 22.0;

/// One report heard, and the seconds it has left on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Report {
    sighting: WarSighting,
    left: f32,
}

#[derive(Resource, Default)]
pub(super) struct Reports(Vec<Report>, Vec<(StopLost, f32)>);

#[derive(Component)]
pub(super) struct ReportLines;

/// Ages what is kept by `seconds`, lets go of what has run out, and takes in
/// what was heard, newest first: a squad's new report stands in for its last.
fn take(kept: &mut Vec<Report>, heard: impl Iterator<Item = WarSighting>, seconds: f32) {
    for report in kept.iter_mut() {
        report.left -= seconds;
    }
    kept.retain(|report| report.left > 0.0);
    let heard_for = array::outriding().heard_for;
    for sighting in heard {
        kept.retain(|report| report.sighting.squad != sighting.squad);
        kept.insert(
            0,
            Report {
                sighting,
                left: heard_for,
            },
        );
    }
    kept.truncate(SHOWN);
}

/// Ages the stops lost kept by `seconds`, and takes in what was heard, newest
/// first: one told again stands in for itself.
fn take_lost(kept: &mut Vec<(StopLost, f32)>, heard: impl Iterator<Item = StopLost>, seconds: f32) {
    for (_, left) in kept.iter_mut() {
        *left -= seconds;
    }
    kept.retain(|(_, left)| *left > 0.0);
    for lost in heard {
        kept.retain(|(one, _)| *one != lost);
        kept.insert(0, (lost, array::outriding().heard_for));
    }
    kept.truncate(SHOWN);
}

pub(super) fn raise(mut commands: Commands) {
    commands.spawn((
        ReportLines,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(theme::SMALL_TEXT),
            ..default()
        },
        TextColor(theme::BRASS),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::SHADOW,
        },
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(super::banners::UNDER + LINE),
            width: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
}

pub(super) fn fold(
    lines: Query<Entity, With<ReportLines>>,
    mut reports: ResMut<Reports>,
    mut commands: Commands,
) {
    for line in &lines {
        commands.entity(line).despawn();
    }
    reports.0.clear();
    reports.1.clear();
}

/// Hears the outriders, and shows what they said: after `survey`, which
/// clears the marks each frame.
pub(super) fn show(
    time: Res<Time<Real>>,
    i18n: Res<I18n>,
    mut links: Query<&mut MessageReceiver<WarSighting>>,
    mut losses: Query<&mut MessageReceiver<StopLost>>,
    mut reports: ResMut<Reports>,
    mut marks: ResMut<Marks>,
    mut lines: Query<&mut Text, With<ReportLines>>,
) {
    let heard: Vec<WarSighting> = links
        .iter_mut()
        .flat_map(|mut link| link.receive().collect::<Vec<_>>())
        .collect();
    take(&mut reports.0, heard.into_iter(), time.delta_secs());
    let lost: Vec<StopLost> = losses
        .iter_mut()
        .flat_map(|mut link| link.receive().collect::<Vec<_>>())
        .collect();
    take_lost(&mut reports.1, lost.into_iter(), time.delta_secs());
    let heard_for = array::outriding().heard_for;
    let mut said = String::new();
    for report in &reports.0 {
        let scene = crate::iso::on_the_ground(report.sighting.at);
        marks.last_seen(scene, report.left / heard_for);
        if !said.is_empty() {
            said.push('\n');
        }
        let number = report.sighting.squad + 1;
        said.push_str(&i18n.fmt(
            war::SIGHTED,
            &[("number", &number), ("count", &report.sighting.foes)],
        ));
    }
    for (lost, _) in &reports.1 {
        if !said.is_empty() {
            said.push('\n');
        }
        let (number, outpost) = (lost.squad + 1, lost.outpost + 1);
        said.push_str(&i18n.fmt(
            war::STOP_LOST,
            &[("number", &number), ("outpost", &outpost)],
        ));
    }
    for mut line in &mut lines {
        if line.0 != said {
            line.0.clone_from(&said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sighting(squad: u8, foes: u16) -> WarSighting {
        WarSighting {
            squad,
            foes,
            at: Vec2::new(f32::from(squad), 0.0),
        }
    }

    #[test]
    fn a_report_is_shown_newest_first_and_let_go_once_its_time_is_up() {
        let heard_for = array::outriding().heard_for;
        let mut kept = Vec::new();
        take(&mut kept, [sighting(5, 3)].into_iter(), 0.0);
        take(&mut kept, [sighting(4, 7)].into_iter(), 1.0);
        let squads: Vec<u8> = kept.iter().map(|one| one.sighting.squad).collect();
        assert_eq!(squads, [4, 5]);
        take(&mut kept, [sighting(5, 9)].into_iter(), 1.0);
        let told: Vec<(u8, u16)> = kept
            .iter()
            .map(|one| (one.sighting.squad, one.sighting.foes))
            .collect();
        assert_eq!(told, [(5, 9), (4, 7)], "a squad's old report stayed up");
        take(&mut kept, std::iter::empty(), heard_for - 0.5);
        assert_eq!(
            kept.len(),
            1,
            "a report outlived heard_for, or one went early"
        );
        take(&mut kept, std::iter::empty(), 1.0);
        assert!(kept.is_empty(), "a report was never let go");
        for squad in 0..10 {
            take(&mut kept, [sighting(squad, 1)].into_iter(), 0.0);
        }
        assert_eq!(kept.len(), SHOWN);
    }

    #[test]
    fn a_stop_lost_is_shown_once_and_let_go_once_its_time_is_up() {
        let heard_for = array::outriding().heard_for;
        let lost = |squad| StopLost { squad, outpost: 1 };
        let mut kept = Vec::new();
        take_lost(&mut kept, [lost(0), lost(2), lost(0)].into_iter(), 0.0);
        let squads: Vec<u8> = kept.iter().map(|(one, _)| one.squad).collect();
        assert_eq!(squads, [0, 2], "one told twice is shown twice");
        take_lost(&mut kept, std::iter::empty(), heard_for);
        assert!(kept.is_empty(), "a stop lost was never let go");
    }
}
