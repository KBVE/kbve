//! Stacks lying on the ground: put down out of a bag, or spilled where a
//! full bag had no room for what it was paid. Told to every end, picked up
//! by a body that reaches one, and gone after a while.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Driven, PickUp, Position, PutDown, Storey};
use rareicon_world::items::{Pack, Stack};
use rareicon_world::lying::{LIES_FOR, Lying, PUT_DOWN_AHEAD, into_or_over, reaches};

use rareicon_world::wear::Where;

use crate::pack::{Carrying, named};

pub struct LyingPlugin;

impl Plugin for LyingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NextLying>()
            .add_message::<Spill>()
            .add_observer(replicate)
            .add_systems(FixedUpdate, (hear_put_downs, hear_pick_ups))
            .add_systems(Update, (lay_spills, wear_away));
    }
}

/// `stack` into `bag`, and what it has no room for left at `at`.
pub(crate) fn bag_or_spill(
    bag: &mut Pack<Stack>,
    stack: Stack,
    at: Vec2,
    storey: Storey,
    spills: &mut MessageWriter<Spill>,
) {
    if let Some(over) = into_or_over(bag, stack) {
        spills.write(Spill {
            stack: over,
            at,
            storey,
        });
    }
}

/// What has no room in a bag, to lie where its body stands.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Spill {
    pub(crate) stack: Stack,
    pub(crate) at: Vec2,
    pub(crate) storey: Storey,
}

/// The id the next stack laid down is given.
#[derive(Resource, Default)]
struct NextLying(u64);

/// Seconds left before a stack lying is gone.
#[derive(Component)]
struct Lies(f32);

