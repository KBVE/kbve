//! The commander's panel along the foot of the screen: who is chosen and how
//! each of those squads stands, and every order a key gives as a button with
//! its key on it. A button is pressed as its key is, through `command`, so an
//! order has one way to the server whichever was used.

use bevy::prelude::*;
use kbve_i18n::I18n;
use mmorpg_net::dim2::{BeatKind, SquadDoing, SquadRoll, SquadStance};
use rareicon_world::squad::SCOUTS;

use super::beats::{self, BORDER, PATROL, ROUTE};
use super::glyphs::{self, Glyph, Glyphs};
use super::idle::IDLE;
use super::{
    CHARGE, FALL_IN, FORMATION, GUARD, HOLD, NEXT_GENERAL, Order, STANCES, STOP, WHOLE_ARMY,
};
use crate::i18n::keys::war;
use crate::ui::pointed::{Pointed, Pressable};
use crate::ui::theme;
use crate::ui::widget::label;

/// The panel's root, to take down with the war.
#[derive(Component)]
pub(super) struct Panel;

/// Where the chosen squads' cards go.
#[derive(Component)]
pub(super) struct Cards;

/// A button that presses this key.
#[derive(Component, Clone, Copy)]
pub(super) struct Presses(pub(super) KeyCode);

/// A button's icon, which the formation's changes with the shape.
#[derive(Component)]
pub(super) struct Icon;

/// The line under the card: what the button under the pointer does, or how
/// to give orders at all.
#[derive(Component)]
pub(super) struct Says;

/// A squad's portrait, which a press chooses that squad alone by.
#[derive(Component, Clone, Copy)]
pub(super) struct Picks(u8);

/// The ? button, which shows or hides every order and its key.
#[derive(Component)]
pub(super) struct Asks;

/// The list of every order and its key, hidden until asked for.
#[derive(Component)]
pub(super) struct Help;

/// Under the panel: a press there is the panel's, not the ground's.
#[derive(Component)]
pub(super) struct OnPanel;

const BUTTON: f32 = 44.0;
/// Screen pixels an icon's texel is drawn at.
const ICON_SCALE: f32 = 2.0;
const COLUMNS: u16 = 5;
const CARD_WIDE: f32 = 58.0;
const PORTRAIT: f32 = 32.0;
const ROWS: f32 = 3.0;
const BAR_HIGH: f32 = 4.0;

/// The buttons, in the order they stand, by the key each presses: a row of
/// orders, a row of how to stand, a row of standing orders and the army.
const BUTTONS: [KeyCode; 15] = [
    CHARGE,
    STOP,
    HOLD,
    GUARD,
    FALL_IN,
    KeyCode::KeyZ,
    KeyCode::KeyX,
    KeyCode::KeyC,
    FORMATION,
    IDLE,
    PATROL,
    BORDER,
    ROUTE,
    WHOLE_ARMY,
    NEXT_GENERAL,
];

/// What a key's button shows, given what is chosen.
fn glyph_of(key: KeyCode, order: &Order) -> Glyph {
    match key {
        FORMATION => match order.shape {
            super::Shape::Line => Glyph::Line,
            super::Shape::Column => Glyph::Column,
            super::Shape::Wedge => Glyph::Wedge,
        },
        HOLD => Glyph::Hold,
        GUARD => Glyph::Guard,
        FALL_IN => Glyph::Rejoin,
        STOP => Glyph::Stop,
        CHARGE => Glyph::Charge,
        WHOLE_ARMY => Glyph::All,
        NEXT_GENERAL => Glyph::Next,
        IDLE => Glyph::Idle,
        PATROL => Glyph::Patrol,
        BORDER => Glyph::Border,
        ROUTE => Glyph::Route,
        _ => match STANCES.iter().find(|(one, _)| *one == key) {
            Some((_, SquadStance::Aggressive)) => Glyph::Aggressive,
            Some((_, SquadStance::Guarding)) => Glyph::Guarding,
            _ => Glyph::Defensive,
        },
    }
}

/// Whether a key's button only means something with squads chosen.
fn wants_a_choice(key: KeyCode) -> bool {
    !matches!(key, FORMATION | WHOLE_ARMY | NEXT_GENERAL | IDLE)
}

