//! Carts, ruled: a client asks to take one by the shafts or let it go, and
//! this end finds the body, whether its hands reach the shafts and whether
//! another's are on them already. A cart taken up gets a [`CartPose`] of its
//! own, every end follows it, and each tick after the walk it is pulled to
//! where its puller stands by `rareicon_world::transport::cart::pulled`.
//! A body asks to ride in one the same way, and is carried in its seat.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Downed, Driven, FEET, Hitch, Position, Ride, Velocity};
use rareicon_world::transport::cart::{self, CartId, CartPose, Hitched, Riding, Slack};

use crate::ground::Footing;
use crate::hours::Hours;
use crate::session::Fallen;

pub struct CartPlugin;

impl Plugin for CartPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(replicate)
            .add_message::<Asking>()
            .add_systems(Update, ((hear, answer).chain(), ride))
            // After the walk has put this tick's bodies where they stand.
            .add_systems(FixedPostUpdate, (let_go, pull, held_by).chain())
            // Last, over whatever else moved a rider this tick: its seat
            // goes where its cart was pulled.
            .add_systems(FixedLast, seat);
    }
}

fn replicate(made: On<Add<CartPose>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// A [`Hitch`] and the link it came over.
#[derive(Message, Clone, Copy)]
struct Asking {
    link: Entity,
    hitch: Hitch,
}

type Hand = (
    Entity,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    Option<&'static Hitched>,
    Has<Riding>,
);

/// The driven body, up: the only one that takes hold.
type Standing = (With<Driven>, Without<Fallen>, Without<Downed>);

type Hands = (Entity, Has<Driven>, Has<Fallen>, Has<Downed>);

type Holding = (
    Entity,
    &'static Hitched,
    Option<&'static ControlledBy>,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
);

type Rider = (
    Entity,
    &'static ControlledBy,
    &'static mut Position,
    Option<&'static Riding>,
    Has<Hitched>,
);

/// The player a body is, by the wire's id: its own, or its owner's.
fn player_of(id: Option<&PlayerId>, companion: Option<&Companion>) -> Option<u64> {
    companion.map(|c| c.owner.0).or(id.map(|id| id.0))
}

/// Where cart `id` stands: its pose if it has been taken up, or where its
/// row lays it.
fn standing(
    poses: &Query<(Entity, &mut CartPose)>,
    id: CartId,
) -> Option<(Option<Entity>, CartPose)> {
    if let Some((entity, pose)) = poses.iter().find(|(_, pose)| pose.cart == id) {
        return Some((Some(entity), *pose));
    }
    let laid = cart::laid().get(usize::from(id.0))?;
    Some((None, laid.pose(id)))
}

fn hear(
    mut links: Query<(Entity, &mut MessageReceiver<Hitch>)>,
    mut asking: MessageWriter<Asking>,
) {
    for (link, mut asks) in links.iter_mut() {
        for hitch in asks.receive() {
            asking.write(Asking { link, hitch });
        }
    }
}

/// A let-go is never refused: whatever the link's bodies have by the shafts
/// is dropped, wherever they stand and whichever of them is driven.
fn answer(
    mut commands: Commands,
    mut asked: MessageReader<Asking>,
    hands: Query<Hand, Standing>,
    holding: Query<Holding>,
    mut poses: Query<(Entity, &mut CartPose)>,
    mut taken: Local<Vec<CartId>>,
) {
    taken.clear();
    for Asking { link, hitch: ask } in asked.read().copied() {
        if !ask.on {
            for (body, ..) in holding
                .iter()
                .filter(|(_, _, owner, ..)| owner.is_some_and(|owner| owner.owner == link))
            {
                commands.entity(body).remove::<(Hitched, Slack)>();
            }
            continue;
        }
        let Some((body, _, id, companion, at, hitched, riding)) =
            hands.iter().find(|(_, owner, ..)| owner.owner == link)
        else {
            continue;
        };
        let Some(player) = player_of(id, companion) else {
            continue;
        };
        let Some((entity, pose)) = standing(&poses, ask.cart) else {
            continue;
        };
        let held = taken.contains(&ask.cart) || holding.iter().any(|(_, on, ..)| on.0 == ask.cart);
        let free = pose.held_by.is_none() && !held && hitched.is_none() && !riding;
        if !free || cart::within_hold(at.0, [pose]) != Some(ask.cart) {
            continue;
        }
        let Some(laid) = cart::laid().get(usize::from(ask.cart.0)) else {
            continue;
        };
        taken.push(ask.cart);
        let held = CartPose {
            held_by: Some(player),
            ..pose
        };
        match entity {
            Some(entity) => {
                if let Ok((_, mut pose)) = poses.get_mut(entity) {
                    *pose = held;
                }
            }
            None => {
                commands.spawn(held);
            }
        }
        commands.entity(body).insert((
            Hitched(ask.cart),
            Slack {
                off: cart::slack(pose, laid.kind, at.0),
                was: at.0,
            },
        ));
    }
}

/// Hands on the shafts are the driven body's, up and standing: one that
/// falls, goes down or is left for another of its party lets go, or its cart
/// rises with it, or heels after whoever is driven now with nobody to drop it.
fn let_go(mut commands: Commands, bodies: Query<Hands, With<Hitched>>) {
    for (body, driven, fallen, downed) in &bodies {
        if !driven || fallen || downed {
            commands.entity(body).remove::<(Hitched, Slack)>();
        }
    }
}

/// A body asking to get into a cart is seated in the first seat free, if its
/// row seats anyone and it stands within reach; one asking to get out is put
/// down beside it, where a body could stand.
fn ride(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<Ride>)>,
    mut riders: Query<Rider, With<Driven>>,
    seated: Query<&Riding>,
    poses: Query<&CartPose>,
    footing: Footing,
    hours: Res<Hours>,
) {
    for (link, mut asks) in links.iter_mut() {
        for ask in asks.receive() {
            let Some((body, _, mut at, riding, hitched)) =
                riders.iter_mut().find(|(_, owner, ..)| owner.owner == link)
            else {
                continue;
            };
            let Some(laid) = cart::laid().get(usize::from(ask.cart.0)) else {
                continue;
            };
            let pose = poses
                .iter()
                .find(|pose| pose.cart == ask.cart)
                .copied()
                .unwrap_or_else(|| laid.pose(ask.cart));
            match (ask.on, riding) {
                (true, None) if !hitched => {
                    if cart::within_hold(at.0, [pose]) != Some(ask.cart) {
                        continue;
                    }
                    let taken: Vec<u8> = seated
                        .iter()
                        .filter(|riding| riding.cart == ask.cart)
                        .map(|riding| riding.seat)
                        .collect();
                    let Some(seat) = (0..laid.kind.riders())
                        .filter_map(|seat| u8::try_from(seat).ok())
                        .find(|seat| !taken.contains(seat))
                    else {
                        continue;
                    };
                    let riding = Riding {
                        cart: ask.cart,
                        seat,
                    };
                    at.0 = cart::seat(pose, riding.seat);
                    commands.entity(body).insert(riding);
                }
                (false, Some(riding)) if riding.cart == ask.cart => {
                    let open = |p: Vec2| {
                        !cart::solid(p, Some(hours.0))
                            && footing.clear_of_goods(p, FEET).distance_squared(p) < 0.01
                            && rareicon_world::props::clear_of_props(p, FEET, &footing.today())
                                .distance_squared(p)
                                < 0.01
                    };
                    let Some(down) = cart::alighting(pose, laid.kind, open) else {
                        continue;
                    };
                    at.0 = down;
                    commands.entity(body).remove::<Riding>();
                }
                _ => {}
            }
        }
    }
}

