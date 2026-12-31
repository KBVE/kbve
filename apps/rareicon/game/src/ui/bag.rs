//! The bag grid, with kind chips and a search box. A narrowed bag is drawn
//! packed rather than with holes; squares keep their real slot via [`BagCell`].

use crate::ui::pointed::{Pointed, Pressable};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use kbve_i18n::I18n;

use super::widget::{Fill, cell, label, row};
use super::{Body, Panel, Tip, Told, Typing, theme};
use crate::GameSet;
use crate::actor::attire::{Slot, Wearing};
use crate::actor::memao::MemaoArt;
use crate::i18n::keys::{self, bag};
use crate::ui::inventory::{BAG_SLOTS, Carried, Stack};
use rareicon_world::wear::Where;

/// Six rows of nine: as wide as the search and its chips above.
pub const COLUMNS: usize = 9;

/// Kinds a player sorts by, not the code's. Empty kinds are still offered so
/// the chip row never changes shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    All,
    Garb,
    Rune,
    Drink,
    Flower,
    Material,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::All,
        Kind::Garb,
        Kind::Rune,
        Kind::Drink,
        Kind::Flower,
        Kind::Material,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Kind::All => bag::kind::ALL,
            Kind::Garb => bag::kind::GARB,
            Kind::Rune => bag::kind::RUNE,
            Kind::Drink => bag::kind::DRINK,
            Kind::Flower => bag::kind::FLOWER,
            Kind::Material => bag::kind::MATERIAL,
        }
    }

    pub fn holds(self, stack: &Stack) -> bool {
        matches!(
            (self, stack),
            (Kind::All, _)
                | (Kind::Garb, Stack::Garb(_))
                | (Kind::Rune, Stack::Rune { .. })
                | (Kind::Drink, Stack::Drink { .. })
                | (Kind::Material, Stack::Material { .. })
                | (Kind::Flower, Stack::Flower { .. })
        )
    }
}

/// A resource, not panel state: the body is rebuilt on every change, which
/// would throw away anything kept on a square, search text included.
#[derive(Resource, Default, Debug)]
pub struct Looking {
    pub kind: Kind,
    pub words: String,
    pub typing: bool,
}

impl Looking {
    /// A whole bag draws its empty squares too; a narrowed one has none to show.
    pub fn whole(&self) -> bool {
        self.kind == Kind::All && self.words.trim().is_empty()
    }

    /// Case-insensitive substring match: half the hoods are not named "hood..." first.
    pub fn wants(&self, stack: &Stack) -> bool {
        if !self.kind.holds(stack) {
            return false;
        }
        let words = self.words.trim().to_lowercase();
        words.is_empty() || stack.name().to_lowercase().contains(&words)
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct BagCell(pub usize);

#[derive(Component, Debug, Clone, Copy)]
struct Chip(Kind);

#[derive(Component, Debug)]
struct SearchBox;

pub struct BagPanelPlugin;

/// Writes [`Typing`] every frame; another box that wants the keyboard runs after.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Focusing;

impl Plugin for BagPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Looking>()
            .init_resource::<Funds>()
            .add_message::<Tapped>()
            .add_systems(
                Update,
                (
                    // `type_into` before the game reads keys, so a click on the
                    // box silences the game that same frame.
                    (
                        focus.in_set(Focusing),
                        type_into,
                        pick_kind,
                        (hand_on, (put_on, drink_what_is_clicked))
                            .chain()
                            .after(super::drag::LetGo),
                    )
                        .chain()
                        .in_set(GameSet::Input),
                    (fill, tell).chain().in_set(GameSet::Present),
                ),
            );
    }
}

/// What this end's player has to spend, in copper, as the server last said:
/// kept in a purse, not in the bag's squares.
#[derive(Resource, Default, Debug)]
pub struct Funds(pub u64);

