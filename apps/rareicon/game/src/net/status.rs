//! Where the connection is, and the one line that tells the player so.

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;
use lightyear::prelude::MessageReceiver;
use mmorpg_net::dim2::Closing;

use crate::i18n::keys::net;
use crate::ui::start::MenuCamera;
use crate::ui::theme;

/// Seconds, on the real clock: a paused or scaled game still has to reconnect.
#[derive(Resource, Debug, Clone, PartialEq)]
pub enum Status {
    /// Wants a token; `admission::ask` is next.
    Asking,
    Knocking,
    Dialing,
    Joined,
    Waiting {
        until: f64,
        /// A `net.why` catalog key.
        why: &'static str,
    },
    /// The server speaks another protocol. Asking again cannot fix it.
    Stale,
}

/// Failures since the last join.
#[derive(Resource, Debug, Default)]
pub struct Tries(pub u32);

/// The server this link is on said it is closing for an update, at this
/// moment on the real clock. Gone with the link it was said on.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Updating {
    pub closes_at: f64,
}

/// A link that closed for an update, until the next world lets us in: the
/// waits between say why, and are short, since the next one is on its way.
#[derive(Resource, Debug, Default)]
pub struct Rotating;

const LONGEST_WAIT: f64 = 15.0;

/// A new world is up within a minute or so; waiting the long backoff past it
/// leaves a player staring at the notice after the world is back.
const ROTATING_WAIT: f64 = 3.0;

/// 1, 2, 4, 8, then [`LONGEST_WAIT`]: quick after a blip, gentle on a server
/// that is down for a while.
pub fn backoff(tries: u32) -> f64 {
    let doubled = 2f64.powi(tries.saturating_sub(1).min(8) as i32);
    doubled.min(LONGEST_WAIT)
}

pub fn wait(tries: u32, rotating: bool) -> f64 {
    let longest = if rotating {
        ROTATING_WAIT
    } else {
        LONGEST_WAIT
    };
    backoff(tries).min(longest)
}

/// `None` is nothing to show.
pub fn say(
    i18n: &I18n,
    status: &Status,
    tries: u32,
    now: f64,
    closes_at: Option<f64>,
) -> Option<String> {
    match status {
        Status::Joined => closes_at.map(|at| {
            let left = (at - now).ceil().max(1.0);
            i18n.fmt(net::CLOSING, &[("seconds", &left)])
        }),
        Status::Asking | Status::Knocking | Status::Dialing => Some(
            i18n.get(match tries {
                0 => net::CONNECTING,
                _ => net::RECONNECTING,
            })
            .to_string(),
        ),
        Status::Waiting { until, why } => {
            let left = (until - now).ceil().max(1.0);
            Some(i18n.fmt(
                net::RETRYING,
                &[("why", &i18n.get(why)), ("seconds", &left)],
            ))
        }
        Status::Stale => Some(i18n.get(net::STALE).to_string()),
    }
}

#[derive(Component)]
struct Notice;

#[derive(Component)]
struct Strip;

pub struct StatusPlugin;

impl Plugin for StatusPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, raise).add_systems(
            Update,
            (
                hear,
                aim,
                show.in_set(crate::GameSet::Present)
                    .run_if(not(in_state(crate::front::Way::Choosing))),
            )
                .chain(),
        );
    }
}

/// A full-width strip so the line centres at any width; `Display::None` while
/// joined takes it out of layout and picking entirely.
fn raise(mut commands: Commands) {
    commands.spawn((
        Strip,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(theme::PAD),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        GlobalZIndex(theme::TIP_LAYER),
        children![(
            Notice,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(theme::TEXT),
                ..default()
            },
            TextColor(theme::INK),
            Node {
                padding: UiRect::axes(Val::Px(theme::PAD), Val::Px(theme::GAP + 2.0)),
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::PANEL_EDGE),
        )],
    ));
}

fn hear(
    time: Res<Time<Real>>,
    mut receivers: Query<&mut MessageReceiver<Closing>>,
    mut commands: Commands,
) {
    for mut receiver in receivers.iter_mut() {
        if let Some(closing) = receiver.receive().last() {
            info!("the server closes for an update in {}s", closing.in_secs);
            commands.insert_resource(Updating {
                closes_at: time.elapsed_secs_f64() + f64::from(closing.in_secs),
            });
        }
    }
}

/// Play's camera is off while the menu's backdrop is up, and a realm that
/// cannot be reached holds the backdrop up waiting on a body that never comes:
/// drawn by play's camera, the line saying so was never seen.
fn aim(
    flyover: Option<Res<crate::flyover::Flyover>>,
    cameras: Query<Entity, With<MenuCamera>>,
    strips: Query<(Entity, Has<UiTargetCamera>), With<Strip>>,
    mut commands: Commands,
) {
    let menu = flyover.and_then(|_| cameras.single().ok());
    for (strip, aimed) in &strips {
        match menu {
            Some(camera) if !aimed => {
                commands.entity(strip).insert(UiTargetCamera(camera));
            }
            None if aimed => {
                commands.entity(strip).remove::<UiTargetCamera>();
            }
            _ => {}
        }
    }
}