/// Every rider in its seat, wherever its cart now stands, and still.
fn seat(
    mut riders: Query<(&Riding, &mut Position, Option<&mut Velocity>)>,
    poses: Query<&CartPose>,
) {
    for (riding, mut at, velocity) in &mut riders {
        let Some(laid) = cart::laid().get(usize::from(riding.cart.0)) else {
            continue;
        };
        let pose = poses
            .iter()
            .find(|pose| pose.cart == riding.cart)
            .copied()
            .unwrap_or_else(|| laid.pose(riding.cart));
        at.set_if_neq(Position(cart::seat(pose, riding.seat)));
        if let Some(mut velocity) = velocity {
            velocity.set_if_neq(Velocity(Vec2::ZERO));
        }
    }
}

/// Every cart a body has by the shafts, pulled to where it stands, held out by
/// what is left of the slack it took hold with.
fn pull(
    mut commands: Commands,
    mut bodies: Query<(Entity, &Position, &Hitched, Option<&mut Slack>)>,
    mut poses: Query<&mut CartPose>,
    hours: Res<Hours>,
) {
    for (body, at, hitched, slack) in &mut bodies {
        let Some(mut pose) = poses.iter_mut().find(|pose| pose.cart == hitched.0) else {
            continue;
        };
        let Some(laid) = cart::laid().get(usize::from(hitched.0.0)) else {
            continue;
        };
        let hands = match slack {
            Some(mut slack) => {
                let off = cart::taken_up(slack.off, at.0.distance(slack.was));
                if slack.off != off || slack.was != at.0 {
                    *slack = Slack { off, was: at.0 };
                }
                at.0 - off
            }
            None => at.0,
        };
        let moved = cart::step(*pose, hands, laid.kind, |at| cart::solid(at, Some(hours.0)));
        // Held fast by something it cannot be pulled through while its puller
        // walks on: the shafts slip from their hands.
        if cart::shafts_end(moved, laid.kind).distance(hands) > cart::SLIPS_AT {
            commands.entity(body).remove::<(Hitched, Slack)>();
            pose.held_by = None;
            continue;
        }
        pose.set_if_neq(moved);
    }
}

