//! A party member's bag, opened beside the driven body's in the window a
//! cart's bed opens in, so things are dragged between the two. Only while the
//! two stand in hand reach: the rule the server keeps for a pass between one
//! player's bodies, so a window this end shows is one the server would answer.

use crate::ui::pointed::{Pointed, Pressable};
use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::items::{Pack, in_hand_reach};

use super::bed::{Bed, Kept, Whose};
use super::widget::{label, row};
use super::{Open, Panel, theme};
use crate::GameSet;
use crate::actor::party::Party;
use crate::actor::vitals::Dead;
use crate::i18n::keys;
use crate::ui::inventory::{Bag, Carried, Stack};

/// The party members a bag can be handed to from the driven body, in the
/// party's order. Written only when it differs: the bag redraws on it.
#[derive(Resource, Default, Debug)]
pub struct Near(pub Vec<Entity>);

/// A name in the bag's header that opens that member's bag beside it.
#[derive(Component, Debug, Clone, Copy)]
struct Beside(Entity);

pub struct HandPlugin;

impl Plugin for HandPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Near>().add_systems(
            Update,
            (
                (near, open_beside).chain().in_set(GameSet::Input),
                // After the drag has moved squares on this end, and after the
                // server's word on a bag has landed.
                mirror.in_set(GameSet::Simulate),
            ),
        );
    }
}

fn near(
    carried: Carried,
    party: Res<Party>,
    bodies: Query<&Transform, (With<Bag>, Without<Dead>)>,
    mut near: ResMut<Near>,
) {
    let from = carried
        .who()
        .and_then(|bearer| Some((bearer, bodies.get(bearer).ok()?.translation.truncate())));
    let found = party
        .members()
        .iter()
        .map(|member| member.who)
        .filter(|who| {
            from.is_some_and(|(bearer, from)| {
                *who != bearer
                    && bodies
                        .get(*who)
                        .is_ok_and(|at| in_hand_reach(from, at.translation.truncate()))
            })
        });
    if !near.0.iter().copied().eq(found.clone()) {
        near.0 = found.collect();
    }
}

/// The header row naming who is near enough, if anybody is.
pub(crate) fn offer(commands: &mut Commands, near: &Near, party: &Party) -> Option<Entity> {
    if near.0.is_empty() {
        return None;
    }
    let line = commands.spawn(row(theme::GAP)).id();
    let said = commands
        .spawn(label("", theme::SMALL_TEXT, theme::FAINT))
        .id();
    // Worded as the spawn lands, so a caller need not carry `I18n` to offer.
    commands.queue(move |world: &mut World| {
        let Some(words) = world
            .get_resource::<I18n>()
            .map(|i18n| i18n.get(keys::hand::HAND_TO).to_string())
        else {
            return;
        };
        if let Some(mut text) = world.get_mut::<Text>(said) {
            text.0 = words;
        }
    });
    commands.entity(line).add_child(said);
    for who in &near.0 {
        let Some(member) = party.members().iter().find(|member| member.who == *who) else {
            continue;
        };
        let button = commands
            .spawn((
                Beside(*who),
                Pressable,
                Node {
                    height: Val::Px(theme::TITLE_HEIGHT),
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(7.0)),
                    border: UiRect::all(Val::Px(theme::EDGE)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                    ..default()
                },
                BackgroundColor(theme::CELL),
                BorderColor::all(theme::CELL_EDGE),
                children![label(member.name.clone(), theme::SMALL_TEXT, theme::INK)],
            ))
            .id();
        commands.entity(line).add_child(button);
    }
    Some(line)
}

/// A name pressed opens that member's bag beside, or shuts it if it is the
/// one already open.
fn open_beside(
    pressed: Query<(&Pointed, &Beside), Changed<Pointed>>,
    bags: Query<&Bag>,
    mut bed: ResMut<Bed>,
    mut open: ResMut<Open>,
) {
    for (interaction, beside) in &pressed {
        if *interaction != Pointed::Pressed {
            continue;
        }
        let showing = open.is_open(Panel::Goods);
        if showing && bed.kept == Some(Kept::Member(beside.0)) {
            open.toggle(Panel::Goods);
            continue;
        }
        *bed = Bed {
            kept: Some(Kept::Member(beside.0)),
            title: "A bag",
            whose: Whose::Yours,
            sells: false,
            goods: bags.get(beside.0).ok().map(|bag| bag.0.clone()),
            keeps: None,
        };
        if !showing {
            open.toggle(Panel::Goods);
        }
    }
}