#[allow(clippy::too_many_arguments)]
fn fill(
    mut commands: Commands,
    assets: Res<AssetServer>,
    painted: Res<crate::actor::memao::Painted>,
    icons: super::icons::Icons,
    // Absent for a frame or two at startup until the grids are cut.
    art: Option<Res<MemaoArt>>,
    mut carried: Carried,
    looking: Res<Looking>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    // Switching party member swaps the bag without anything reading as
    // changed, so the last bearer is tracked here.
    mut shown_for: Local<Option<Entity>>,
    open: Res<super::Open>,
    // A shut bag is not rebuilt on every rune spent; it catches up when opened.
    mut stale: Local<bool>,
    funds: Res<Funds>,
    near: Res<super::hand::Near>,
    party: Res<crate::actor::party::Party>,
    i18n: Res<I18n>,
) {
    let bearer = carried.who();
    if carried.changed()
        || *shown_for != bearer
        || art.as_ref().is_some_and(|art| art.is_added())
        || looking.is_changed()
        || funds.is_changed()
        || near.is_changed()
    {
        *stale = true;
        *shown_for = bearer;
    }
    if !*stale || !open.is_open(Panel::Bag) {
        return;
    }
    *stale = false;
    let held: Vec<Option<Stack>> = carried
        .get()
        .map_or_else(|| vec![None; BAG_SLOTS], |bag| bag.slots.to_vec());
    let used = carried.get().map_or(0, |bag| bag.used());
    for (entity, body, children) in &bodies {
        if body.0 != Panel::Bag {
            continue;
        }
        super::clear_body(&mut commands, children);

        let header = header(&mut commands, &looking, &i18n);
        commands.entity(entity).add_child(header);
        if let Some(offer) = super::hand::offer(&mut commands, &near, &party) {
            commands.entity(entity).add_child(offer);
        }

        let shown: Vec<(usize, Option<Stack>)> = match looking.whole() {
            true => held.iter().copied().enumerate().collect(),
            false => held
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, held)| held.is_some_and(|stack| looking.wants(&stack)))
                .collect(),
        };
        let found = shown.len();

        let mut line = None;
        for (row_at, (at, held)) in shown.into_iter().enumerate() {
            let held = &held;
            if row_at % COLUMNS == 0 {
                let fresh = commands.spawn(row(theme::GAP)).id();
                commands.entity(entity).add_child(fresh);
                line = Some(fresh);
            }
            let fill = if held.is_some() {
                Fill::Holding
            } else {
                Fill::Empty
            };
            let square = commands
                .spawn((BagCell(at), Pressable, fill, cell(fill)))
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

        let said = tally(&i18n, looking.whole(), used, found);
        let tally = commands.spawn(label(said, theme::TEXT, theme::FAINT)).id();
        commands.entity(entity).add_child(tally);
        let said = i18n.fmt(
            bag::PURSE,
            &[("money", &crate::i18n::money(&i18n, funds.0))],
        );
        let purse = commands.spawn(label(said, theme::TEXT, theme::INK)).id();
        commands.entity(entity).add_child(purse);
    }
}

/// Filtered, the useful number is matches found, not squares used.
fn tally(i18n: &I18n, whole: bool, used: usize, found: usize) -> String {
    match (whole, found) {
        (true, _) => i18n.fmt(bag::USED, &[("used", &used), ("slots", &BAG_SLOTS)]),
        (false, 0) => i18n.get(bag::NOTHING_MATCHES).to_string(),
        (false, found) => i18n.count(bag::MATCHES, found as u64, &[]),
    }
}

/// `told` with what `garb` adds, where its row says it adds anything.
fn what_it_does(told: Told, garb: rareicon_world::items::Garb, i18n: &I18n) -> Told {
    let line = |key, points: u32| i18n.fmt(key, &[("points", &points)]);
    let told = match (garb.bite(), garb.attack()) {
        (0, 0) => told,
        (0, points) => told.and(line(bag::ATTACK, points)),
        (points, _) => told.and(line(bag::BITE, points)),
    };
    let told = match garb.armor() {
        0 => told,
        points => told.and(line(bag::ARMOR, points)),
    };
    match garb.sigil() {
        Some(sigil) => {
            let name = &rareicon_world::items::get(sigil).name;
            relic(
                told.and(i18n.fmt(bag::BOUND, &[("sigil", name)])),
                sigil,
                i18n,
            )
        }
        None => told,
    }
}

/// `told` with whose art `key`'s picture is, where it is a relic.
fn relic(told: Told, key: rareicon_world::items::ItemKey, i18n: &I18n) -> Told {
    let Some(shipped) = crate::relics::of(key) else {
        return told;
    };
    told.and(i18n.get(keys::relic::TOOLTIP_LABEL)).and(i18n.fmt(
        keys::relic::TOOLTIP_CREDIT,
        &[("author", &shipped.author), ("licence", &shipped.licence)],
    ))
}

/// Across the pip in the corner of a bound garment's square.
const PIP: f32 = 6.0;

/// Exhaustive, so a new slot cannot reach the tooltip unworded.
fn worn_on(slot: Slot) -> &'static str {
    match slot {
        Slot::Shirt => bag::worn::SHIRT,
        Slot::Jacket => bag::worn::JACKET,
        Slot::Bottoms => bag::worn::BOTTOMS,
        Slot::Belt => bag::worn::BELT,
        Slot::Socks => bag::worn::SOCKS,
        Slot::Shoes => bag::worn::SHOES,
        Slot::Gloves => bag::worn::GLOVES,
        Slot::Shoulders => bag::worn::SHOULDERS,
        Slot::Wings => bag::worn::WINGS,
        Slot::Eyes => bag::worn::EYES,
        Slot::Hat => bag::worn::HAT,
        Slot::Axe => bag::worn::AXE,
        Slot::Pick => bag::worn::PICK,
        Slot::Farm => bag::worn::FARM,
        Slot::Sword => bag::worn::SWORD,
    }
}

