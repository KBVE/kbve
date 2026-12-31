//! Bags and outfits are the server's: this end shows the ones it is sent and
//! asks for what the player does with them, trades with other players among it.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Bagged, Companion, Offered, Pursed, PutOn, Sip, Store, Stow, TakeOff, TradeAnswer, TradeOffer,
    Wearing,
};
use mmorpg_net::{GameChannel, PlayerId, PlayerName, TargetId};
use rareicon_world::items::in_hand_reach;

use crate::GameSet;
use crate::actor::attire::Worn;
use crate::actor::player::Player;
use crate::ui::bag::Tapped;
use crate::ui::bed::Bed;
use crate::ui::drag::{Dropped, LetGo, Square};
use crate::ui::inventory::{Bag, Give, Stack};
use crate::ui::{theme, widget};

pub struct NetPackPlugin;

impl Plugin for NetPackPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Incoming>()
            .add_systems(
                Update,
                (
                    hear_bagged,
                    hear_pursed,
                    follow_wearing,
                    ask,
                    hand,
                    hear_offers,
                    answer,
                    show_offer,
                )
                    .in_set(GameSet::Simulate),
            )
            .add_systems(Update, change.after(LetGo).in_set(GameSet::Input));
    }
}

pub(super) fn named(id: Option<&PlayerId>, companion: Option<&Companion>) -> Option<TargetId> {
    match (id, companion) {
        (_, Some(companion)) => Some(TargetId::Companion {
            owner: companion.owner.0,
            slot: companion.slot,
        }),
        (Some(id), None) => Some(TargetId::Player(id.0)),
        (None, None) => None,
    }
}

/// The purse as the server says it stands.
fn hear_pursed(
    mut receivers: Query<&mut MessageReceiver<Pursed>>,
    mut funds: ResMut<crate::ui::bag::Funds>,
) {
    for mut receiver in receivers.iter_mut() {
        if let Some(Pursed(copper)) = receiver.receive().last() {
            funds.0 = copper;
        }
    }
}

fn hear_bagged(
    mut commands: Commands,
    mut receivers: Query<&mut MessageReceiver<Bagged>>,
    mut bodies: Query<(
        Entity,
        Option<&PlayerId>,
        Option<&Companion>,
        Option<&mut Bag>,
    )>,
) {
    for mut receiver in receivers.iter_mut() {
        for bagged in receiver.receive() {
            let Some((body, .., bag)) = bodies
                .iter_mut()
                .find(|(_, id, companion, _)| named(*id, *companion) == Some(bagged.body))
            else {
                continue;
            };
            let mut sent = Bag::default();
            for (square, stack) in sent.slots.iter_mut().zip(bagged.slots) {
                *square = stack.map(Into::into);
            }
            match bag {
                Some(mut bag) => *bag = sent,
                None => {
                    commands.entity(body).insert(sent);
                }
            }
        }
    }
}

/// What every body is drawn wearing is what the server says it wears. Also on
/// the frame a body is dressed, since its `Wearing` can land before its `Worn`.
fn follow_wearing(mut bodies: Query<(&Wearing, &mut Worn), Or<(Changed<Wearing>, Added<Worn>)>>) {
    for (wearing, mut worn) in bodies.iter_mut() {
        let mut dressed = Worn::default();
        for garb in &wearing.0.kit {
            dressed.wear((*garb).into());
        }
        *worn = dressed;
    }
}

/// The body the keys are in, and where it stands.
type Bearer = (
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Transform,
);

/// Another player's own body, for an offer.
type Other = (&'static PlayerId, &'static Transform);

fn ask(
    mut tapped: MessageReader<Tapped>,
    ours: Query<Bearer, With<Player>>,
    others: Query<Other, (Without<Player>, Without<Companion>)>,
    bags: Query<&Bag, With<Player>>,
    me: Option<Res<super::connect::Me>>,
    mut put_on: Query<&mut MessageSender<PutOn>, With<Connected>>,
    mut sip: Query<&mut MessageSender<Sip>, With<Connected>>,
    mut take_off: Query<&mut MessageSender<TakeOff>, With<Connected>>,
    mut offer: Query<&mut MessageSender<TradeOffer>, With<Connected>>,
) {
    let bearer = ours.single().ok();
    let body = bearer.and_then(|(id, companion, _)| named(id, companion));
    for tap in tapped.read() {
        let Some(body) = body else {
            continue;
        };
        match *tap {
            Tapped::PutOn(square, slot) => {
                if let Ok(mut sender) = put_on.single_mut() {
                    sender.send::<GameChannel>(PutOn {
                        body,
                        from: Store::Body(body),
                        square: square as u8,
                        slot: slot.into(),
                    });
                }
            }
            Tapped::Sipped(square) => {
                if let Ok(mut sender) = sip.single_mut() {
                    sender.send::<GameChannel>(Sip {
                        body,
                        square: square as u8,
                    });
                }
            }
            Tapped::TookOff(slot) => {
                if let Ok(mut sender) = take_off.single_mut() {
                    sender.send::<GameChannel>(TakeOff {
                        body,
                        slot: slot.into(),
                        to: Store::Body(body),
                        into: None,
                    });
                }
            }
            Tapped::Offered(square) => {
                let (Some((.., at)), Some(me)) = (bearer, me.as_ref()) else {
                    continue;
                };
                let Some(count) = bags
                    .single()
                    .ok()
                    .and_then(|bag| bag.slots.get(square).copied().flatten())
                    .map(|stack| stack.count())
                else {
                    continue;
                };
                let Some(to) = nearest_player(at.translation.truncate(), me.0.player_id, &others)
                else {
                    info!("pack: nobody is near enough to offer that to");
                    continue;
                };
                if let Ok(mut sender) = offer.single_mut() {
                    sender.send::<GameChannel>(TradeOffer {
                        body,
                        to,
                        square: square as u8,
                        count,
                    });
                }
            }
        }
    }
}