fn replicate(laid: On<Add<Lying>>, mut commands: Commands) {
    commands
        .entity(laid.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn lay(commands: &mut Commands, next: &mut NextLying, stack: Stack, at: Vec2, storey: Storey) {
    next.0 += 1;
    commands.spawn((
        Lying {
            id: next.0,
            stack,
            at,
            storey,
        },
        Lies(LIES_FOR),
    ));
}

/// A body of a player's, wherever it stands, and its bag.
type Holder = (
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    Option<&'static Storey>,
    &'static mut Carrying,
);

fn storey_of(storey: Option<&Storey>, at: Vec2) -> Storey {
    storey
        .copied()
        .unwrap_or_else(|| rareicon_world::structures::storey_at(at))
}

fn hear_put_downs(
    mut commands: Commands,
    mut next: ResMut<NextLying>,
    mut links: Query<(Entity, &mut MessageReceiver<PutDown>)>,
    mut bodies: Query<Holder>,
) {
    for (link, mut receiver) in &mut links {
        for ask in receiver.receive() {
            let Some((.., at, storey, mut bag)) =
                bodies.iter_mut().find(|(owner, id, companion, ..)| {
                    owner.owner == link && named(*id, *companion) == Some(ask.body)
                })
            else {
                continue;
            };
            let Some(stack) = put_down(&mut bag.0, ask) else {
                // Told again as it stands: the client moved it before it asked.
                bag.set_changed();
                continue;
            };
            let storey = storey_of(storey, at.0);
            lay(
                &mut commands,
                &mut next,
                stack,
                at.0 - Vec2::Y * PUT_DOWN_AHEAD,
                storey,
            );
        }
    }
}

/// `ask`'s count of its square taken out of `bag`, if it holds that many.
fn put_down(bag: &mut Pack<Stack>, ask: PutDown) -> Option<Stack> {
    let mut hand = Pack::of(1);
    bag.pass(usize::from(ask.square), ask.count, &mut hand)
        .then(|| hand.slots[0])
        .flatten()
}

fn hear_pick_ups(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<PickUp>)>,
    mut bodies: Query<Holder, With<Driven>>,
    mut lying: Query<(Entity, &mut Lying)>,
    hours: Option<Res<crate::hours::Hours>>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    for (link, mut receiver) in &mut links {
        for PickUp(id) in receiver.receive() {
            let Some((.., at, storey, mut bag)) =
                bodies.iter_mut().find(|(owner, ..)| owner.owner == link)
            else {
                continue;
            };
            let Some((entity, mut there)) = lying.iter_mut().find(|(_, there)| there.id == id)
            else {
                continue;
            };
            if !reaches(&there, at.0, storey_of(storey, at.0)) {
                continue;
            }
            let Some(found) = there.stack.spoiled(Where::Open, now) else {
                commands.entity(entity).despawn();
                continue;
            };
            match into_or_over(&mut bag.0, found) {
                None => commands.entity(entity).despawn(),
                Some(over) if over != there.stack => there.stack = over,
                Some(_) => {}
            }
        }
    }
}

fn lay_spills(
    mut commands: Commands,
    mut next: ResMut<NextLying>,
    mut spills: MessageReader<Spill>,
) {
    for spill in spills.read() {
        lay(
            &mut commands,
            &mut next,
            spill.stack,
            spill.at,
            spill.storey,
        );
    }
}

/// A stack that has lain its time gone.
fn wear_away(mut commands: Commands, time: Res<Time>, mut lying: Query<(Entity, &mut Lies)>) {
    for (entity, mut lies) in &mut lying {
        lies.0 -= time.delta_secs();
        if lies.0 <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::TargetId;
    use rareicon_world::items::{Item, item};

    fn rubies(count: u16) -> Stack {
        Stack::new(Item::Thing(item::RUBY), count)
    }

    /// Part of a square is put down and the rest kept; a square holding
    /// fewer than asked puts down nothing.
    /// What a full bag cannot take is left lying, and what it can is not.
    #[test]
    fn a_full_bag_spills_what_it_has_no_room_for() {
        use bevy::ecs::system::RunSystemOnce;
        use rareicon_world::items::{Item, item};
        let mut world = World::new();
        world.init_resource::<Messages<Spill>>();
        let kept = world
            .run_system_once(|mut spills: MessageWriter<Spill>| {
                let mut bag = Pack::of(1);
                let ruby = Stack::new(Item::Thing(item::RUBY), 1);
                let cheese = Stack::new(Item::Thing(item::CHEESE), 1);
                bag_or_spill(&mut bag, ruby, Vec2::ONE, Storey::GROUND, &mut spills);
                bag_or_spill(&mut bag, cheese, Vec2::ONE, Storey::GROUND, &mut spills);
                bag.count(|held| held.item == ruby.item)
            })
            .unwrap();
        assert_eq!(kept, 1);
        let spills: Vec<_> = world
            .resource::<Messages<Spill>>()
            .iter_current_update_messages()
            .collect();
        assert_eq!(spills.len(), 1);
        assert!(spills[0].stack.item.is(item::CHEESE));
    }

    #[test]
    fn part_of_a_square_is_put_down_and_the_rest_kept() {
        let mut bag = Pack::of(4);
        bag.slots[1] = Some(rubies(5));
        let ask = |count| PutDown {
            body: TargetId::Player(7),
            square: 1,
            count,
        };
        assert_eq!(put_down(&mut bag, ask(2)), Some(rubies(2)));
        assert_eq!(bag.slots[1], Some(rubies(3)));
        assert_eq!(put_down(&mut bag, ask(9)), None);
        assert_eq!(bag.slots[1], Some(rubies(3)));
    }

    /// A spill lies where it was spilled until it has lain its time.
    #[test]
    fn a_spill_lies_and_wears_away() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<NextLying>()
            .add_message::<Spill>()
            .add_systems(Update, (lay_spills, wear_away).chain());
        app.world_mut().write_message(Spill {
            stack: rubies(3),
            at: Vec2::new(40.0, 40.0),
            storey: Storey::GROUND,
        });
        app.update();
        let mut found = app.world_mut().query::<&Lying>();
        let lying: Vec<Lying> = found.iter(app.world()).copied().collect();
        assert_eq!(lying.len(), 1);
        assert_eq!(lying[0].stack, rubies(3));
        let mut lies = app.world_mut().query::<&mut Lies>();
        lies.single_mut(app.world_mut()).unwrap().0 = 0.0;
        app.update();
        assert_eq!(found.iter(app.world()).count(), 0, "worn away");
    }
}