/// What a key's button is called, given what is chosen.
fn named(key: KeyCode, order: &Order) -> &'static str {
    match key {
        FORMATION => match order.shape {
            super::Shape::Line => war::LINE,
            super::Shape::Column => war::COLUMN,
            super::Shape::Wedge => war::WEDGE,
        },
        HOLD => war::HOLD,
        GUARD => war::GUARD,
        FALL_IN => war::REJOIN,
        STOP => war::STOP,
        CHARGE => war::CHARGE,
        WHOLE_ARMY => war::ALL,
        NEXT_GENERAL => war::NEXT,
        IDLE => war::IDLE,
        PATROL => war::PATROL,
        BORDER => war::BORDER,
        ROUTE => war::ROUTE,
        _ => match STANCES.iter().find(|(one, _)| *one == key) {
            Some((_, SquadStance::Aggressive)) => war::AGGRESSIVE,
            Some((_, SquadStance::Guarding)) => war::GUARDING,
            _ => war::DEFENSIVE,
        },
    }
}

/// The letter printed on a key's button.
fn key_letter(key: KeyCode) -> String {
    match key {
        KeyCode::Period => ".".to_string(),
        _ => format!("{key:?}").trim_start_matches("Key").to_string(),
    }
}

/// Whether a key's button stands lit: the stance every chosen squad is in, or
/// a march that fights its way waiting on its click.
fn lit(key: KeyCode, order: &Order) -> bool {
    if key == CHARGE {
        return order.charging;
    }
    if let Some(kind) = beats::kind_of(key) {
        return order.drawing.as_ref().is_some_and(|one| one.kind == kind);
    }
    let Some((_, stance)) = STANCES.iter().find(|(one, _)| *one == key) else {
        return false;
    };
    let chosen = order.named();
    let Some(roll) = &order.roll else {
        return false;
    };
    let stances: Vec<SquadStance> = roll
        .squads
        .iter()
        .filter(|one| chosen.contains(&one.squad))
        .map(|one| one.stance)
        .collect();
    !stances.is_empty() && stances.iter().all(|one| one == stance)
}

pub(super) fn raise(mut commands: Commands, i18n: Res<I18n>, mut images: ResMut<Assets<Image>>) {
    let made = Glyphs::made(&mut images);
    let icon = glyphs::SIDE as f32 * ICON_SCALE;
    let buttons: Vec<Entity> = BUTTONS
        .iter()
        .map(|key| {
            commands
                .spawn((
                    Presses(*key),
                    OnPanel,
                    Pressable,
                    Node {
                        width: Val::Px(BUTTON),
                        height: Val::Px(BUTTON),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(theme::EDGE)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
                        ..default()
                    },
                    BackgroundColor(theme::CELL),
                    BorderColor::all(theme::CELL_EDGE),
                    children![
                        (
                            Icon,
                            ImageNode::new(made.of(Glyph::Stop)).with_color(theme::PARCHMENT),
                            Node {
                                width: Val::Px(icon),
                                height: Val::Px(icon),
                                ..default()
                            },
                        ),
                        (
                            label(key_letter(*key), theme::SMALL_TEXT, theme::BRASS_DIM),
                            Node {
                                position_type: PositionType::Absolute,
                                top: Val::Px(1.0),
                                left: Val::Px(3.0),
                                ..default()
                            },
                        ),
                    ],
                ))
                .id()
        })
        .collect();
    commands.insert_resource(made);
    let grid = commands
        .spawn(Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::px(COLUMNS, BUTTON),
            column_gap: Val::Px(theme::GAP),
            row_gap: Val::Px(theme::GAP),
            ..default()
        })
        .add_children(&buttons)
        .id();
    let cards = commands
        .spawn((
            Cards,
            Node {
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_content: AlignContent::Center,
                column_gap: Val::Px(theme::GAP),
                row_gap: Val::Px(theme::GAP),
                ..default()
            },
            children![label(
                i18n.get(war::NOBODY),
                theme::SMALL_TEXT,
                theme::FAINT
            )],
        ))
        .id();
    let says = commands
        .spawn((
            Says,
            label(i18n.get(war::ASK), theme::SMALL_TEXT, theme::FAINT),
        ))
        .id();
    let asks = commands
        .spawn((
            Asks,
            OnPanel,
            Pressable,
            Node {
                width: Val::Px(theme::TITLE_HEIGHT),
                height: Val::Px(theme::TITLE_HEIGHT),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::TITLE_HEIGHT / 2.0)),
                ..default()
            },
            BackgroundColor(theme::CELL),
            BorderColor::all(theme::CELL_EDGE),
            children![label("?", theme::SMALL_TEXT, theme::BRASS)],
        ))
        .id();
    let hint = commands
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(theme::ROW_GAP),
            ..default()
        })
        .add_children(&[asks, says])
        .id();
    let lines: Vec<Entity> = i18n
        .get(war::HELP)
        .split(" / ")
        .map(|line| {
            commands
                .spawn(label(line, theme::SMALL_TEXT, theme::PARCHMENT))
                .id()
        })
        .collect();
    let help = plate(&mut commands, &lines);
    commands.entity(help).insert((
        Panel,
        Help,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            bottom: Val::Px(card_high() + theme::GAP),
            left: Val::Px(theme::GAP),
            max_width: Val::Px(theme::TIP_WIDTH * 3.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: Val::Px(2.0),
            padding: UiRect::all(Val::Px(theme::PAD)),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS * 2.0)),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
    let chosen = plate(&mut commands, &[cards, hint]);
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(card_wide()),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Start,
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER - 1),
        ))
        .add_child(chosen);
    let card = plate(&mut commands, &[grid]);
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER - 1),
        ))
        .add_child(card);
}