/// The open member's bag and its window kept one: a drop on this end is
/// written into the bag (alone, that is the move; online the server's
/// `Bagged` follows and has the last word), and a bag changed from elsewhere
/// is drawn. Shut once the member is out of reach, fallen, or driven.
fn mirror(
    near: Res<Near>,
    mut bed: ResMut<Bed>,
    mut open: ResMut<Open>,
    mut bags: Query<&mut Bag>,
    mut last: Local<Option<Pack<Stack>>>,
) {
    let Some(Kept::Member(who)) = bed.kept else {
        if last.is_some() {
            *last = None;
        }
        return;
    };
    let bag = match near.0.contains(&who) {
        true => bags.get_mut(who).ok(),
        false => None,
    };
    let Some(mut bag) = bag else {
        *bed = Bed::default();
        if open.is_open(Panel::Goods) {
            open.toggle(Panel::Goods);
        }
        *last = None;
        return;
    };
    if bed.goods.as_ref() != last.as_ref() {
        if let Some(goods) = bed.goods.as_ref()
            && bag.0 != *goods
        {
            bag.0 = goods.clone();
        }
        *last = bed.goods.clone();
    } else if bed.goods.as_ref() != Some(&bag.0) {
        bed.goods = Some(bag.0.clone());
        *last = bed.goods.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::player::Player;
    use crate::actor::spell::Spell;
    use bevy::ecs::system::RunSystemOnce;

    fn runes(count: u16) -> Stack {
        Stack::Rune {
            spell: Spell::HolyShield,
            count,
        }
    }

    /// The driven body with three runes, and a companion `away` from it.
    fn party(away: f32) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Party>()
            .init_resource::<Near>()
            .init_resource::<Bed>()
            .init_resource::<Open>()
            .add_systems(Update, (near, mirror).chain());
        let mut held = Bag::default();
        held.slots[0] = Some(runes(3));
        let me = app
            .world_mut()
            .spawn((Player, held, Transform::default()))
            .id();
        let friend = app
            .world_mut()
            .spawn((Bag::default(), Transform::from_xyz(away, 0.0, 0.0)))
            .id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut party: ResMut<Party>| {
                party.enlist(&mut commands, me, "You");
                party.enlist(&mut commands, friend, "Ash");
            })
            .unwrap();
        (app, me, friend)
    }

    fn open_on(app: &mut App, friend: Entity) {
        let goods = app.world().get::<Bag>(friend).map(|bag| bag.0.clone());
        *app.world_mut().resource_mut::<Bed>() = Bed {
            kept: Some(Kept::Member(friend)),
            goods,
            ..Bed::default()
        };
        app.world_mut().resource_mut::<Open>().toggle(Panel::Goods);
        app.update();
    }

    #[test]
    fn only_members_in_hand_reach_are_offered_and_never_the_driven_body() {
        let (mut app, _, friend) = party(30.0);
        app.update();
        assert_eq!(app.world().resource::<Near>().0, vec![friend]);

        let (mut app, ..) = party(rareicon_world::items::HAND_REACH + 1.0);
        app.update();
        assert!(app.world().resource::<Near>().0.is_empty());
    }

    /// A drop into the window moves it into the member's own bag, and what
    /// the server then says of that bag is what the window shows.
    #[test]
    fn a_drop_beside_lands_in_the_members_bag_and_the_servers_word_is_drawn() {
        let (mut app, me, friend) = party(30.0);
        app.update();
        open_on(&mut app, friend);

        let world = app.world_mut();
        let mut mine = world.get::<Bag>(me).unwrap().0.clone();
        let mut bed = world.resource_mut::<Bed>();
        let goods = bed.goods.as_mut().unwrap();
        assert!(mine.drop_into(0, 2, goods, 4));
        world.get_mut::<Bag>(me).unwrap().0 = mine;
        app.update();
        assert_eq!(
            app.world().get::<Bag>(friend).unwrap().slots[4],
            Some(runes(2))
        );

        app.world_mut().get_mut::<Bag>(friend).unwrap().slots[4] = Some(runes(1));
        app.update();
        let bed = app.world().resource::<Bed>();
        assert_eq!(bed.goods.as_ref().unwrap().slots[4], Some(runes(1)));
    }

    #[test]
    fn the_window_shuts_when_the_member_walks_out_of_reach() {
        let (mut app, _, friend) = party(30.0);
        app.update();
        open_on(&mut app, friend);
        app.world_mut()
            .get_mut::<Transform>(friend)
            .unwrap()
            .translation
            .x = 400.0;
        app.update();
        assert_eq!(app.world().resource::<Bed>().kept, None);
        assert!(!app.world().resource::<Open>().is_open(Panel::Goods));
    }
}
