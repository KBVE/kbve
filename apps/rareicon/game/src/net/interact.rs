//! What the player reaches for, put to `rareicon_world::interact` and offered
//! as `ui::interact`'s menu, and what is chosen from it carried out: a word
//! asked of the server as the deed it always was, a purse or a lock opened as
//! its thievery game.
//!
//! Somebody is reached for by the work key or a click, through
//! `scenery::harvest`'s focus. A door is not in that focus, so the work key
//! reaches the nearest door offering anything when nothing in focus is in
//! reach, and a click reaches the one under the pointer.
//!
//! `RAREICON_INTERACT` (`?interact=` on the page) opens the menu on the first
//! villager in reach, for a shot of it.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Deed as Sent, DeedRequest, Wary};
use mmorpg_net::{GameChannel, NpcId};
use rareicon_world::great_doors::{DoorId, DoorOpen};
use rareicon_world::interact::{Interaction as Act, Target, interactions};
use rareicon_world::thievery::Lock;

use crate::GameSet;
use crate::actor::player::Player;
use crate::input::{Action, Bindings, Pointing, Touched};
use crate::scenery::harvest::{Asked, Deed, Focus, Folk, Requested};
use crate::ui::interact::{Chosen, Menu, MenuPlugin, Offered};
use crate::ui::thievery::{Open, Playing};

/// How tall a door is drawn, for where its menu goes.
const DOOR_TOP: f32 = 24.0;

/// How far off a door's edge on the ground a click still lands on it: the
/// pointer falls on the ground behind a leaf drawn up the screen.
const DOOR_SLACK: f32 = 14.0;

pub struct NetInteractPlugin;

impl Plugin for NetInteractPlugin {
    fn build(&self, app: &mut App) {
        // Also the cart and shop's: a stall's keeper opens their stall.
        app.add_plugins(MenuPlugin)
            .add_message::<crate::net::cart::Opening>()
            .add_systems(
                Update,
                (reach_for, keep_up, carry_out)
                    .chain()
                    .after(Asked)
                    .in_set(GameSet::Simulate),
            );
    }
}

type Bodies<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform, &'static NpcId, Has<Wary>), With<Folk>>;

/// A body as the rule knows it.
fn body_of(entity: Entity, bodies: &Bodies) -> Option<Offered> {
    let (_, at, npc, wary) = bodies.get(entity).ok()?;
    let at = at.translation.truncate();
    Some(Offered {
        target: Target::Body {
            npc: rareicon_world::sheet::NpcId(npc.0),
            at,
            wary,
        },
        body: Some(entity),
        foot: at,
        top: crate::actor::ailment::OVER_HEAD,
        acts: Vec::new(),
    })
}

/// A door as the rule knows it.
fn door_of(state: &DoorOpen) -> Offered {
    Offered {
        target: Target::Door {
            door: state.door,
            open: state.open,
            keyed: state.lock.is_some(),
        },
        body: None,
        foot: middle(state.door).unwrap_or_default(),
        top: DOOR_TOP,
        acts: Vec::new(),
    }
}

fn middle(door: DoorId) -> Option<Vec2> {
    let (low, high) = match door {
        DoorId::Great(at) => rareicon_world::great_doors::doors()
            .get(usize::from(at))?
            .bounds(),
        DoorId::House(hung) => hung.bounds(),
    };
    Some((low + high) / 2.0)
}

/// `offered` with what it offers a body at `from`.
fn offering(mut offered: Offered, from: Vec2) -> Offered {
    offered.acts = interactions(offered.target, from, crate::iso::now(), 0.0);
    offered
}

/// The nearest door to `from` that offers anything there.
fn nearest_door(from: Vec2, doors: &Query<&DoorOpen>) -> Option<Offered> {
    doors
        .iter()
        .map(|state| offering(door_of(state), from))
        .filter(|offered| !offered.acts.is_empty())
        .min_by(|one, two| one.foot.distance(from).total_cmp(&two.foot.distance(from)))
}

/// The door whose edge the pointer is on, if it offers anything from `from`.
fn pointed_door(pointer: Vec2, from: Vec2, doors: &Query<&DoorOpen>) -> Option<Offered> {
    doors
        .iter()
        .filter_map(|state| {
            let off = rareicon_world::thievery::door_apart(state.door, pointer)?;
            (off <= DOOR_SLACK).then_some((off, state))
        })
        .min_by(|one, two| one.0.total_cmp(&two.0))
        .map(|(_, state)| offering(door_of(state), from))
        .filter(|offered| !offered.acts.is_empty())
}

