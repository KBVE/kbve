//! A cart's bed, a barrel, a shop's shelf or a party member's bag, open
//! beside the bag: what the server says is in it, drawn as the bag's squares
//! are, whose it is, and what a shop asks for each.

use crate::ui::pointed::{Pointed, Pressable};
use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::items::Pack;
use rareicon_world::thievery::Lock;
use rareicon_world::transport::cart::CartId;
use rareicon_world::vessel::{Keeper, Vessel};
use rareicon_world::wear::Where;

use super::bag::{COLUMNS, picture};
use super::widget::{Fill, cell, label, row};
use super::{Body, Open, Panel, Tip, Told, theme};
use crate::GameSet;
use crate::actor::memao::{MemaoArt, Painted};
use crate::actor::party::Party;
use crate::i18n::keys;
use crate::ui::inventory::Stack;

/// Whose a cart is, as this end's player sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Whose {
    #[default]
    Nobody,
    Yours,
    Theirs,
}

/// What is open beside the bag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Cart(CartId),
    /// By its house's south-west inside tile.
    Shop(IVec2),
    /// A barrel, by where it stands.
    Vessel(Vessel),
    /// A player's vault, by whose it is.
    Vault(u64),
    /// Another of the party's own bodies' bags, by the body.
    Member(Entity),
}

impl Kept {
    /// Where what is in it sits, by the row of what holds it: asked once,
    /// as it is opened, since a barrel is found by its piece.
    pub fn keeps(self) -> Where {
        match self {
            Kept::Cart(cart) => rareicon_world::transport::cart::laid()
                .get(usize::from(cart.0))
                .map_or(Where::Open, |laid| laid.kind.keeps()),
            Kept::Vessel(vessel) => vessel.keeps(),
            Kept::Shop(_) | Kept::Vault(_) | Kept::Member(_) => Where::Open,
        }
    }
}

/// The cart or shop open, if one is, and what is in it once the server has
/// said.
#[derive(Resource, Default, Debug)]
pub struct Bed {
    pub kept: Option<Kept>,
    /// What it is called: a hand cart, a wagon, the sign over a shop.
    pub title: &'static str,
    pub whose: Whose,
    /// Whether what is taken from it is paid for.
    pub sells: bool,
    pub goods: Option<Pack<Stack>>,
    /// Where what is in it sits, worked out as it opened; none is loose.
    pub keeps: Option<Where>,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct BedCell(pub usize);

/// The button that starts on a shop's lock.
#[derive(Component, Debug)]
struct PickIt;

pub struct BedPanelPlugin;

impl Plugin for BedPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bed>().add_systems(
            Update,
            (
                pick.in_set(GameSet::Input),
                (forget_when_shut, beside_the_bag, fill, tell)
                    .chain()
                    .in_set(GameSet::Present),
            ),
        );
    }
}

/// A window shut by its button or Escape lets the cart go too.
fn forget_when_shut(open: Res<Open>, mut bed: ResMut<Bed>) {
    if !open.is_open(Panel::Goods) && bed.kept.is_some() {
        *bed = Bed::default();
    }
}

/// Opened beside the bag it is loaded from, the bag moved over if the two
/// would not fit side by side where it stands. Over its first few frames: the
/// two are opened together, and the bag's width settles as its rows lay out.
fn beside_the_bag(
    open: Res<Open>,
    mut was_open: Local<bool>,
    mut pending: Local<u8>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    scale: Res<UiScale>,
    mut panels: Query<(&Panel, &mut Node, &ComputedNode)>,
) {
    let now = open.is_open(Panel::Goods);
    if now && !*was_open {
        *pending = SETTLES_IN;
    }
    *was_open = now;
    if *pending == 0 || !now || !open.is_open(Panel::Bag) {
        return;
    }
    let Some((bag_at, bag_size)) =
        panels
            .iter()
            .find(|(panel, ..)| **panel == Panel::Bag)
            .map(|(_, node, computed)| {
                (
                    Vec2::new(px(node.left), px(node.top)),
                    super::ui_box(computed),
                )
            })
    else {
        return;
    };
    let cart_size = panels
        .iter()
        .find(|(panel, ..)| **panel == Panel::Goods)
        .map_or(Vec2::ZERO, |(.., computed)| super::ui_box(computed));
    if bag_size.x <= 0.0 || cart_size.x <= 0.0 {
        return;
    }
    *pending -= 1;
    let room = window
        .single()
        .map_or(Vec2::ZERO, |window| window.size() / scale.0);
    let bag_left = bag_at
        .x
        .min(room.x - bag_size.x - theme::GAP - cart_size.x)
        .max(0.0);
    for (panel, mut node, _) in &mut panels {
        match panel {
            Panel::Bag if bag_left != bag_at.x => node.left = Val::Px(bag_left),
            Panel::Goods => {
                node.left = Val::Px(bag_left + bag_size.x + theme::GAP);
                node.top = Val::Px(bag_at.y);
            }
            _ => {}
        }
    }
}

/// Frames a window pair is placed again over after opening.
const SETTLES_IN: u8 = 8;

fn px(value: Val) -> f32 {
    match value {
        Val::Px(px) => px,
        _ => 0.0,
    }
}