/// Every write is compared first: a countdown re-renders once a second, not
/// once a frame, and a joined game writes nothing at all.
fn show(
    time: Res<Time<Real>>,
    status: Res<Status>,
    tries: Res<Tries>,
    updating: Option<Res<Updating>>,
    mut notices: Query<(&mut Text, &mut TextColor, &ChildOf), With<Notice>>,
    mut strips: Query<&mut Node, Without<Notice>>,
    i18n: Res<I18n>,
) {
    let closes_at = updating.map(|updating| updating.closes_at);
    let counting = matches!(*status, Status::Waiting { .. }) || closes_at.is_some();
    if !status.is_changed() && !counting {
        return;
    }

    let line = say(&i18n, &status, tries.0, time.elapsed_secs_f64(), closes_at);
    let colour = match *status {
        Status::Stale => theme::DANGER,
        Status::Waiting { .. } => theme::ACCENT,
        Status::Joined if closes_at.is_some() => theme::ACCENT,
        _ => theme::INK,
    };

    for (mut text, mut ink, parent) in notices.iter_mut() {
        if let Some(line) = &line
            && text.0 != *line
        {
            text.0.clone_from(line);
        }
        if ink.0 != colour {
            ink.0 = colour;
        }
        let Ok(mut strip) = strips.get_mut(parent.parent()) else {
            continue;
        };
        let display = if line.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if strip.display != display {
            strip.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_then_levels_off() {
        let waits: Vec<f64> = (1..=7).map(backoff).collect();
        assert_eq!(waits, [1.0, 2.0, 4.0, 8.0, 15.0, 15.0, 15.0]);
        assert_eq!(backoff(u32::MAX), LONGEST_WAIT);
    }

    fn said(status: &Status, tries: u32, now: f64) -> Option<String> {
        say(&crate::i18n::english(), status, tries, now, None)
    }

    #[test]
    fn a_world_closing_for_an_update_counts_down_while_joined() {
        let i18n = crate::i18n::english();
        assert_eq!(
            say(&i18n, &Status::Joined, 0, 12.4, Some(60.0)).as_deref(),
            Some("the world is being updated — closing in 48s")
        );
        assert_eq!(
            say(&i18n, &Status::Joined, 0, 75.0, Some(60.0)).as_deref(),
            Some("the world is being updated — closing in 1s")
        );
    }

    #[test]
    fn a_rotation_is_waited_out_in_short_steps() {
        assert_eq!(wait(1, true), 1.0);
        assert_eq!(wait(9, true), ROTATING_WAIT);
        assert_eq!(wait(9, false), LONGEST_WAIT);
    }

    #[test]
    fn the_next_world_is_waited_for_by_name() {
        let waiting = Status::Waiting {
            until: 3.0,
            why: net::why::UPDATING,
        };
        assert_eq!(
            said(&waiting, 2, 0.0).as_deref(),
            Some("the world is being updated — retrying in 3s")
        );
    }

    #[test]
    fn a_joined_game_shows_nothing() {
        assert_eq!(said(&Status::Joined, 3, 0.0), None);
    }

    #[test]
    fn a_countdown_names_whole_seconds_and_never_zero() {
        let waiting = Status::Waiting {
            until: 10.0,
            why: net::why::LOST,
        };
        assert_eq!(
            said(&waiting, 1, 7.2).as_deref(),
            Some("lost the server — retrying in 3s")
        );
        assert_eq!(
            said(&waiting, 1, 10.5).as_deref(),
            Some("lost the server — retrying in 1s")
        );
    }

    #[test]
    fn a_second_try_says_so() {
        assert_eq!(
            said(&Status::Dialing, 0, 0.0).as_deref(),
            Some("connecting…")
        );
        assert_eq!(
            said(&Status::Dialing, 2, 0.0).as_deref(),
            Some("reconnecting…")
        );
    }

    #[test]
    fn a_stale_client_is_told_to_reload() {
        assert_eq!(
            said(&Status::Stale, 0, 0.0).as_deref(),
            Some("a newer version is out — reload")
        );
    }

    #[test]
    fn every_reason_to_wait_is_worded() {
        let i18n = crate::i18n::english();
        for why in [
            net::why::NOT_LET_IN,
            net::why::LOST,
            net::why::UNREACHABLE,
            net::why::TURNED_AWAY,
            net::why::NOT_ANSWERING,
            net::why::UPDATING,
        ] {
            assert_ne!(i18n.get(why), why);
        }
    }
}
