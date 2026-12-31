//! What a death cost, said over the world while the player is down.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::i18n::keys::slain;

/// Seconds on screen: the whole count down, and a little of the walk back.
const SHOWN_FOR: f64 = 8.0;

/// The server's word that this player fell, from `net`.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct Felled {
    /// The killer's name; none for a fall nobody dealt.
    pub by: Option<String>,
    /// Stacks spilled from the bag.
    pub dropped: u16,
    /// Worn pieces that took wear.
    pub worn: u8,
}

pub struct SlainPlugin;

impl Plugin for SlainPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Felled>()
            .add_systems(Startup, raise)
            .add_systems(Update, show.in_set(GameSet::Present));
    }
}

#[derive(Component)]
struct Notice;

#[derive(Component)]
struct Words;

pub fn said(felled: &Felled, i18n: &I18n) -> String {
    let who = match &felled.by {
        Some(name) => i18n.fmt(slain::BY, &[("name", name)]),
        None => i18n.get(slain::FELL).to_string(),
    };
    let bag = match felled.dropped {
        0 => i18n.get(slain::KEPT).to_string(),
        many => i18n.count(slain::DROPPED, u64::from(many), &[]),
    };
    let mut lines = vec![who, bag];
    if felled.worn > 0 {
        lines.push(i18n.count(slain::WORN, u64::from(felled.worn), &[]));
    }
    lines.join("\n")
}

/// A third of the way down, clear of the vitals in the corner and of the
/// mail strip at the top.
fn raise(mut commands: Commands) {
    commands.spawn((
        Notice,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(30.0),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(theme::TIP_LAYER),
        children![(
            Words,
            label("", theme::TITLE_TEXT, theme::DANGER),
            TextLayout::justify(Justify::Center),
            super::widget::framed(Node {
                padding: UiRect::axes(Val::Px(theme::PAD), Val::Px(theme::GAP + 2.0)),
                ..default()
            }),
        )],
    ));
}

fn show(
    time: Res<Time<Real>>,
    i18n: Res<I18n>,
    mut felled: MessageReader<Felled>,
    mut until: Local<f64>,
    mut notices: Query<&mut Node, With<Notice>>,
    mut words: Query<&mut Text, With<Words>>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(felled) = felled.read().last() {
        *until = now + SHOWN_FOR;
        for mut text in &mut words {
            text.0 = said(felled, &i18n);
        }
    }
    let display = match now < *until {
        true => Display::Flex,
        false => Display::None,
    };
    for mut notice in &mut notices {
        if notice.display != display {
            notice.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_death_says_who_and_what_it_cost() {
        let i18n = crate::i18n::english();
        let felled = Felled {
            by: Some("Poison Slime".into()),
            dropped: 3,
            worn: 1,
        };
        assert_eq!(
            said(&felled, &i18n),
            "Slain by Poison Slime.\nYour bag spilled 3 stacks where you fell.\n1 worn piece took wear."
        );
    }

    #[test]
    fn a_fall_with_nothing_on_says_so() {
        let i18n = crate::i18n::english();
        let felled = Felled {
            by: None,
            dropped: 0,
            worn: 0,
        };
        assert_eq!(said(&felled, &i18n), "You fell.\nYour bag was empty.");
    }

    #[test]
    fn the_notice_shows_a_while() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::i18n::english())
            .add_message::<Felled>()
            .add_systems(Startup, raise)
            .add_systems(Update, show);
        app.update();
        let shown = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Node, With<Notice>>()
                .single(app.world())
                .unwrap()
                .display
        };
        assert_eq!(shown(&mut app), Display::None);
        app.world_mut().write_message(Felled {
            by: None,
            dropped: 1,
            worn: 0,
        });
        app.update();
        assert_eq!(shown(&mut app), Display::Flex);
    }
}