fn reach_for(
    mut asked: MessageReader<Requested>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    bound: Res<Bindings>,
    touched: Res<Touched>,
    focus: Res<Focus>,
    pointing: Res<Pointing>,
    playing: Res<Playing>,
    player: Query<&Transform, With<Player>>,
    bodies: Bodies,
    doors: Query<&DoorOpen>,
    mut menu: ResMut<Menu>,
) {
    let spoken = asked
        .read()
        .filter(|asked| asked.deed == Deed::Talk)
        .last()
        .map(|asked| asked.found.entity);
    if playing.is_playing() {
        return;
    }
    let Ok(from) = player.single().map(|at| at.translation.truncate()) else {
        return;
    };
    let reached = spoken.and_then(|body| body_of(body, &bodies)).or_else(|| {
        let busy = focus.0.is_some_and(|found| found.in_reach);
        if bound.just_pressed(Action::Work, &keys) && !busy {
            return nearest_door(from, &doors);
        }
        let pointed = focus.0.is_some_and(|found| found.pointed);
        if mouse.just_pressed(MouseButton::Left) && !touched.0 && !pointed {
            return pointing.0.and_then(|at| pointed_door(at, from, &doors));
        }
        None
    });
    let reached = reached.or_else(|| {
        crate::dev::asked("interact").filter(|_| menu.offered().is_none())?;
        bodies
            .iter()
            .filter_map(|(body, ..)| body_of(body, &bodies))
            .map(|offered| offering(offered, from))
            .find(|offered| !offered.acts.is_empty())
    });
    if let Some(reached) = reached {
        menu.offer(offering(reached, from));
    }
}

/// What an open menu offers, asked again as the player and the target move
/// and its state changes: it shuts once the target offers nothing, out of
/// reach or gone.
fn keep_up(
    player: Query<&Transform, With<Player>>,
    bodies: Bodies,
    doors: Query<&DoorOpen>,
    playing: Res<Playing>,
    mut menu: ResMut<Menu>,
) {
    let Some(open) = menu.offered() else {
        return;
    };
    let now = match (open.body, open.target) {
        (Some(body), _) => body_of(body, &bodies),
        (None, Target::Door { door, .. }) => Some(
            doors
                .iter()
                .find(|state| state.door == door)
                .map(door_of)
                .unwrap_or_else(|| {
                    door_of(&DoorOpen {
                        door,
                        open: true,
                        lock: None,
                        holder: None,
                    })
                }),
        ),
        (None, Target::Body { .. }) => None,
    };
    let from = player.single().map(|at| at.translation.truncate());
    match (now, from) {
        (Some(now), Ok(from)) if !playing.is_playing() => {
            let now = offering(now, from);
            if menu.offered() != Some(&now) {
                menu.offer(now);
            }
        }
        _ => menu.shut(),
    }
}

