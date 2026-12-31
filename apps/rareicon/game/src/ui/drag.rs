//! Squares picked up and put down: a press let go where it began is a click,
//! carried off it is a drag, and let go over another square a drop. Bag, cart
//! and worn squares alike, so one hand moves things about any of them and
//! between them: a sword in hand goes straight into a wagon.
//! A stack is carried whole, but for one of it with Ctrl held as it is
//! carried off, or half of it with Shift. Let go over no window, what was
//! carried out of the bag is put down on the ground.

use crate::ui::pointed::Pointed;
use bevy::prelude::*;

use super::bag::{BagCell, picture};
use super::bed::{Bed, BedCell, Kept};
use super::character::WornCell;
use super::widget::{Fill, cell};
use super::{Open, Panel, theme, ui_box, ui_cursor};
use crate::GameSet;
use crate::actor::attire::{Slot, Wearing};
use crate::actor::memao::{MemaoArt, Painted};
use crate::input::Finger;
use crate::ui::inventory::{Carried, Stack};
use rareicon_world::items::Heap;

/// A square of a store this end shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Square {
    Bag(usize),
    Bed(usize),
    /// What the body the keys are in wears there.
    Worn(Slot),
}

/// A square pressed and let go without being carried off it.
#[derive(Message, Clone, Copy, Debug)]
pub struct Clicked(pub Square);

/// A square carried onto another and let go there.
#[derive(Message, Clone, Copy, Debug)]
pub struct Dropped {
    pub from: Square,
    pub onto: Square,
    /// How many were carried.
    pub count: u16,
}

/// What was carried out of the bag and let go over no window: put down on
/// the ground at the bearer's feet.
#[derive(Message, Clone, Copy, Debug)]
pub struct ToGround {
    pub square: usize,
    pub count: u16,
}

/// Logical pixels a press moves before it is a drag: a hand is not still.
pub(super) const CARRIED_OFF: f32 = 6.0;

#[derive(Resource, Default, Debug)]
struct Grab(Option<Held>);

#[derive(Debug)]
struct Held {
    from: Square,
    at: Vec2,
    /// Where the pointer was last seen: a finger lifted has no position.
    last: Vec2,
    carried: bool,
    count: u16,
}

#[derive(Component)]
struct Ghost;

/// Readers of [`Clicked`] and [`Dropped`] run after this, so they act the
/// frame the hand lets go.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LetGo;

pub struct DragPlugin;

impl Plugin for DragPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Grab>()
            .add_message::<Clicked>()
            .add_message::<Dropped>()
            .add_message::<ToGround>()
            .add_systems(
                Update,
                (
                    cancel_shut,
                    pick_up,
                    carry,
                    put_down.in_set(LetGo),
                    move_here,
                )
                    .chain()
                    .in_set(GameSet::Input),
            );
    }
}

/// A shut panel has no box, so a release would read as over no window.
fn cancel_shut(
    mut commands: Commands,
    mut grab: ResMut<Grab>,
    open: Res<Open>,
    ghosts: Query<Entity, With<Ghost>>,
) {
    let Some(held) = grab.0.as_ref() else {
        return;
    };
    let panel = match held.from {
        Square::Bag(_) => Panel::Bag,
        Square::Bed(_) => Panel::Goods,
        Square::Worn(_) => Panel::Character,
    };
    if open.is_open(panel) {
        return;
    }
    grab.0 = None;
    for ghost in &ghosts {
        commands.entity(ghost).despawn();
    }
}

fn pick_up(
    mut grab: ResMut<Grab>,
    windows: Query<&Window>,
    finger: Res<Finger>,
    scale: Res<UiScale>,
    bags: Query<(&Pointed, &BagCell), Changed<Pointed>>,
    beds: Query<(&Pointed, &BedCell), Changed<Pointed>>,
    worn: Query<(&Pointed, &WornCell), Changed<Pointed>>,
) {
    if grab.0.is_some() {
        return;
    }
    let pressed = bags
        .iter()
        .filter(|(interaction, _)| **interaction == Pointed::Pressed)
        .map(|(_, square)| Square::Bag(square.0))
        .chain(
            beds.iter()
                .filter(|(interaction, _)| **interaction == Pointed::Pressed)
                .map(|(_, square)| Square::Bed(square.0)),
        )
        .chain(
            worn.iter()
                .filter(|(interaction, _)| **interaction == Pointed::Pressed)
                .map(|(_, square)| Square::Worn(square.0)),
        )
        .next();
    let (Some(from), Some(at)) = (
        pressed,
        windows
            .single()
            .ok()
            .and_then(|window| ui_cursor(window, &finger, &scale)),
    ) else {
        return;
    };
    grab.0 = Some(Held {
        from,
        at,
        last: at,
        carried: false,
        count: 0,
    });
}

/// What `square` holds, from the bag, the open bed or the back.
fn held_in(square: Square, carried: &Carried, bed: &Bed, wearing: &Wearing) -> Option<Stack> {
    match square {
        Square::Bag(at) => carried.get()?.slots.get(at).copied().flatten(),
        Square::Bed(at) => bed.goods.as_ref()?.slots.get(at).copied().flatten(),
        Square::Worn(slot) => wearing.get()?.get(slot).map(Stack::Garb),
    }
}