/// Screen pixels the command card's plate takes from the left edge.
pub(super) fn card_wide() -> f32 {
    let columns = f32::from(COLUMNS);
    BUTTON * columns + theme::GAP * (columns - 1.0) + (theme::PAD + theme::EDGE) * 2.0
}

/// Screen pixels the command card's plate stands from the foot.
fn card_high() -> f32 {
    BUTTON * ROWS + theme::GAP * (ROWS - 1.0) + (theme::PAD + theme::EDGE) * 2.0
}

/// A plate along the foot of the screen holding `pieces`, pressed as the panel.
fn plate(commands: &mut Commands, pieces: &[Entity]) -> Entity {
    commands
        .spawn((
            OnPanel,
            Pressable,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(theme::ROW_GAP),
                padding: UiRect::all(Val::Px(theme::PAD)),
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::top(Val::Px(theme::RADIUS * 2.0)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::PANEL_EDGE),
        ))
        .add_children(pieces)
        .id()
}

/// A press on a button is its key, for `command` to carry out next.
/// A press on a portrait chooses that squad alone, and on ? shows or hides
/// the help.
pub(super) fn press(
    buttons: Query<(&Pointed, &Presses), Changed<Pointed>>,
    portraits: Query<(&Pointed, &Picks), Changed<Pointed>>,
    asks: Query<&Pointed, (With<Asks>, Changed<Pointed>)>,
    mut help: Query<&mut Node, With<Help>>,
    mut order: ResMut<Order>,
) {
    for (pointed, presses) in &buttons {
        if *pointed == Pointed::Pressed {
            order.clicked.push(presses.0);
        }
    }
    for (pointed, picks) in &portraits {
        if *pointed == Pointed::Pressed {
            order.chosen = vec![picks.0];
        }
    }
    if asks.iter().any(|pointed| *pointed == Pointed::Pressed) {
        for mut node in &mut help {
            node.display = match node.display {
                Display::None => Display::Flex,
                _ => Display::None,
            };
        }
    }
}

/// Whether the pointer is over the panel, so a press there orders nobody.
pub(super) fn over(pieces: &Query<&Pointed, With<OnPanel>>) -> bool {
    pieces.iter().any(|pointed| *pointed != Pointed::None)
}

/// A squad's portrait as the roll says.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Card {
    squad: u8,
    standing: u8,
    broken: bool,
    group: Option<usize>,
    doing: Glyph,
}

/// What a squad is about, as its portrait shows it: broken over all else,
/// its stance while it only stands.
fn doing_of(roll: &SquadRoll) -> Glyph {
    if roll.broken {
        return Glyph::Broken;
    }
    match roll.doing {
        SquadDoing::Stand => match roll.stance {
            SquadStance::Aggressive => Glyph::Aggressive,
            SquadStance::Guarding => Glyph::Guarding,
            SquadStance::Defensive => Glyph::Defensive,
        },
        SquadDoing::March => Glyph::March,
        SquadDoing::Hold => Glyph::Hold,
        SquadDoing::Attack(_) => Glyph::Charge,
        SquadDoing::Guard(_) => Glyph::Guard,
        SquadDoing::Beat(BeatKind::Patrol) => Glyph::Patrol,
        SquadDoing::Beat(BeatKind::Border) => Glyph::Border,
        SquadDoing::Beat(BeatKind::Route) => Glyph::Route,
    }
}