/// A garment dragged on or off, asked of the server as a put-on or a
/// take-off: `drag::move_here` has changed it over here already.
fn change(
    mut dropped: MessageReader<Dropped>,
    ours: Query<Bearer, With<Player>>,
    bed: Res<Bed>,
    mut put_on: Query<&mut MessageSender<PutOn>, With<Connected>>,
    mut take_off: Query<&mut MessageSender<TakeOff>, With<Connected>>,
) {
    let Some(body) = ours
        .single()
        .ok()
        .and_then(|(id, companion, _)| named(id, companion))
    else {
        dropped.clear();
        return;
    };
    let store = |square: Square| match square {
        Square::Bag(at) => Some((Store::Body(body), at as u8)),
        Square::Bed(at) => Some((super::cart::store(bed.kept?)?, at as u8)),
        Square::Worn(_) => None,
    };
    for drop in dropped.read() {
        match (drop.from, drop.onto) {
            (Square::Worn(slot), onto) => {
                let (Some((to, into)), Ok(mut sender)) = (store(onto), take_off.single_mut())
                else {
                    continue;
                };
                sender.send::<GameChannel>(TakeOff {
                    body,
                    slot: slot.into(),
                    to,
                    into: Some(into),
                });
            }
            (from, Square::Worn(slot)) => {
                let (Some((from, square)), Ok(mut sender)) = (store(from), put_on.single_mut())
                else {
                    continue;
                };
                sender.send::<GameChannel>(PutOn {
                    body,
                    from,
                    square,
                    slot: slot.into(),
                });
            }
            _ => {}
        }
    }
}

/// The nearest other player in hand reach of `from`.
fn nearest_player(
    from: Vec2,
    me: u64,
    others: &Query<Other, (Without<Player>, Without<Companion>)>,
) -> Option<u64> {
    others
        .iter()
        .filter(|(id, _)| id.0 != me)
        .map(|(id, at)| (id.0, at.translation.truncate()))
        .filter(|(_, there)| in_hand_reach(from, *there))
        .min_by(|one, other| from.distance(one.1).total_cmp(&from.distance(other.1)))
        .map(|(id, _)| id)
}

/// A hand-over between our own bodies is the server's to rule on.
fn hand(
    mut given: MessageReader<Give>,
    bodies: Query<(Option<&PlayerId>, Option<&Companion>)>,
    mut pass: Query<&mut MessageSender<Stow>, With<Connected>>,
) {
    for give in given.read() {
        let name = |who: Entity| {
            bodies
                .get(who)
                .ok()
                .and_then(|(id, companion)| named(id, companion))
        };
        let (Some(from), Some(to), Ok(mut sender)) =
            (name(give.from), name(give.to), pass.single_mut())
        else {
            continue;
        };
        sender.send::<GameChannel>(Stow {
            from: Store::Body(from),
            to: Store::Body(to),
            square: give.square as u8,
            count: give.count,
            into: None,
        });
    }
}

/// Offers standing to this player, newest last.
#[derive(Resource, Debug, Default)]
pub struct Incoming(pub Vec<(u64, rareicon_world::items::Stack)>);

impl Incoming {
    fn hear(&mut self, offered: Offered) {
        self.0.retain(|(from, _)| *from != offered.from);
        if let Some(stack) = offered.stack {
            self.0.push((offered.from, stack));
        }
    }
}

fn hear_offers(
    mut receivers: Query<&mut MessageReceiver<Offered>>,
    mut incoming: ResMut<Incoming>,
) {
    for mut receiver in receivers.iter_mut() {
        for offered in receiver.receive() {
            incoming.hear(offered);
        }
    }
}