#[allow(clippy::too_many_arguments)]
fn carry(
    mut commands: Commands,
    mut grab: ResMut<Grab>,
    windows: Query<&Window>,
    finger: Res<Finger>,
    scale: Res<UiScale>,
    carried: Carried,
    bed: Res<Bed>,
    wearing: Wearing,
    assets: Res<AssetServer>,
    art: Option<Res<MemaoArt>>,
    painted: Res<Painted>,
    icons: super::icons::Icons,
    mut ghosts: Query<(Entity, &mut Node), With<Ghost>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let Some(held) = grab.0.as_mut() else {
        return;
    };
    let Some(cursor) = windows
        .single()
        .ok()
        .and_then(|window| ui_cursor(window, &finger, &scale))
    else {
        return;
    };
    held.last = cursor;
    if !held.carried && cursor.distance(held.at) < CARRIED_OFF {
        return;
    }
    held.carried = true;
    let corner = cursor - Vec2::splat(theme::CELL_SIZE / 2.0);
    if let Ok((_, mut node)) = ghosts.single_mut() {
        node.left = Val::Px(corner.x);
        node.top = Val::Px(corner.y);
        return;
    }
    let Some(stack) = held_in(held.from, &carried, &bed, &wearing) else {
        grab.0 = None;
        return;
    };
    held.count = picked(
        stack.count(),
        keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
    );
    let mut carrying = stack;
    carrying.set_count(held.count);
    let ghost = commands
        .spawn((
            Ghost,
            cell(Fill::Holding),
            GlobalZIndex(theme::TIP_LAYER - 1),
            Pickable::IGNORE,
        ))
        .id();
    commands
        .entity(ghost)
        .entry::<Node>()
        .and_modify(move |mut node| {
            node.position_type = PositionType::Absolute;
            node.left = Val::Px(corner.x);
            node.top = Val::Px(corner.y);
        });
    picture(
        &mut commands,
        ghost,
        Some(carrying),
        &assets,
        art.as_deref(),
        &painted,
        &icons,
    );
}

/// How many of a stack of `count` are carried off: one with `one` held, half
/// with `half`, else all of it.
fn picked(count: u16, one: bool, half: bool) -> u16 {
    match (one, half) {
        (true, _) => count.min(1),
        (false, true) => count.div_ceil(2),
        (false, false) => count,
    }
}

#[allow(clippy::too_many_arguments)]
fn put_down(
    mut commands: Commands,
    mut grab: ResMut<Grab>,
    mouse: Res<ButtonInput<MouseButton>>,
    finger: Res<Finger>,
    // Squares only: the ghost under the pointer, or a square's own icon, is
    // no place to let go.
    squares: Query<
        (
            &ComputedNode,
            &UiGlobalTransform,
            &InheritedVisibility,
            Option<&BagCell>,
            Option<&BedCell>,
            Option<&WornCell>,
        ),
        Or<(With<BagCell>, With<BedCell>, With<WornCell>)>,
    >,
    ghosts: Query<Entity, With<Ghost>>,
    panels: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<super::Panel>>,
    mut clicked: MessageWriter<Clicked>,
    mut dropped: MessageWriter<Dropped>,
    mut grounded: MessageWriter<ToGround>,
) {
    if grab.0.is_none() || mouse.pressed(MouseButton::Left) || finger.0.is_some() {
        return;
    }
    let Some(held) = grab.0.take() else { return };
    for ghost in &ghosts {
        commands.entity(ghost).despawn();
    }
    if !held.carried {
        clicked.write(Clicked(held.from));
        return;
    }
    let cursor = held.last;
    let under = |node: &ComputedNode, at: &UiGlobalTransform| {
        let half = ui_box(node) / 2.0;
        let middle = at.translation * node.inverse_scale_factor();
        (cursor.x - middle.x).abs() <= half.x && (cursor.y - middle.y).abs() <= half.y
    };
    if let Square::Bag(square) = held.from
        && !panels
            .iter()
            .any(|(node, at, seen)| seen.get() && under(node, at))
    {
        grounded.write(ToGround {
            square,
            count: held.count,
        });
        return;
    }
    let onto = squares
        .iter()
        .filter(|(.., seen, _, _, _)| seen.get())
        .find(|(node, at, ..)| under(node, at))
        .and_then(|(.., bag, bed, worn)| {
            bag.map(|square| Square::Bag(square.0))
                .or(bed.map(|square| Square::Bed(square.0)))
                .or(worn.map(|square| Square::Worn(square.0)))
        });
    if let Some(onto) = onto
        && onto != held.from
    {
        dropped.write(Dropped {
            from: held.from,
            onto,
            count: held.count,
        });
    }
}