/// Whose hands are on each cart, as the bodies holding it say: what every
/// client reads its own Let go off, so the two cannot come apart.
fn held_by(bodies: Query<Holding>, mut poses: Query<&mut CartPose>) {
    for mut pose in &mut poses {
        let holder = bodies
            .iter()
            .find(|(_, hitched, ..)| hitched.0 == pose.cart)
            .and_then(|(_, _, _, id, companion)| player_of(id, companion));
        if pose.held_by != holder {
            pose.held_by = holder;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_with_a_cart_by_the_shafts_pulls_it_after_it() {
        let mut app = App::new();
        app.init_resource::<Hours>();
        app.add_systems(Update, (let_go, pull, held_by).chain());
        let id = CartId(0);
        let laid = cart::laid()[0];
        let hands = laid.at + Vec2::new(200.0, 40.0);
        app.world_mut().spawn(CartPose {
            held_by: Some(7),
            ..laid.pose(id)
        });
        app.world_mut()
            .spawn((Position(hands), Hitched(id), Driven, PlayerId(7)));
        app.update();

        let pose = *app
            .world_mut()
            .query::<&CartPose>()
            .single(app.world())
            .unwrap();
        let held = cart::shafts_end(pose, laid.kind);
        assert!(
            held.distance(hands) < 1e-2,
            "the shafts end at {held}, the hands at {hands}"
        );
        assert_eq!(pose.held_by, Some(7));
    }

    #[test]
    fn a_rider_is_carried_in_its_seat_as_its_cart_is_pulled() {
        let mut app = App::new();
        app.init_resource::<Hours>();
        app.add_systems(Update, (pull, seat).chain());
        let Some(wagon) = cart::laid()
            .iter()
            .position(|laid| laid.kind == cart::Kind::Wagon)
        else {
            return;
        };
        let id = CartId(wagon as u16);
        let laid = cart::laid()[wagon];
        let hands = laid.at + Vec2::new(300.0, 0.0);
        app.world_mut().spawn(CartPose {
            held_by: Some(7),
            ..laid.pose(id)
        });
        app.world_mut()
            .spawn((Position(hands), Hitched(id), Driven));
        let rider = app
            .world_mut()
            .spawn((
                Position(laid.at),
                Velocity(Vec2::new(40.0, 0.0)),
                Riding { cart: id, seat: 0 },
            ))
            .id();
        app.update();

        let pose = *app
            .world_mut()
            .query::<&CartPose>()
            .single(app.world())
            .unwrap();
        let at = app.world().get::<Position>(rider).unwrap().0;
        assert_eq!(at, cart::seat(pose, 0));
        assert_ne!(
            pose.at, laid.at,
            "the cart was not pulled, so this proves nothing"
        );
        assert_eq!(app.world().get::<Velocity>(rider).unwrap().0, Vec2::ZERO);
    }

    #[test]
    fn a_cart_whose_puller_is_gone_is_let_go() {
        let mut app = App::new();
        app.init_resource::<Hours>();
        app.add_systems(Update, (let_go, pull, held_by).chain());
        let id = CartId(0);
        app.world_mut().spawn(CartPose {
            held_by: Some(7),
            ..cart::laid()[0].pose(id)
        });
        app.update();
        let pose = *app
            .world_mut()
            .query::<&CartPose>()
            .single(app.world())
            .unwrap();
        assert_eq!(pose.held_by, None);
    }

    fn pose_of(app: &mut App) -> CartPose {
        *app.world_mut()
            .query::<&CartPose>()
            .single(app.world())
            .unwrap()
    }

    fn held(id: CartId) -> CartPose {
        CartPose {
            held_by: Some(7),
            ..cart::laid()[usize::from(id.0)].pose(id)
        }
    }

    fn holder(world: &mut World, link: Entity, at: Vec2, id: CartId) -> Entity {
        world
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
                PlayerId(7),
                Driven,
                Position(at),
                Hitched(id),
            ))
            .id()
    }

    fn holds(app: &App, body: Entity) -> bool {
        app.world().get::<Hitched>(body).is_some()
    }

    fn ticking() -> App {
        let mut app = App::new();
        app.init_resource::<Hours>();
        app.add_systems(Update, (let_go, pull, held_by).chain());
        app
    }

    #[test]
    fn a_holder_that_falls_lets_go_of_its_cart() {
        for down in [false, true] {
            let mut app = ticking();
            let id = CartId(0);
            let pose = held(id);
            app.world_mut().spawn(pose);
            let link = app.world_mut().spawn_empty().id();
            let body = holder(
                app.world_mut(),
                link,
                cart::shafts_end(pose, cart::laid()[0].kind),
                id,
            );
            match down {
                true => app
                    .world_mut()
                    .entity_mut(body)
                    .insert(Downed::at(rareicon_world::WorldTime::default())),
                false => app.world_mut().entity_mut(body).insert(Fallen::now()),
            };
            app.update();
            assert!(!holds(&app, body), "still has it by the shafts");
            assert_eq!(pose_of(&mut app).held_by, None);
        }
    }

    #[test]
    fn a_body_left_for_another_of_its_party_lets_go() {
        let mut app = ticking();
        let id = CartId(0);
        let pose = held(id);
        app.world_mut().spawn(pose);
        let link = app.world_mut().spawn_empty().id();
        let body = holder(
            app.world_mut(),
            link,
            cart::shafts_end(pose, cart::laid()[0].kind),
            id,
        );
        app.world_mut().entity_mut(body).remove::<Driven>();
        app.update();
        assert!(
            !holds(&app, body),
            "heels after the driven one, cart and all"
        );
        assert_eq!(pose_of(&mut app).held_by, None);
    }

    #[test]
    fn a_cart_says_whose_hands_are_on_it() {
        let mut app = ticking();
        let id = CartId(0);
        let pose = CartPose {
            held_by: None,
            ..held(id)
        };
        app.world_mut().spawn(pose);
        let link = app.world_mut().spawn_empty().id();
        let hands = cart::shafts_end(pose, cart::laid()[0].kind);
        app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: default(),
            },
            Companion {
                owner: PlayerId(9),
                slot: 1,
            },
            Driven,
            Position(hands),
            Hitched(id),
        ));
        app.update();
        assert_eq!(pose_of(&mut app).held_by, Some(9));
    }

    fn answering() -> App {
        let mut app = App::new();
        app.add_message::<Asking>();
        app.add_systems(Update, answer);
        app
    }

    fn ask(app: &mut App, link: Entity, cart: CartId, on: bool) {
        app.world_mut().write_message(Asking {
            link,
            hitch: Hitch { cart, on },
        });
        app.update();
    }

    /// Far off its shafts, fallen, and with another of its party driven: the
    /// let-go is honoured all the same.
    #[test]
    fn a_let_go_is_always_honoured() {
        let mut app = answering();
        let id = CartId(0);
        let pose = held(id);
        app.world_mut().spawn(pose);
        let link = app.world_mut().spawn_empty().id();
        let far = pose.at + Vec2::new(40.0, 0.0) * rareicon_world::TILE_SIZE as f32;
        let body = holder(app.world_mut(), link, far, id);
        app.world_mut()
            .entity_mut(body)
            .remove::<Driven>()
            .insert(Fallen::now());
        app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: default(),
            },
            Companion {
                owner: PlayerId(7),
                slot: 1,
            },
            Driven,
            Position(far),
        ));
        ask(&mut app, link, id, false);
        assert!(!holds(&app, body), "the let-go was refused");
    }

    #[test]
    fn a_let_go_from_another_link_is_not_ours() {
        let mut app = answering();
        let id = CartId(0);
        let pose = held(id);
        app.world_mut().spawn(pose);
        let link = app.world_mut().spawn_empty().id();
        let other = app.world_mut().spawn_empty().id();
        let body = holder(app.world_mut(), link, pose.at, id);
        ask(&mut app, other, id, false);
        assert!(holds(&app, body), "a stranger let go of our cart");
    }

    /// While anybody's hands are on a cart nobody else takes hold of it, even
    /// a body of the same party the keys were moved to.
    #[test]
    fn a_cart_in_hand_is_not_taken_twice() {
        let mut app = answering();
        let id = CartId(0);
        let pose = CartPose {
            held_by: None,
            ..held(id)
        };
        app.world_mut().spawn(pose);
        let link = app.world_mut().spawn_empty().id();
        let hands = cart::shafts_end(pose, cart::laid()[0].kind);
        let body = holder(app.world_mut(), link, hands, id);
        app.world_mut().entity_mut(body).remove::<Driven>();
        let other = app
            .world_mut()
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
                Companion {
                    owner: PlayerId(7),
                    slot: 1,
                },
                Driven,
                Position(hands),
            ))
            .id();
        ask(&mut app, link, id, true);
        assert!(!holds(&app, other), "took hold of a cart already in hand");
    }
}