fn fill(
    mut commands: Commands,
    bed: Res<Bed>,
    open: Res<Open>,
    icons: super::icons::Icons,
    assets: Res<AssetServer>,
    art: Option<Res<MemaoArt>>,
    painted: Res<Painted>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    party: Res<Party>,
    i18n: Res<I18n>,
) {
    if !open.is_open(Panel::Goods) || !(bed.is_changed() || open.is_changed()) {
        return;
    }
    for (entity, body, children) in &bodies {
        if body.0 != Panel::Goods {
            continue;
        }
        super::clear_body(&mut commands, children);
        let said = match bed.kept {
            Some(Kept::Member(who)) => {
                let name = party
                    .members()
                    .iter()
                    .find(|member| member.who == who)
                    .map_or("", |member| member.name.as_str());
                match name {
                    "You" => i18n.get(keys::bed::OWN_BAG).to_string(),
                    name => i18n.fmt(keys::bed::MEMBER_BAG, &[("name", &name)]),
                }
            }
            _ => i18n.fmt(heading_of(&bed), &[("title", &bed.title)]),
        };
        let heading = commands.spawn(label(said, theme::TEXT, theme::INK)).id();
        commands.entity(entity).add_child(heading);
        if bed.sells {
            let button = commands
                .spawn((
                    PickIt,
                    Pressable,
                    cell(Fill::Holding),
                    children![label(
                        i18n.get(keys::bed::PICK_LOCK),
                        theme::TEXT,
                        theme::INK
                    )],
                ))
                .id();
            commands
                .entity(button)
                .entry::<Node>()
                .and_modify(|mut node| {
                    node.width = Val::Auto;
                    node.padding = UiRect::horizontal(Val::Px(theme::PAD));
                });
            commands.entity(entity).add_child(button);
        }
        let Some(goods) = bed.goods.as_ref() else {
            let said = match bed.whose {
                Whose::Theirs => keys::bed::LOCKED,
                _ => keys::bed::LOOKING,
            };
            let waiting = commands
                .spawn(label(i18n.get(said), theme::TEXT, theme::FAINT))
                .id();
            commands.entity(entity).add_child(waiting);
            continue;
        };
        let mut line = None;
        for (at, held) in goods.slots.iter().enumerate() {
            if at % COLUMNS == 0 {
                let fresh = commands.spawn(row(theme::GAP)).id();
                commands.entity(entity).add_child(fresh);
                line = Some(fresh);
            }
            let fill = match held {
                Some(_) => Fill::Holding,
                None => Fill::Empty,
            };
            let square = commands
                .spawn((BedCell(at), Pressable, fill, cell(fill)))
                .id();
            picture(
                &mut commands,
                square,
                *held,
                &assets,
                art.as_deref(),
                &painted,
                &icons,
            );
            if let Some(line) = line {
                commands.entity(line).add_child(square);
            }
        }
        let said = i18n.fmt(
            keys::bed::USED,
            &[("used", &goods.used()), ("squares", &goods.slots.len())],
        );
        let tally = commands.spawn(label(said, theme::TEXT, theme::FAINT)).id();
        commands.entity(entity).add_child(tally);
    }
}

/// The heading of anything but a party member's bag, as a key over `{{title}}`.
fn heading_of(bed: &Bed) -> &'static str {
    use keys::bed::*;
    match (bed.kept, bed.sells, bed.whose) {
        (Some(Kept::Shop(house)), true, _)
            if rareicon_world::furnished::stall_at(house).is_some() =>
        {
            STALL
        }
        (Some(Kept::Shop(_)), true, _) => SHOP,
        (Some(Kept::Shop(_)), false, _) => SHOP_PICKED,
        (Some(Kept::Vessel(vessel)), _, Whose::Theirs) => match (vessel.keeper(), &bed.goods) {
            (Keeper::Household(_), None) => HOUSEHOLD,
            (Keeper::Household(_), Some(_)) => HOUSEHOLD_PICKED,
            (_, None) => TOWN,
            (_, Some(_)) => TOWN_PICKED,
        },
        (Some(Kept::Vault(_)), _, _) => VAULT,
        (_, _, Whose::Nobody) => NOBODYS,
        (_, _, Whose::Yours) => YOURS,
        (_, _, Whose::Theirs) => THEIRS,
    }
}

fn tell(
    mut tip: ResMut<Tip>,
    bed: Res<Bed>,
    clock: Res<crate::world::clock::Clock>,
    cells: Query<(&Pointed, &BedCell)>,
    i18n: Res<I18n>,
) {
    let Some(goods) = bed.goods.as_ref() else {
        return;
    };
    for (interaction, square) in &cells {
        if *interaction == Pointed::None {
            continue;
        }
        let Some(Some(stack)) = goods.slots.get(square.0) else {
            continue;
        };
        let told = Told::of(stack.name()).counted(stack.count());
        let keeps = bed.keeps.unwrap_or(Where::Open);
        let told = match super::inventory::freshness(&i18n, stack, keeps, clock.0) {
            Some(fresh) => told.and(fresh),
            None => told,
        };
        let key = rareicon_world::items::Stack::from(*stack).item.key();
        tip.0 = Some(match (bed.sells, key) {
            (true, Some(key)) => {
                let held: u16 = goods
                    .slots
                    .iter()
                    .flatten()
                    .map(|held| rareicon_world::items::Stack::from(*held))
                    .filter(|held| held.item.key() == Some(key))
                    .map(|held| held.count)
                    .sum();
                let price = rareicon_world::stock::price_now(key, held);
                told.and(i18n.fmt(
                    keys::bed::EACH,
                    &[("price", &rareicon_world::money::said(u64::from(price)))],
                ))
            }
            _ => told,
        });
    }
}

/// A shop's lock asked to be worked, by its game.
fn pick(
    bed: Res<Bed>,
    buttons: Query<&Pointed, (Changed<Pointed>, With<PickIt>)>,
    mut games: MessageWriter<super::thievery::Open>,
) {
    let Some(Kept::Shop(house)) = bed.kept else {
        return;
    };
    if buttons.iter().any(|pressed| *pressed == Pointed::Pressed) {
        games.write(super::thievery::Open::Lock(Lock::Shop(house)));
    }
}