/// What a square shows of what it holds: the row's own picture where it has
/// one, else a garment or a bottle drawn, the rest counted.
pub(crate) fn picture(
    commands: &mut Commands,
    square: Entity,
    held: Option<Stack>,
    assets: &AssetServer,
    art: Option<&MemaoArt>,
    painted: &crate::actor::memao::Painted,
    icons: &super::icons::Icons,
) {
    if let Some(stack) = held
        && let Some(key) = rareicon_world::items::Stack::from(stack).item.key()
        && let Some(drawn) = icons.of(key)
    {
        let drawn = commands.spawn(drawn).id();
        commands.entity(square).add_child(drawn);
        if stack.count() > 1 {
            let tally = commands
                .spawn((
                    label(format!("{}", stack.count()), theme::TEXT, theme::INK),
                    Node {
                        position_type: PositionType::Absolute,
                        right: Val::Px(theme::EDGE * 2.0),
                        bottom: Val::Px(0.0),
                        ..default()
                    },
                ))
                .id();
            commands.entity(square).add_child(tally);
        }
        return;
    }
    match held {
        Some(Stack::Garb(garb)) => {
            if let Some(art) = art
                && let Some(picture) =
                    crate::actor::attire::icon(assets, art, painted, garb, theme::ICON_SIZE)
            {
                let drawn = commands.spawn(picture).id();
                commands.entity(square).add_child(drawn);
            }
            if garb.mark != 0 {
                let pip = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            right: Val::Px(theme::EDGE),
                            top: Val::Px(theme::EDGE),
                            width: Val::Px(PIP),
                            height: Val::Px(PIP),
                            border_radius: BorderRadius::all(Val::Px(PIP / 2.0)),
                            ..default()
                        },
                        BackgroundColor(theme::ACCENT),
                    ))
                    .id();
                commands.entity(square).add_child(pip);
            }
        }
        // Their own colours (`Paint::as_drawn`), dyed in the square alone.
        Some(Stack::Drink { what, count }) => {
            if count > 1 {
                let tally = commands
                    .spawn((
                        label(format!("{count}"), theme::TEXT, theme::INK),
                        Node {
                            position_type: PositionType::Absolute,
                            right: Val::Px(theme::EDGE * 2.0),
                            bottom: Val::Px(0.0),
                            ..default()
                        },
                    ))
                    .id();
                commands.entity(square).add_child(tally);
            }
            if let Some(art) = art {
                let picture = crate::actor::memao::icon(
                    assets,
                    art,
                    painted,
                    crate::actor::memao::Set::Daily,
                    "Drink",
                    what.vessel(),
                    crate::actor::memao::Paint::as_drawn(),
                    what.frame(),
                    theme::ICON_SIZE,
                );
                let drawn = commands.spawn(picture).id();
                commands
                    .entity(drawn)
                    .entry::<ImageNode>()
                    .and_modify(move |mut node| node.color = what.tint());
                commands.entity(square).add_child(drawn);
            }
        }
        Some(
            stack @ (Stack::Flower { .. }
            | Stack::Rune { .. }
            | Stack::Material { .. }
            | Stack::Tool { .. }),
        ) => {
            let tally = commands
                .spawn(label(
                    format!("x{}", stack.count()),
                    theme::TEXT,
                    theme::INK,
                ))
                .id();
            commands.entity(square).add_child(tally);
        }
        None => {}
    }
}