/// Keeps the buttons' icons and lights, the line under them, and the cards up
/// with what is chosen. Cards are laid again only when what they say changes.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    order: Res<Order>,
    i18n: Res<I18n>,
    made: Option<Res<Glyphs>>,
    mut buttons: Query<(
        &Presses,
        &Pointed,
        &Children,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut icons: Query<&mut ImageNode, With<Icon>>,
    mut says: Query<&mut Text, With<Says>>,
    cards: Query<Entity, With<Cards>>,
    mut shown: Local<Vec<Card>>,
    mut commands: Commands,
) {
    let anybody = !order.named().is_empty();
    let mut pointed_at = None;
    for (presses, pointed, children, mut back, mut edge) in &mut buttons {
        let key = presses.0;
        if *pointed != Pointed::None {
            pointed_at = Some(key);
        }
        let lit = lit(key, &order);
        let tint = match (lit, anybody || !wants_a_choice(key)) {
            (true, _) => theme::BRASS,
            (false, true) => theme::PARCHMENT,
            (false, false) => theme::FAINT,
        };
        for child in children {
            if let Ok(mut icon) = icons.get_mut(*child) {
                let glyph = made.as_ref().map(|made| made.of(glyph_of(key, &order)));
                if let Some(glyph) = glyph
                    && icon.image != glyph
                {
                    icon.image = glyph;
                }
                if icon.color != tint {
                    icon.color = tint;
                }
            }
        }
        let fill = match pointed {
            Pointed::None => theme::CELL,
            _ => theme::CELL_HOVER,
        };
        back.set_if_neq(BackgroundColor(fill));
        let rim = match lit {
            true => theme::BRASS,
            false => theme::CELL_EDGE,
        };
        edge.set_if_neq(BorderColor::all(rim));
    }
    let line = match pointed_at {
        Some(key) => format!("{} ({})", i18n.get(named(key, &order)), key_letter(key)),
        None => i18n.get(war::ASK).to_string(),
    };
    for mut text in &mut says {
        if text.0 != line {
            text.0 = line.clone();
        }
    }
    let chosen = order.named();
    let now: Vec<Card> = chosen
        .iter()
        .map(|squad| {
            let roll = order
                .roll
                .iter()
                .flat_map(|roll| &roll.squads)
                .find(|one| one.squad == *squad);
            let group = super::badges::group_of(&order.groups, *squad);
            Card {
                squad: *squad,
                standing: roll.map_or(0, |one| one.standing),
                broken: roll.is_some_and(|one| one.broken),
                group,
                doing: roll.map_or(Glyph::Defensive, doing_of),
            }
        })
        .collect();
    if *shown == now {
        return;
    }
    let (Ok(holder), Some(made)) = (cards.single(), made) else {
        return;
    };
    commands.entity(holder).despawn_children();
    if now.is_empty() {
        let none = commands
            .spawn(label(
                i18n.get(war::NOBODY),
                theme::SMALL_TEXT,
                theme::FAINT,
            ))
            .id();
        commands.entity(holder).add_child(none);
    }
    for one in &now {
        let card = card(&mut commands, one, &made);
        commands.entity(holder).add_child(card);
    }
    *shown = now;
}