fn carry_out(
    mut chosen: MessageReader<Chosen>,
    mut opens: MessageWriter<Open>,
    mut stalls: MessageWriter<crate::net::cart::Opening>,
    mut sender: Query<&mut MessageSender<DeedRequest>, With<Connected>>,
) {
    for chosen in chosen.read() {
        match (chosen.act, chosen.target) {
            (Act::Talk, Target::Body { at, .. }) => {
                if let Ok(mut sender) = sender.single_mut() {
                    sender.send::<GameChannel>(DeedRequest {
                        deed: Sent::Talk,
                        at,
                    });
                }
            }
            // At the stall they keep, which opens as a shop's shelf does.
            (Act::Trade, Target::Body { at, .. }) => {
                if let Some(stall) =
                    rareicon_world::furnished::open_stall_near(at, crate::iso::now())
                {
                    let name = rareicon_world::items::placed_as(&stall.piece)
                        .map_or("Stall", |(row, _)| row.name.as_str());
                    stalls.write(crate::net::cart::Opening(
                        crate::ui::bed::Kept::Shop(stall.at.floor().as_ivec2()),
                        name,
                    ));
                }
            }
            (Act::Pickpocket, Target::Body { npc, at, .. }) => {
                opens.write(Open::Purse { at, npc });
            }
            (Act::Lockpick, Target::Door { door, .. }) => {
                opens.write(Open::Lock(Lock::Door(door)));
            }
            (act, target) => warn!("{act:?} has nothing to do to {target:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::great_doors::Hung;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Bindings>()
            .init_resource::<Touched>()
            .init_resource::<Focus>()
            .init_resource::<Pointing>()
            .init_resource::<Playing>()
            .init_resource::<Menu>()
            .add_message::<Requested>()
            .add_message::<Chosen>()
            .add_message::<Open>()
            .add_message::<crate::net::cart::Opening>()
            .add_systems(Update, (reach_for, keep_up, carry_out).chain());
        app.world_mut()
            .spawn((Player, Transform::from_xyz(4_000.0, 4_000.0, 0.0)));
        app
    }

    fn villager(app: &mut App, x: f32, wary: bool) -> Entity {
        let mut body = app.world_mut().spawn((
            Folk("Villager"),
            NpcId(rareicon_world::sheet::NpcId::of("villager").0),
            Transform::from_xyz(x, 4_000.0, 0.0),
        ));
        if wary {
            body.insert(Wary);
        }
        body.id()
    }

    fn spoken_to(app: &mut App, body: Entity) {
        let at = app
            .world()
            .get::<Transform>(body)
            .unwrap()
            .translation
            .truncate();
        app.world_mut().write_message(Requested {
            deed: Deed::Talk,
            found: crate::scenery::harvest::Focused {
                entity: body,
                foot: at,
                what: crate::scenery::harvest::What::Folk(crate::actor::fauna::Quarry {
                    top: 30.0,
                    wide: 8.0,
                    name: "Villager",
                }),
                in_reach: true,
                pointed: false,
                lacking: None,
            },
        });
        app.update();
    }

    fn offered(app: &App) -> Vec<Act> {
        app.world()
            .resource::<Menu>()
            .offered()
            .map(|open| open.acts.clone())
            .unwrap_or_default()
    }

    fn take(app: &mut App, act: Act) -> Vec<Open> {
        let open = app.world().resource::<Menu>().offered().cloned().unwrap();
        app.world_mut().write_message(Chosen {
            act,
            target: open.target,
        });
        app.update();
        app.world_mut()
            .resource_mut::<Messages<Open>>()
            .drain()
            .collect()
    }

    #[test]
    fn speaking_to_a_villager_offers_talk_and_their_purse() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, false);
        spoken_to(&mut app, them);
        assert_eq!(offered(&app), [Act::Talk, Act::Pickpocket]);
    }

    #[test]
    fn a_wary_villager_offers_only_talk() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, true);
        spoken_to(&mut app, them);
        assert_eq!(offered(&app), [Act::Talk]);
    }

    #[test]
    fn pickpocket_opens_the_purse_game_on_them() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, false);
        spoken_to(&mut app, them);
        let opened = take(&mut app, Act::Pickpocket);
        assert_eq!(
            opened,
            [Open::Purse {
                at: Vec2::new(4_010.0, 4_000.0),
                npc: rareicon_world::sheet::NpcId::of("villager"),
            }]
        );
    }

    #[test]
    fn talk_opens_no_game() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, false);
        spoken_to(&mut app, them);
        assert!(take(&mut app, Act::Talk).is_empty());
    }

    #[test]
    fn walking_off_shuts_the_menu() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, false);
        spoken_to(&mut app, them);
        assert!(!offered(&app).is_empty());
        app.world_mut()
            .get_mut::<Transform>(them)
            .unwrap()
            .translation
            .x = 4_200.0;
        app.update();
        assert!(app.world().resource::<Menu>().offered().is_none());
    }

    #[test]
    fn a_purse_felt_for_comes_off_the_menu_as_it_is_open() {
        let mut app = app();
        let them = villager(&mut app, 4_010.0, false);
        spoken_to(&mut app, them);
        app.world_mut().entity_mut(them).insert(Wary);
        app.update();
        assert_eq!(offered(&app), [Act::Talk]);
    }

    #[test]
    fn the_work_key_reaches_a_locked_door_and_lockpick_opens_its_lock() {
        let mut app = app();
        let hung = Hung {
            storey: 0,
            tile: IVec2::new(250, 250),
            along_x: true,
        };
        app.world_mut().spawn(DoorOpen {
            door: DoorId::House(hung),
            open: false,
            lock: Some(rareicon_world::access::Key::of("unknown-key")),
            holder: None,
        });
        let (low, high) = hung.bounds();
        app.world_mut()
            .query_filtered::<&mut Transform, With<Player>>()
            .single_mut(app.world_mut())
            .unwrap()
            .translation = ((low + high) / 2.0 + Vec2::new(0.0, 8.0)).extend(0.0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        app.update();
        assert_eq!(offered(&app), [Act::Lockpick]);
        let opened = take(&mut app, Act::Lockpick);
        assert_eq!(opened, [Open::Lock(Lock::Door(DoorId::House(hung)))]);
    }
}
