//! Playing alone, this end is the authority over house doors, as the server
//! is online: it opens each shut one for the player and their party as they
//! come near, and shuts the ones `RAREICON_SHUT` names (`?shut=` on the page)
//! or locks the ones `RAREICON_LOCK` does (`?lock=unknown-key@all`).
//! The great doors alone are `actor::fauna::dragon`'s to swing, by the
//! players this end's own wardens let in at their hail, as the server's do.

use bevy::prelude::*;
use rareicon_world::access::{self, Door, Key};
use rareicon_world::great_doors::{Comer, DoorOpen, Swinging, decide_houses, hang};

use crate::actor::party::Party;
use crate::actor::player::Player;
use crate::net::Online;
use crate::ui::inventory::Bag;

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LetInHere>()
            .add_systems(
                Update,
                (shut_asked, swing)
                    .chain()
                    .before(Swinging)
                    .run_if(not(resource_exists::<Online>)),
            )
            .add_systems(
                Update,
                (hail_here.after(crate::scenery::harvest::Asked), fall_quiet)
                    .run_if(not(resource_exists::<Online>)),
            );
    }
}

/// The great doors this end's wardens have let the player in at by night,
/// by index: `estate::LetIn` on a server.
#[derive(Resource, Default, Debug)]
pub struct LetInHere(pub Vec<u16>);

/// A warden's answer called over his gate, and how long it has been up.
#[derive(Component)]
struct Called(f32);

/// Seconds a warden's answer stays up, as the server's does.
const CALLED_FOR: f32 = 5.0;

/// World pixels over a warden's feet his answer is drawn at.
const CALLED_OVER: f32 = 40.0;

/// A hail answered by the gate's own rule, `GreatDoor::answer`, as the
/// server answers it: let in, the player's door is kept in [`LetInHere`]
/// while they stay by it at night, and the warden's line goes up where he
/// would stand.
fn hail_here(
    mut commands: Commands,
    mut asked: MessageReader<crate::scenery::harvest::Requested>,
    clock: Res<crate::world::clock::Clock>,
    player: Query<&Transform, With<Player>>,
    mut let_in: ResMut<LetInHere>,
    i18n: Res<kbve_i18n::I18n>,
) {
    use crate::scenery::harvest::{Deed, What};
    use rareicon_world::great_doors::{About, Answer, LOCKDOWN, doors};
    let Ok(at) = player.single().map(|at| at.translation.truncate()) else {
        return;
    };
    let reach = LOCKDOWN * rareicon_world::TILE_SIZE as f32;
    let now = clock.0;
    let_in.0.retain(|door| {
        now.is_night()
            && doors().get(usize::from(*door)).is_some_and(|door| {
                let (low, high) = door.bounds();
                at.distance((low + high) / 2.0) <= reach
            })
    });
    for asked in asked.read() {
        let (What::Hail(hailing), Deed::Hail) = (asked.found.what, asked.deed) else {
            continue;
        };
        let Some(door) = doors().get(usize::from(hailing.door)) else {
            continue;
        };
        let Some(answer) = door.answer(at, now, &About::default()) else {
            continue;
        };
        if answer == Answer::LetIn && !let_in.0.contains(&hailing.door) {
            let_in.0.push(hailing.door);
        }
        let Some(stand) = door.warden_stand() else {
            continue;
        };
        commands.spawn((
            Text2d::new(i18n.get(answer.said())),
            TextFont {
                font_size: FontSize::Px(5.0),
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.95, 0.78)),
            Transform::from_xyz(stand.x, stand.y + CALLED_OVER, 900.0),
            Called(0.0),
        ));
    }
}

fn fall_quiet(mut commands: Commands, time: Res<Time>, mut called: Query<(Entity, &mut Called)>) {
    for (said, mut up) in &mut called {
        up.0 += time.delta_secs();
        if up.0 >= CALLED_FOR {
            commands.entity(said).despawn();
        }
    }
}

/// Each house door shut or locked opened for the player or one of their
/// party near it, a locked one only for a body carrying its key in its bag.
fn swing(
    mut doors: Query<&mut DoorOpen>,
    party: Option<Res<Party>>,
    player: Query<Entity, With<Player>>,
    bodies: Query<(&Transform, Option<&Bag>)>,
) {
    let members = party
        .iter()
        .flat_map(|party| party.members().iter().map(|member| member.who));
    let carried: Vec<(Vec2, Vec<Key>)> = player
        .iter()
        .chain(members)
        .filter_map(|who| bodies.get(who).ok())
        .map(|(at, bag)| {
            let items = bag.into_iter().flat_map(|bag| {
                bag.slots
                    .iter()
                    .flatten()
                    .map(|stack| rareicon_world::items::Stack::from(*stack).item)
            });
            (at.translation.truncate(), access::keys_of(items))
        })
        .collect();
    // Played alone and unhosted, nobody holds a house to keep anyone out of.
    let near: Vec<Comer> = carried
        .iter()
        .map(|(at, keys)| Comer {
            at: *at,
            keys,
            player: None,
        })
        .collect();
    decide_houses(&mut doors, &near);
}

fn shut_asked(
    mut commands: Commands,
    added: Query<&Door, Added<Door>>,
    held: Query<(Entity, &DoorOpen)>,
) {
    let shut = crate::dev::asked("shut");
    let lock = crate::dev::asked("lock");
    for door in &added {
        if let Some(rest) = access::asked_rest(shut.as_deref(), lock.as_deref(), door.house) {
            hang(&mut commands, &held, door.hung, rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::harvest::{Deed, Focused, Hailing, Requested, What};
    use rareicon_world::great_doors::{Kind, doors};

    /// Alone, a hail at night from where a gate's warden hears lets the
    /// player in at that gate, as a server's warden does; by day it is
    /// answered and nobody is kept.
    #[test]
    fn a_hail_alone_lets_the_player_in_as_a_server_does() {
        let (at, door) = doors()
            .iter()
            .enumerate()
            .find(|(_, door)| matches!(door.kind, Kind::Portcullis { .. }))
            .expect("a portcullis");
        let spot = door.hail_spot().unwrap();
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<LetInHere>()
            .insert_resource(crate::i18n::english())
            .insert_resource(crate::world::clock::Clock(
                rareicon_world::WorldTime::from_days(1.0),
            ))
            .add_message::<Requested>()
            .add_systems(Update, hail_here);
        app.world_mut()
            .spawn((Player, Transform::from_xyz(spot.x, spot.y, 0.0)));
        let hail = Requested {
            deed: Deed::Hail,
            found: Focused {
                entity: Entity::PLACEHOLDER,
                foot: spot,
                what: What::Hail(Hailing {
                    door: at as u16,
                    at: spot,
                }),
                in_reach: true,
                pointed: false,
                lacking: None,
            },
        };
        app.world_mut().write_message(hail);
        app.update();
        assert_eq!(app.world().resource::<LetInHere>().0, vec![at as u16]);
        let called: Vec<String> = app
            .world_mut()
            .query::<&Text2d>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect();
        assert_eq!(called, ["Who goes there? ... Pass, friend."]);
        app.world_mut()
            .resource_mut::<crate::world::clock::Clock>()
            .0 = rareicon_world::WorldTime::default();
        app.update();
        assert!(
            app.world().resource::<LetInHere>().0.is_empty(),
            "kept by day"
        );
    }
}