fn header(commands: &mut Commands, looking: &Looking, i18n: &I18n) -> Entity {
    // A cursor while focused, so it is never in doubt where a letter goes.
    let (said, ink) = match (looking.words.is_empty(), looking.typing) {
        (true, false) => (i18n.get(bag::SEARCH).to_string(), theme::FAINT),
        (true, true) => ("|".to_string(), theme::ACCENT),
        (false, typing) => (
            match typing {
                true => format!("{}|", looking.words),
                false => looking.words.clone(),
            },
            theme::INK,
        ),
    };
    let box_edge = match looking.typing {
        true => theme::ACCENT,
        false => theme::CELL_EDGE,
    };

    let search = commands
        .spawn((
            SearchBox,
            Pressable,
            Node {
                width: Val::Px(theme::CELL_SIZE * 2.6),
                height: Val::Px(theme::TITLE_HEIGHT),
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(6.0)),
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::CELL_EMPTY),
            BorderColor::all(box_edge),
            children![label(said, theme::TEXT, ink)],
        ))
        .id();

    let chips: Vec<Entity> = Kind::ALL
        .into_iter()
        .map(|kind| {
            let on = kind == looking.kind;
            commands
                .spawn((
                    Chip(kind),
                    Pressable,
                    Node {
                        height: Val::Px(theme::TITLE_HEIGHT),
                        align_items: AlignItems::Center,
                        padding: UiRect::horizontal(Val::Px(7.0)),
                        border: UiRect::all(Val::Px(theme::EDGE)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                        ..default()
                    },
                    BackgroundColor(match on {
                        true => theme::CELL_HOVER,
                        false => theme::CELL,
                    }),
                    BorderColor::all(match on {
                        true => theme::ACCENT,
                        false => theme::CELL_EDGE,
                    }),
                    children![label(
                        i18n.get(kind.title()).to_string(),
                        theme::SMALL_TEXT,
                        match on {
                            true => theme::INK,
                            false => theme::FAINT,
                        },
                    )],
                ))
                .id()
        })
        .collect();

    let bar = commands.spawn(row(theme::GAP)).id();
    commands.entity(bar).add_child(search);
    commands.entity(bar).add_children(&chips);
    bar
}

/// Any click elsewhere, including on a bag square, takes focus away.
fn focus(
    mut looking: ResMut<Looking>,
    mut typing: ResMut<Typing>,
    mouse: Res<ButtonInput<MouseButton>>,
    boxes: Query<&Pointed, With<SearchBox>>,
) {
    if mouse.just_pressed(MouseButton::Left) {
        let on_box = boxes
            .iter()
            .any(|interaction| *interaction != Pointed::None);
        if looking.typing != on_box {
            looking.typing = on_box;
        }
    }
    // Every frame: the gate is per-frame and its consumer clears it.
    typing.0 = looking.typing;
}

/// Reads keyboard messages, not button state: the gate has swallowed that, and
/// messages carry the layout's character rather than the US key.
fn type_into(
    mut looking: ResMut<Looking>,
    mut typing: ResMut<Typing>,
    mut pressed: MessageReader<KeyboardInput>,
    open: Res<super::Open>,
    mut keys: Option<ResMut<ButtonInput<KeyCode>>>,
) {
    // Closing the bag while focused would leave the game deaf with no way out.
    if !open.is_open(Panel::Bag) && looking.typing {
        looking.typing = false;
        typing.0 = false;
    }
    if !looking.typing {
        return;
    }

    // The key that lets the keyboard go is still the box's: the gate opens
    // this frame, and unswallowed it would take a trade or shut a window too.
    let mut done = |key: KeyCode| {
        if let Some(keys) = keys.as_deref_mut() {
            keys.reset(key);
        }
    };
    for press in pressed.read() {
        if press.state != ButtonState::Pressed {
            continue;
        }
        match &press.logical_key {
            Key::Backspace => {
                looking.words.pop();
            }
            // Enter keeps the search; Escape clears it.
            Key::Enter => {
                looking.typing = false;
                typing.0 = false;
                done(KeyCode::Enter);
            }
            Key::Escape => {
                looking.words.clear();
                looking.typing = false;
                typing.0 = false;
                done(KeyCode::Escape);
            }
            Key::Space => looking.words.push(' '),
            Key::Character(said) => {
                // Some layouts deliver control characters here.
                looking
                    .words
                    .extend(said.chars().filter(|glyph| !glyph.is_control()));
            }
            _ => {}
        }
    }
}

/// Clicking the active chip resets to everything.
fn pick_kind(mut looking: ResMut<Looking>, chips: Query<(&Pointed, &Chip), Changed<Pointed>>) {
    for (interaction, chip) in &chips {
        if *interaction != Pointed::Pressed {
            continue;
        }
        looking.kind = match looking.kind == chip.0 {
            true => Kind::All,
            false => chip.0,
        };
    }
}

/// A bag square the player used, for a server to rule on online.
#[derive(Message, Debug, Clone, Copy)]
#[cfg_attr(
    not(feature = "net"),
    allow(dead_code, reason = "only a server reads it")
)]
pub enum Tapped {
    /// The garment in it was put on, in its slot.
    PutOn(usize, crate::actor::attire::Slot),
    /// The drink or food in it was swallowed.
    Sipped(usize),
    /// What is worn in a slot was taken off, from the wardrobe rather than a square.
    TookOff(crate::actor::attire::Slot),
    /// All of it was offered to the nearest other player.
    Offered(usize),
}