/// Enter takes the newest offer and Backspace refuses it, but not while a
/// box has the keyboard: there they are a search's own keys.
fn answer(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::ui::Typing>,
    mut incoming: ResMut<Incoming>,
    mut answers: Query<&mut MessageSender<TradeAnswer>, With<Connected>>,
) {
    if typing.0 {
        return;
    }
    let accept = match (
        keys.just_pressed(KeyCode::Enter),
        keys.just_pressed(KeyCode::Backspace),
    ) {
        (true, _) => true,
        (false, true) => false,
        (false, false) => return,
    };
    let Some((from, _)) = incoming.0.pop() else {
        return;
    };
    if let Ok(mut sender) = answers.single_mut() {
        sender.send::<GameChannel>(TradeAnswer { from, accept });
    }
}

#[derive(Component)]
struct OfferPrompt;

/// One line across the top for the newest offer.
fn show_offer(
    mut commands: Commands,
    incoming: Res<Incoming>,
    names: Query<(&PlayerId, &PlayerName)>,
    shown: Query<Entity, With<OfferPrompt>>,
) {
    if !incoming.is_changed() {
        return;
    }
    for prompt in &shown {
        commands.entity(prompt).despawn();
    }
    let Some((from, stack)) = incoming.0.last() else {
        return;
    };
    let who = names
        .iter()
        .find(|(id, _)| id.0 == *from)
        .map_or_else(|| "Somebody".to_string(), |(_, name)| name.0.clone());
    let what = Stack::from(*stack);
    commands.spawn((
        OfferPrompt,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(theme::GAP * 4.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![widget::label(
            format!(
                "{who} offers {} × {} — Enter to take, Backspace to refuse",
                what.count(),
                what.name()
            ),
            theme::TEXT,
            theme::INK,
        )],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body dressed after its `Wearing` arrived still wears what the server
    /// says, and a garment taken off is gone from the drawing too.
    #[test]
    fn a_body_is_drawn_in_what_the_server_says_including_what_came_off() {
        use rareicon_world::items::{Slot, Wardrobe, kit_worn};

        let mut app = App::new();
        app.add_systems(Update, follow_wearing);
        let mut wardrobe = Wardrobe::of(kit_worn(0));
        wardrobe.take_off(Slot::Sword);
        let who = app.world_mut().spawn(Wearing(wardrobe.clone())).id();
        app.update();
        app.world_mut().entity_mut(who).insert(Worn::nth(0));
        app.update();
        let drawn = |app: &App| {
            let mut drawn: Vec<rareicon_world::items::Garb> = app
                .world()
                .get::<Worn>(who)
                .unwrap()
                .iter()
                .map(|garb| garb.into())
                .collect();
            drawn.sort_by_key(|garb| garb.slot);
            drawn
        };
        assert!(drawn(&app).iter().all(|garb| garb.slot != Slot::Sword));

        wardrobe.take_off(Slot::Axe);
        app.world_mut().get_mut::<Wearing>(who).unwrap().0 = wardrobe;
        app.update();
        assert!(drawn(&app).iter().all(|garb| garb.slot != Slot::Axe));
    }

    /// Enter and Backspace typed into the search box answer no offer.
    #[test]
    fn a_key_typed_into_a_box_answers_no_offer() {
        let heal = rareicon_world::items::Stack::new(
            rareicon_world::items::Item::rune(rareicon_world::spells::Spell::Heal),
            1,
        );
        for (typing, kept) in [(true, 1), (false, 0)] {
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .insert_resource(crate::ui::Typing(typing))
                .insert_resource(Incoming(vec![(7, heal)]))
                .add_systems(Update, answer);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.update();
            assert_eq!(app.world().resource::<Incoming>().0.len(), kept);
        }
    }

    #[test]
    fn a_withdrawn_offer_leaves_and_a_new_one_from_the_same_player_replaces_it() {
        let heal = |count| {
            rareicon_world::items::Stack::new(
                rareicon_world::items::Item::rune(rareicon_world::spells::Spell::Heal),
                count,
            )
        };
        let mut incoming = Incoming::default();
        incoming.hear(Offered {
            from: 7,
            stack: Some(heal(1)),
        });
        incoming.hear(Offered {
            from: 7,
            stack: Some(heal(2)),
        });
        assert_eq!(incoming.0, vec![(7, heal(2))]);
        incoming.hear(Offered {
            from: 7,
            stack: None,
        });
        assert!(incoming.0.is_empty());
    }

    /// The client draws a body's outfit with its own garments and the server
    /// reads tools off the shared ones; the two have to be one outfit.
    #[test]
    fn the_starting_outfit_is_the_same_at_both_ends() {
        for who in 0..8 {
            let mut shared =
                rareicon_world::items::Wardrobe::of(rareicon_world::items::kit_worn(who)).kit;
            shared.sort_by_key(|garb| garb.slot);
            let drawn: Vec<rareicon_world::items::Garb> =
                Worn::nth(who).iter().map(|garb| garb.into()).collect();
            assert_eq!(drawn, shared);
        }
    }
}
