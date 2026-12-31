//! Says when a tool or a weapon in hand is close to breaking, and when it has.
//! Read off what the server says is worn: one that breaks is gone from its slot
//! and in no bag.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::inventory::{Bag, Stack};
use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::actor::attire::{Garb, Slot, Worn};
use crate::actor::player::Player;
use crate::i18n::keys::breaking;
use crate::world::clock::Clock;

const HANDS: [Slot; 4] = [Slot::Axe, Slot::Pick, Slot::Farm, Slot::Sword];

/// Percent left at which it is said to be going.
const LOW: u8 = 10;

/// Percent left past which one gone from its slot was taken off, not broken:
/// the server tells wear a whole percent at a time.
const SPENT: u8 = 2;

/// Seconds the bag has to show one that was only taken off.
const BAG_SETTLES: f64 = 0.5;

const SHOWN_FOR: f64 = 6.0;

pub struct BreakingPlugin;

impl Plugin for BreakingPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Said>()
            .add_systems(Startup, raise)
            .add_systems(Update, (watch, show).chain().in_set(GameSet::Present));
    }
}

#[derive(Message, Clone, Debug, PartialEq, Eq)]
enum Said {
    Soon(String),
    Broke(String),
}

#[derive(Default)]
struct Watched {
    who: Option<Entity>,
    held: [Option<Garb>; HANDS.len()],
    warned: [bool; HANDS.len()],
    /// Gone from its slot, and when to look for it in the bag.
    gone: Vec<(Garb, f64)>,
}

fn same(one: &Garb, other: &Garb) -> bool {
    (one.slot, one.pick, one.hue) == (other.slot, other.pick, other.hue)
}

fn watch(
    time: Res<Time<Real>>,
    clock: Res<Clock>,
    bodies: Query<(Entity, &Worn, Option<&Bag>), With<Player>>,
    mut watched: Local<Watched>,
    mut said: MessageWriter<Said>,
) {
    let Ok((who, worn, bag)) = bodies.single() else {
        return;
    };
    // Another body's gear says nothing of this one's.
    if watched.who != Some(who) {
        *watched = Watched {
            who: Some(who),
            ..default()
        };
    }
    let now = time.elapsed_secs_f64();
    for (hand, slot) in HANDS.into_iter().enumerate() {
        let held = worn.get(slot);
        if let (Some(was), None) = (watched.held[hand], held)
            && was.percent(clock.0) <= SPENT
        {
            watched.gone.push((was, now + BAG_SETTLES));
        }
        let low = held.is_some_and(|garb| garb.percent(clock.0) <= LOW);
        if low
            && !watched.warned[hand]
            && let Some(garb) = held
        {
            said.write(Said::Soon(garb.name()));
        }
        watched.warned[hand] = low;
        watched.held[hand] = held;
    }
    watched.gone.retain(|(garb, due)| {
        if now < *due {
            return true;
        }
        let put_away = bag.is_some_and(|bag| {
            bag.slots
                .iter()
                .flatten()
                .any(|stack| matches!(stack, Stack::Garb(kept) if same(kept, garb)))
        });
        if !put_away {
            said.write(Said::Broke(garb.name()));
        }
        false
    });
}

#[derive(Component)]
struct Notice;

#[derive(Component)]
struct Words;

/// Above where a death is said, so both can show.
fn raise(mut commands: Commands) {
    commands.spawn((
        Notice,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(20.0),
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
    mut said: MessageReader<Said>,
    mut until: Local<f64>,
    mut notices: Query<&mut Node, With<Notice>>,
    mut words: Query<&mut Text, With<Words>>,
) {
    let now = time.elapsed_secs_f64();
    let lines: Vec<String> = said
        .read()
        .map(|said| match said {
            Said::Soon(item) => i18n.fmt(breaking::SOON, &[("item", item)]),
            Said::Broke(item) => i18n.fmt(breaking::BROKE, &[("item", item)]),
        })
        .collect();
    if !lines.is_empty() {
        *until = now + SHOWN_FOR;
        for mut text in &mut words {
            text.0 = lines.join("\n");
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
    use std::time::Duration;

    use rareicon_world::items::{Garb as Shared, WOODEN, WOODEN_SWORD};
    use rareicon_world::wear::{HANDHELD, Stamp};

    use super::*;

    #[derive(Resource, Default)]
    struct Heard(Vec<Said>);

    fn sword(left: f32) -> Garb {
        let mut garb = Shared::new(rareicon_world::items::Slot::Sword, WOODEN_SWORD, WOODEN);
        garb.worn = Stamp {
            milli: (HANDHELD.life * (1.0 - left) * 1000.0) as u32,
            since: 0,
        };
        garb.into()
    }

    fn holding(garb: Garb) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Clock>()
            .init_resource::<Heard>()
            .add_message::<Said>()
            .add_systems(
                Update,
                (
                    watch,
                    |mut said: MessageReader<Said>, mut heard: ResMut<Heard>| {
                        heard.0.extend(said.read().cloned());
                    },
                )
                    .chain(),
            );
        let mut worn = Worn::default();
        worn.wear(garb);
        let who = app.world_mut().spawn((Player, worn, Bag::default())).id();
        app.update();
        (app, who)
    }

    fn heard(app: &mut App) -> Vec<Said> {
        app.update();
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(1));
        app.update();
        app.world().resource::<Heard>().0.clone()
    }

    #[test]
    fn a_sword_nearly_through_is_said_once_and_so_is_its_breaking() {
        let (mut app, who) = holding(sword(0.01));
        let name = sword(1.0).name();
        assert_eq!(heard(&mut app), [Said::Soon(name.clone())]);
        app.world_mut()
            .get_mut::<Worn>(who)
            .unwrap()
            .take_off(Slot::Sword);
        assert_eq!(
            heard(&mut app),
            [Said::Soon(name.clone()), Said::Broke(name)]
        );
    }

    #[test]
    fn a_sword_put_away_did_not_break() {
        let (mut app, who) = holding(sword(0.01));
        let off = app
            .world_mut()
            .get_mut::<Worn>(who)
            .unwrap()
            .take_off(Slot::Sword)
            .unwrap();
        app.world_mut().get_mut::<Bag>(who).unwrap().slots[0] = Some(Stack::Garb(off));
        assert_eq!(heard(&mut app).len(), 1, "only the warning");

        let (mut app, who) = holding(sword(0.8));
        app.world_mut()
            .get_mut::<Worn>(who)
            .unwrap()
            .take_off(Slot::Sword);
        assert_eq!(heard(&mut app), []);
    }
}