fn card(commands: &mut Commands, card: &Card, made: &Glyphs) -> Entity {
    let Card {
        squad,
        standing,
        broken,
        group,
        doing,
    } = *card;
    let whole = SCOUTS as f32;
    let share = (f32::from(standing) / whole).clamp(0.0, 1.0);
    let (back, bar, tint) = match (broken, standing) {
        (_, 0) => (theme::CELL_EMPTY, theme::FAINT, theme::FAINT),
        (true, _) => (theme::CELL, theme::DANGER, theme::DANGER),
        (false, _) => (theme::CELL, theme::OURS, theme::PARCHMENT),
    };
    commands
        .spawn((
            Picks(squad),
            OnPanel,
            Pressable,
            Node {
                width: Val::Px(CARD_WIDE),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                padding: UiRect::all(Val::Px(theme::GAP)),
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                ..default()
            },
            BackgroundColor(back),
            BorderColor::all(theme::CELL_EDGE),
            children![
                (
                    Node {
                        justify_content: JustifyContent::SpaceBetween,
                        ..default()
                    },
                    children![
                        label(format!("#{}", squad + 1), theme::SMALL_TEXT, theme::BRASS),
                        label(
                            group.map(|digit| digit.to_string()).unwrap_or_default(),
                            theme::SMALL_TEXT,
                            theme::PARCHMENT
                        ),
                    ],
                ),
                (
                    Node {
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    children![(
                        ImageNode::new(made.of(doing)).with_color(tint),
                        Node {
                            width: Val::Px(PORTRAIT),
                            height: Val::Px(PORTRAIT),
                            ..default()
                        },
                    )],
                ),
                (
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(BAR_HIGH),
                        ..default()
                    },
                    BackgroundColor(theme::CELL_EMPTY),
                    children![(
                        Node {
                            width: Val::Percent(share * 100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(bar),
                    )],
                ),
                (
                    label(
                        format!("{standing}/{SCOUTS}"),
                        theme::SMALL_TEXT,
                        theme::INK
                    ),
                    Node {
                        align_self: AlignSelf::Center,
                        ..default()
                    },
                ),
            ],
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_prints_the_key_it_presses() {
        assert_eq!(key_letter(KeyCode::KeyF), "F");
        assert_eq!(key_letter(FALL_IN), "R");
        let letters: Vec<String> = BUTTONS.iter().map(|key| key_letter(*key)).collect();
        assert!(letters.iter().all(|one| one.len() == 1), "{letters:?}");
    }

    #[test]
    fn each_button_has_its_own_icon_and_the_formation_s_follows_the_shape() {
        let mut order = super::super::tests::with_generals();
        let mut drawn: Vec<Glyph> = BUTTONS.iter().map(|key| glyph_of(*key, &order)).collect();
        drawn.sort_by_key(|glyph| format!("{glyph:?}"));
        drawn.dedup();
        assert_eq!(drawn.len(), BUTTONS.len(), "two buttons share an icon");
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes.push(glyph_of(FORMATION, &order));
            order.pressed(FORMATION);
        }
        assert_eq!(shapes, [Glyph::Line, Glyph::Column, Glyph::Wedge]);
        assert!(!wants_a_choice(WHOLE_ARMY) && wants_a_choice(HOLD));
    }

    #[test]
    fn a_portrait_shows_what_its_squad_is_about_and_broken_over_all() {
        let mut roll = SquadRoll {
            squad: 0,
            at: Vec2::ZERO,
            standing: 5,
            stance: SquadStance::Guarding,
            broken: false,
            doing: SquadDoing::Stand,
            road: Vec::new(),
        };
        assert_eq!(doing_of(&roll), Glyph::Guarding);
        roll.doing = SquadDoing::March;
        assert_eq!(doing_of(&roll), Glyph::March);
        roll.doing = SquadDoing::Beat(BeatKind::Route);
        assert_eq!(doing_of(&roll), Glyph::Route);
        roll.broken = true;
        assert_eq!(doing_of(&roll), Glyph::Broken);
    }

    #[test]
    fn the_formation_button_names_each_shape_f_goes_round() {
        let mut order = super::super::tests::with_generals();
        let mut names = Vec::new();
        for _ in 0..4 {
            names.push(named(FORMATION, &order));
            order.pressed(FORMATION);
        }
        assert_eq!(names, [war::LINE, war::COLUMN, war::WEDGE, war::LINE]);
    }

    #[test]
    fn the_stance_every_chosen_squad_is_in_is_lit_and_no_other() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![0, 1];
        let mut roll = order.roll.clone().unwrap();
        let squad = |squad, stance| mmorpg_net::dim2::SquadRoll {
            squad,
            at: Vec2::ZERO,
            standing: 5,
            stance,
            broken: false,
            doing: mmorpg_net::dim2::SquadDoing::Stand,
            road: Vec::new(),
        };
        roll.squads = vec![
            squad(0, SquadStance::Defensive),
            squad(1, SquadStance::Defensive),
        ];
        order.heard(roll.clone());
        assert!(lit(KeyCode::KeyC, &order));
        assert!(!lit(KeyCode::KeyZ, &order));
        roll.squads[1].stance = SquadStance::Aggressive;
        order.heard(roll);
        assert!(!lit(KeyCode::KeyC, &order), "a mixed choice lit one stance");
        assert!(!lit(HOLD, &order));
        assert!(!lit(CHARGE, &order));
        order.pressed(CHARGE);
        assert!(
            lit(CHARGE, &order),
            "a march waiting on its click was not lit"
        );
    }
}