/// Shift hands a square to the party member whose bag is open beside, else
/// the nearest; Alt offers it to another player; Ctrl is not used because it
/// sits down.
pub(crate) fn held(keys: Option<&ButtonInput<KeyCode>>) -> (bool, bool) {
    let Some(keys) = keys else {
        return (false, false);
    };
    (
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
        keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
    )
}

/// The party member nearest `from`, in hand reach, other than `bearer`.
fn nearest_member(
    bearer: Entity,
    from: Vec2,
    members: &Query<(Entity, &Transform), Members>,
) -> Option<Entity> {
    members
        .iter()
        .filter(|(who, _)| *who != bearer)
        .map(|(who, at)| (who, from.distance(at.translation.truncate())))
        .filter(|(_, away)| *away <= rareicon_world::items::HAND_REACH)
        .min_by(|one, other| one.1.total_cmp(&other.1))
        .map(|(who, _)| who)
}

/// Who a square can be handed to: a living member of the party with a bag.
type Members = (
    With<crate::actor::party::PartyMember>,
    With<crate::ui::inventory::Bag>,
    Without<crate::actor::vitals::Dead>,
);

fn hand_on(
    carried: Carried,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    members: Query<(Entity, &Transform), Members>,
    bed: Option<Res<super::bed::Bed>>,
    bags: Query<&crate::ui::inventory::Bag, Without<crate::actor::player::Player>>,
    mut give: MessageWriter<crate::ui::inventory::Give>,
    mut tapped: MessageWriter<Tapped>,
    mut clicked: MessageReader<super::drag::Clicked>,
) {
    let (shift, alt) = held(keys.as_deref());
    if !shift && !alt {
        return;
    }
    let (Some(bearer), Some(bag)) = (carried.who(), carried.get()) else {
        return;
    };
    let beside = match bed.as_ref().and_then(|bed| bed.kept) {
        Some(super::bed::Kept::Member(who)) if who != bearer => Some(who),
        _ => None,
    };
    for super::drag::Clicked(square) in clicked.read() {
        // Shift on the open member's square hands it back.
        if let (super::drag::Square::Bed(square), Some(member), true) = (*square, beside, shift) {
            let Some(Some(stack)) = bags.get(member).ok().and_then(|bag| bag.slots.get(square))
            else {
                continue;
            };
            give.write(crate::ui::inventory::Give {
                from: member,
                to: bearer,
                square,
                count: stack.count(),
            });
            continue;
        }
        let super::drag::Square::Bag(square) = *square else {
            continue;
        };
        let Some(stack) = bag.slots[square] else {
            continue;
        };
        if alt {
            tapped.write(Tapped::Offered(square));
            continue;
        }
        let Ok((_, at)) = members.get(bearer) else {
            continue;
        };
        match beside.or_else(|| nearest_member(bearer, at.translation.truncate(), &members)) {
            Some(to) => {
                give.write(crate::ui::inventory::Give {
                    from: bearer,
                    to,
                    square,
                    count: stack.count(),
                });
            }
            None => info!("ui: nobody of the party is near enough to hand that to"),
        }
    }
}

fn put_on(
    mut carried: Carried,
    mut wearing: Wearing,
    mut tapped: MessageWriter<Tapped>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut clicked: MessageReader<super::drag::Clicked>,
    clock: Res<crate::world::clock::Clock>,
) {
    if held(keys.as_deref()) != (false, false) {
        return;
    }
    let (Some(mut bag), Some(mut worn)) = (carried.get_mut(), wearing.get_mut()) else {
        return;
    };
    for super::drag::Clicked(square) in clicked.read() {
        let super::drag::Square::Bag(square) = *square else {
            continue;
        };
        let Some(Stack::Garb(garb)) = bag.slots[square] else {
            continue;
        };
        tapped.write(Tapped::PutOn(square, garb.slot));
        worn.change(garb.slot, &mut bag.0, Some(square), clock.0);
    }
}

/// Separate from [`put_on`]: they share only the click. A body already drinking
/// (`drink::Sipping`) is skipped before anything is spent, or the bottle would
/// vanish with no animation.
fn drink_what_is_clicked(
    mut carried: Carried,
    mut tapped: MessageWriter<Tapped>,
    mut drank: MessageWriter<crate::actor::drink::Drank>,
    who: Query<
        Entity,
        (
            With<crate::actor::player::Player>,
            Without<crate::actor::drink::Sipping>,
        ),
    >,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut clicked: MessageReader<super::drag::Clicked>,
) {
    if held(keys.as_deref()) != (false, false) {
        return;
    }
    let (Some(mut bag), Ok(who)) = (carried.get_mut(), who.single()) else {
        return;
    };
    for super::drag::Clicked(square) in clicked.read() {
        let super::drag::Square::Bag(square) = *square else {
            continue;
        };
        let Some(stack) = bag.slots[square].as_mut() else {
            continue;
        };
        let drink = match stack {
            Stack::Drink { what, .. } => Some(*what),
            _ => None,
        };
        if rareicon_world::items::Stack::from(*stack)
            .item
            .swallowed()
            .is_none()
        {
            continue;
        }
        let left = stack.count() - 1;
        rareicon_world::items::Heap::set_count(stack, left);
        // No empty stacks left behind; same rule as `Bag::spend`.
        if left == 0 {
            bag.slots[square] = None;
        }
        tapped.write(Tapped::Sipped(square));
        if let Some(what) = drink {
            drank.write(crate::actor::drink::Drank::alone(who, what));
        }
    }
}