/// Each drop made on this end at once: offline it is the move, online the
/// server's answer follows and puts right whatever it refused.
fn move_here(
    mut dropped: MessageReader<Dropped>,
    mut carried: Carried,
    mut wearing: Wearing,
    mut bed: ResMut<Bed>,
    clock: Res<crate::world::clock::Clock>,
) {
    for drop in dropped.read() {
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        let mut worn = wearing.get_mut();
        // A shop's is paid for, and the server says what that came to.
        let shelved = matches!(drop.from, Square::Bed(_)) || matches!(drop.onto, Square::Bed(_));
        if bed.sells && shelved {
            continue;
        }
        // The server keeps no worn moves with a shop, picked or not.
        let shop = matches!(bed.kept, Some(Kept::Shop(_)));
        let goods = bed.goods.as_mut();
        match (drop.from, drop.onto, goods) {
            (Square::Bag(from), Square::Bag(onto), _) => {
                bag.shift(from, onto, drop.count);
            }
            (Square::Bed(from), Square::Bed(onto), Some(goods)) => {
                goods.shift(from, onto, drop.count);
            }
            (Square::Bag(from), Square::Bed(onto), Some(goods)) => {
                bag.drop_into(from, drop.count, goods, onto);
            }
            (Square::Bed(from), Square::Bag(onto), Some(goods)) => {
                goods.drop_into(from, drop.count, &mut bag, onto);
            }
            (Square::Worn(slot), Square::Bag(at), _) | (Square::Bag(at), Square::Worn(slot), _) => {
                if let Some(worn) = worn.as_mut() {
                    worn.change(slot, &mut bag.0, Some(at), clock.0);
                }
            }
            (Square::Worn(slot), Square::Bed(at), Some(goods))
            | (Square::Bed(at), Square::Worn(slot), Some(goods))
                if !shop =>
            {
                if let Some(worn) = worn.as_mut() {
                    worn.change(slot, goods, Some(at), clock.0);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_is_carried_whole_one_or_half() {
        assert_eq!(picked(7, false, false), 7);
        assert_eq!(picked(7, true, false), 1);
        assert_eq!(picked(7, false, true), 4);
        assert_eq!(picked(1, false, true), 1);
        assert_eq!(picked(7, true, true), 1, "one wins over half");
    }

    #[test]
    fn a_grab_is_cancelled_when_its_panel_shuts() {
        let mut app = App::new();
        let mut open = Open::default();
        open.toggle(Panel::Bag);
        app.insert_resource(open)
            .insert_resource(Grab(Some(Held {
                from: Square::Bag(0),
                at: Vec2::ZERO,
                last: Vec2::ZERO,
                carried: true,
                count: 1,
            })))
            .add_systems(Update, cancel_shut);
        let ghost = app.world_mut().spawn(Ghost).id();

        app.update();
        assert!(app.world().resource::<Grab>().0.is_some());
        assert!(app.world().get_entity(ghost).is_ok());

        app.world_mut().resource_mut::<Open>().shut();
        app.update();
        assert!(app.world().resource::<Grab>().0.is_none());
        assert!(app.world().get_entity(ghost).is_err());
    }

    /// This end changes a dragged garment over at once by the rule the
    /// server keeps, so what it shows is what the server answers.
    #[test]
    fn a_sword_dragged_from_the_hand_lands_where_it_is_dropped_or_stays() {
        use crate::actor::attire::{Garb, Worn};
        use crate::actor::drink::Drink;
        use crate::ui::inventory::Bag;

        let mut app = App::new();
        app.init_resource::<Bed>()
            .init_resource::<crate::world::clock::Clock>()
            .add_message::<Dropped>()
            .add_systems(Update, move_here);
        let mut worn = Worn::default();
        worn.wear(Garb::new(Slot::Sword, 1, 0));
        let mut bag = Bag::default();
        bag.slots[0] = Some(Stack::Drink {
            what: Drink::from_key(rareicon_world::items::DRINKS[0]).unwrap(),
            count: 1,
        });
        let who = app
            .world_mut()
            .spawn((crate::actor::player::Player, worn, bag))
            .id();
        let drop = |app: &mut App, from, onto| {
            app.world_mut().write_message(Dropped {
                from,
                onto,
                count: 1,
            });
            app.update();
        };

        drop(&mut app, Square::Worn(Slot::Sword), Square::Bag(0));
        assert!(
            app.world()
                .get::<Worn>(who)
                .unwrap()
                .get(Slot::Sword)
                .is_some()
        );

        drop(&mut app, Square::Worn(Slot::Sword), Square::Bag(4));
        assert!(
            app.world()
                .get::<Worn>(who)
                .unwrap()
                .get(Slot::Sword)
                .is_none()
        );
        assert!(matches!(
            app.world().get::<Bag>(who).unwrap().slots[4],
            Some(Stack::Garb(garb)) if garb.slot == Slot::Sword
        ));

        drop(&mut app, Square::Bag(4), Square::Worn(Slot::Hat));
        assert!(
            app.world()
                .get::<Worn>(who)
                .unwrap()
                .get(Slot::Hat)
                .is_none()
        );
        drop(&mut app, Square::Bag(4), Square::Worn(Slot::Sword));
        assert!(
            app.world()
                .get::<Worn>(who)
                .unwrap()
                .get(Slot::Sword)
                .is_some()
        );
        assert_eq!(app.world().get::<Bag>(who).unwrap().slots[4], None);
    }
}