/// A line for each thing the row's drink does, as `pack::sip` does them.
fn what_a_drink_does(what: crate::actor::drink::Drink, i18n: &I18n) -> Vec<String> {
    use rareicon_world::items::{burns, cures, rouses, sharpens, shields};

    let back = what.restores();
    let (mana, rage) = rouses(what.key());
    let mut lines = Vec::new();
    if let Some(burns) = burns(what.key()) {
        lines.push(i18n.fmt(bag::DRINK_THROWN, &[("burns", &burns)]));
    }
    if let Some((attack, lasts)) = sharpens(what.key()) {
        lines.push(i18n.fmt(
            bag::DRINK_SHARPENS,
            &[("attack", &attack), ("seconds", &(lasts as u32))],
        ));
    }
    if back.health + back.energy > 0 {
        lines.push(i18n.fmt(
            bag::DRINK,
            &[("health", &back.health), ("energy", &back.energy)],
        ));
    }
    if mana > 0 {
        lines.push(i18n.fmt(bag::DRINK_MANA, &[("mana", &mana)]));
    }
    if rage > 0 {
        lines.push(i18n.fmt(bag::DRINK_RAGE, &[("rage", &rage)]));
    }
    if cures(what.key()) {
        lines.push(i18n.get(bag::DRINK_CURES).to_string());
    }
    if shields(what.key()) {
        lines.push(i18n.get(bag::DRINK_SHIELDS).to_string());
    }
    lines
}

fn tell(
    mut tip: ResMut<Tip>,
    carried: Carried,
    clock: Res<crate::world::clock::Clock>,
    cells: Query<(&Pointed, &BagCell)>,
    i18n: Res<I18n>,
) {
    let Some(bag) = carried.get() else {
        return;
    };
    for (interaction, square) in &cells {
        if *interaction == Pointed::None {
            continue;
        }
        let Some(stack) = bag.slots[square.0] else {
            continue;
        };
        tip.0 = Some(match stack {
            Stack::Garb(garb) => {
                let told = Told::of(garb.name()).and(i18n.get(worn_on(garb.slot)));
                what_it_does(told, garb.into(), &i18n)
            }
            Stack::Flower { .. } | Stack::Material { .. } | Stack::Tool { .. } => {
                let told = Told::of(stack.name()).counted(stack.count());
                let item = rareicon_world::items::Stack::from(stack).item;
                let told = match item.key() {
                    Some(key) => relic(told, key, &i18n),
                    None => told,
                };
                let eaten = item.swallowed();
                let told = match eaten.map(rareicon_world::items::restores) {
                    Some((health, energy)) => {
                        told.and(i18n.fmt(bag::DRINK, &[("health", &health), ("energy", &energy)]))
                    }
                    None => told,
                };
                let told = match eaten.and_then(rareicon_world::items::lingers) {
                    Some((health, lasts)) => told.and(i18n.fmt(
                        bag::FOOD_LINGERS,
                        &[("health", &(health as u32)), ("seconds", &(lasts as u32))],
                    )),
                    None => told,
                };
                match super::inventory::freshness(&i18n, &stack, Where::Open, clock.0) {
                    Some(fresh) => told.and(fresh),
                    None => told,
                }
            }
            Stack::Drink { what, .. } => what_a_drink_does(what, &i18n)
                .into_iter()
                .fold(Told::of(stack.name()).counted(stack.count()), Told::and),
            Stack::Rune { spell, .. } => Told::of(stack.name())
                .counted(stack.count())
                .and(spell.told()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::actor::attire::{Garb, Slot};
    use crate::actor::spell::Spell;

    fn one_of_each() -> [Stack; 3] {
        [
            Stack::Garb(Garb {
                slot: Slot::Shirt,
                pick: 1,
                hue: 0,
                worn: rareicon_world::wear::Stamp::NEW,
                mark: 0,
            }),
            Stack::Rune {
                spell: Spell::HolyShield,
                count: 3,
            },
            Stack::Flower {
                species: 0,
                count: 2,
                worn: rareicon_world::wear::Stamp::NEW,
            },
        ]
    }

    #[test]
    fn a_garment_bound_with_a_relic_says_whose_art_it_is() {
        let i18n = crate::i18n::english();
        let shipped = &crate::relics::all()[0];
        let mut garb = rareicon_world::items::Garb::new(rareicon_world::items::Slot::Shirt, 1, 0);
        garb.mark = shipped.key.0;
        let told = what_it_does(Told::of("Shirt"), garb, &i18n);
        let at = told
            .lines
            .iter()
            .position(|line| line == i18n.get(keys::relic::TOOLTIP_LABEL))
            .expect("a relic line");
        let credit = &told.lines[at + 1];
        assert!(credit.contains(&shipped.author) && credit.contains(&shipped.licence));
        assert!(!credit.contains("{{"), "{credit}");

        let plain = what_it_does(
            Told::of("Shirt"),
            rareicon_world::items::Garb::new(rareicon_world::items::Slot::Shirt, 1, 0),
            &i18n,
        );
        assert!(!plain.lines.iter().any(|line| line == "Relic"));
    }

    #[test]
    fn the_tally_counts_squares_or_matches() {
        let i18n = crate::i18n::english();
        assert_eq!(
            tally(&i18n, true, 4, 0),
            format!("4 of {BAG_SLOTS} squares used")
        );
        assert_eq!(
            tally(&i18n, false, 4, 0),
            "0 matches — nothing in the bag answers to that"
        );
        assert_eq!(tally(&i18n, false, 4, 1), "1 match");
        assert_eq!(tally(&i18n, false, 4, 2), "2 matches");
    }

    #[test]
    fn a_garment_says_where_it_is_worn() {
        let i18n = crate::i18n::english();
        for slot in [Slot::Shirt, Slot::Shoulders, Slot::Farm, Slot::Sword] {
            assert_eq!(i18n.get(worn_on(slot)), format!("Worn on the {slot:?}"));
        }
        for kind in Kind::ALL {
            assert_ne!(i18n.get(kind.title()), kind.title());
        }
    }

    #[test]
    fn a_chip_keeps_its_own_kind_and_nothing_else() {
        let [garb, rune, flower] = one_of_each();
        assert!(Kind::Garb.holds(&garb) && !Kind::Garb.holds(&rune));
        assert!(Kind::Rune.holds(&rune) && !Kind::Rune.holds(&flower));
        assert!(Kind::Flower.holds(&flower) && !Kind::Flower.holds(&garb));
        for stack in one_of_each() {
            assert!(Kind::All.holds(&stack), "a chip for everything dropped one");
        }
    }

    #[test]
    fn the_box_matches_anywhere_in_a_name_and_ignores_case() {
        let looking = Looking {
            kind: Kind::All,
            words: "  SHIELD ".to_string(),
            typing: true,
        };
        let rune = Stack::Rune {
            spell: Spell::HolyShield,
            count: 1,
        };
        assert!(
            looking.wants(&rune),
            "searching for {:?} missed {}",
            looking.words,
            rune.name()
        );

        let flower = Stack::Flower {
            species: 0,
            count: 1,
            worn: rareicon_world::wear::Stamp::NEW,
        };
        assert!(!looking.wants(&flower), "the search matched everything");
    }

    #[test]
    fn a_kind_and_a_word_narrow_together() {
        // AND, not OR.
        let looking = Looking {
            kind: Kind::Rune,
            words: "holy".to_string(),
            typing: false,
        };
        let [gear, rune, flower] = one_of_each();
        assert!(looking.wants(&rune));
        assert!(!looking.wants(&flower));
        assert!(!looking.wants(&gear));
    }

    #[test]
    fn an_untouched_bag_is_shown_whole() {
        assert!(Looking::default().whole());
        assert!(
            !Looking {
                kind: Kind::Rune,
                ..default()
            }
            .whole()
        );
        assert!(
            !Looking {
                words: "hat".to_string(),
                ..default()
            }
            .whole()
        );
        // Whitespace is not a search, or a stray space empties the bag.
        assert!(
            Looking {
                words: "   ".to_string(),
                ..default()
            }
            .whole()
        );
    }

    fn typing_at(words: &str) -> App {
        let mut app = App::new();
        app.init_resource::<Typing>()
            .init_resource::<super::super::Open>()
            .insert_resource(Looking {
                words: words.to_string(),
                typing: true,
                ..default()
            })
            .add_message::<KeyboardInput>()
            .add_systems(Update, type_into);
        app.world_mut()
            .resource_mut::<super::super::Open>()
            .toggle(Panel::Bag);
        app
    }

    fn press(app: &mut App, key: Key) {
        let window = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }

    #[test]
    fn letters_land_in_the_box_and_backspace_takes_them_out() {
        let mut app = typing_at("");
        press(&mut app, Key::Character("h".into()));
        press(&mut app, Key::Character("a".into()));
        press(&mut app, Key::Character("t".into()));
        assert_eq!(app.world().resource::<Looking>().words, "hat");

        press(&mut app, Key::Backspace);
        assert_eq!(app.world().resource::<Looking>().words, "ha");

        press(&mut app, Key::Space);
        press(&mut app, Key::Character("x".into()));
        assert_eq!(app.world().resource::<Looking>().words, "ha x");
    }

    #[test]
    fn enter_keeps_the_search_and_escape_throws_it_away() {
        let mut app = typing_at("hat");
        press(&mut app, Key::Enter);
        let looking = app.world().resource::<Looking>();
        assert_eq!(looking.words, "hat", "finishing a search cleared it");
        assert!(!looking.typing, "the box kept the keyboard");
        assert!(
            !app.world().resource::<Typing>().0,
            "the game is still deaf"
        );

        let mut app = typing_at("hat");
        press(&mut app, Key::Escape);
        let looking = app.world().resource::<Looking>();
        assert!(looking.words.is_empty(), "escape left the search on");
        assert!(!looking.typing);
    }

    /// The Enter that finishes a search is not also a press the game sees,
    /// whichever way the frame orders the gate and the box.
    #[test]
    fn the_key_that_finishes_a_search_goes_no_further() {
        let mut app = typing_at("hat");
        app.init_resource::<ButtonInput<KeyCode>>();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        press(&mut app, Key::Enter);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Enter) && !keys.pressed(KeyCode::Enter));
    }

    #[test]
    fn closing_the_bag_gives_the_keyboard_back() {
        let mut app = typing_at("hat");
        app.world_mut()
            .resource_mut::<super::super::Open>()
            .toggle(Panel::Bag);
        app.update();

        assert!(!app.world().resource::<Looking>().typing);
        assert!(!app.world().resource::<Typing>().0);
    }

    #[test]
    fn a_swallowed_keyboard_holds_nothing_down() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Typing(true))
            .add_systems(Update, super::super::swallow_keys);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW),
            "a key held while typing still reached the game"
        );
    }

    #[test]
    fn a_narrowed_square_still_knows_which_slot_it_is() {
        let mut bag = crate::ui::inventory::Bag::default();
        bag.slots[7] = Some(Stack::Rune {
            spell: Spell::HolyShield,
            count: 1,
        });
        let looking = Looking {
            kind: Kind::Rune,
            ..default()
        };
        let shown: Vec<usize> = bag
            .slots
            .iter()
            .enumerate()
            .filter(|(_, held)| held.is_some_and(|stack| looking.wants(&stack)))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(shown, vec![7], "the filter renumbered the squares");
    }

    /// With a member's bag open beside, Shift hands to that member and not
    /// the nearest, and Shift on its square hands it back.
    #[test]
    fn shift_hands_to_the_member_open_beside_and_back() {
        use crate::actor::party::PartyMember;
        use crate::actor::player::Player;
        use crate::ui::bed::{Bed, Kept};
        use crate::ui::drag::{Clicked, Square};
        use crate::ui::inventory::{Bag, Give};

        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bed>()
            .add_message::<Give>()
            .add_message::<Tapped>()
            .add_message::<Clicked>()
            .add_systems(Update, hand_on);
        let [garb, rune, _] = one_of_each();
        let mut held = Bag::default();
        held.slots[0] = Some(rune);
        let me = app
            .world_mut()
            .spawn((Player, PartyMember, held, Transform::default()))
            .id();
        app.world_mut().spawn((
            PartyMember,
            Bag::default(),
            Transform::from_xyz(5.0, 0.0, 0.0),
        ));
        let mut theirs = Bag::default();
        theirs.slots[2] = Some(garb);
        let far = app
            .world_mut()
            .spawn((PartyMember, theirs, Transform::from_xyz(60.0, 0.0, 0.0)))
            .id();
        app.world_mut().resource_mut::<Bed>().kept = Some(Kept::Member(far));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);

        let given = |app: &mut App, square| {
            app.world_mut().write_message(Clicked(square));
            app.update();
            app.world_mut()
                .resource_mut::<Messages<Give>>()
                .drain()
                .map(|give| (give.from, give.to, give.square, give.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(given(&mut app, Square::Bag(0)), vec![(me, far, 0, 3)]);
        assert_eq!(given(&mut app, Square::Bed(2)), vec![(far, me, 2, 1)]);
    }

    #[test]
    fn the_bag_is_a_whole_grid() {
        assert_eq!(BAG_SLOTS % COLUMNS, 0);
    }
}
